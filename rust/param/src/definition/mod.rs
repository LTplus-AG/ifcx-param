// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Canonical definition documents, in the subset the M0.5 slice evaluates, and their evaluation
//! to procedural records (`spec/hashes-records.md`, Procedural records) and stamps, then baked
//! through a [`crate::kernel::Kernel`] into baked children and a derived record.
//!
//! The subset: scalar and enum inputs with literal defaults, material inputs, derived values,
//! checks, representation entries of `block` and `extrude` ops (profiles `rectangle`,
//! `rectangleHollow`, `circle`, `circleHollow`), and `block` envelopes. `properties` and `ifc` are
//! typed; the ports are evaluated after geometry and kept for the derived record, then the
//! properties and `ifc.occurrence` attributes, their values not kept yet. Anchor points are
//! typed and not evaluated. Members that never reach the records or stamps (metadata, catalog tables) load and are not read. Anything else
//! (`use`, `group`, `switch`, `repeat`, `revolve`, booleans, `mesh`, `polygon`, slot inputs,
//! lookup tables) is [`LoadError::Unsupported`], and a construct of a release later than the
//! document's `language` is a load error. Value tests (`range`, `step`, `allowed`, `steps`) are
//! not applied yet: they come with value resolution.
//!
//! [`LoadError::Unsupported`] says nothing about validity. Loading stops at the first member the
//! slice cannot evaluate, so a document that also breaks a load rule elsewhere, even inside that
//! member, may report Unsupported rather than the load error. A frame with `rotate` (1.3) is a
//! load error in an earlier document and unsupported from 1.3, whether on an op or a port.
//!
//! Known limit: member shapes are checked by the loader's rules, not validated against
//! `spec/schemas/definition-canonical-1.schema.json`, so a document the schema rejects may load.
//! A JSON Schema check lands before 0.2.0. Nor are `ifc` attributes checked against the
//! settable-attribute allowlist, or literal enumeration values against their IFC enumeration
//! (`spec/settable-attributes.md`); the spec makes both load errors.

mod bake;
mod eval;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub use bake::{Bake, BakeError, BakedChild, Stamp};
pub use eval::{Evaluation, Failure, ValidationError};

use crate::expr::{
    builtin, dimension, input_literal, resolve_names, typecheck, Error, ErrorCode, Lit, NameKind,
    Node, Scope, Type, TypeEnv, AREA, VOLTAGE,
};
use crate::hash::{digest, evaluation_projection, value_digest};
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
    /// A member this evaluator does not evaluate yet. It makes no claim that the document is
    /// valid: other load errors may go unreported.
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
    /// The digest of the evaluation projection, the `sourceHash` `definition`.
    evaluation_digest: String,
    /// The document digest, the derived record's `dependencies.definition`.
    document_digest: String,
    language: String,
    env: TypeEnv,
    /// Each enum's member ids.
    enums: BTreeMap<String, BTreeSet<String>>,
    inputs: BTreeMap<String, Input>,
    derived: BTreeMap<String, Node>,
    /// The derived values, each after those it reads.
    derived_order: Vec<String>,
    /// The checks in id order: id, expression, whether severity is `error`.
    checks: Vec<(String, Node, bool)>,
    /// The outputs step 7's canonical order evaluates after geometry: the properties in key
    /// order, then the `ifc.occurrence` attributes in name order, each with its field path.
    outputs: Vec<(String, Node)>,
    entries: Vec<Entry>,
    envelopes: Envelopes,
    /// The ports in id order, evaluated before `outputs`.
    ports: Vec<Port>,
    /// Whether the document declares `interface.ports`, so the derived record holds `ports`.
    declares_ports: bool,
    reads_handedness: bool,
}

struct Derived {
    node: Node,
    /// The derived values the expression reads, in any branch.
    reads: Vec<String>,
}

#[derive(Debug, Clone)]
struct Input {
    ty: Type,
    /// `scope: instance`; the default scope is `type`.
    instance: bool,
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

/// The envelopes in id order.
type Envelopes = Vec<(String, Op)>;

/// A port: its `when`, then its members in name order (`spec/evaluation.md`, item 4).
#[derive(Debug, Clone)]
struct Port {
    id: String,
    path: String,
    when: Option<Node>,
    /// `domain`, `flow` and `system` when stated, written to the derived record as they stand.
    labels: Vec<(String, String)>,
    members: Vec<(String, PortMember)>,
}

#[derive(Debug, Clone)]
enum PortMember {
    Value(Node),
    Frame(Frame),
}

/// The members of a port, `spec/schemas/definition-canonical-1.schema.json`.
const PORT_MEMBERS: &[&str] = &[
    "code",
    "connectionTypes",
    "crossSection",
    "description",
    "domain",
    "flow",
    "frame",
    "label",
    "nominalSize",
    "phases",
    "size",
    "system",
    "voltage",
    "when",
];

#[derive(Debug, Clone)]
enum Solid {
    Block([Node; 3]),
    Extrude { profile: Profile, depth: Node },
}

#[derive(Debug, Clone)]
struct Profile {
    op: &'static str,
    origin: Option<Node>,
    /// The members in name order.
    members: Vec<(&'static str, Node)>,
}

/// Profile ops and their length members.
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

/// Fails on a member of `m` outside `allowed`: unsupported when `unsupported`, otherwise
/// invalid.
fn only(
    m: &BTreeMap<String, Value>,
    allowed: &[&str],
    path: &str,
    unsupported_member: bool,
) -> Result<(), LoadError> {
    match m.keys().find(|k| !allowed.contains(&k.as_str())) {
        None => Ok(()),
        Some(k) if unsupported_member => Err(unsupported(
            &format!("{path}/{}", token(k)),
            format!("member {k:?}"),
        )),
        Some(k) => Err(invalid(&format!("{path}/{}", token(k)), "unknown member")),
    }
}

/// The releases a `language` may name.
const LANGUAGES: &[&str] = &[
    "ifcx-param/1.0",
    "ifcx-param/1.1",
    "ifcx-param/1.2",
    "ifcx-param/1.3",
];

/// Every op a representation entry may hold in some release, with that release
/// (`spec/ops.md`); the subset evaluates `block` and `extrude`.
const OPS: &[(&str, &str)] = &[
    ("rectangle", "1.0"),
    ("rectangleHollow", "1.0"),
    ("circle", "1.0"),
    ("circleHollow", "1.0"),
    ("polygon", "1.0"),
    ("block", "1.0"),
    ("extrude", "1.0"),
    ("revolve", "1.0"),
    ("difference", "1.0"),
    ("union", "1.0"),
    ("mesh", "1.0"),
    ("group", "1.0"),
    ("switch", "1.0"),
    ("repeat", "1.0"),
    ("use", "1.0"),
    ("place", "1.1"),
    ("mirror", "1.1"),
    ("element", "1.1"),
    ("line", "1.1"),
    ("arc", "1.1"),
    ("polyline", "1.1"),
    ("sweep", "1.2"),
    ("sweepLayers", "1.2"),
    ("polyline3", "1.2"),
];

/// `limitAstNodes`, provisional in `spec/limits.md`: the expression nodes of one definition
/// document, summed.
const MAX_AST_NODES: usize = 100_000;

/// The nodes of a lowered expression, a `lit` counting one. Its depth is capped at
/// `limitAstDepth` by lowering.
fn count(node: &Node) -> usize {
    1 + match node {
        Node::Lit(_) | Node::Ref(_) => 0,
        Node::Get(inner, _) | Node::Lambda(_, inner) => count(inner),
        Node::Call { args, .. } | Node::List(args) => args.iter().map(count).sum(),
    }
}

/// Whether release `since` comes after `release`; both are `major.minor`.
fn after(since: &str, release: &str) -> bool {
    let parse = |r: &str| {
        let (major, minor) = r.split_once('.').unwrap_or((r, "0"));
        (
            major.parse::<u32>().unwrap_or(0),
            minor.parse::<u32>().unwrap_or(0),
        )
    };
    parse(since) > parse(release)
}

/// An op of `node` that a release later than `release` adds, if any.
fn later_op(node: &Node, release: &str) -> Option<&'static str> {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        let op = match n {
            Node::Lit(_) | Node::Ref(_) => None,
            Node::List(args) => {
                stack.extend(args);
                None
            }
            Node::Get(inner, _) => {
                stack.push(inner);
                builtin("get")
            }
            Node::Lambda(_, inner) => {
                stack.push(inner);
                builtin("lambda")
            }
            Node::Call { op, args } => {
                stack.extend(args);
                Some(*op)
            }
        };
        if let Some(op) = op.filter(|op| after(op.since, release)) {
            return Some(op.name);
        }
    }
    None
}

/// The `docId` grammar: lowercase DNS labels, then one or more path segments.
fn is_doc_id(s: &str) -> bool {
    let mut parts = s.split('/');
    let dns = parts.next().unwrap_or("");
    let label = |l: &str| {
        !l.is_empty()
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let segment = |p: &str| {
        p.bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && label(p)
    };
    let path: Vec<&str> = parts.collect();
    dns.split('.').all(label) && !path.is_empty() && path.into_iter().all(segment)
}

/// Semantic Versioning 2.0.0, as the `semver` pattern of the common schema.
fn is_semver(s: &str) -> bool {
    let number = |n: &str| {
        !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && (n == "0" || !n.starts_with('0'))
    };
    let ident =
        |i: &str| !i.is_empty() && i.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let pre_ident = |i: &str| ident(i) && (!i.bytes().all(|b| b.is_ascii_digit()) || number(i));
    let (rest, build) = match s.split_once('+') {
        Some((r, b)) => (r, Some(b)),
        None => (s, None),
    };
    let (core, pre) = match rest.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (rest, None),
    };
    let core: Vec<&str> = core.split('.').collect();
    core.len() == 3
        && core.into_iter().all(number)
        && pre.is_none_or(|p| p.split('.').all(pre_ident))
        && build.is_none_or(|b| b.split('.').all(ident))
}

/// Whether every string and member name of the document is in NFC, as lowering writes them.
fn all_nfc(doc: &Value) -> bool {
    let is_nfc = |s: &str| crate::expr::nfc(s) == s;
    let mut stack = vec![doc];
    while let Some(v) = stack.pop() {
        match v {
            Value::String(s) if !is_nfc(s) => return false,
            Value::Array(a) => stack.extend(a),
            Value::Object(m) => {
                if !m.keys().all(|k| is_nfc(k)) {
                    return false;
                }
                stack.extend(m.values());
            }
            _ => {}
        }
    }
    true
}

/// Whether an object is an expression node: exactly `op` and `args`, as the reference
/// `isAstNode` reads it. Any other object is data, whatever its keys.
fn is_expr(m: &BTreeMap<String, Value>) -> bool {
    m.len() == 2 && m.contains_key("op") && m.contains_key("args")
}

/// A structural string: one that does not start with `=`, which would be expression text.
fn structural(s: &str) -> bool {
    !s.starts_with('=')
}

/// The members of an input declaration.
const INPUT_MEMBERS: &[&str] = &[
    "allowed",
    "default",
    "description",
    "displayUnit",
    "label",
    "optional",
    "portCode",
    "range",
    "schedulable",
    "scope",
    "step",
    "steps",
    "type",
    "ui",
    "uri",
];

/// The id grammar of inputs, enum members and ops: `[a-z][A-Za-z0-9]*`, not `true` or `false`.
fn is_id(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some('a'..='z'))
        && chars.all(|c| c.is_ascii_alphanumeric())
        && s != "true"
        && s != "false"
}

/// An object's members in the order of their names' UTF-16 code units, the order RFC 8785 and
/// the spec's "id order" and "key order" use.
fn utf16_order(m: &BTreeMap<String, Value>) -> Vec<(&String, &Value)> {
    let mut out: Vec<_> = m.iter().collect();
    out.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
    out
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
    /// Whether an expression names `handedness`, so its evaluation depends on it.
    #[cfg(feature = "conformance")]
    pub(crate) fn reads_handedness(&self) -> bool {
        self.reads_handedness
    }

    /// Loads a canonical definition document from its stored bytes: parsed with the document
    /// depth cap, rejected unless the bytes are canonical, then typed. Member shapes are not yet
    /// validated against the definition schema (see the module docs).
    pub fn load(bytes: &str) -> Result<Self, LoadError> {
        let document = parse_document(bytes).map_err(|e| LoadError::Invalid {
            code: e.registry_code(),
            path: String::new(),
            message: e.to_string(),
        })?;
        if canonical_string(&document).ok().as_deref() != Some(bytes) {
            return Err(invalid("", "the bytes are not in canonical form"));
        }
        let mut def = Loader::default().load(&document)?;
        def.document_digest = digest(bytes.as_bytes());
        Ok(def)
    }

    /// The effective bake profile of a requested one: `Body` plus each requested identifier
    /// the definition declares (`Clearance` when it has envelopes), sorted.
    fn effective_profile(&self, requested: &[String]) -> Vec<String> {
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
    enums: BTreeMap<String, BTreeSet<String>>,
    op_ids: BTreeSet<String>,
    /// The expression nodes lowered so far, for `limitAstNodes`.
    nodes: usize,
    /// The release the document's `language` names, such as `"1.0"`.
    release: &'static str,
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
        if !is_semver(str_member(top, "version", "")?) {
            return Err(invalid("/version", "not a semantic version"));
        }
        if !is_doc_id(str_member(top, "id", "")?) {
            return Err(invalid("/id", "not a document id"));
        }
        if !all_nfc(doc) {
            return Err(invalid("", "a string or member name not in NFC"));
        }
        let language = str_member(top, "language", "")?.to_string();
        let Some(&known) = LANGUAGES.iter().find(|l| **l == language) else {
            return Err(invalid(
                "/language",
                format!("{language:?} is not a release"),
            ));
        };
        self.release = &known["ifcx-param/".len()..];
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
            "properties",
            "ifc",
        ];
        for k in top.keys() {
            let k = k.as_str();
            if ["context", "datums"].contains(&k) {
                return Err(self.beyond("1.1", &format!("/{k}"), format!("member {k:?}")));
            }
            if !READ.contains(&k) && !NOT_READ.contains(&k) {
                return Err(invalid(&format!("/{}", token(k)), "unknown member"));
            }
        }
        self.enums(top.get("enums"))?;
        self.tables(top.get("tables"))?;
        let inputs = self.inputs(top.get("inputs"))?;
        let derived = self.derived(top.get("derived"))?;
        let derived_order = acyclic(&derived)?;
        self.ui(top.get("inputs"))?;
        let mut checks = Vec::new();
        if let Some(c) = top.get("checks") {
            for (name, check) in utf16_order(obj(c, "/checks")?) {
                let path = format!("/checks/{}", token(name));
                let c = obj(check, &path)?;
                only(
                    c,
                    &["expr", "severity", "message", "label", "description"],
                    &path,
                    false,
                )?;
                if !c.contains_key("message") {
                    return Err(invalid(&format!("{path}/message"), "missing"));
                }
                let node = self.expr(c.get("expr"), &format!("{path}/expr"), &Type::Boolean)?;
                let error = match c.get("severity") {
                    Some(Value::String(s)) if s == "error" => true,
                    Some(Value::String(s)) if s == "warning" => false,
                    _ => return Err(invalid(&path, "severity is not error or warning")),
                };
                checks.push((name.clone(), node, error));
            }
        }
        let outputs = self.outputs(top.get("properties"), top.get("ifc"), &inputs, &derived)?;
        let derived = derived.into_iter().map(|(k, d)| (k, d.node)).collect();
        let mut entries = Vec::new();
        if let Some(r) = top.get("representations") {
            let Value::Array(list) = r else {
                return Err(invalid("/representations", "not an array"));
            };
            for (i, entry) in list.iter().enumerate() {
                entries.push(self.entry(entry, &format!("/representations/{i}"), &inputs)?);
            }
        }
        let interface = top.get("interface");
        let declares_ports = interface.and_then(|i| i.get_member("ports")).is_some();
        let (envelopes, ports) = self.interface(interface, &inputs)?;
        Ok(Definition {
            evaluation_digest: value_digest(&evaluation_projection(doc))
                .expect("a parsed document is finite"),
            document_digest: String::new(),
            language,
            env: self.env,
            enums: self.enums,
            inputs,
            derived,
            derived_order,
            checks,
            outputs,
            entries,
            envelopes,
            ports,
            declares_ports,
            reads_handedness: names_handedness(doc),
        })
    }

    /// Each input's `ui.enabled` and `ui.visible`, typed as booleans and not evaluated: they
    /// steer an editor, not the records.
    fn ui(&mut self, inputs: Option<&Value>) -> Result<(), LoadError> {
        let Some(Value::Object(inputs)) = inputs else {
            return Ok(());
        };
        for (name, decl) in inputs {
            let Some(ui) = decl.get_member("ui") else {
                continue;
            };
            let path = format!("/inputs/{}/ui", token(name));
            let ui = obj(ui, &path)?;
            for k in ["enabled", "visible"] {
                if let Some(e) = ui.get(k) {
                    self.typed(Some(e), &format!("{path}/{k}"), Some(&Type::Boolean), false)?;
                }
            }
        }
        Ok(())
    }

    /// A construct of release `since` that the slice does not evaluate: a load error when the
    /// document's `language` is earlier (the Release rule), otherwise unsupported.
    fn beyond(&self, since: &str, path: &str, what: impl Into<String>) -> LoadError {
        let what = what.into();
        if after(since, self.release) {
            invalid(
                path,
                format!("{what} is {since}, later than {}", self.release),
            )
        } else {
            unsupported(path, what)
        }
    }

    /// An op's `id`: the id grammar, and unique among the definition's op ids.
    fn op_id(&mut self, m: &BTreeMap<String, Value>, path: &str) -> Result<(), LoadError> {
        let Some(id) = m.get("id") else { return Ok(()) };
        let path = format!("{path}/id");
        match id {
            Value::String(s) if is_id(s) => {
                if !self.op_ids.insert(s.clone()) {
                    return Err(invalid(&path, format!("a second op with the id {s:?}")));
                }
                Ok(())
            }
            _ => Err(invalid(&path, "not an op id")),
        }
    }

    /// The properties in key order, then the `ifc.occurrence` attributes in name order, typed;
    /// `ifc.type` is typed and not kept. A writer evaluates it for the type node, and the slice
    /// writes none, so typing it may stay pending.
    fn outputs(
        &mut self,
        properties: Option<&Value>,
        ifc: Option<&Value>,
        inputs: &BTreeMap<String, Input>,
        derived: &BTreeMap<String, Derived>,
    ) -> Result<Vec<(String, Node)>, LoadError> {
        let mut out = Vec::new();
        if let Some(p) = properties {
            for (key, v) in utf16_order(obj(p, "/properties")?) {
                // One field path for either form (`spec/evaluation.md`, Field paths).
                let path = format!("/properties/{}", token(key));
                let expr = match v {
                    Value::Object(m) if !is_expr(m) => {
                        only(m, &["expr", "displayUnit"], &path, false)?;
                        m.get("expr")
                    }
                    v => Some(v),
                };
                out.push((format!("#{path}"), self.typed(expr, &path, None, true)?));
            }
        }
        if let Some(ifc) = ifc {
            let ifc = obj(ifc, "/ifc")?;
            only(ifc, &["type", "occurrence"], "/ifc", false)?;
            for node in ["type", "occurrence"] {
                let Some(attrs) = ifc.get(node) else { continue };
                for (name, v) in utf16_order(obj(attrs, &format!("/ifc/{node}"))?) {
                    if name == "label" || name == "description" {
                        continue;
                    }
                    let path = format!("/ifc/{node}/{}", token(name));
                    let typed = self.typed(Some(v), &path, None, node == "occurrence")?;
                    if node == "occurrence" {
                        out.push((format!("#{path}"), typed));
                    } else if let Some(name) = instance_read(&typed, inputs, derived) {
                        return Err(invalid(
                            &path,
                            format!(
                                "ifc.type reads {name:?}, an instance-scoped input or a context"
                            ),
                        ));
                    }
                }
            }
        }
        Ok(out)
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
                    Value::Object(o) => {
                        only(o, &["id", "code", "label", "description"], &path, false)?;
                        str_member(o, "id", &path).map(str::to_string)
                    }
                    _ => Err(invalid(
                        &path,
                        "a member that is not an object, as canonical form writes it",
                    )),
                })
                .collect::<Result<Vec<_>, _>>()?;
            self.enums
                .insert(name.clone(), ids.iter().cloned().collect());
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
            let t = obj(t, &path)?;
            only(
                t,
                &[
                    "catalog",
                    "package",
                    "digest",
                    "mustMatchRow",
                    "keys",
                    "columns",
                    "rows",
                    "label",
                    "description",
                ],
                &path,
                false,
            )?;
            let has = |ks: &[&str]| ks.iter().any(|k| t.contains_key(*k));
            let all = |ks: &[&str]| ks.iter().all(|k| t.contains_key(*k));
            // The three exclusive forms: catalog, inline, pinned package.
            if t.contains_key("catalog") && !has(&["package", "digest", "columns", "rows", "keys"])
            {
                // Not read by records or stamps.
            } else if all(&["columns", "rows"]) && !has(&["catalog", "package", "digest"])
                || all(&["package", "digest"])
                    && !has(&["catalog", "columns", "rows", "keys", "mustMatchRow"])
            {
                return Err(unsupported(&path, "a lookup table"));
            } else {
                return Err(invalid(&path, "not a catalog, inline or package table"));
            }
            self.scope
                .declare(name, NameKind::Table)
                .map_err(|e| expr_error(&path, e))?;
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
            only(decl, INPUT_MEMBERS, &path, false)?;
            let ty_json = decl.get("type").unwrap_or(&Value::Null);
            let ty = match Type::declared(ty_json) {
                Some(Type::Slot) => return Err(unsupported(&path, "a slot input")),
                Some(ty) => ty,
                None if matches!(ty_json, Value::String(s) if ["path", "layerSet", "profileSet"].contains(&s.as_str())) => {
                    return Err(self.beyond("1.2", &format!("{path}/type"), "an input type"))
                }
                None => return Err(invalid(&format!("{path}/type"), "not an input type")),
            };
            let flag = |k: &str| match decl.get(k) {
                None => Ok(false),
                Some(Value::Bool(b)) => Ok(*b),
                Some(_) => Err(invalid(&format!("{path}/{k}"), "not a boolean")),
            };
            let optional = flag("optional")?;
            if flag("schedulable")? && !decl.contains_key("uri") {
                return Err(invalid(
                    &format!("{path}/uri"),
                    "a schedulable input without a uri",
                ));
            }
            if let Type::Enum(e) = &ty {
                if !self.enums.contains_key(e) {
                    return Err(invalid(&format!("{path}/type"), format!("no enum {e:?}")));
                }
            }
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
            let instance = match decl.get("scope") {
                None => false,
                Some(Value::String(s)) if s == "type" => false,
                Some(Value::String(s)) if s == "instance" => true,
                Some(_) => return Err(invalid(&format!("{path}/scope"), "not type or instance")),
            };
            self.env.input(name, Some(ty.clone()));
            out.insert(
                name.clone(),
                Input {
                    ty,
                    instance,
                    default,
                },
            );
        }
        Ok(out)
    }

    fn derived(&mut self, derived: Option<&Value>) -> Result<BTreeMap<String, Derived>, LoadError> {
        let mut out = BTreeMap::new();
        let Some(derived) = derived else {
            return Ok(out);
        };
        let derived = obj(derived, "/derived")?;
        let mut types = BTreeMap::new();
        for (name, d) in derived {
            let path = format!("/derived/{}", token(name));
            let d = obj(d, &path)?;
            only(d, &["type", "expr", "label", "description"], &path, false)?;
            let ty_json = d.get("type").unwrap_or(&Value::Null);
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
        for (name, ty) in &types {
            let path = format!("/derived/{}/expr", token(name));
            let node = self.expr(derived[name].get_member("expr"), &path, ty)?;
            let mut reads = BTreeSet::new();
            refs(&node, &mut reads);
            let reads = reads
                .into_iter()
                .filter(|r| types.contains_key(r))
                .collect();
            out.insert(name.clone(), Derived { node, reads });
        }
        Ok(out)
    }

    /// Lowers and types one expression member, which must fit `want`.
    fn expr(&mut self, v: Option<&Value>, path: &str, want: &Type) -> Result<Node, LoadError> {
        self.typed(v, path, Some(want), true)
    }

    /// Lowers and types one expression member, which must fit `want` when given. Typing that
    /// stays pending (a 1.1 builtin, a field path) is unsupported for a member the slice
    /// evaluates, and no obstacle for one it only types (`evaluated` false).
    fn typed(
        &mut self,
        v: Option<&Value>,
        path: &str,
        want: Option<&Type>,
        evaluated: bool,
    ) -> Result<Node, LoadError> {
        let v = v.ok_or_else(|| invalid(path, "missing"))?;
        let node = Node::from_json(v).map_err(|e| expr_error(path, e))?;
        // Names and releases are checked whether typing covers the expression or not (lowering
        // rules 5 and 10).
        resolve_names(&node, &self.scope).map_err(|e| expr_error(path, e))?;
        if let Some(op) = later_op(&node, self.release) {
            let message = format!("{op} is not in release {}", self.release);
            return Err(expr_error(
                path,
                Error::new(ErrorCode::UnknownFunction, message),
            ));
        }
        self.nodes += count(&node);
        if self.nodes > MAX_AST_NODES {
            return Err(LoadError::Invalid {
                code: "limitAstNodes",
                path: path.to_string(),
                message: format!("more than {MAX_AST_NODES} expression nodes in the document"),
            });
        }
        let typed = typecheck(&node, &self.env).map_err(|e| expr_error(path, e))?;
        match (typed, want) {
            (Some(t), Some(want)) if t.ty.fits(want) => {}
            (Some(_), None) => {}
            (None, _) if !evaluated => {}
            (None, _) => return Err(unsupported(path, "an expression typing does not cover yet")),
            _ => {
                return Err(LoadError::Invalid {
                    code: ErrorCode::Type.registry_code().unwrap_or("load"),
                    path: path.to_string(),
                    message: match want {
                        Some(want) => format!("not of type {want:?}"),
                        None => "not typed".into(),
                    },
                })
            }
        }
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
        match identifier.as_str() {
            "Body" | "Clearance" => {}
            "FootPrint" | "Annotation" | "Axis" => {
                let since = if identifier == "Axis" { "1.2" } else { "1.1" };
                return Err(self.beyond(since, &format!("{path}/identifier"), identifier));
            }
            _ => {
                return Err(invalid(
                    &format!("{path}/identifier"),
                    "not a representation identifier",
                ))
            }
        }
        let key = match m.get("targetView") {
            None => identifier.clone(),
            Some(Value::String(v)) if structural(v) => format!("{identifier}@{v}"),
            Some(_) => {
                return Err(invalid(
                    &format!("{path}/targetView"),
                    "not a structural string",
                ))
            }
        };
        only(
            m,
            &[
                "identifier",
                "targetView",
                "when",
                "ops",
                "label",
                "description",
            ],
            path,
            false,
        )?;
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
            "extrude" => {
                return Err(invalid(
                    &p("op"),
                    "an envelope extrude that is not a cutOut",
                ))
            }
            _ => {
                let known = OPS.iter().find(|(op, _)| *op == name).filter(|_| !envelope);
                return Err(match known {
                    Some((_, since)) => self.beyond(since, &p("op"), format!("the op {name:?}")),
                    None => invalid(&p("op"), format!("{name:?} is not an op here")),
                });
            }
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
                "part",
            ]
        };
        self.op_id(m, path)?;
        if !envelope && m.contains_key("clips") {
            return Err(self.beyond("1.2", &p("clips"), "clips (Annex C item 37)"));
        }
        // A bare material input reference, which the subset requires, names the part, so a
        // `part` member does not apply.
        if matches!(m.get("part"), Some(v) if !matches!(v, Value::String(s) if structural(s))) {
            return Err(invalid(&p("part"), "not a structural string"));
        }
        only(m, &[common, members].concat(), path, false)?;
        match m.get("emit") {
            None | Some(Value::Bool(true)) => {}
            Some(Value::Bool(false)) => return Err(unsupported(&p("emit"), "emit: false")),
            Some(_) => return Err(invalid(&p("emit"), "not a boolean")),
        }
        let when = self.optional(m.get("when"), &p("when"), &Type::Boolean)?;
        let at = m.get("at").map(|at| self.frame(at, &p("at"))).transpose()?;
        let material = match m.get("material") {
            None => None,
            Some(v) => match self.expr(Some(v), &p("material"), &Type::Material)? {
                Node::Ref(names)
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
            if name != "polygon" {
                return Err(invalid(
                    &format!("{path}/op"),
                    format!("{name:?} is not a profile"),
                ));
            }
            return Err(unsupported(
                &format!("{path}/op"),
                format!("the profile {name:?}"),
            ));
        };
        for k in ["when", "at", "emit"] {
            if m.contains_key(k) {
                return Err(unsupported(
                    &format!("{path}/{k}"),
                    format!("{k} on a profile"),
                ));
            }
        }
        only(
            m,
            &[&["op", "origin", "id", "label", "description"], lengths].concat(),
            path,
            false,
        )?;
        self.op_id(m, path)?;
        let origin = m
            .get("origin")
            .map(|o| self.list(Some(o), &format!("{path}/origin"), 2, length()))
            .transpose()?;
        let mut members = Vec::new();
        for &k in lengths {
            members.push((k, self.expr(m.get(k), &format!("{path}/{k}"), &length())?));
        }
        members.sort_by_key(|(k, _)| *k);
        Ok(Profile {
            op,
            origin,
            members,
        })
    }

    /// A frame (an op's `at`, a port's `frame`): `origin` alone, or with `axis` and
    /// `refDirection` both (Annex C item 72, provisionally). `rotate` is 1.3: a load error in an
    /// earlier document. From 1.3 the frame's own members are typed (the schema's member set),
    /// `rotate`'s get name and release checks only, then the frame is unsupported.
    fn frame(&mut self, v: &Value, path: &str) -> Result<Frame, LoadError> {
        let m = obj(v, path)?;
        if is_expr(m) {
            return Err(unsupported(path, "a frame written as an expression"));
        }
        let rotate = m.get("rotate");
        if rotate.is_some() && after("1.3", self.release) {
            return Err(self.beyond("1.3", &format!("{path}/rotate"), "a rotated frame"));
        }
        only(
            m,
            &["origin", "axis", "refDirection", "rotate"],
            path,
            false,
        )?;
        if let Some(r) = rotate {
            let triple = |t: Type| Type::List(vec![t; 3].into());
            // The loader's order for frame members, as in the unrotated branch: origin, then the
            // axes. Evaluation walks them in name order; which load error comes first is open (E2).
            for (k, t) in [
                ("origin", length()),
                ("axis", Type::dimensionless()),
                ("refDirection", Type::dimensionless()),
            ] {
                if let Some(v) = m.get(k) {
                    self.typed(Some(v), &format!("{path}/{k}"), Some(&triple(t)), true)?;
                }
            }
            let rp = format!("{path}/rotate");
            let rm = obj(r, &rp)?;
            // `rotate` may be an expression (wire-schemas.md, Member kinds): its names and
            // releases are checked like any other expression's.
            // The spec gives `rotate`'s members no types yet: names and releases only.
            if is_expr(rm) {
                self.typed(Some(r), &rp, None, false)?;
            } else {
                only(rm, &["axis", "angle"], &rp, false)?;
                self.typed(rm.get("axis"), &format!("{rp}/axis"), None, false)?;
                self.typed(rm.get("angle"), &format!("{rp}/angle"), None, false)?;
            }
            return Err(unsupported(&rp, "a rotated frame"));
        }
        let origin = m
            .get("origin")
            .map(|o| self.list(Some(o), &format!("{path}/origin"), 3, length()))
            .transpose()?;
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
    ) -> Result<(Envelopes, Vec<Port>), LoadError> {
        let mut envelopes = Vec::new();
        let mut ports = Vec::new();
        let Some(v) = v else {
            return Ok((envelopes, ports));
        };
        let m = obj(v, "/interface")?;
        for k in ["outputs", "voids"] {
            if m.contains_key(k) {
                return Err(self.beyond(
                    "1.1",
                    &format!("/interface/{k}"),
                    format!("interface {k}"),
                ));
            }
        }
        if let Some(p) = m.get("ports") {
            for (id, port) in utf16_order(obj(p, "/interface/ports")?) {
                let path = format!("/interface/ports/{}", token(id));
                ports.push(self.port(id, port, &path)?);
            }
        }
        only(
            m,
            &["anchors", "ports", "envelopes", "label", "description"],
            "/interface",
            false,
        )?;
        // Anchors are not stored or evaluated; each `point` is typed, as step 3 does.
        if let Some(a) = m.get("anchors") {
            for (id, anchor) in utf16_order(obj(a, "/interface/anchors")?) {
                let path = format!("/interface/anchors/{}", token(id));
                let am = obj(anchor, &path)?;
                only(am, &["point", "label", "description"], &path, false)?;
                let point = Type::List(vec![length(); 3].into());
                self.typed(
                    am.get("point"),
                    &format!("{path}/point"),
                    Some(&point),
                    false,
                )?;
            }
        }
        if let Some(e) = m.get("envelopes") {
            for (id, env) in utf16_order(obj(e, "/interface/envelopes")?) {
                let path = format!("/interface/envelopes/{}", token(id));
                let e = obj(env, &path)?;
                let kind = match e.get("kind") {
                    Some(Value::String(k))
                        if [
                            "installation",
                            "operation",
                            "maintenance",
                            "functional",
                            "cutOut",
                        ]
                        .contains(&k.as_str()) =>
                    {
                        k.as_str()
                    }
                    _ => {
                        return Err(invalid(
                            &format!("{path}/kind"),
                            "missing or not an envelope kind",
                        ))
                    }
                };
                // A cutOut is one extrude of a circle, any other kind one block.
                match (kind, e.get("op")) {
                    ("cutOut", Some(Value::String(op))) if op == "extrude" => {
                        return Err(unsupported(&path, "a cutOut envelope"))
                    }
                    ("cutOut", _) => {
                        return Err(invalid(
                            &format!("{path}/op"),
                            "a cutOut that is not an extrude",
                        ))
                    }
                    _ => {}
                }
                envelopes.push((id.clone(), self.op(env, &path, inputs, true)?));
            }
        }
        Ok((envelopes, ports))
    }

    /// One port (spec sketch, Ports): `frame`, `domain` and `flow` required, `size` too unless
    /// the domain is `CABLE`, and the cable fields only on a `CABLE` port.
    fn port(&mut self, id: &str, v: &Value, path: &str) -> Result<Port, LoadError> {
        let m = obj(v, path)?;
        only(m, PORT_MEMBERS, path, false)?;
        let p = |k: &str| format!("{path}/{k}");
        let label = |k: &str, required: bool| match m.get(k) {
            Some(Value::String(s)) if structural(s) => Ok(s.as_str()),
            None if !required => Ok(""),
            None => Err(invalid(&p(k), "missing")),
            Some(_) => Err(invalid(&p(k), "not a structural string")),
        };
        let mut labels = Vec::new();
        for (k, required) in [("domain", true), ("flow", true), ("system", false)] {
            let l = label(k, required)?;
            if !l.is_empty() {
                labels.push((k.to_string(), l.to_string()));
            }
        }
        let cable = labels[0].1 == "CABLE";
        if !m.contains_key("frame") {
            return Err(invalid(&p("frame"), "missing"));
        }
        if !cable && !m.contains_key("size") {
            return Err(invalid(&p("size"), "missing on a port that is not CABLE"));
        }
        let when = self.optional(m.get("when"), &p("when"), &Type::Boolean)?;
        let mut members = Vec::new();
        for (k, v) in utf16_order(m) {
            let want = match k.as_str() {
                "frame" => {
                    members.push((k.clone(), PortMember::Frame(self.frame(v, &p(k))?)));
                    continue;
                }
                "voltage" | "phases" | "crossSection" if !cable => {
                    return Err(invalid(&p(k), "only on a CABLE port"));
                }
                "code" | "nominalSize" => Some(Type::String),
                "size" => Some(length()),
                "voltage" => Some(Type::Quantity(dimension(VOLTAGE))),
                "phases" => Some(Type::Integer),
                "crossSection" => Some(Type::Quantity(dimension(AREA))),
                // A list of URIs: every element must type as a string, checked below. Whether
                // each is a URI is not checked (provisional).
                "connectionTypes" => None,
                _ => continue,
            };
            let node = self.typed(Some(v), &p(k), want.as_ref(), true)?;
            if k == "connectionTypes" {
                let strings = typecheck(&node, &self.env).ok().flatten().is_some_and(
                    |t| matches!(&t.ty, Type::List(items) if items.iter().all(|i| *i == Type::String)),
                );
                if !strings {
                    let message = "not a list of strings";
                    return Err(expr_error(&p(k), Error::new(ErrorCode::Type, message)));
                }
            }
            members.push((k.clone(), PortMember::Value(node)));
        }
        Ok(Port {
            id: id.to_string(),
            path: format!("#{path}"),
            when,
            labels,
            members,
        })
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

/// Every declared name a `ref` in `node` holds, outside a lambda whose variable shadows it.
/// The depth is an expression's, which lowering caps at `limitAstDepth`.
fn refs(node: &Node, out: &mut BTreeSet<String>) {
    match node {
        Node::Ref(path) => {
            out.insert(path[0].clone());
        }
        Node::Call { args, .. } | Node::List(args) => args.iter().for_each(|a| refs(a, out)),
        Node::Get(inner, _) => refs(inner, out),
        Node::Lambda(var, inner) => {
            let mut body = BTreeSet::new();
            refs(inner, &mut body);
            body.remove(var);
            out.extend(body);
        }
        Node::Lit(_) => {}
    }
}

/// An instance-scoped input or a context (`handedness`) that `node` reads, directly or through
/// derived values. Each derived value is visited once.
fn instance_read(
    node: &Node,
    inputs: &BTreeMap<String, Input>,
    derived: &BTreeMap<String, Derived>,
) -> Option<String> {
    let mut names = BTreeSet::new();
    refs(node, &mut names);
    let mut stack: Vec<String> = names.into_iter().collect();
    let mut seen = BTreeSet::new();
    while let Some(name) = stack.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        if name == "handedness" || inputs.get(&name).is_some_and(|i| i.instance) {
            return Some(name);
        }
        if let Some(d) = derived.get(&name) {
            let mut read = BTreeSet::new();
            refs(&d.node, &mut read);
            stack.extend(read);
        }
    }
    None
}

/// Whether any expression of the document names `handedness`, outside a lambda whose variable
/// shadows it: those the subset reads and those it loads unread (`properties`, `ifc`, `ui`,
/// ports, anchors) alike, since each puts `handedness` in the `sourceHash` context. An
/// iterative walk over the canonical JSON, where an expression is `{"op", "args"}`.
fn names_handedness(doc: &Value) -> bool {
    let mut stack = vec![doc];
    while let Some(v) = stack.pop() {
        match v {
            Value::Array(items) => stack.extend(items),
            Value::Object(m) if !is_expr(m) => stack.extend(m.values()),
            Value::Object(m) => {
                let args = match m.get("args") {
                    Some(Value::Array(a)) => a.as_slice(),
                    _ => &[],
                };
                let first = matches!(args.first(), Some(Value::String(s)) if s == "handedness");
                match m.get("op") {
                    Some(Value::String(op)) if op == "ref" && first => return true,
                    Some(Value::String(op)) if op == "lambda" && first => {}
                    _ => stack.extend(m.values()),
                }
            }
            _ => {}
        }
    }
    false
}

/// A cycle among derived values is a load error (step 3); otherwise the derived values, each
/// after those it reads. An iterative depth-first walk with a visited set: it visits each
/// derived value once, so it ends on any input.
fn acyclic(derived: &BTreeMap<String, Derived>) -> Result<Vec<String>, LoadError> {
    let mut done = BTreeSet::new();
    let mut order = Vec::new();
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
            match derived[name].reads.get(*next) {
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
                    order.push(name.to_string());
                    stack.pop();
                    chain.remove(name);
                }
            }
        }
    }
    Ok(order)
}
