// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The document API (ADR 0020, D1 and D16): load a definition document in source or canonical
//! form, describe what an author or a flex panel edits, and flex it. The same module backs the
//! JavaScript bindings of this repository's npm package and the `ifcx-param` export of
//! `@ifc-lite/wasm`, so both expose the same functions. It holds no kernel: flex returns
//! procedural records, not meshes, and neither `kernelBoolean` nor a kernel's budget trip.
//!
//! Everything a caller reads is JSON ([`Value`]), so a binding passes it through as text:
//! [`Document::describe`], [`Flex::to_json`] and [`report`]. A diagnostic is the spec's
//! (`spec/evaluation.md`, Diagnostics) with a message and, for an error inside an expression of a
//! source document, the pointer of its text and offsets in UTF-16 code units (D5, D12).
//!
//! What the slice evaluator covers is what loads; a member past it is reported as `unsupported`,
//! apart from the diagnostics. Value tests (`range`, `step`, `allowed`, `steps`) apply to each
//! `default` at load (failing at `#/inputs/<id>/default`), to each value [`Document::flex`] and
//! [`Definition::evaluate`] are given (at `#/inputs/<id>`), and to each value a `use` by `ref`
//! binds (at `<site>#/inputs/<id>`).

mod cases;
mod cut;

use std::collections::BTreeMap;

use crate::carrier::{EdgeError, NodeError};
use crate::definition::{
    is_expr, Catalog, Catalogs, Context, Definition, Evaluation, Failure, Host, LoadError,
    LoadErrors, Member, Nest, Resolve, SourceSpan, TypeNodes, MAX_ERRORS,
};
use crate::expr::{to_text, Node};
use crate::jcs::{canonical_string, parse_document, Value};
use cut::Cut;

/// The form of a definition document (ADR 0020): `source` holds expression text, `canonical`
/// the AST the digests are taken over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Form {
    /// `form: source`.
    Source,
    /// `form: canonical`, or no `form`, which the canonical schema then rejects.
    Canonical,
}

/// A loaded definition document.
#[derive(Debug, Clone)]
pub struct Document {
    form: Form,
    definition: Definition,
    /// The canonical form as stored bytes.
    canonical: String,
    /// The canonical form, parsed.
    document: Value,
}

/// A failure or an `unsupported` construct, as a tool reports it: the members of
/// `spec/evaluation.md`, Diagnostics, that apply, a message, and where in its text an error
/// inside an expression of a source document sits.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Diagnostic {
    /// `load`, `evaluation` or `validation`; `None` for `unsupported`, which has no kind and is
    /// not a failure of the document, and for a pending instance.
    pub kind: Option<&'static str>,
    /// A watchdog left the instance pending (`spec/limits.md`, Watchdogs): no failure and not
    /// unsupported.
    pub pending: bool,
    /// The registry code; `None` for a check that is false and a pending instance. Beside
    /// [`Diagnostic::check`] it is the code of the error that reached the check.
    pub code: Option<&'static str>,
    /// The field path of the member where the failure arose, `#/derived/area/expr`.
    pub path: Option<String>,
    /// For an error in a derived value, the field path of the member that read it.
    pub at: Option<String>,
    /// For a failed check, the check's field path.
    pub check: Option<String>,
    /// For an error on a node, as [`NodeError`] and [`EdgeError`] give it, the node's path.
    pub node: Option<String>,
    /// For a rejected flex value, the key that holds it; for a slot candidate that is not
    /// evaluable, `slotCycle` or a per-instance charge, the instance's slot input key that
    /// holds or selects it (`frame`).
    pub attribute: Option<String>,
    /// For a diagnostic on a member of a slot value's `values`, at any depth, the JSON Pointer
    /// to it within the key's value: `/values/projection`.
    pub pointer: Option<String>,
    /// Where in the expression text the error sits.
    pub source: Option<SourceSpan>,
    /// What is wrong, free text.
    pub message: String,
}

/// The result of [`Document::flex`].
#[derive(Debug, Clone)]
pub struct Flex {
    pub(crate) derived: BTreeMap<String, Value>,
    pub(crate) datums: Option<BTreeMap<String, Value>>,
    pub(crate) checks: BTreeMap<String, bool>,
    pub(crate) ui: Option<BTreeMap<String, Value>>,
    pub(crate) result: Result<Evaluation, Failure>,
}

impl Document {
    /// Loads a definition document from JSON text, in the form its `form` member names. A
    /// canonical document need not be in canonical bytes: it is canonicalised first, and
    /// [`Document::canonical`] returns the bytes. Fails with every diagnostic found, sorted by
    /// field path; never an empty list. A source document is checked against the canonical
    /// schema once its expressions lower, so a schema failure shows only when no other load
    /// error remains.
    ///
    /// A `use` by `ref` is `unresolved`: [`Document::load_with`] resolves it.
    pub fn load(text: &str) -> Result<Self, LoadErrors<Diagnostic>> {
        Self::load_with(text, &|_: &str, _: &str| None)
    }

    /// As [`Document::load`], with each definition a `use` pins by `ref` found through
    /// `resolver` ([`Definition::load_with`]).
    pub fn load_with(text: &str, resolver: &dyn Resolve) -> Result<Self, LoadErrors<Diagnostic>> {
        let parsed = parse_document(text)
            .map_err(|e| LoadErrors::from(LoadError::from_json(e)).map(Diagnostic::load))?;
        let form = match &parsed {
            Value::Object(m) if m.get("form") == Some(&Value::String("source".into())) => {
                Form::Source
            }
            _ => Form::Canonical,
        };
        let host = Host::new(resolver);
        let loaded = Definition::load_any(parsed, &mut Nest::new(&host));
        let (definition, canonical, document) =
            loaded.map_err(|f| f.errors.map(Diagnostic::load))?;
        Ok(Self {
            form,
            definition,
            canonical,
            document,
        })
    }

    /// The form the document was written in.
    pub fn form(&self) -> Form {
        self.form
    }

    /// The canonical form, in the bytes a writer stores.
    pub fn canonical(&self) -> &str {
        &self.canonical
    }

    /// The loaded definition, for evaluating and baking.
    pub fn definition(&self) -> &Definition {
        &self.definition
    }

    /// What an author or a flex panel edits, as the canonical form states it: `form`, `id`,
    /// `version`, `language` and `class`; `inputs`, each declaration without `ui` (type,
    /// default, `range`, `step`, `allowed`, `steps`, `displayUnit`, `ifcProperty`, `scope`,
    /// `optional`, labels); `derived`, each without its `expr`; `checks`, each without its `expr`;
    /// `properties`, each with the `type` of its expression as a derived value declares one, with its
    /// `displayUnit` and `ifcProperty`, and without its `expr` and `when`;
    /// `datums`, when it declares any, each with the `axis` it is normal to, its labels, and as `input`
    /// the input that an `offset` takes as its whole `by`, a labelled dimension;
    /// `representations`, the identifier of each entry in order; and `envelopes`, their ids.
    pub fn describe(&self) -> Value {
        let doc = &self.document;
        let mut out = BTreeMap::from([(
            "form".to_string(),
            Value::String(
                match self.form {
                    Form::Source => "source",
                    Form::Canonical => "canonical",
                }
                .into(),
            ),
        )]);
        for k in ["id", "version", "language", "class"] {
            if let Some(v) = doc.get_member(k) {
                out.insert(k.into(), v.clone());
            }
        }
        for (section, dropped) in [("inputs", "ui"), ("derived", "expr"), ("checks", "expr")] {
            let declared = match doc.get_member(section) {
                Some(Value::Object(m)) => m
                    .iter()
                    .map(|(id, decl)| (id.clone(), without(decl, dropped)))
                    .collect(),
                _ => BTreeMap::new(),
            };
            out.insert(section.into(), Value::Object(declared));
        }
        let written = doc.get_member("datums");
        let mut datums = BTreeMap::new();
        for (id, axis, input) in self.definition.datum_axes() {
            let text = |s: &str| Value::String(s.to_string());
            let mut datum = BTreeMap::from([("axis".to_string(), text(axis))]);
            datum.extend(input.map(|input| ("input".to_string(), text(input))));
            for k in ["label", "description"] {
                let v = written.and_then(|all| all.get_member(id)?.get_member(k));
                datum.extend(v.map(|v| (k.to_string(), v.clone())));
            }
            datums.insert(id.to_string(), Value::Object(datum));
        }
        if !datums.is_empty() {
            out.insert("datums".into(), Value::Object(datums));
        }
        if let Some(declared @ Value::Object(m)) = doc.get_member("context") {
            if !m.is_empty() {
                out.insert("context".into(), declared.clone());
            }
        }
        let written = doc.get_member("properties");
        let properties = self.definition.property_types().map(|(key, ty)| {
            let mut property = match written.and_then(|all| all.get_member(key)) {
                Some(Value::Object(m)) if !is_expr(m) => m.clone(),
                _ => BTreeMap::new(),
            };
            property.remove("expr");
            property.remove("when");
            property.extend(ty.declaration().map(|ty| ("type".to_string(), ty)));
            (key.to_string(), Value::Object(property))
        });
        out.insert("properties".into(), Value::Object(properties.collect()));
        let identifiers = match doc.get_member("representations") {
            Some(Value::Array(entries)) => entries
                .iter()
                .filter_map(|e| e.get_member("identifier").cloned())
                .collect(),
            _ => Vec::new(),
        };
        out.insert("representations".into(), Value::Array(identifiers));
        let envelopes = match doc
            .get_member("interface")
            .and_then(|i| i.get_member("envelopes"))
        {
            Some(Value::Object(m)) => m.keys().map(|k| Value::String(k.clone())).collect(),
            _ => Vec::new(),
        };
        out.insert("envelopes".into(), Value::Array(envelopes));
        Value::Object(out)
    }

    /// Evaluates the definition with `values`, input ids to values over the defaults, under the
    /// bake profile `representations` (`Body` is always in it). A value is a typed literal, as a
    /// flex case writes it (`{"q": "900", "u": "mm"}`, `3`, `true`, `"text"`,
    /// `{"enum": "Hand", "member": "left"}`), or its stored form; a material is its URI, bare or
    /// as `{"uri": "https://..."}`, and a material input left out takes its `default` URI (`spec/value-resolution.md`, V5), or is
    /// unset without one.
    ///
    /// No geometry is baked. Of the errors of a bake only `meshDifference` is found here, unless the
    /// meshes before it hold more points than `limitOutput` allows. Another error of the bake, such
    /// as a kernel's, can come before it, and [`Evaluation::bake`] decides which is first.
    ///
    /// A slot candidate resolves nowhere: [`Document::flex_with`] resolves it.
    pub fn flex(&self, values: &BTreeMap<String, Value>, representations: &[String]) -> Flex {
        self.flex_with(values, representations, &|_: &str, _: &str| None)
    }

    /// As [`Document::flex`], with the candidate of each slot value in effect found through
    /// `resolver`, as [`crate::definition::Definition::evaluate_with`] finds it.
    pub fn flex_with(
        &self,
        values: &BTreeMap<String, Value>,
        representations: &[String],
        resolver: &dyn Resolve,
    ) -> Flex {
        self.flex_in(values, representations, &Context::default(), resolver)
    }

    /// As [`Document::flex_with`], in an external evaluation context, as a flex case's
    /// `context` binds `handedness`.
    pub fn flex_in(
        &self,
        values: &BTreeMap<String, Value>,
        representations: &[String],
        context: &Context,
        resolver: &dyn Resolve,
    ) -> Flex {
        self.definition
            .flex(values, representations, context, resolver)
    }

    /// The rows of the definition's tables, each as the type node a writer writes from it
    /// (`docs/spec-sketch.md`, Expanding a type node): those of the catalog package `package`, its
    /// `<id>@<version>` and digest, which a definition with a catalog table needs, or without one
    /// those of the inline tables. `values` are given beside the row, by input id, as
    /// [`Document::flex`] takes them, a slot value in stored form, and go over its cells; a material
    /// may also be the `{"ref"}` of its node. One for a type-scoped input goes on the type node, one for an instance-scoped input
    /// is an occurrence's.
    ///
    /// `resolver` finds the package, which `catalogs` keeps, checked, for the next call. Fails with
    /// the load errors of the package, or a validation error for each value that is none of its
    /// input. [`TypeNodes::row`] says what a row can fail with.
    pub fn type_nodes(
        &self,
        package: Option<(&str, &str)>,
        values: &BTreeMap<String, Value>,
        resolver: &dyn Resolve,
        catalogs: &Catalogs,
    ) -> Result<TypeNodes<'_>, Vec<Diagnostic>> {
        let host = Host::new(resolver);
        (self.definition).type_nodes(&self.document, package, values, &host, catalogs)
    }

    /// Checks the data package `text`, JSON in any layout, by itself and for this definition
    /// (`spec/evaluation.md`, Data packages), as its author does before the package is pinned. Gives
    /// the catalog package, or `None` for a lookup package outside the family of the definition's
    /// catalog table. Fails with every load error found, at its path in the package. Of `resolver` only
    /// the watchdog is asked.
    pub fn check_package(
        &self,
        text: &str,
        resolver: &dyn Resolve,
    ) -> Result<Option<Catalog>, LoadErrors<Diagnostic>> {
        (self.definition)
            .check_package(text, &Host::new(resolver))
            .map_err(|errors| errors.map(Diagnostic::load))
    }

    /// The source form: the canonical form with each expression printed as text
    /// ([`crate::expr::to_text`]), which writes a quantity in SI whatever unit its author
    /// used. `None` when an expression has no text form, a quantity past `limitUnitNames`.
    /// `resolver` is the one the document was loaded with: the text is loaded again, and
    /// returned only when it has this document's canonical form.
    pub fn to_source(&self, resolver: &dyn Resolve) -> Option<Value> {
        // An object of `op` and `args` in a member that takes free JSON is data: it prints to
        // text that does not load back to it.
        let mut source = self.document.rebuild(|v| match v {
            Value::Object(m) if is_expr(m) => {
                let text = to_text(&Node::from_json(v).ok()?).ok()?;
                Some(Value::String(text))
            }
            _ => None,
        });
        if let Value::Object(m) = &mut source {
            m.insert("form".into(), Value::String("source".into()));
        }
        let text = canonical_string(&source).ok()?;
        let again = Self::load_with(&text, resolver).ok()?;
        (again.canonical == self.canonical).then_some(source)
    }
}

/// The document digest (`spec/hashes-records.md`, Document digests) of a canonical definition,
/// data package or supplied mesh given as JSON text, over its RFC 8785 bytes whatever bytes
/// `text` holds. A source document has none: digest its [`Document::canonical`].
pub fn digest(text: &str) -> Result<String, Vec<Diagnostic>> {
    parse_document(text)
        .and_then(|v| crate::hash::value_digest(&v))
        .map_err(|e| vec![json_error(e)])
}

impl Flex {
    /// The evaluation, when the instance evaluated.
    pub fn evaluation(&self) -> Option<&Evaluation> {
        self.result.as_ref().ok()
    }

    /// Each derived value that evaluated, in its stored form: a quantity in SI.
    pub fn derived(&self) -> &BTreeMap<String, Value> {
        &self.derived
    }

    /// Each datum that evaluated, as its signed offset in metres (`spec/datums.md`). `None` for a
    /// definition without datums. [`Document::describe`] gives the axis of each.
    pub fn datums(&self) -> Option<&BTreeMap<String, Value>> {
        self.datums.as_ref()
    }

    /// Each root check evaluated: whether it holds. A check of severity `warning` that is false
    /// is here and not in [`Flex::diagnostics`]. A check that reaches an unsupported construct, or
    /// `limitLookup`, `limitListBytes` or `limitValueBytes`, is left out.
    pub fn checks(&self) -> &BTreeMap<String, bool> {
        &self.checks
    }

    /// What each input's `ui.enabled` and `ui.visible` come to, `{"enabled"?, "visible"?}` by input id,
    /// also when a check failed or the instance did not evaluate. An input that declares neither is left out,
    /// and so is a member that an error keeps from a value: an editor then shows the input. `None` when
    /// the values were rejected, so that nothing was evaluated, and when a watchdog stopped this work or that
    /// of the derived values: an editor then keeps what it showed last.
    pub fn ui(&self) -> Option<&BTreeMap<String, Value>> {
        self.ui.as_ref()
    }

    /// Why the instance did not evaluate: the failure, the construct not implemented yet, or
    /// the member whose work tripped a watchdog ([`Diagnostic::pending`]).
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        match &self.result {
            Ok(_) => Vec::new(),
            Err(f) => Diagnostic::evaluation(f),
        }
    }

    /// `{"derived", "checks", "diagnostics", "unsupported"}`, with [`Flex::datums`] as `datums` and [`Flex::ui`] as `ui`, and with `sourceHash` and
    /// `records` (the record set, `spec/hashes-records.md`), its material `partition`, the `properties`
    /// and, when the definition declares any, the `ports`, the `outputs` and `ifc` ([`Evaluation::ifc`]) when the
    /// instance evaluated. Each check is `"pass"` or `"fail"`, as a flex case expects them.
    pub fn to_json(&self) -> Value {
        let mut out = match report(&self.diagnostics()) {
            Value::Object(m) => m,
            _ => BTreeMap::new(),
        };
        out.insert("derived".into(), Value::Object(self.derived.clone()));
        if let Some(datums) = &self.datums {
            out.insert("datums".into(), Value::Object(datums.clone()));
        }
        out.insert("checks".into(), checks_json(&self.checks));
        if let Some(ui) = &self.ui {
            out.insert("ui".into(), Value::Object(ui.clone()));
        }
        if let Ok(e) = &self.result {
            evaluation_fields(&mut out, e, true);
        }
        Value::Object(out)
    }

    /// As [`Flex::to_json`], without the records, the partition and the shared children, for a
    /// caller that reads values only. `max` is about the most bytes of JSON one member takes: a
    /// list past it keeps its first entries and a map its smallest, at least one, and the rest
    /// are never written. `truncated`, present when that happened, maps the JSON Pointer of each member
    /// cut, `/properties`, to the number of entries it has in all.
    pub fn values_json(&self, max: usize) -> Value {
        let mut cut = Cut::new(max);
        let mut out = cut.report(&self.diagnostics());
        out.insert("derived".into(), cut.map("/derived", &self.derived));
        if let Some(datums) = &self.datums {
            out.insert("datums".into(), cut.map("/datums", datums));
        }
        let checks = checks_json(&self.checks);
        out.insert("checks".into(), cut.value("/checks", &checks));
        if let Some(ui) = &self.ui {
            // One that hides or disables an input goes last, since an editor shows what is not here.
            let steers = |id: &str| match &ui[id] {
                Value::Object(members) => members.values().any(|v| *v == Value::Bool(false)),
                _ => false,
            };
            let ui = cut.entries("/ui", ui.iter().collect(), steers);
            out.insert("ui".into(), ui);
        }
        if let Ok(e) = &self.result {
            out.insert("sourceHash".into(), Value::String(e.source_hash().into()));
            let properties = cut.map("/properties", e.properties());
            out.insert("properties".into(), properties);
            if let Some(ports) = e.ports() {
                out.insert("ports".into(), cut.value("/ports", ports));
            }
            if let Some(outputs) = e.outputs() {
                out.insert("outputs".into(), cut.value("/outputs", outputs));
            }
            if let Some(Value::Object(mut ifc)) = e.ifc() {
                for (member, attributes) in &mut ifc {
                    *attributes = cut.value(&format!("/ifc/{member}"), attributes);
                }
                out.insert("ifc".into(), Value::Object(ifc));
            }
        }
        cut.finish(out)
    }

    /// The report of [`Flex::values_json`] with the records, the partition and the shared
    /// children, each whole, and no values. An instance whose meshes would pass the vertices of
    /// `limitOutput` ([`Evaluation::exceeds_output_vertices`]) has that diagnostic instead.
    pub fn geometry_json(&self, max: usize) -> Value {
        let mut cut = Cut::new(max);
        let evaluation = self.evaluation();
        let over = evaluation.is_some_and(Evaluation::exceeds_output_vertices);
        let diagnostics = if over {
            let message = "the instance's meshes hold more points than limitOutput allows";
            let (kind, code) = (Some("evaluation"), Some("limitOutput"));
            vec![Diagnostic::new(kind, code, message.into())]
        } else {
            self.diagnostics()
        };
        let mut out = cut.report(&diagnostics);
        if let Some(e) = evaluation.filter(|_| !over) {
            evaluation_fields(&mut out, e, false);
        }
        cut.finish(out)
    }
}

/// A shared child owns its record set, and so does that of an `element`, which has a `class` and no
/// `sourceHash`. The instance walk already bounded nesting by limitUseDepth.
/// `values` adds the properties, the ports, the outputs and the IFC attributes.
fn evaluation_fields(out: &mut BTreeMap<String, Value>, e: &Evaluation, values: bool) {
    match e.element() {
        Some(element) => {
            out.insert("class".into(), Value::String(element.class.clone()));
            out.extend(element.material.clone().map(|m| ("material".into(), m)));
        }
        None => {
            out.insert("sourceHash".into(), Value::String(e.source_hash().into()));
        }
    }
    out.insert("records".into(), e.records());
    out.insert("partition".into(), e.partition().clone());
    if values {
        out.insert("properties".into(), Value::Object(e.properties().clone()));
        if let Some(ports) = e.ports() {
            out.insert("ports".into(), ports.clone());
        }
        if let Some(outputs) = e.outputs() {
            out.insert("outputs".into(), outputs.clone());
        }
        if let Some(ifc) = e.ifc() {
            out.insert("ifc".into(), ifc);
        }
    }
    if !e.shared_children().is_empty() {
        let children = e
            .shared_children()
            .iter()
            .map(|(site, (frames, child))| {
                let mut fields = BTreeMap::from([("frames".into(), frames.placing())]);
                evaluation_fields(&mut fields, child, values);
                (site.clone(), Value::Object(fields))
            })
            .collect();
        out.insert("sharedChildren".into(), Value::Object(children));
    }
}

/// Each root check's outcome, `"pass"` or `"fail"`, as a flex case expects them.
pub(crate) fn checks_json(checks: &BTreeMap<String, bool>) -> Value {
    let outcome = |holds: bool| if holds { "pass" } else { "fail" };
    Value::Object(
        checks
            .iter()
            .map(|(id, holds)| (id.clone(), Value::String(outcome(*holds).into())))
            .collect(),
    )
}

/// `{"diagnostics": [...], "unsupported": [...]}`: the failures, then apart from them the
/// constructs not implemented yet, each as [`Diagnostic::to_json`] writes it, and `pending`
/// when a watchdog left the instance pending, which is neither.
pub fn report(diagnostics: &[Diagnostic]) -> Value {
    report_within(diagnostics, usize::MAX)
}

/// As [`report`], with each list cut at about `max` bytes of JSON and `truncated` as
/// [`Flex::values_json`] gives it.
pub fn report_within(diagnostics: &[Diagnostic], max: usize) -> Value {
    let mut cut = Cut::new(max);
    let out = cut.report(diagnostics);
    cut.finish(out)
}

impl LoadErrors<Diagnostic> {
    /// As [`report_within`]: `truncated` gives [`LoadErrors::total`] as the total of
    /// `/diagnostics` when the load found more than the list holds.
    pub fn report_within(&self, max: usize) -> Value {
        let mut cut = Cut::new(max);
        let out = cut.report(self);
        // The load cut its own lists to MAX_ERRORS.
        for (at, total) in [
            ("/diagnostics", self.total()),
            ("/unsupported", self.unsupported()),
        ] {
            if total > MAX_ERRORS {
                cut.total(at, total);
            }
        }
        cut.finish(out)
    }
}

impl Diagnostic {
    pub(crate) fn new(
        kind: Option<&'static str>,
        code: Option<&'static str>,
        message: String,
    ) -> Self {
        Self {
            kind,
            code,
            pending: false,
            path: None,
            at: None,
            check: None,
            node: None,
            attribute: None,
            pointer: None,
            source: None,
            message,
        }
    }

    pub(crate) fn load(e: LoadError) -> Self {
        let message = e.to_string();
        let path = Some(format!("#{}", e.path()));
        match e {
            LoadError::Invalid { code, source, .. } => Self {
                path,
                source,
                ..Self::new(Some("load"), Some(code), message)
            },
            LoadError::Pending { .. } => Self {
                path,
                pending: true,
                ..Self::new(None, None, message)
            },
            _ => Self {
                path,
                ..Self::new(None, Some(e.registry_code()), message)
            },
        }
    }

    pub(crate) fn evaluation(f: &Failure) -> Vec<Self> {
        let message = f.to_string();
        match f {
            Failure::Validation(errors) => errors
                .iter()
                .map(|e| Self {
                    attribute: Some(e.input.clone()),
                    pointer: e.pointer.clone(),
                    ..Self::new(
                        Some("validation"),
                        Some(e.code),
                        match e.code {
                            "notNfc" => format!("notNfc on {}: {}", e.input, crate::expr::NOT_NFC),
                            code => format!("{code} on {}", e.input),
                        },
                    )
                })
                .collect(),
            Failure::Check(id) => vec![Self {
                check: Some(format!("#/checks/{}", crate::definition::token(id))),
                ..Self::new(Some("evaluation"), None, message)
            }],
            Failure::NestedCheck { site, id } => vec![Self {
                check: Some(format!("{site}#/checks/{}", crate::definition::token(id))),
                ..Self::new(Some("evaluation"), None, message)
            }],
            // The members of the error that reached the check, beside `check`.
            Failure::CheckError { site, id, error } => Self::evaluation(error)
                .into_iter()
                .map(|d| Self {
                    check: Some(format!("{site}#/checks/{}", crate::definition::token(id))),
                    message: message.clone(),
                    ..d
                })
                .collect(),
            Failure::Evaluation {
                code,
                path,
                at,
                source,
            } => vec![Self {
                path: Some(path.clone()),
                at: at.clone(),
                source: source.clone(),
                ..Self::new(Some("evaluation"), Some(code), message)
            }],
            // At the nested input, on the slot key holding the value, with the pointer to the
            // member (`spec/evaluation.md`, Diagnostics).
            Failure::SlotMember {
                code,
                path,
                key,
                pointer,
            } => vec![Self {
                path: Some(path.clone()),
                attribute: Some(key.clone()),
                pointer: Some(pointer.clone()),
                ..Self::new(Some("evaluation"), Some(code), message)
            }],
            Failure::Limit { code } => vec![Self::new(Some("evaluation"), Some(code), message)],
            Failure::Charge { code, key } => vec![Self {
                attribute: key.clone(),
                ..Self::new(Some("evaluation"), Some(code), message)
            }],
            Failure::Load { code, path } => vec![Self {
                path: Some(path.clone()),
                ..Self::new(Some("load"), Some(code), message)
            }],
            Failure::Pending { path } => vec![Self {
                path: Some(path.clone()),
                pending: true,
                ..Self::new(None, None, message)
            }],
            // The instance's slot key that holds the pin, or else the member that does
            // (`spec/evaluation.md`, Diagnostics).
            Failure::Slot {
                code,
                key,
                pointer,
                path,
                ..
            } => vec![Self {
                attribute: key.clone(),
                pointer: pointer.clone(),
                path: path.as_ref().map(|p| format!("#{p}")),
                ..Self::new(Some("load"), Some(code), message)
            }],
            Failure::SlotCycle { key, .. } => vec![Self {
                attribute: key.clone(),
                ..Self::new(Some("evaluation"), Some("slotCycle"), message)
            }],
            Failure::Unsupported {
                path, at, source, ..
            } => vec![Self {
                path: Some(path.clone()),
                at: at.clone(),
                source: source.clone(),
                ..Self::new(None, Some("unsupported"), message)
            }],
        }
    }

    /// `{"diagnostic": {...}, "message"}` with `pointer`, `start` and `end` for an error inside
    /// expression text. `diagnostic` holds exactly the members `spec/evaluation.md`, Diagnostics,
    /// gives it (`unsupported`, which has no kind, holds `code` and `path`).
    pub fn to_json(&self) -> Value {
        let mut diagnostic = BTreeMap::new();
        let mut put = |k: &str, v: Option<&str>| {
            if let Some(v) = v {
                diagnostic.insert(k.to_string(), Value::String(v.into()));
            }
        };
        put("kind", self.kind);
        put("code", self.code);
        put("path", self.path.as_deref());
        put("at", self.at.as_deref());
        put("check", self.check.as_deref());
        put("node", self.node.as_deref());
        put("attribute", self.attribute.as_deref());
        put("pointer", self.pointer.as_deref());
        let mut out = BTreeMap::from([
            ("diagnostic".to_string(), Value::Object(diagnostic)),
            ("message".to_string(), Value::String(self.message.clone())),
        ]);
        if let Some(s) = &self.source {
            out.insert("pointer".into(), Value::String(s.pointer.clone()));
            out.insert("start".into(), Value::Number(s.span.start as f64));
            out.insert("end".into(), Value::Number(s.span.end as f64));
        }
        Value::Object(out)
    }
}

impl From<&NodeError> for Diagnostic {
    fn from(e: &NodeError) -> Self {
        Self {
            path: e.path.clone(),
            node: Some(e.node.clone()),
            attribute: Some(e.attribute.clone()),
            pointer: e.pointer.clone(),
            ..Self::new(Some(e.kind), Some(e.code), e.to_string())
        }
    }
}

impl From<&EdgeError> for Diagnostic {
    fn from(e: &EdgeError) -> Self {
        Self {
            node: Some(e.node.clone()),
            ..Self::new(Some("validation"), Some(e.code), e.to_string())
        }
    }
}

fn json_error(e: crate::jcs::JcsError) -> Diagnostic {
    Diagnostic::load(LoadError::from_json(e))
}

/// An object without its member `key`.
fn without(v: &Value, key: &str) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| *k != key)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        ),
        _ => v.clone(),
    }
}
