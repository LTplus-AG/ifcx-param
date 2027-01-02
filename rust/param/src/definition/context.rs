// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Evaluation context outside a definition's own inputs (`spec/context.md`, and `spec/hashes-records.md`,
//! `sourceHash` `context` and `cuts`).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::eval::{json, Failure, Meter, Run};
use super::{
    expr_error, invalid, is_expr, length, token, utf16_order, Definition, Loader, Member, NameKind,
};
use crate::expr::{field_name, is_id, EvalError, EvalErrorCode, Type, Val, Values};
use crate::jcs::Value;

/// Side of an evaluated instance (`spec/hashes-records.md`, `sourceHash` `context`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Handedness {
    /// Default unmirrored orientation (`"normal"`).
    #[default]
    Normal,
    /// Mirrored orientation (`"mirrored"`).
    Mirrored,
}

impl Handedness {
    /// The canonical string form written to `handedness` bindings and `sourceHash` preimages.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Mirrored => "mirrored",
        }
    }

    /// The side a reflection gives.
    pub(crate) fn other(self) -> Self {
        match self {
            Self::Normal => Self::Mirrored,
            Self::Mirrored => Self::Normal,
        }
    }

    /// The side [`Handedness::as_str`] writes as `s`, or `None` for another string.
    pub fn parse(s: &str) -> Option<Self> {
        [Self::Normal, Self::Mirrored]
            .into_iter()
            .find(|side| side.as_str() == s)
    }
}

/// An opening cut recorded in a cut host's stamp (`spec/hashes-records.md`, `sourceHash` `cuts`).
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// The node path of the opening.
    pub child: String,
    /// The name of its void child.
    pub void: String,
    /// Digest of the evaluated void geometry.
    pub digest: String,
    /// 4x4 transform matrix placing the void in the host frame.
    pub transform: [[f64; 4]; 4],
}

/// External context supplied to [`super::Definition::evaluate_in`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Context {
    /// Instance handedness inherited across non-shared and shared `use` evaluations.
    pub handedness: Handedness,
    /// What each context the definition declares is bound to (1.1, `spec/context.md`): the values of its
    /// fields in stored form, a quantity in SI. One that is missing is unbound, a field that is missing
    /// or of another type is one the binding lacks, and a name that the definition does not declare is ignored.
    pub bound: BTreeMap<String, BTreeMap<String, Value>>,
    /// The `cutHeight` of the project's bake profile (1.1), which the effective profile of a definition that
    /// declares a view cut has. It binds no context: [`super::Definition::context_from`] does.
    pub cut_height: Option<f64>,
    /// Whether this evaluation is a generated child (`use`), which always records handedness.
    pub generated: bool,
    /// A generated child's stored `$mirrorX` flag, independent of expression handedness.
    pub mirror_x: bool,
    /// The digest of each `BodyBase` child of a cut host by its name (`spec/cuts.md`, The stamp), `None` unless
    /// this is a cut host with a known base.
    pub base: Option<BTreeMap<String, String>>,
    /// Cuts applied to a cut host, sorted canonically by `(child, void)`.
    pub cuts: Vec<Cut>,
}

/// What stands around an occurrence in its file, from which [`super::Definition::context_from`] binds the
/// contexts it declares.
#[derive(Debug, Clone, Default)]
pub struct Surroundings<'a> {
    /// The node it is a child of.
    pub host: Option<HostNode<'a>>,
    /// The `cutHeight` of the project's bake profile.
    pub cut_height: Option<f64>,
    /// How far its origin lies above its storey: the z translations from the child of the storey down to the
    /// occurrence, added in that order. `None` when it is in no storey or a placement on the way is not upright.
    pub elevation: Option<f64>,
}

/// The node that a hosted occurrence is a child of.
#[derive(Debug, Clone, Default)]
pub struct HostNode<'a> {
    /// The code of its composed `bsi::ifc::class`.
    pub class: Option<&'a str>,
    /// The `outputs` of its current derived record, `None` for a plain host.
    pub outputs: Option<&'a Value>,
    /// The host definition for type checking its outputs. Without it the caller supplies checked values.
    pub definition: Option<&'a Definition>,
    /// Its composed attributes.
    pub attributes: BTreeMap<&'a str, &'a Value>,
}

pub(crate) fn utf16_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Validates and canonically sorts `cuts` for `sourceHash` and `bodyKey` preimages.
pub(crate) fn cuts_value(cuts: &[Cut]) -> Result<Value, Failure> {
    let mut ordered: Vec<&Cut> = cuts.iter().collect();
    ordered.sort_by(|a, b| utf16_cmp(&a.child, &b.child).then_with(|| utf16_cmp(&a.void, &b.void)));
    let mut out = Vec::with_capacity(ordered.len());
    for cut in ordered {
        let mut matrix = Vec::with_capacity(4);
        for row in cut.transform {
            let mut row_vals = Vec::with_capacity(4);
            for cell in row {
                if !cell.is_finite() {
                    return Err(Run::fail("#/inputs", "nonFinite"));
                }
                row_vals.push(Value::Number(if cell == 0.0 { 0.0 } else { cell }));
            }
            matrix.push(Value::Array(row_vals));
        }
        out.push(Value::Object(BTreeMap::from([
            ("child".to_string(), Value::String(cut.child.clone())),
            ("void".to_string(), Value::String(cut.void.clone())),
            ("digest".to_string(), Value::String(cut.digest.clone())),
            ("transform".to_string(), Value::Array(matrix)),
        ])));
    }
    Ok(Value::Array(out))
}

#[cfg(not(test))]
type Class = String;

#[cfg(test)]
use tests::Class;

/// A context that a definition declares (`spec/context.md`, Declaration).
#[derive(Debug, Clone)]
pub(super) struct Declared {
    /// `from: "parent"`, and not a kind.
    pub(super) parent: bool,
    /// The IFC classes the host may have; empty for any.
    // The document retains the ordered list. Binding only tests membership.
    class: BTreeSet<Class>,
    required: bool,
    pub(super) provides: BTreeMap<String, Field>,
}

/// A field that a context provides.
#[derive(Debug, Clone)]
pub(super) struct Field {
    pub(super) ty: Type,
    /// The output of a parametric host that gives it.
    pub(super) output: Option<String>,
    /// The attribute of a plain host that gives it.
    pub(super) attribute: Option<String>,
}

/// What a run reads of each declared context that is bound: the fields its binding has.
pub(super) type Bindings = BTreeMap<String, BTreeMap<String, Val>>;

/// What an expression or a `use` names of the contexts of a document, in every branch.
#[derive(Debug, Clone, Default)]
pub(super) struct Named(BTreeMap<String, BTreeSet<String>>);

impl Named {
    /// The `sourceHash` `context` of an instance with `bindings`: each context in it that is bound, with
    /// the fields in it that the binding has.
    fn value<'a>(&'a self, bindings: &'a Bindings) -> impl Iterator<Item = (String, Value)> + 'a {
        self.0.iter().filter_map(|(name, fields)| {
            let bound = bindings.get(name)?;
            let fields = (bound.iter())
                .filter(|(f, _)| fields.contains(*f))
                .map(|(f, v)| (f.clone(), json(v)));
            Some((name.clone(), Value::Object(fields.collect())))
        })
    }
}

/// What the expressions and the `use` ops of the canonical document `doc` name of `contexts`. A `use` that
/// passes a context on names every field of it. An iterative walk, as `names_handedness` is.
pub(super) fn named(doc: &Value, contexts: &BTreeMap<String, Declared>) -> Named {
    let mut out = Named::default();
    if contexts.is_empty() {
        return out;
    }
    let mut passed = BTreeSet::new();
    let mut stack = vec![doc];
    while let Some(v) = stack.pop() {
        let m = match v {
            Value::Array(items) => {
                stack.extend(items);
                continue;
            }
            Value::Object(m) => m,
            _ => continue,
        };
        let list = |k: &str| match m.get(k) {
            Some(Value::Array(a)) => a.as_slice(),
            _ => &[],
        };
        let op = match m.get("op") {
            Some(Value::String(op)) => op.as_str(),
            _ => "",
        };
        if is_expr(m) && op == "ref" {
            if let Some(Value::String(name)) = list("args").first() {
                if contexts.contains_key(name) {
                    let fields = out.0.entry(name.clone()).or_default();
                    if let Some(Value::String(field)) = list("args").get(1) {
                        fields.insert(field.clone());
                    }
                }
            }
            continue;
        }
        if op == "use" {
            for item in list("context") {
                if let Value::String(name) = item {
                    passed.insert(name);
                }
            }
        }
        stack.extend(m.values());
    }
    for name in passed {
        if let Some(c) = contexts.get(name) {
            let fields = out.0.entry(name.clone()).or_default();
            #[cfg(test)]
            tests::NAMED.with(|n| n.set(n.get() + c.provides.len()));
            fields.extend(c.provides.keys().cloned());
        }
    }
    out
}

impl Loader<'_> {
    /// Declares the contexts of `v`, the member `context` (`spec/context.md`, Declaration). A name whose
    /// declaration has an error is broken, so that no expression that reads it has another.
    pub(super) fn contexts(&mut self, v: Option<&Value>) -> BTreeMap<String, Declared> {
        let mut out = BTreeMap::new();
        let Some(m) = v.and_then(|v| self.keep(super::obj(v, "/context"))) else {
            return out;
        };
        for (name, declared) in utf16_order(m) {
            let path = format!("/context/{}", token(name));
            let fits = self.scope.declare(name, NameKind::Context);
            let fits = self.keep(fits.map_err(|e| expr_error(&path, e)));
            let found = self.context(declared, &path);
            match (fits, found) {
                (Some(()), Some(c)) => {
                    let fields = c.provides.iter().map(|(f, d)| (f.clone(), d.ty.clone()));
                    self.env.context_fields(name, &fields.collect());
                    out.insert(name.clone(), c);
                }
                _ => {
                    self.broken.insert(name.clone());
                }
            }
        }
        out
    }

    fn context(&mut self, v: &Value, path: &str) -> Option<Declared> {
        let m = self.keep(super::obj(v, path))?;
        let p = |k: &str| format!("{path}/{k}");
        let mut sound = true;
        let mut wrong = |me: &mut Self, at: &str, what: String| {
            me.report(invalid(at, what));
            sound = false;
        };
        let parent = match (m.get("from"), m.get("kind")) {
            (Some(Value::String(from)), None) if from == "parent" => true,
            (None, Some(Value::String(kind))) if kind == "viewCut" => false,
            (None, Some(Value::String(kind))) if kind == "level" || kind == "joins" => {
                let e = self.beyond("1.2", &p("kind"), format!("a context of kind {kind}"));
                self.report(e);
                return None;
            }
            (Some(_), None) => {
                wrong(self, &p("from"), "from is not \"parent\"".into());
                true
            }
            (None, Some(_)) => {
                wrong(self, &p("kind"), "not a kind of context".into());
                false
            }
            _ => {
                let what = "a context takes exactly one of from and kind".into();
                wrong(self, path, what);
                true
            }
        };
        if m.contains_key("max") {
            let e = self.beyond("1.2", &p("max"), "member \"max\"");
            self.report(e);
        }
        let members = [
            "from",
            "kind",
            "class",
            "required",
            "provides",
            "max",
            "label",
            "description",
        ];
        self.only(m, &members, path);
        let required = match m.get("required") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                wrong(self, &p("required"), "not a boolean".into());
                false
            }
        };
        let mut class = BTreeSet::new();
        match m.get("class") {
            None => {}
            Some(_) if !parent => {
                wrong(self, &p("class"), "only a parent has a class".into());
            }
            Some(Value::Array(list)) if !list.is_empty() => {
                for (i, c) in list.iter().enumerate() {
                    match c {
                        Value::String(c) if class.insert(Class::from(c.as_str())) => {}
                        _ => wrong(
                            self,
                            &format!("{}/{i}", p("class")),
                            "not a class, or one listed before".into(),
                        ),
                    }
                }
            }
            Some(_) => wrong(self, &p("class"), "not a list of classes".into()),
        }
        let mut provides = BTreeMap::new();
        let fields = m.get("provides");
        if let Some(fields) = fields.and_then(|f| self.keep(super::obj(f, &p("provides")))) {
            for (field, d) in utf16_order(fields) {
                let at = format!("{}/{}", p("provides"), token(field));
                match self.context_field(field, d, parent, &at) {
                    Some(d) => {
                        provides.insert(field.clone(), d);
                    }
                    None => sound = false,
                }
            }
        }
        sound.then_some(Declared {
            parent,
            class,
            required,
            provides,
        })
    }

    /// One field: its type, a value type, and for a host's where it comes from, by default its output
    /// of the same name.
    fn context_field(&mut self, id: &str, v: &Value, parent: bool, at: &str) -> Option<Field> {
        let m = self.keep(super::obj(v, at))?;
        self.only(m, &["type", "from"], at);
        let mut sound = true;
        if !is_id(id) {
            self.report(invalid(at, format!("{id:?} is outside the id grammar")));
            sound = false;
        }
        let ty = match m.get("type").and_then(Type::declared) {
            Some(Type::Enum(e)) if !self.enums.contains_key(&e) => None,
            Some(
                t @ (Type::Quantity(_)
                | Type::Integer
                | Type::Boolean
                | Type::String
                | Type::Enum(_)),
            ) => Some(t),
            _ => None,
        };
        if ty.is_none() {
            self.report(invalid(&format!("{at}/type"), "not a value type"));
        }
        if !parent && (id != "height" || ty.as_ref().is_some_and(|ty| *ty != length())) {
            let what = "a viewCut provides only height, a length";
            self.report(invalid(at, what));
            sound = false;
        }
        let (mut output, mut attribute) = (None, None);
        match m.get("from") {
            None => output = Some(id.to_string()),
            Some(from) if parent => {
                let from = self.keep(super::obj(from, &format!("{at}/from")))?;
                self.only(from, &["output", "attribute"], &format!("{at}/from"));
                for (k, to) in [("output", &mut output), ("attribute", &mut attribute)] {
                    match from.get(k) {
                        None => {}
                        Some(Value::String(s)) if !s.is_empty() => *to = Some(s.clone()),
                        Some(_) => {
                            self.report(invalid(&format!("{at}/from/{k}"), "not a name"));
                            sound = false;
                        }
                    }
                }
                if from.is_empty() {
                    let what = "neither an output nor an attribute";
                    self.report(invalid(&format!("{at}/from"), what));
                    sound = false;
                }
            }
            Some(_) => {
                let what = "the project gives the height of a viewCut";
                self.report(invalid(&format!("{at}/from"), what));
                sound = false;
            }
        }
        sound.then_some(Field {
            ty: ty?,
            output,
            attribute,
        })
    }

    /// The names a `use` passes on, its member `context` (`spec/context.md`, Generated children): each a host
    /// context declared here, and for a `ref` one that the nested definition declares as a host with no
    /// field that the one here lacks.
    pub(super) fn passed_contexts(
        &mut self,
        v: &Value,
        at: &str,
        nested: Option<&Definition>,
    ) -> Option<Vec<String>> {
        let Value::Array(list) = v else {
            self.report(invalid(at, "not a list of context names"));
            return None;
        };
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();
        for (i, name) in list.iter().enumerate() {
            let at = format!("{at}/{i}");
            let why = match name {
                Value::String(name) if self.broken.contains(name) => continue,
                Value::String(name) => match self.contexts.get(name) {
                    None => Some("no context that the definition declares".to_string()),
                    Some(c) if !c.parent => Some("only the host can be passed on".into()),
                    Some(_) if !seen.insert(name) => Some("passed on twice".into()),
                    Some(c) => {
                        // A definition's declarations are fixed throughout this load.
                        // Reuse the answer, but report a mismatch at each use site.
                        let why = nested.and_then(|d| {
                            self.context_fits
                                .entry((d.document_digest.clone(), name.clone()))
                                .or_insert_with(|| lacks(c, d.contexts.get(name)))
                                .clone()
                        });
                        out.push(name.clone());
                        why
                    }
                },
                _ => Some("not a name".into()),
            };
            if let Some(why) = why {
                self.report(invalid(&at, why));
            }
        }
        Some(out)
    }
}

/// Why the context `here` cannot be passed on as the context `there` of a nested definition.
fn lacks(here: &Declared, there: Option<&Declared>) -> Option<String> {
    let Some(there) = there.filter(|c| c.parent) else {
        return Some("the nested definition declares no host of this name".into());
    };
    #[cfg(test)]
    tests::CHECKED.with(|n| n.set(n.get() + 1));
    let field = (there.provides.iter()).find(|(f, d)| match here.provides.get(*f) {
        // Each definition has enums of its own.
        Some(h) => h.ty != d.ty || matches!(d.ty, Type::Enum(_)),
        None => true,
    });
    field.map(|(f, _)| format!("the nested definition reads {f}, which is not provided here"))
}

/// The two context queries used to order and prepare occurrences.
#[derive(Debug, Clone, Default)]
pub(super) struct Kinds {
    host: bool,
    view_cut: bool,
}

impl Kinds {
    pub(super) fn of(contexts: &BTreeMap<String, Declared>) -> Self {
        let mut kinds = Self::default();
        for c in contexts.values() {
            #[cfg(test)]
            tests::KINDS.with(|n| n.set(n.get() + 1));
            kinds.host |= c.parent;
            kinds.view_cut |= !c.parent;
        }
        kinds
    }
}

impl Definition {
    /// Whether an occurrence has to be evaluated after the node it is a child of: whether a declared context is
    /// its host (`spec/context.md`, Host).
    pub fn reads_host(&self) -> bool {
        self.kinds.host
    }

    /// Whether an occurrence takes something away from its host: whether `interface.voids` declares a void (`spec/cuts.md`,
    /// Voids).
    pub fn declares_voids(&self) -> bool {
        !self.voids.is_empty()
    }

    /// Whether the effective bake profile has the `cutHeight` of the project's: whether a declared context is a
    /// view cut.
    pub fn reads_view_cut(&self) -> bool {
        self.kinds.view_cut
    }

    /// The context of an occurrence of this definition with `around` around it (`spec/context.md`, Host and
    /// View cut). A host whose class a declaration does not list binds nothing. A field is the host's output of
    /// the name given, else its attribute, and the binding lacks one that is neither or has another type.
    pub fn context_from(&self, around: &Surroundings<'_>) -> Result<Context, Failure> {
        self.bind_host(around, &mut Meter::new(None, None), |_| None)
    }

    pub(super) fn bind_host<'a>(
        &self,
        around: &Surroundings<'_>,
        meter: &mut Meter<'_>,
        lookup: impl Fn(&str) -> Option<&'a Value>,
    ) -> Result<Context, Failure> {
        self.context_space(meter, "#")?;
        let mut bound = BTreeMap::new();
        for (name, c) in &self.contexts {
            if !c.parent {
                if let (Some(cut), Some(z)) = (around.cut_height, around.elevation) {
                    let height = ("height".to_string(), Value::Number(cut - z));
                    bound.insert(name.clone(), BTreeMap::from([height]));
                }
                continue;
            }
            let Some(host) = &around.host else { continue };
            let listed = |class: &str| c.class.contains(class);
            if !c.class.is_empty() && !host.class.is_some_and(listed) {
                continue;
            }
            let mut fields = BTreeMap::new();
            for (f, d) in &c.provides {
                let output = d
                    .output
                    .as_ref()
                    .and_then(|o| Some((o, host.outputs?.get_member(o)?)));
                let value = if let Some((id, value)) = output {
                    if let Some(def) = host.definition {
                        let ty = def.interface_outputs.as_ref().and_then(|o| o.types.get(id));
                        if ty != Some(&d.ty) {
                            continue;
                        }
                    }
                    value
                } else if let Some(value) = d.attribute.as_ref().and_then(|a| {
                    host.attributes
                        .get(a.as_str())
                        .copied()
                        .or_else(|| lookup(a))
                }) {
                    value
                } else {
                    continue;
                };
                // Context fields are scalar. Never copy an unrelated compound attribute.
                match value {
                    Value::String(s) => meter.values("#", |_| s.len() as u64)?,
                    Value::Number(_) | Value::Bool(_) => {}
                    _ => continue,
                }
                fields.insert(f.clone(), value.clone());
            }
            bound.insert(name.clone(), fields);
        }
        Ok(Context {
            bound,
            cut_height: around.cut_height,
            ..Context::default()
        })
    }

    /// Includes missing fields: read_contexts installs a deferred error for each of them.
    fn context_space(&self, meter: &mut Meter<'_>, path: &str) -> Result<(), Failure> {
        for (name, c) in &self.contexts {
            let entry = 32 + name.len() as u64;
            meter.values(path, |_| entry)?;
            for field in c.provides.keys() {
                meter.values(path, |_| entry + field.len() as u64)?;
            }
        }
        Ok(())
    }

    /// The bindings of the declared contexts in `bound`, each with the fields that hold a value of
    /// their type.
    pub(super) fn bindings(
        &self,
        context: &Context,
        meter: &mut Meter<'_>,
    ) -> Result<Bindings, Failure> {
        self.context_space(meter, "#")?;
        let mut bound = Bindings::new();
        for (name, c) in &self.contexts {
            let Some(given) = context.bound.get(name) else {
                continue;
            };
            let mut fields = BTreeMap::new();
            for (f, d) in &c.provides {
                let Some(value) = given.get(f) else { continue };
                if let Value::String(s) = value {
                    meter.values("#", |_| s.len() as u64)?;
                }
                if let Some(v) = self.field_value(&d.ty, value) {
                    fields.insert(f.clone(), v);
                }
            }
            bound.insert(name.clone(), fields);
        }
        Ok(bound)
    }

    /// The binding of the context `name` that `v` at `at` writes as an object of typed literals, each in its stored
    /// form; none for `null`. The error is the pointer of what binds nothing.
    pub(crate) fn bound_literals(
        &self,
        name: &str,
        v: &Value,
        at: &str,
    ) -> Result<Option<BTreeMap<String, Value>>, String> {
        let declared = self.contexts.get(name).ok_or_else(|| at.to_string())?;
        let given = match v {
            Value::Null => return Ok(None),
            Value::Object(given) => given,
            _ => return Err(at.to_string()),
        };
        let fields = given.iter().map(|(f, v)| {
            let field = declared.provides.get(f);
            let v = field.and_then(|d| self.expected_literal(v, &d.ty));
            v.map(|v| (f.clone(), v))
                .ok_or_else(|| format!("{at}/{}", token(f)))
        });
        fields.collect::<Result<_, _>>().map(Some)
    }

    /// `v`, in stored form, as a value of `ty`.
    fn field_value(&self, ty: &Type, v: &Value) -> Option<Val> {
        Some(match (ty, v) {
            (Type::Quantity(_), Value::Number(x)) if x.is_finite() => {
                Val::Number(if *x == 0.0 { 0.0 } else { *x })
            }
            (Type::Integer, Value::Number(x))
                if x.fract() == 0.0 && x.abs() <= 9_007_199_254_740_991.0 =>
            {
                Val::Integer(*x as i64)
            }
            (Type::Boolean, Value::Bool(b)) => Val::Boolean(*b),
            (Type::String, Value::String(s)) => Val::String(s.clone()),
            (Type::Enum(e), Value::String(m)) if self.enums.get(e)?.contains(m) => {
                Val::Enum(m.clone())
            }
            _ => return None,
        })
    }

    /// The bindings of a nested definition that a `use` of this one passes `names` to.
    pub(super) fn pass(
        &self,
        nested: &Definition,
        names: &[String],
        from: &Bindings,
        meter: &mut Meter<'_>,
        path: &str,
    ) -> Result<Bindings, Failure> {
        nested.context_space(meter, path)?;
        let mut bound = Bindings::new();
        for name in names {
            let Some(target) = nested.contexts.get(name).filter(|c| c.parent) else {
                continue;
            };
            let Some(given) = from.get(name) else {
                continue;
            };
            let source = &self.contexts[name];
            let mut fields = BTreeMap::new();
            for (f, d) in &target.provides {
                if source.provides.get(f).is_none_or(|src| src.ty != d.ty)
                    || matches!(d.ty, Type::Enum(_))
                {
                    continue;
                }
                let Some(value) = given.get(f) else { continue };
                if let Val::String(s) = value {
                    meter.values(path, |_| s.len() as u64)?;
                }
                fields.insert(f.clone(), value.clone());
            }
            bound.insert(name.clone(), fields);
        }
        Ok(bound)
    }

    /// Puts what the contexts give in `values`: whether each is bound, and each field. A read of a field of
    /// one that is not, or that the binding lacks, is an error where the read stands.
    pub(super) fn read_contexts(&self, values: &mut Values, bindings: &Bindings) {
        for (name, c) in &self.contexts {
            let bound = bindings.get(name);
            values.value(name, Val::Boolean(bound.is_some()));
            for field in c.provides.keys() {
                let at = field_name(name, field);
                match bound.map(|b| b.get(field)) {
                    Some(Some(v)) => values.input(&at, Some(v.clone())),
                    Some(None) => {
                        let what = format!("the binding of {name} has no {field}");
                        values.failed(&at, EvalError::new(EvalErrorCode::ContextField, what));
                    }
                    None => {
                        let what = format!("{name} is not bound");
                        values.failed(&at, EvalError::new(EvalErrorCode::ContextUnbound, what));
                    }
                }
            }
        }
    }

    /// The `context` of the `sourceHash` preimage (`spec/hashes-records.md`).
    pub(super) fn context_value(&self, context: &Context, bindings: &Bindings) -> Value {
        let mut out: BTreeMap<String, Value> = self.named.value(bindings).collect();
        if context.generated || self.reads_handedness {
            let side = Value::String(context.handedness.as_str().into());
            out.insert("handedness".into(), side);
        }
        if context.generated && context.mirror_x {
            out.insert("$mirrorX".into(), Value::Bool(true));
        }
        Value::Object(out)
    }
}

impl Run<'_> {
    /// Fails where a required context is not bound, the first in name order (`spec/context.md`, Errors).
    pub(super) fn required_contexts(&self) -> Result<(), Failure> {
        let missing = (self.def.contexts.iter())
            .find(|(name, c)| c.required && !self.bound.contains_key(*name));
        match missing {
            Some((name, _)) => Err(Run::fail(
                format!("#/context/{}", token(name)),
                "contextUnbound",
            )),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{named, Loader, Member};
    use crate::document::Document;
    use crate::jcs::{parse, Value};
    use std::cell::Cell;

    thread_local! {
        pub(super) static KINDS: Cell<usize> = const { Cell::new(0) };
        pub(super) static CLASSES: Cell<usize> = const { Cell::new(0) };
        pub(super) static NAMED: Cell<usize> = const { Cell::new(0) };
        pub(super) static CHECKED: Cell<usize> = const { Cell::new(0) };
    }

    #[test]
    fn occurrence_order_reuses_the_context_kinds() {
        for size in [2, 4] {
            let declarations = (0..size)
                .map(|i| format!(r#""host{i}":{{"from":"parent"}}"#))
                .collect::<Vec<_>>()
                .join(",");
            KINDS.with(|n| n.set(0));
            let doc = Document::load(&format!(
                r#"{{"form":"source","kind":"definition","id":"example.org/test/window",
                "version":"1.0.0","language":"ifcx-param/1.1","class":"IfcWindow","inputs":{{}},
                "context":{{{declarations}}}}}"#
            ))
            .unwrap();
            for _ in 0..16 {
                assert!(doc.definition().reads_host());
                assert!(!doc.definition().reads_view_cut());
            }
            // load_source_in visits the declarations once in the source and
            // once in its canonical form. Occurrence queries add no visits.
            assert_eq!(KINDS.with(Cell::get), 2 * size);
        }
    }

    /// Count comparisons, including equality in a sequential search.
    #[derive(Debug, Clone, Eq)]
    pub(super) struct Class(String);

    impl From<&str> for Class {
        fn from(s: &str) -> Self {
            Self(s.into())
        }
    }

    impl std::borrow::Borrow<str> for Class {
        fn borrow(&self) -> &str {
            &self.0
        }
    }

    impl PartialEq for Class {
        fn eq(&self, other: &Self) -> bool {
            self.cmp(other).is_eq()
        }
    }

    impl PartialOrd for Class {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for Class {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            CLASSES.with(|n| n.set(n.get() + 1));
            self.0.cmp(&other.0)
        }
    }

    #[test]
    fn each_host_class_is_indexed_once_in_declaration_order() {
        let declaration = |list| {
            Value::Object(std::collections::BTreeMap::from([
                ("from".into(), Value::String("parent".into())),
                ("class".into(), Value::Array(list)),
            ]))
        };
        for size in [128, 256] {
            let mut loader = Loader::default();
            let mut list: Vec<_> = (0..size)
                .map(|i| Value::String(format!("IfcClass{i}")))
                .collect();
            CLASSES.with(|n| n.set(0));
            let valid = loader
                .context(&declaration(list.clone()), "/context/host")
                .unwrap();
            assert_eq!(valid.class.len(), list.len());
            // Allow forty comparisons per insert. A scan needs at least
            // sixty-three on average even for the smaller list.
            let comparisons = CLASSES.with(Cell::get);
            assert!((1..=40 * size).contains(&comparisons), "{comparisons}");
            list.push(list[0].clone());
            assert!(loader
                .context(&declaration(list), "/context/host")
                .is_none());
        }
    }

    /// #174: all uses contribute the same set of fields, and the same
    /// target declaration needs just one compatibility check per loader.
    #[test]
    fn repeated_uses_collect_and_check_a_context_once() {
        let child = Document::load(r#"{"form":"source","kind":"definition","id":"example.org/test/door",
            "version":"1.0.0","language":"ifcx-param/1.1","class":"IfcDoor","inputs":{},
            "context":{"host":{"from":"parent","provides":{"width":{"type":"length"},"count":{"type":"integer"}}}}}"#).unwrap();
        let def = child.definition();
        let mut loader = Loader {
            contexts: def.contexts.clone(),
            ..Loader::default()
        };
        let use_op = parse(r#"{"op":"use","context":["host"]}"#).unwrap();
        let names = use_op.get_member("context").unwrap();
        let ops = Value::Array(vec![use_op.clone(); 8]);
        NAMED.with(|n| n.set(0));
        CHECKED.with(|n| n.set(0));
        let fields = named(&ops, &loader.contexts);
        assert_eq!(fields.0["host"].len(), 2);
        for i in 0..8 {
            let at = format!("/ops/{i}/context");
            assert_eq!(
                loader.passed_contexts(names, &at, Some(def)).unwrap(),
                ["host"]
            );
        }
        assert_eq!(NAMED.with(Cell::get), 2);
        assert_eq!(CHECKED.with(Cell::get), 1);
        assert!(loader.errors.is_empty());

        // A different parent lacks width. Keep both diagnostics, in path order,
        // even if we visit its uses in the other order.
        let mut contexts = def.contexts.clone();
        contexts.get_mut("host").unwrap().provides.remove("width");
        let mut missing = Loader {
            contexts,
            ..Loader::default()
        };
        for i in [2, 1] {
            let at = format!("/ops/{i}/context");
            missing.passed_contexts(names, &at, Some(def)).unwrap();
        }
        let errors = missing.errors.finish();
        let paths: Vec<_> = errors.iter().map(|error| error.path()).collect();
        assert_eq!(paths, ["/ops/1/context/0", "/ops/2/context/0"]);
        assert_eq!(CHECKED.with(Cell::get), 2);
    }
}
