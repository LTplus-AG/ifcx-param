// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Canonical definition documents, in the subset the M0.5 slice evaluates, and their evaluation
//! to procedural records (`spec/hashes-records.md`, Procedural records) and stamps.
//!
//! The subset: scalar and enum inputs with literal defaults, material inputs, derived values,
//! checks, representation entries of `block` and `extrude` ops (profiles `rectangle`,
//! `rectangleHollow`, `circle`, `circleHollow`), and `block` envelopes. Members that never reach
//! the records or stamps (metadata, `properties`, `ifc`, anchors, catalog tables) load and are
//! not read; declared ports load, and a derived record is not built for them. Anything else
//! (`use`, `group`, `switch`, `repeat`, `revolve`, booleans, `mesh`, `polygon`, slot inputs,
//! lookup tables, contexts) is [`LoadError::Unsupported`]. Value tests (`range`, `step`,
//! `allowed`, `steps`) are not applied yet: they come with value resolution.

mod eval;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub use eval::{Evaluation, Failure};

use crate::expr::{input_literal, typecheck, ErrorCode, Lit, NameKind, Node, Scope, Type, TypeEnv};
use crate::hash::digest;
use crate::jcs::{canonical_string, parse_document, Value};

/// Why a document did not load.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadError {
    /// A load error of the spec, with its registry code (`load` where no row names one) and the
    /// pointer of the member that breaks the rule.
    Invalid {
        /// The registry code.
        code: &'static str,
        /// The JSON Pointer of the member.
        path: String,
        /// What is wrong, free text.
        message: String,
    },
    /// A member valid in the spec that this evaluator does not evaluate yet.
    Unsupported {
        /// The JSON Pointer of the member.
        path: String,
        /// What it is.
        what: String,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid {
                code,
                path,
                message,
            } => write!(f, "{code} at {path}: {message}"),
            Self::Unsupported { path, what } => write!(f, "not supported yet at {path}: {what}"),
        }
    }
}

impl std::error::Error for LoadError {}

fn invalid(path: &str, message: impl Into<String>) -> LoadError {
    LoadError::Invalid {
        code: "load",
        path: path.to_string(),
        message: message.into(),
    }
}

fn unsupported(path: &str, what: impl Into<String>) -> LoadError {
    LoadError::Unsupported {
        path: path.to_string(),
        what: what.into(),
    }
}

fn expr_error(path: &str, e: crate::expr::Error) -> LoadError {
    LoadError::Invalid {
        code: e.code.registry_code().unwrap_or("load"),
        path: path.to_string(),
        message: e.message,
    }
}

/// A canonical definition document of the subset, loaded and typed.
#[derive(Debug, Clone)]
pub struct Definition {
    document: Value,
    digest: String,
    id: String,
    language: String,
    env: TypeEnv,
    inputs: BTreeMap<String, Input>,
    derived: BTreeMap<String, (Type, Node)>,
    checks: BTreeMap<String, (Node, bool)>,
    entries: Vec<Entry>,
    envelopes: BTreeMap<String, Op>,
    reads_handedness: bool,
    declares_ports: bool,
}

#[derive(Debug, Clone)]
struct Input {
    ty: Type,
    /// A literal default; a material's `{uri}` default is checked and not kept, since a
    /// material always has a value key.
    default: Option<Lit>,
}

#[derive(Debug, Clone)]
struct Entry {
    /// The field path of the entry, `#/representations/0`.
    path: String,
    identifier: String,
    key: String,
    when: Option<Node>,
    ops: Vec<Op>,
}

#[derive(Debug, Clone)]
struct Op {
    /// The field path of the op, `#/representations/0/ops/1`.
    path: String,
    when: Option<Node>,
    at: Option<Frame>,
    /// The material input a bare reference names, which also names the part; none on an
    /// envelope.
    material: Option<String>,
    solid: Solid,
}

#[derive(Debug, Clone)]
struct Frame {
    origin: Option<Node>,
    axes: Option<(Node, Node)>,
}

#[derive(Debug, Clone)]
enum Solid {
    Block([Node; 3]),
    Extrude { profile: Profile, depth: Node },
}

#[derive(Debug, Clone)]
struct Profile {
    op: &'static str,
    origin: Option<Node>,
    /// The members in record order.
    members: Vec<(&'static str, Node)>,
}

/// Profile ops and their length members, in record order.
const PROFILES: [(&str, &[&str]); 4] = [
    ("rectangle", &["x", "y"]),
    ("rectangleHollow", &["x", "y", "wall"]),
    ("circle", &["radius"]),
    ("circleHollow", &["radius", "wall"]),
];

/// Top-level members that load and are not read by records or stamps.
const NOT_READ: &[&str] = &[
    "class",
    "licence",
    "outputGrant",
    "disclaimer",
    "migrations",
    "flex",
    "label",
    "description",
    "manufacturer",
    "uri",
    "classification",
    "frameConvention",
    "properties",
    "ifc",
];

fn length() -> Type {
    Type::declared(&Value::String("length".into())).expect("length is a type")
}

fn obj<'a>(v: &'a Value, path: &str) -> Result<&'a BTreeMap<String, Value>, LoadError> {
    match v {
        Value::Object(m) => Ok(m),
        _ => Err(invalid(path, "not an object")),
    }
}

fn str_member<'a>(
    m: &'a BTreeMap<String, Value>,
    key: &str,
    path: &str,
) -> Result<&'a str, LoadError> {
    match m.get(key) {
        Some(Value::String(s)) => Ok(s),
        _ => Err(invalid(&format!("{path}/{key}"), "missing or not a string")),
    }
}

/// RFC 6901 escaping of one pointer token.
fn token(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}

impl Definition {
    /// Loads a canonical definition document from its stored bytes: parsed with the document
    /// depth cap, rejected unless the bytes are canonical, then typed. Its document digest is
    /// the SHA-256 of the bytes.
    pub fn load(bytes: &str) -> Result<Self, LoadError> {
        let document = parse_document(bytes).map_err(|e| LoadError::Invalid {
            code: e.registry_code(),
            path: String::new(),
            message: e.to_string(),
        })?;
        if canonical_string(&document).ok().as_deref() != Some(bytes) {
            return Err(invalid("", "the bytes are not in canonical form"));
        }
        let mut d = Loader::default().load(&document)?;
        d.digest = digest(bytes.as_bytes());
        d.document = document;
        Ok(d)
    }

    /// The definition id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The `language` member, such as `ifcx-param/1.0`.
    pub fn language(&self) -> &str {
        &self.language
    }

    /// The document digest.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The parsed canonical document.
    pub fn document(&self) -> &Value {
        &self.document
    }

    /// Whether the definition declares `interface.ports`, which a derived record must then
    /// hold; this evaluator does not evaluate ports yet.
    pub fn declares_ports(&self) -> bool {
        self.declares_ports
    }

    /// The effective bake profile of a requested one: `Body` plus each requested identifier
    /// the definition declares (`Clearance` when it has envelopes), sorted.
    pub fn effective_profile(&self, requested: &[String]) -> Vec<String> {
        let declared = |r: &str| {
            self.entries.iter().any(|e| e.identifier == r)
                || (r == "Clearance" && !self.envelopes.is_empty())
        };
        let mut out: BTreeSet<String> = requested.iter().filter(|r| declared(r)).cloned().collect();
        out.insert("Body".into());
        out.into_iter().collect()
    }
}

#[derive(Default)]
struct Loader {
    scope: Scope,
    env: TypeEnv,
    handedness: bool,
}

impl Loader {
    fn load(mut self, doc: &Value) -> Result<Definition, LoadError> {
        let top = obj(doc, "")?;
        if str_member(top, "form", "")? != "canonical" {
            return Err(invalid("/form", "not a canonical document"));
        }
        if str_member(top, "kind", "")? != "definition" {
            return Err(invalid("/kind", "not a definition"));
        }
        str_member(top, "version", "")?;
        let id = str_member(top, "id", "")?.to_string();
        let language = str_member(top, "language", "")?.to_string();
        const READ: &[&str] = &[
            "form",
            "kind",
            "id",
            "version",
            "language",
            "enums",
            "inputs",
            "tables",
            "derived",
            "checks",
            "representations",
            "interface",
        ];
        if let Some(k) = top
            .keys()
            .find(|k| !READ.contains(&k.as_str()) && !NOT_READ.contains(&k.as_str()))
        {
            return Err(unsupported(
                &format!("/{}", token(k)),
                format!("member {k:?}"),
            ));
        }
        self.enums(top.get("enums"))?;
        self.tables(top.get("tables"))?;
        let inputs = self.inputs(top.get("inputs"))?;
        let derived = self.derived(top.get("derived"))?;
        let mut checks = BTreeMap::new();
        if let Some(c) = top.get("checks") {
            for (name, check) in obj(c, "/checks")? {
                let path = format!("/checks/{}", token(name));
                let c = obj(check, &path)?;
                let node = self.expr(c.get("expr"), &path, &Type::Boolean)?;
                let error = match c.get("severity") {
                    Some(Value::String(s)) if s == "error" => true,
                    Some(Value::String(s)) if s == "warning" => false,
                    _ => return Err(invalid(&path, "severity is not error or warning")),
                };
                checks.insert(name.clone(), (node, error));
            }
        }
        let mut entries = Vec::new();
        if let Some(r) = top.get("representations") {
            let Value::Array(list) = r else {
                return Err(invalid("/representations", "not an array"));
            };
            for (i, entry) in list.iter().enumerate() {
                entries.push(self.entry(entry, &format!("/representations/{i}"), &inputs)?);
            }
        }
        let (envelopes, declares_ports) = self.interface(top.get("interface"), &inputs)?;
        Ok(Definition {
            document: Value::Null,
            digest: String::new(),
            id,
            language,
            env: self.env,
            inputs,
            derived,
            checks,
            entries,
            envelopes,
            reads_handedness: self.handedness,
            declares_ports,
        })
    }

    fn enums(&mut self, enums: Option<&Value>) -> Result<(), LoadError> {
        let Some(enums) = enums else { return Ok(()) };
        for (name, members) in obj(enums, "/enums")? {
            let path = format!("/enums/{}", token(name));
            let Value::Array(members) = members else {
                return Err(invalid(&path, "not an array"));
            };
            let ids = members
                .iter()
                .map(|m| match m {
                    Value::String(s) => Ok(s.clone()),
                    Value::Object(o) => str_member(o, "id", &path).map(str::to_string),
                    _ => Err(invalid(&path, "a member that is not a string or {id}")),
                })
                .collect::<Result<Vec<_>, _>>()?;
            self.scope
                .declare_enum(name, ids)
                .map_err(|e| expr_error(&path, e))?;
        }
        Ok(())
    }

    /// Catalog tables load and are not read; any other table is unsupported.
    fn tables(&mut self, tables: Option<&Value>) -> Result<(), LoadError> {
        let Some(tables) = tables else { return Ok(()) };
        for (name, t) in obj(tables, "/tables")? {
            let path = format!("/tables/{}", token(name));
            if !obj(t, &path)?.contains_key("catalog") {
                return Err(unsupported(&path, "a lookup table"));
            }
        }
        Ok(())
    }

    fn inputs(&mut self, inputs: Option<&Value>) -> Result<BTreeMap<String, Input>, LoadError> {
        let mut out = BTreeMap::new();
        let Some(inputs) = inputs else { return Ok(out) };
        let inputs = obj(inputs, "/inputs")?;
        for name in inputs.keys() {
            let path = format!("/inputs/{}", token(name));
            self.scope
                .declare(name, NameKind::Input)
                .map_err(|e| expr_error(&path, e))?;
        }
        for (name, decl) in inputs {
            let path = format!("/inputs/{}", token(name));
            let decl = obj(decl, &path)?;
            let ty_json = decl.get("type").unwrap_or(&Value::Null);
            let ty = match Type::declared(ty_json) {
                Some(Type::Slot) => return Err(unsupported(&path, "a slot input")),
                Some(ty) => ty,
                None if matches!(ty_json, Value::String(_)) => {
                    return Err(unsupported(&format!("{path}/type"), "an input type"))
                }
                None => return Err(invalid(&format!("{path}/type"), "not an input type")),
            };
            let optional = matches!(decl.get("optional"), Some(Value::Bool(true)));
            let mut default = None;
            match (decl.get("default"), &ty) {
                (None, _) if optional => {}
                (None, _) => return Err(invalid(&path, "no default and not optional")),
                (Some(Value::Object(d)), Type::Material) => match d.get("uri") {
                    Some(Value::String(_)) if d.len() == 1 => {}
                    _ => return Err(invalid(&format!("{path}/default"), "not a {uri}")),
                },
                (Some(_), Type::Material) => {
                    return Err(invalid(&format!("{path}/default"), "not a {uri}"))
                }
                (Some(d), _) => {
                    default = Some(
                        input_literal(d, &ty, &self.scope)
                            .map_err(|e| expr_error(&format!("{path}/default"), e))?,
                    )
                }
            }
            self.env.input(name, Some(ty.clone()));
            out.insert(name.clone(), Input { ty, default });
        }
        Ok(out)
    }

    fn derived(
        &mut self,
        derived: Option<&Value>,
    ) -> Result<BTreeMap<String, (Type, Node)>, LoadError> {
        let mut out = BTreeMap::new();
        let Some(derived) = derived else {
            return Ok(out);
        };
        let derived = obj(derived, "/derived")?;
        let mut types = BTreeMap::new();
        for (name, d) in derived {
            let path = format!("/derived/{}", token(name));
            let ty_json = obj(d, &path)?.get("type").unwrap_or(&Value::Null);
            let ty = match Type::declared(ty_json) {
                Some(
                    t @ (Type::Quantity(_)
                    | Type::Integer
                    | Type::Boolean
                    | Type::String
                    | Type::Enum(_)),
                ) => t,
                _ => return Err(invalid(&format!("{path}/type"), "not a value type")),
            };
            self.scope
                .declare(name, NameKind::Derived)
                .map_err(|e| expr_error(&path, e))?;
            self.env.value(name, ty.clone());
            types.insert(name.clone(), ty);
        }
        for (name, ty) in types {
            let path = format!("/derived/{}/expr", token(&name));
            let node = self.expr(derived[&name].get_member("expr"), &path, &ty)?;
            out.insert(name, (ty, node));
        }
        acyclic(&out)?;
        Ok(out)
    }

    /// Lowers and types one expression member, which must fit `want`.
    fn expr(&mut self, v: Option<&Value>, path: &str, want: &Type) -> Result<Node, LoadError> {
        let v = v.ok_or_else(|| invalid(path, "missing"))?;
        let node = Node::from_json(v).map_err(|e| expr_error(path, e))?;
        let typed = typecheck(&node, &self.env).map_err(|e| expr_error(path, e))?;
        match typed {
            Some(t) if t.ty.fits(want) => {}
            _ => {
                return Err(LoadError::Invalid {
                    code: ErrorCode::Type.registry_code().unwrap_or("load"),
                    path: path.to_string(),
                    message: format!("not of type {want:?}"),
                })
            }
        }
        self.handedness |= reads(&node, "handedness");
        Ok(node)
    }

    /// A list of `n` members of type `want`.
    fn list(
        &mut self,
        v: Option<&Value>,
        path: &str,
        n: usize,
        want: Type,
    ) -> Result<Node, LoadError> {
        self.expr(v, path, &Type::List(vec![want; n].into()))
    }

    fn entry(
        &mut self,
        v: &Value,
        path: &str,
        inputs: &BTreeMap<String, Input>,
    ) -> Result<Entry, LoadError> {
        let m = obj(v, path)?;
        let identifier = str_member(m, "identifier", path)?.to_string();
        if identifier != "Body" && identifier != "Clearance" {
            return Err(unsupported(&format!("{path}/identifier"), identifier));
        }
        let key = match m.get("targetView") {
            None => identifier.clone(),
            Some(Value::String(v)) => format!("{identifier}@{v}"),
            Some(_) => return Err(invalid(&format!("{path}/targetView"), "not a string")),
        };
        if let Some(k) = m
            .keys()
            .find(|k| !["identifier", "targetView", "when", "ops"].contains(&k.as_str()))
        {
            return Err(invalid(&format!("{path}/{}", token(k)), "unknown member"));
        }
        let when = self.optional(m.get("when"), &format!("{path}/when"), &Type::Boolean)?;
        let Some(Value::Array(ops)) = m.get("ops") else {
            return Err(invalid(&format!("{path}/ops"), "missing or not an array"));
        };
        let ops = ops
            .iter()
            .enumerate()
            .map(|(i, op)| self.op(op, &format!("{path}/ops/{i}"), inputs, false))
            .collect::<Result<_, _>>()?;
        Ok(Entry {
            path: format!("#{path}"),
            identifier,
            key,
            when,
            ops,
        })
    }

    fn optional(
        &mut self,
        v: Option<&Value>,
        path: &str,
        want: &Type,
    ) -> Result<Option<Node>, LoadError> {
        v.map(|v| self.expr(Some(v), path, want)).transpose()
    }

    /// A solid op, or with `envelope` an envelope's `block`.
    fn op(
        &mut self,
        v: &Value,
        path: &str,
        inputs: &BTreeMap<String, Input>,
        envelope: bool,
    ) -> Result<Op, LoadError> {
        let m = obj(v, path)?;
        let name = str_member(m, "op", path)?;
        let p = |k: &str| format!("{path}/{k}");
        let (solid, members): (_, &[&str]) = match name {
            "block" => {
                let mut b = Vec::new();
                for k in ["x", "y", "z"] {
                    b.push(self.list(m.get(k), &p(k), 2, length())?);
                }
                let [x, y, z] = <[Node; 3]>::try_from(b).expect("three intervals");
                (Solid::Block([x, y, z]), &["x", "y", "z"])
            }
            "extrude" if !envelope => {
                let profile = self.profile(m.get("profile"), &p("profile"))?;
                let depth = self.expr(m.get("depth"), &p("depth"), &length())?;
                (Solid::Extrude { profile, depth }, &["profile", "depth"])
            }
            "extrude" => return Err(unsupported(path, "a cutOut envelope")),
            _ => return Err(unsupported(&p("op"), format!("the op {name:?}"))),
        };
        let common: &[&str] = if envelope {
            &["op", "id", "when", "at", "label", "description", "kind"]
        } else {
            &[
                "op",
                "id",
                "when",
                "emit",
                "at",
                "label",
                "description",
                "material",
            ]
        };
        if let Some(k) = m
            .keys()
            .find(|k| !common.contains(&k.as_str()) && !members.contains(&k.as_str()))
        {
            return Err(invalid(&p(&token(k)), "unknown member"));
        }
        if matches!(m.get("emit"), Some(v) if *v != Value::Bool(true)) {
            return Err(unsupported(&p("emit"), "emit: false"));
        }
        let when = self.optional(m.get("when"), &p("when"), &Type::Boolean)?;
        let at = match m.get("at") {
            None => None,
            Some(at) => Some(self.frame(at, &p("at"))?),
        };
        let material = match m.get("material") {
            None => None,
            Some(v) => match Node::from_json(v) {
                Ok(Node::Ref(names))
                    if names.len() == 1
                        && matches!(inputs.get(&names[0]), Some(i) if i.ty == Type::Material) =>
                {
                    Some(names[0].clone())
                }
                _ => {
                    return Err(unsupported(
                        &p("material"),
                        "a material that is not a bare material input reference",
                    ))
                }
            },
        };
        if material.is_none() && !envelope {
            return Err(unsupported(
                path,
                "a solid without material (Annex C item 47)",
            ));
        }
        Ok(Op {
            path: format!("#{path}"),
            when,
            at,
            material,
            solid,
        })
    }

    fn profile(&mut self, v: Option<&Value>, path: &str) -> Result<Profile, LoadError> {
        let m = obj(v.ok_or_else(|| invalid(path, "missing"))?, path)?;
        let name = str_member(m, "op", path)?;
        let Some(&(op, lengths)) = PROFILES.iter().find(|(n, _)| *n == name) else {
            return Err(unsupported(
                &format!("{path}/op"),
                format!("the profile {name:?}"),
            ));
        };
        if let Some(k) = m
            .keys()
            .find(|k| *k != "op" && *k != "origin" && !lengths.contains(&k.as_str()))
        {
            return Err(invalid(&format!("{path}/{}", token(k)), "unknown member"));
        }
        let origin = match m.get("origin") {
            None => None,
            o => Some(self.list(o, &format!("{path}/origin"), 2, length())?),
        };
        let mut members = Vec::new();
        for &k in lengths {
            members.push((k, self.expr(m.get(k), &format!("{path}/{k}"), &length())?));
        }
        Ok(Profile {
            op,
            origin,
            members,
        })
    }

    /// An `at`: `origin` alone, or with `axis` and `refDirection` both (Annex C item 72,
    /// provisionally).
    fn frame(&mut self, v: &Value, path: &str) -> Result<Frame, LoadError> {
        let m = obj(v, path)?;
        if let Some(k) = m
            .keys()
            .find(|k| !["origin", "axis", "refDirection"].contains(&k.as_str()))
        {
            return Err(invalid(&format!("{path}/{}", token(k)), "unknown member"));
        }
        let origin = match m.get("origin") {
            None => None,
            o => Some(self.list(o, &format!("{path}/origin"), 3, length())?),
        };
        let axes = match (m.get("axis"), m.get("refDirection")) {
            (None, None) => None,
            (Some(a), Some(r)) => {
                let a = self.list(Some(a), &format!("{path}/axis"), 3, Type::dimensionless())?;
                let r = self.list(
                    Some(r),
                    &format!("{path}/refDirection"),
                    3,
                    Type::dimensionless(),
                )?;
                Some((a, r))
            }
            _ => {
                return Err(unsupported(
                    path,
                    "axis without refDirection, or the reverse (Annex C item 72)",
                ))
            }
        };
        Ok(Frame { origin, axes })
    }

    fn interface(
        &mut self,
        v: Option<&Value>,
        inputs: &BTreeMap<String, Input>,
    ) -> Result<(BTreeMap<String, Op>, bool), LoadError> {
        let mut envelopes = BTreeMap::new();
        let Some(v) = v else {
            return Ok((envelopes, false));
        };
        let m = obj(v, "/interface")?;
        if let Some(k) = m
            .keys()
            .find(|k| !["anchors", "ports", "envelopes"].contains(&k.as_str()))
        {
            return Err(unsupported(
                &format!("/interface/{}", token(k)),
                format!("member {k:?}"),
            ));
        }
        if let Some(e) = m.get("envelopes") {
            for (id, env) in obj(e, "/interface/envelopes")? {
                let path = format!("/interface/envelopes/{}", token(id));
                envelopes.insert(id.clone(), self.op(env, &path, inputs, true)?);
            }
        }
        Ok((envelopes, m.contains_key("ports")))
    }
}

trait Member {
    fn get_member(&self, key: &str) -> Option<&Value>;
}

impl Member for Value {
    fn get_member(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Object(m) => m.get(key),
            _ => None,
        }
    }
}

/// Whether `node` holds a `ref` to `name`, in any branch.
fn reads(node: &Node, name: &str) -> bool {
    let mut out = BTreeSet::new();
    refs(node, &mut out);
    out.contains(name)
}

/// Every name a `ref` in `node` holds. The depth is an expression's, which lowering caps at
/// `limitAstDepth`.
fn refs(node: &Node, out: &mut BTreeSet<String>) {
    match node {
        Node::Ref(path) => {
            out.insert(path[0].clone());
        }
        Node::Call { args, .. } | Node::List(args) => args.iter().for_each(|a| refs(a, out)),
        Node::Get(inner, _) | Node::Lambda(_, inner) => refs(inner, out),
        Node::Lit(_) => {}
    }
}

/// A cycle among derived values is a load error (step 3). An iterative depth-first walk with
/// a visited set: it visits each derived value once, so it ends on any input.
fn acyclic(derived: &BTreeMap<String, (Type, Node)>) -> Result<(), LoadError> {
    let edges: BTreeMap<&str, Vec<String>> = derived
        .iter()
        .map(|(n, (_, node))| {
            let mut out = BTreeSet::new();
            refs(node, &mut out);
            (
                n.as_str(),
                out.into_iter()
                    .filter(|r| derived.contains_key(r))
                    .collect(),
            )
        })
        .collect();
    let mut done = BTreeSet::new();
    for start in derived.keys() {
        // (name, next edge) on the current chain, and the chain's names.
        let mut stack: Vec<(&str, usize)> = vec![(start.as_str(), 0)];
        let mut chain = BTreeSet::from([start.as_str()]);
        while let Some(&mut (name, ref mut next)) = stack.last_mut() {
            if done.contains(name) {
                stack.pop();
                chain.remove(name);
                continue;
            }
            match edges[name].get(*next) {
                Some(to) => {
                    *next += 1;
                    if !chain.insert(to.as_str()) {
                        return Err(invalid(
                            &format!("/derived/{}/expr", token(name)),
                            format!("a cycle through {to:?}"),
                        ));
                    }
                    stack.push((to.as_str(), 0));
                }
                None => {
                    done.insert(name);
                    stack.pop();
                    chain.remove(name);
                }
            }
        }
    }
    Ok(())
}
