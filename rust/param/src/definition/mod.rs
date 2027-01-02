// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Canonical definition documents, in the subset the M0.5 slice evaluates, and their evaluation
//! to procedural records (`spec/hashes-records.md`, Procedural records) and stamps, then baked
//! by the mesh rules of `spec/ops.md` into baked children and a derived record.
//!
//! The subset: scalar and enum inputs with literal defaults, material inputs, derived values,
//! checks, inline tables whose columns may mix every role, and pinned lookup packages, whose
//! `lookup` calls read `lookup` columns only and charge one `limitLookup` meter per instance,
//! representation entries of `block`, `extrude`, `revolve` and `mesh` ops (profiles `rectangle`,
//! `rectangleHollow`, `circle`, `circleHollow`, `polygon`, each with an
//! `at` that keeps its plane) composed through `group`, `switch` and
//! `repeat`, `difference` and `union`, whose records hold those of the ops their `of` names,
//! `emit: false`, `when` on every op and profile, `use` by `ref`, slot inputs, whose
//! candidates evaluation resolves and checks in step 4, and `use` by `slot`, which
//! expands the candidate in effect at its use site, and envelopes, a `block` or a cutOut's `extrude`. The ops load into an
//! op graph and evaluation expands it into flat records in the canonical order
//! (`spec/evaluation.md`), each record carrying the frames of the ops that enclose it.
//! `properties` and `ifc` are
//! typed; the ports are evaluated after geometry and kept for the derived record, then the
//! properties, kept for a tool, and `ifc.occurrence` attributes, their values not kept yet. Anchor points are
//! typed and not evaluated. Members that never reach the records or stamps (metadata, catalog
//! tables) load and are not read. A solid with neither `material` nor `part` takes the object's
//! material. A `mesh` op places a supplied mesh from the [`Meshes`] the resolver gives
//! ([`Resolve::meshes`]). A boolean bakes through the host's [`Kernel`](crate::kernel::Kernel).
//! Anything else is [`LoadError::Unsupported`], and a construct of a release later than the
//! document's `language` is a load error. Value tests
//! (`range`, `step`, `allowed`, `steps`) apply to a `default` at load, to the values an
//! evaluation is given and to each value a `use` by `ref` binds (`spec/value-resolution.md`,
//! Range, step and allowed); slot values are tested once a slot evaluates.
//! [`Definition::evaluate_node`] resolves an occurrence's values through its type node
//! (`spec/value-resolution.md`, Resolution table) before evaluating them. A [`Package`] loads a
//! data package by itself, and [`Definition::catalog`] checks the catalog package a type node pins.
//!
//! The names of a document are checked first (`limitName`), and a longer one stops the load. Then
//! it is checked against `spec/schemas/definition-canonical-1.schema.json`
//! (`spec/wire-schemas.md`, Use), whose first failure in each declaration is a load error, and by
//! the loader in full: a failure in one member does not stop the members beside it. [`LoadErrors`]
//! holds the first 1,000 load errors by field path and the total (`spec/evaluation.md`, Load
//! report). An expression that reads a name whose declaration failed is not checked further, so
//! one mistake is reported once. [`LoadError::Unsupported`] marks a member
//! the slice cannot evaluate; the load rules inside that member are not checked, so the list
//! makes no claim about them. A frame with `rotate` (1.3) is a load error in an earlier document
//! and unsupported from 1.3, whether on an op or a port.
//!
//! An `ifc` attribute outside the definition `class`'s settable-attribute allowlist is a load
//! error, and so is a literal enumeration value that is not a member in a schema that covers the
//! class (`spec/settable-attributes.md`, rules 4 and 6 and decision 7), and a value that is not of
//! the attribute's value kind (decision 2). A computed value that is not a member is the evaluation
//! error `ifcEnumeration`. An `IfcPositiveLengthMeasure` of zero or below is `ifcBound`: a load
//! error for a literal, an evaluation error for a computed value (decision 3).

mod bake;
mod body_key;
mod boolean;
mod child;
mod compose;
mod context;
mod cost;
mod datum;
mod element;
mod eval;
mod expand;
mod file;
#[cfg(feature = "layer")]
mod layer;
mod mesh;
mod names;
mod nest;
mod package;
mod ports;
mod record;
mod report;
mod resolve;
mod row_index;
mod settable;
mod slot;
mod step4;
mod table;
mod type_node;

#[cfg(feature = "conformance")]
pub(crate) use table::{cell_literal, duplicate_key};
mod value_test;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::sync::Arc;

#[cfg(feature = "layer")]
pub(crate) use bake::write_geometry;
pub(crate) use bake::{append, baked, checked as checked_mesh, mesh_digest, stored_bytes, Budget};
#[cfg(feature = "conformance")]
pub(crate) use bake::{normal_length, orthogonal, round, triple, Placement};
pub use bake::{stale_marker, Bake, BakeError, BakedChild, Stamp};
#[cfg(feature = "layer")]
pub(crate) use child::input_key;
pub(crate) use context::{cuts_value, utf16_cmp};
pub use context::{Context, Cut, Handedness, HostNode, Surroundings};
pub use element::ElementChild;
#[cfg(feature = "conformance")]
pub(crate) use eval::Trace;
pub use eval::{Evaluation, Failure, OtherRow, ValidationError};
pub use file::{
    check_schemas, FileLimit, FileLimits, FileRun, FileStop, Given, Instance, InstanceFailure,
    SchemaIssue,
};
pub use mesh::Meshes;
pub(crate) use nest::Host;
pub(crate) use nest::Nest;
pub use nest::Resolve;
pub use package::{Catalog, Catalogs, Package};
pub use ports::{check_ports, check_record, PortIssue, RecordIssue};
pub use record::Frames;
pub(crate) use report::declaration;
use report::Found;
pub use report::LoadErrors;
pub(crate) use report::MAX_ERRORS;
pub use type_node::{TypeNode, TypeNodes};

use crate::expr::{
    after, builtin, dimension, input_literal, is_id, lower_item, nfc, resolve_names, typecheck,
    Defaults, Error, ErrorCode, Lit, NameKind, Node, NodeKind, Scope, Span, TableRows, Type,
    TypeEnv, Unit, Val, AREA, MAX_LIST_LENGTH, VOLTAGE,
};
use crate::hash::{digest, evaluation_projection, value_digest};
use crate::jcs::{canonical_string, parse_document, Value};
use crate::schema::pattern::{self, structural};
use crate::schema::{check_definition, listed};
use settable::Bound;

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
        /// Where the error sits in the expression text, for a document loaded from source form
        /// with an error inside an expression; `None` otherwise.
        source: Option<SourceSpan>,
    },
    /// A member this evaluator does not evaluate yet. It makes no claim that the document is
    /// valid: load errors inside the member go unreported.
    Unsupported {
        /// The JSON Pointer of the member.
        path: String,
        /// What it is.
        what: String,
    },
    /// A watchdog stopped the load ([`Resolve::exhausted`]): the document is pending, neither
    /// loaded nor wrong. Always reported alone.
    Pending {
        /// The JSON Pointer of the member whose load it stopped.
        path: String,
    },
}

/// Where an error sits in the expression text of a source-form document (ADR 0020 D5, D12).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceSpan {
    /// The JSON Pointer, in the source document, of the expression string the offsets count in:
    /// the member's own string, or for a member written as a JSON array the item's
    /// (`/representations/0/ops/0/x/1`), or for a property written as an object its `expr`.
    pub pointer: String,
    /// The offsets in that string, in UTF-16 code units from its leading `=`.
    pub span: Span,
}

impl SourceSpan {
    /// The span of `e` in the string at `pointer`, if `e` has one.
    pub(crate) fn of(pointer: String, span: Option<Span>) -> Option<Self> {
        span.map(|span| Self { pointer, span })
    }
}

/// The JSON Pointer suffix (`/1`, `/0/2`) of the item, at any depth, of a list read from a JSON
/// array in whose text an error arose: at each level the first item for which `fails` holds.
/// Empty for a node lowered from one string, which carries its own span.
pub(crate) fn item(node: &Node, fails: impl FnMut(&Node) -> bool) -> String {
    item_node(node, fails).0
}

/// As [`item`], with the item's node, or `node` itself when it is not a list from an array.
fn item_node(node: &Node, mut fails: impl FnMut(&Node) -> bool) -> (String, &Node) {
    let mut out = String::new();
    let mut n = node;
    while let (None, NodeKind::List(items)) = (n.span, &n.kind) {
        let Some((i, failed)) = items.iter().enumerate().find(|(_, a)| fails(a)) else {
            break;
        };
        let _ = write!(out, "/{i}");
        n = failed;
    }
    (out, n)
}

/// As [`item_node`], for an expression over `limitListLength`, which the `flatten` calls of an array's items
/// count towards in order. Where items pass it only together, no text holds the error, and a later item that
/// passes it alone is not the one: `node` itself.
fn past_list_length<'n>(node: &'n Node, env: &TypeEnv) -> (String, &'n Node) {
    let mut work = vec![(String::new(), node)];
    let mut total = 0u64;
    while let Some((at, n)) = work.pop() {
        if let (None, NodeKind::List(items)) = (n.span, &n.kind) {
            let items = items.iter().enumerate().rev();
            work.extend(items.map(|(i, item)| (format!("{at}/{i}"), item)));
            continue;
        }
        match typecheck(n, env) {
            Ok(typed) => total += typed.as_ref().map_or(0, cost::flattened),
            Err(_) => return (at, n),
        }
        if total > MAX_LIST_LENGTH as u64 {
            break;
        }
    }
    (String::new(), node)
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid {
                code,
                path,
                message,
                ..
            } => write!(f, "{code} at {path}: {message}"),
            Self::Unsupported { path, what } => write!(f, "not supported yet at {path}: {what}"),
            Self::Pending { path } => write!(f, "pending: a watchdog stopped the load at {path}"),
        }
    }
}

impl std::error::Error for LoadError {}

impl LoadError {
    /// A JSON error of the whole document.
    pub(crate) fn from_json(e: crate::jcs::JcsError) -> Self {
        Self::Invalid {
            code: e.registry_code(),
            path: String::new(),
            message: e.to_string(),
            source: None,
        }
    }

    /// The JSON Pointer of the member.
    pub fn path(&self) -> &str {
        match self {
            Self::Invalid { path, .. }
            | Self::Unsupported { path, .. }
            | Self::Pending { path } => path,
        }
    }

    /// This error of a member, with `path` the member's own.
    fn below(&self, path: &str) -> Self {
        let mut e = self.clone();
        let (Self::Invalid { path: at, .. }
        | Self::Unsupported { path: at, .. }
        | Self::Pending { path: at }) = &mut e;
        at.insert_str(0, path);
        e
    }

    /// The registry code: the code of an [`LoadError::Invalid`], or `unsupported` for an
    /// [`LoadError::Unsupported`]. `Unsupported` is not a failure of the document, and the load
    /// rules inside the member it names are not all checked, so a tool reports it apart from the
    /// document's diagnostics. A [`LoadError::Pending`] gives `pending`, which is no code either.
    pub fn registry_code(&self) -> &'static str {
        match self {
            Self::Invalid { code, .. } => code,
            Self::Unsupported { .. } => "unsupported",
            Self::Pending { .. } => "pending",
        }
    }
}

fn invalid(path: &str, message: impl Into<String>) -> LoadError {
    coded("load", path, message)
}

/// A load error with registry code `code`.
fn coded(code: &'static str, path: &str, message: impl Into<String>) -> LoadError {
    LoadError::Invalid {
        code,
        path: path.to_string(),
        message: message.into(),
        source: None,
    }
}

fn unsupported(path: &str, what: impl Into<String>) -> LoadError {
    LoadError::Unsupported {
        path: path.to_string(),
        what: what.into(),
    }
}

fn expr_error(path: &str, e: crate::expr::Error) -> LoadError {
    located_error(path, e, None)
}

/// `e` at field path `path`, inside the text at `source` when it is known.
fn located_error(path: &str, e: crate::expr::Error, source: Option<SourceSpan>) -> LoadError {
    LoadError::Invalid {
        code: e.code.registry_code().unwrap_or("load"),
        path: path.to_string(),
        message: e.message,
        source,
    }
}

/// A canonical definition document of the subset, loaded and typed.
#[derive(Debug, Clone)]
pub struct Definition {
    /// The digest of the evaluation projection, the `sourceHash` `definition`.
    evaluation_digest: String,
    /// The document digest, the derived record's `dependencies.definition`.
    document_digest: String,
    // Table name to (evaluation digest, document digest).
    packages: BTreeMap<String, (String, String)>,
    language: String,
    env: TypeEnv,
    /// Each enum's member ids.
    enums: BTreeMap<String, BTreeSet<String>>,
    /// Stored values share the enum namespace across occurrences.
    enum_scope: std::sync::OnceLock<Scope>,
    inputs: BTreeMap<String, Input>,
    /// Its `<id>@<version>`, which step 4 tells definitions apart by.
    pin: String,
    /// Its IFC `class`, which a slot's carrier checks compare.
    class: String,
    /// What the `use` ops naming each slot input bind, in any branch, for `slotBound` and the enum
    /// part of `slotRequires`.
    slot_bound: BTreeMap<String, slot::Bound>,
    /// Whether it or a definition it uses by `ref`, at any depth, has a slot input, so that
    /// step 4 resolves slot values and walks their candidates.
    reaches_slots: bool,
    /// What Uses(d) and Cost(d) were counted from, for step 4 to count again with the
    /// candidates in effect.
    recurrence: cost::Recurrence,
    /// The expression of each derived value, and of each datum its offset.
    derived: BTreeMap<String, Node>,
    /// The derived values and datums, each after those it reads.
    derived_order: Vec<String>,
    /// Positions in `derived_order` whose expressions are not shared literals.
    dynamic_derived: Vec<usize>,
    /// The datums among `derived`.
    datums: BTreeMap<String, datum::Datum>,
    /// The checks in id order: id, expression, whether severity is `error`.
    checks: Vec<(String, Node, bool)>,
    /// Each `ui.enabled` and `ui.visible` in input id order: the input, the member, its expression.
    ui: Vec<(String, &'static str, Node)>,
    /// The members of `ifc` it declares, `type` and `occurrence`, each a key of `ifcxparam::ifc`.
    ifc: Vec<&'static str>,
    /// The outputs step 7's canonical order evaluates after geometry: the properties in key
    /// order, then the `ifc.occurrence` attributes in name order, then those of `ifc.type`.
    outputs: Vec<Output>,
    /// Every op of the representations and envelopes; an op that holds others names them by
    /// their index here.
    graph: Vec<Op>,
    entries: Vec<Entry>,
    /// Each void of `interface.voids` (1.1) in id order, as an entry of identifier [`VOID`] whose key is the name of its
    /// child.
    voids: Vec<Entry>,
    /// The representation identifiers of the entries of its elements, which count as declared.
    element_reps: BTreeSet<String>,
    /// How deep its elements nest.
    element_depth: u32,
    envelopes: Envelopes,
    /// The ports in id order, evaluated before `outputs`.
    ports: Vec<Port>,
    /// Whether the document declares `interface.ports`, so the derived record holds `ports`.
    declares_ports: bool,
    reads_handedness: bool,
    /// The contexts it declares (1.1), and what its expressions and uses name of them.
    contexts: BTreeMap<String, context::Declared>,
    named: context::Named,
    kinds: context::Kinds,
    /// `interface.outputs` (1.1) in id order; none where the document declares none.
    interface_outputs: Option<Published>,
    /// The bounds of the static recurrence (`spec/limits.md`) a parent's own add: Uses(d) and
    /// Cost(d).
    uses: u64,
    cost: u64,
    /// Slots(d, R) for each identifier R, at load: none when no non-shared use in an entry for R, at
    /// any depth, reads a slot.
    slots: body_key::Slots,
    /// What each representation reads of it, for its body keys and those of what uses it.
    reads: [body_key::Reads; body_key::REPS.len()],
    /// Placed(d), at load.
    placed: u64,
    /// Booleans(d), and the slots it is counted over, each op after those it holds and names;
    /// none in a definition without a boolean.
    boolean_depth: u32,
    ranked: Vec<usize>,
    /// What the ops of each record-set key hold, which a `use` merges into an operand.
    holds: BTreeMap<String, boolean::Holds>,
    /// Each input's default, a material's as its default URI, which a `use` that does not bind
    /// the input reads; built once, however many sites use the definition.
    defaults: Defaults,
    /// The `definitionKey` of its id, the infix of its value and slot keys.
    key: String,
    /// The inline tables, whose rows value resolution compares a type node with.
    rows: Vec<Rows>,
    /// The places in `rows` of the tables that compare an input: those a `use` of this definition checks.
    comparing: Vec<usize>,
    catalog: Option<CatalogTable>,
    /// The release its `language` names, such as `"1.0"`.
    release: &'static str,
    /// The supplied meshes the load was given, which a `mesh` op places.
    meshes: Meshes,
}

/// An inline table's rows as value resolution compares them (`spec/value-resolution.md`, Rows).
#[derive(Debug, Clone)]
struct Rows {
    name: String,
    must_match: bool,
    index: row_index::RowIndex,
    /// What its rows write on a type node.
    cells: type_node::RowCells,
}

/// A definition's catalog table, whose rows are those of the package a type node pins.
#[derive(Debug, Clone)]
struct CatalogTable {
    name: String,
    /// The package family it names.
    family: String,
    must_match: bool,
}

/// A derived value, or a datum as the expression that gives its offset.
struct Derived {
    node: Node,
    /// The derived values and datums the expression reads, in any branch.
    reads: Vec<String>,
    /// Where a cycle that closes here is reported.
    path: String,
}

#[derive(Debug, Clone)]
struct Input {
    ty: Type,
    /// `scope: instance`; the default scope is `type`.
    instance: bool,
    /// Whether it states a `default`, be it one of its type or not.
    has_default: bool,
    /// A literal default. A material's default is a `{uri}`, not a value: it is kept apart,
    /// for flex (V5).
    default: Option<Lit>,
    /// A material's default URI.
    default_uri: Option<String>,
    /// A slot input's class and requirements.
    slot: Option<slot::SlotSpec>,
    /// A slot input's `default`, a slot value.
    slot_default: Option<slot::SlotValue>,
    /// Its `range` and `step`, `allowed` or `steps`, if it states any.
    test: Option<value_test::ValueTest>,
}

/// The identifier of the voids a definition declares, no representation identifier of a document.
const VOID: &str = "Void";

#[derive(Debug, Clone)]
struct Entry {
    /// The field path of the entry, `#/representations/0`.
    path: String,
    identifier: String,
    key: String,
    when: Option<Node>,
    /// Its ops in the graph.
    ops: Vec<usize>,
}

/// An inline table, whose `input` columns wait for the inputs, as [`Loader::tables`] found it.
struct RowTable<'v> {
    name: &'v str,
    must_match: Option<&'v Value>,
    columns: &'v BTreeMap<String, Value>,
    rows: &'v BTreeMap<String, Value>,
}

/// One op of the op graph: a solid, or an op that expands others.
#[derive(Debug, Clone)]
struct Op {
    /// The field path of the op, `#/representations/0/ops/1`.
    path: OpPath,
    when: Option<Node>,
    at: Option<Frame>,
    fate: Fate,
    /// In an entry that holds a boolean, higher than the rank of every op it holds or names.
    rank: usize,
    kind: OpKind,
}

/// Where the records of an op go, its own or those of the ops it expands (`spec/ops.md`, Common
/// members, `emit`; Annex C item 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Fate {
    /// Where the op stands.
    #[default]
    Drawn,
    /// Nowhere: `emit: false` on an op that no `of` names.
    Hidden,
    /// Into the `operands` of the booleans whose `of` names it, whatever its `emit`.
    Consumed,
    /// Nowhere where it stands, and it is not evaluated there: only a `place` or `mirror` names it,
    /// and it is evaluated where that draws it, whatever its `emit`.
    Placed,
}

impl Fate {
    /// What `emit` gives an op, until an `of` that names it is found.
    fn of(emit: Option<&Value>) -> Self {
        match emit {
            Some(Value::Bool(false)) => Self::Hidden,
            _ => Self::Drawn,
        }
    }
}

#[derive(Debug, Clone)]
enum OpKind {
    Solid {
        /// The material input a bare reference names, which also names the part; none on an
        /// envelope, or on a solid that takes the object's material, whose records have no part.
        material: Option<String>,
        solid: Solid,
    },
    /// Its ops in list order, placed in its frame.
    Group(Vec<usize>),
    /// The ops of the case `on` selects, by enum member id.
    Switch {
        on: Node,
        cases: BTreeMap<String, Vec<usize>>,
    },
    /// Its body once per index 0 to `count` − 1, with `index` bound, each iteration's `key`
    /// first.
    Repeat {
        count: Node,
        /// The literal `max`, at most `limitRepeat`.
        max: i64,
        index: String,
        key: Option<Node>,
        /// The nodes of `key`, counted once, since step 4 weighs the op on each node of its walk.
        key_nodes: u64,
        body: Vec<usize>,
    },
    /// A `place` or `mirror` (1.1): the ops its `of` names, each drawn in its frame.
    Place {
        of: Vec<Drawn>,
        /// Of a `mirror`, the axis its plane is normal to (0 for x) and where the plane lies on it.
        mirror: Option<(usize, Node)>,
    },
    /// A `use`: what it inserts, and each binding of `values` by nested input id,
    /// typed as that input.
    Use {
        shared: bool,
        id: String,
        target: Target,
        values: BTreeMap<String, Node>,
        /// The contexts it passes on (1.1).
        context: Vec<String>,
        /// The elements around it in its definition, if any.
        within: Option<Arc<element::Within>>,
    },
    /// An `element` (1.1): a child with geometry, properties and attributes written here.
    Element(Box<element::Element>),
}

/// An op that a `place` or `mirror` draws.
#[derive(Debug, Clone)]
struct Drawn {
    /// Its graph slot.
    op: usize,
    /// It and the operands that booleans in it name beside it, in document order: what is evaluated
    /// to draw it. Every `place` of the op shares the list.
    with: Arc<[usize]>,
    /// How many keyed `repeat`s enclose it where it stands, whose keys its use sites have.
    keys: usize,
}

impl OpKind {
    /// Whether the op has no record of its own and expands others.
    fn expands(&self) -> bool {
        !matches!(self, Self::Solid { .. })
    }
}

/// What a `use` inserts.
#[derive(Debug, Clone)]
enum Target {
    /// The definition its `ref` pins, held once however many sites use it.
    Ref(Arc<Definition>),
    /// The candidate of the slot input it names, known once the slot resolves at evaluation.
    Slot(String),
}

#[derive(Debug, Clone)]
struct Frame {
    origin: Option<Node>,
    axes: Option<(Node, Node)>,
}

/// The envelopes in id order, each with its op in the graph.
type Envelopes = Vec<(String, usize)>;

/// Ops still to load, depth first: the graph slot each fills, its value, its path and the
/// [`Loader::scopes`] entry it lowers in.
type Work<'v> = Vec<(usize, &'v Value, Position, usize)>;

/// The path of an op in the input. Siblings share their list pointer.
/// A single op in a case or repeat has no index.
#[derive(Debug, Clone, Default)]
struct Position(Arc<str>, Option<usize>);

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)?;
        if let Some(i) = self.1 {
            write!(f, "/{i}")?;
        }
        Ok(())
    }
}

/// Retain just the position while loading. Records need the full path,
/// with a leading '#', only if evaluation reaches the op.
#[derive(Debug, Clone, Default)]
struct OpPath {
    position: Position,
    full: std::sync::OnceLock<String>,
}

impl std::ops::Deref for OpPath {
    type Target = str;

    fn deref(&self) -> &str {
        self.full.get_or_init(|| format!("#{}", self.position))
    }
}

impl fmt::Display for OpPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self)
    }
}

/// The names an op's expressions may read where a `repeat` encloses it, the innermost
/// enclosing `repeat` without a `key`, if any, where a `use` or `element` is a load error, and
/// the innermost enclosing `repeat` of any kind.
#[derive(Default)]
struct Scoped {
    scope: Scope,
    keyless: Option<String>,
    repeat: Option<String>,
}

/// The declaration types are needed even after quantities have been stored as SI numbers.
#[derive(Debug, Clone, Default)]
struct Published {
    ordered: Vec<Output>,
    types: BTreeMap<String, Type>,
}

/// A property or an `ifc` attribute.
#[derive(Debug, Clone)]
struct Output {
    /// The key of a property; `None` for an attribute.
    property: Option<String>,
    /// Its field path.
    path: String,
    /// The pointer of its expression, which for a property written as an object is its `expr`.
    pointer: String,
    node: Node,
    /// A property's `when`: it is not written where that is false.
    when: Option<Node>,
    /// What an attribute's IFC type asks of the value.
    bound: Bound,
}

impl Output {
    /// The member of `ifc` that holds the attribute, and its name; `None` for a property.
    fn ifc_attribute(&self) -> Option<(&'static str, &str)> {
        let at = self.pointer.strip_prefix("/ifc/")?;
        (["type", "occurrence"].into_iter())
            .find_map(|member| Some((member, at.strip_prefix(member)?.strip_prefix('/')?)))
    }
}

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

/// The evaluation error of the value `v` of the port member `member`, or None: a `phases` outside 1
/// to 3 or a `voltageType` outside its closed set (Annex C item 70), and a `size` or `height` that is
/// not above zero (item 143).
fn port_fault(member: &str, v: &Val) -> Option<&'static str> {
    let (holds, code) = match (member, v) {
        ("phases", Val::Integer(n)) => ((1..=3).contains(n), "portPhases"),
        ("size" | "height", _) => (Bound::Positive.holds(v), "portSize"),
        ("voltageType", Val::String(s)) => (
            listed("portVoltageType", &Value::String(s.clone())),
            "portVoltageType",
        ),
        _ => return None,
    };
    (!holds).then_some(code)
}

#[derive(Debug, Clone)]
enum PortMember {
    /// An expression, and the `when` of one written `{expr, when}`.
    Value {
        node: Node,
        when: Option<Node>,
    },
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
    "height",
    "label",
    "nominalSize",
    "phases",
    "size",
    "system",
    "voltage",
    "voltageType",
    "when",
];

#[derive(Debug, Clone)]
enum Solid {
    /// A planar leaf shares expansion, placement and record accounting with solids.
    Curve {
        kind: &'static str,
        class: String,
        style: String,
        closed: bool,
        members: Vec<(&'static str, Node)>,
    },
    Block([Node; 3]),
    Extrude {
        profile: Profile,
        depth: Node,
    },
    Revolve {
        profile: Profile,
        angle: Node,
    },
    /// A supplied mesh, by its `digest`, a string.
    Mesh(Node),
    /// A `difference` or `union`.
    Boolean(boolean::Boolean),
}

#[derive(Debug, Clone)]
struct Profile {
    op: &'static str,
    /// False: the `extrude` or `revolve` that holds it yields an empty result (O1).
    when: Option<Node>,
    /// Its own frame, which keeps the profile plane.
    at: Option<Box<Frame>>,
    origin: Option<Node>,
    /// The members in name order.
    members: Vec<(&'static str, Node)>,
}

/// Profile ops and their members: lengths, or a polygon's `points`.
const PROFILES: [(&str, &[&str]); 5] = [
    ("rectangle", &["x", "y"]),
    ("rectangleHollow", &["x", "y", "wall"]),
    ("circle", &["radius"]),
    ("circleHollow", &["radius", "wall"]),
    ("polygon", &["points"]),
];

/// `limitPoints`: the points of one `polygon`, the length of its `points` list.
const MAX_POINTS: usize = 10_000;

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

/// Whether `ty` is an input type of release 1.2.
fn later_type(ty: &Value) -> bool {
    matches!(ty, Value::String(s) if ["path", "layerSet", "profileSet"].contains(&s.as_str()))
}

fn length() -> Type {
    Type::declared(&Value::String("length".into())).expect("length is a type")
}

fn angle() -> Type {
    Type::declared(&Value::String("angle".into())).expect("angle is a type")
}

fn obj<'a>(v: &'a Value, path: &str) -> Result<&'a BTreeMap<String, Value>, LoadError> {
    match v {
        Value::Object(m) => Ok(m),
        _ => Err(invalid(path, "not an object")),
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
/// (`spec/ops.md`).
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

/// `limitAstNodes` in `spec/limits.md`: the expression nodes of one definition
/// document, summed.
const MAX_AST_NODES: usize = 100_000;

/// Why an expression that typing leaves pending ([`typecheck`]) is unsupported.
const UNTYPED: &str = "an expression typing does not cover yet";

/// Why an expression that typing leaves pending and that calls `flatten` is unsupported in a member that
/// nothing evaluates too: its elements count towards `limitListLength` and Cost (`spec/limits.md`), and
/// only typing counts them.
const UNCOUNTED: &str = "flatten in an expression typing does not cover yet";

/// `limitRepeat`: the largest `max` of a `repeat`.
const MAX_REPEAT: i64 = 10_000;

/// The nodes of a lowered expression, a `lit` counting one. Its depth is capped at
/// `limitAstDepth` by lowering.
fn count(node: &Node) -> usize {
    1 + match &node.kind {
        NodeKind::Lit(_) | NodeKind::Ref(_) => 0,
        NodeKind::Get(inner, _) | NodeKind::Lambda(_, inner) => count(inner),
        NodeKind::Call { args, .. } | NodeKind::List(args) => args.iter().map(count).sum(),
    }
}

/// Whether `node` calls `flatten`, in any branch.
fn calls_flatten(node: &Node) -> bool {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        match &n.kind {
            NodeKind::Lit(_) | NodeKind::Ref(_) => {}
            NodeKind::Get(inner, _) | NodeKind::Lambda(_, inner) => stack.push(inner),
            NodeKind::Call { op, .. } if op.name == "flatten" => return true,
            NodeKind::Call { args, .. } | NodeKind::List(args) => stack.extend(args),
        }
    }
    false
}

/// The release a `language` such as `ifcx-param/1.0` names.
fn release_of(language: &str) -> &str {
    language.strip_prefix("ifcx-param/").unwrap_or(language)
}

/// An op of `node` that a release later than `release` adds, if any.
fn later_op(node: &Node, release: &str) -> Option<&'static str> {
    let mut stack = vec![node];
    while let Some(n) = stack.pop() {
        let op = match &n.kind {
            NodeKind::Lit(_) | NodeKind::Ref(_) => None,
            NodeKind::List(args) => {
                stack.extend(args.iter().rev());
                None
            }
            NodeKind::Get(inner, _) => {
                stack.push(inner);
                builtin("get")
            }
            NodeKind::Lambda(_, inner) => {
                stack.push(inner);
                builtin("lambda")
            }
            NodeKind::Call { op, args } => {
                stack.extend(args.iter().rev());
                Some(*op)
            }
        };
        if let Some(op) = op.filter(|op| after(op.since, release)) {
            return Some(op.name);
        }
    }
    None
}

/// Whether an object is an expression node: exactly `op` and `args`, as the reference
/// `isAstNode` reads it. Any other object is data, whatever its keys.
pub(crate) fn is_expr(m: &BTreeMap<String, Value>) -> bool {
    m.len() == 2 && m.contains_key("op") && m.contains_key("args")
}

/// The members of an input declaration.
const INPUT_MEMBERS: &[&str] = &[
    "allowed",
    "default",
    "description",
    "displayUnit",
    "ifcProperty",
    "label",
    "optional",
    "part",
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

/// The `set` and `name` of the `ifcProperty` of an input or a property, when both are well formed.
fn standard_property(v: &Value) -> Option<(&str, &str)> {
    let stated = v.get_member("ifcProperty")?;
    match (stated.get_member("set")?, stated.get_member("name")?) {
        (Value::String(set), Value::String(name))
            if pattern::standard_set(set) && pattern::stated(name) =>
        {
            Some((set.as_str(), name.as_str()))
        }
        _ => None,
    }
}

/// An object's members in the order of their names' UTF-16 code units, the order RFC 8785 and
/// the spec's "id order" and "key order" use.
pub(crate) fn utf16_order<T>(m: &BTreeMap<String, T>) -> Vec<(&String, &T)> {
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

/// An optional member as loaded: `Some(None)` when it is absent, None when it is present and
/// failed to load (its error reported).
fn present<T>(member: Option<Option<T>>) -> Option<Option<T>> {
    member.map_or(Some(None), |m| m.map(Some))
}

/// A source document as lowering reads it: every string in NFC, except expression text, whose
/// offsets count in the text as written (lowering normalises its string literals), and each
/// enum's string members written as `{id}`.
fn normalise_source(doc: &Value) -> Value {
    let mut out = nfc_except_text(doc);
    if let Value::Object(top) = &mut out {
        let Some(Value::Object(enums)) = top.get_mut("enums") else {
            return out;
        };
        for members in enums.values_mut() {
            if let Value::Array(members) = members {
                for m in members.iter_mut() {
                    if let Value::String(id) = m {
                        *m = Value::Object(BTreeMap::from([(
                            "id".to_string(),
                            Value::String(std::mem::take(id)),
                        )]));
                    }
                }
            }
        }
    }
    out
}

/// `v` with every string in NFC but those beginning with `=`. Member names are left as written,
/// as the reference lowering leaves them, so one not in NFC fails the canonical load.
fn nfc_except_text(v: &Value) -> Value {
    v.rebuild(|v| match v {
        Value::String(s) if !s.starts_with('=') => Some(Value::String(nfc(s))),
        _ => None,
    })
}

/// The canonical form of a normalised source document: each expression position lowering
/// visited (keyed by the address of its value in `source`) replaced by its AST, then every
/// remaining string in NFC (a `=` string in a literal position is a string).
fn canonical_form(source: &Value, lowered: &BTreeMap<usize, Value>) -> Value {
    source.rebuild(|v| match (lowered.get(&address(v)), v) {
        (Some(node), _) => Some(node.clone()),
        (None, Value::String(s)) => Some(Value::String(nfc(s))),
        _ => None,
    })
}

/// The address of a value inside the document being loaded, which stays borrowed and unmoved
/// while it loads: the key of an expression position in [`Loader::lowered`].
fn address(v: &Value) -> usize {
    std::ptr::from_ref(v) as usize
}

/// RFC 6901 escaping of one pointer token.
pub(crate) fn token(s: &str) -> String {
    s.replace('~', "~0").replace('/', "~1")
}

impl Definition {
    /// Loads a canonical definition document from its stored bytes: parsed with the document
    /// depth cap, rejected unless the bytes are canonical, checked against the definition schema
    /// (`spec/wire-schemas.md`, Use), then typed. Fails with the load errors found, sorted by
    /// field path (E2). A failure to parse and non-canonical bytes each stop loading and are
    /// reported alone, as are the names past `limitName`.
    ///
    /// A `use` by `ref` is `unresolved`: [`Definition::load_with`] resolves it.
    pub fn load(bytes: &str) -> Result<Self, LoadErrors> {
        Self::load_with(bytes, &|_: &str, _: &str| None)
    }

    /// As [`Definition::load`], with each definition a `use` pins by `ref` found through
    /// `resolver` and loaded first, in either form, each pin once.
    pub fn load_with(bytes: &str, resolver: &dyn Resolve) -> Result<Self, LoadErrors> {
        Self::load_in(bytes, &mut nest::Nest::new(&Host::new(resolver)))
    }

    /// Loads a parsed document in the form its `form` member names, as
    /// [`crate::document::Document::load`] does: a canonical one need not be in canonical bytes.
    /// Returns the definition, its canonical bytes and the document they hold.
    pub(crate) fn load_any(
        parsed: Value,
        nest: &mut nest::Nest<'_>,
    ) -> Result<(Self, String, Value), LoadFailure> {
        if parsed.get_member("form") == Some(&Value::String("source".into())) {
            return Self::load_source_in(parsed, nest);
        }
        let bytes = canonical_string(&parsed).map_err(LoadError::from_json)?;
        let found = names::check(&parsed, false)?;
        let nested = nest.prepare(&parsed);
        let def = Self::load_prepared(&bytes, &parsed, nested, nest, found)?;
        Ok((def, bytes, parsed))
    }

    fn load_in(bytes: &str, nest: &mut nest::Nest<'_>) -> Result<Self, LoadErrors> {
        let document = parse_document(bytes).map_err(LoadError::from_json)?;
        if canonical_string(&document).ok().as_deref() != Some(bytes) {
            return Err(invalid("", "the bytes are not in canonical form").into());
        }
        let found = names::check(&document, false)?;
        let nested = nest.prepare(&document);
        Self::load_prepared(bytes, &document, nested, nest, found).map_err(|f| f.errors)
    }

    /// Loads `document`, whose canonical bytes are `bytes`, once its names are checked and its
    /// nested definitions are resolved. `found` is what that check found besides.
    fn load_prepared(
        bytes: &str,
        document: &Value,
        nested: nest::Prepared,
        nest: &nest::Nest<'_>,
        mut found: Found,
    ) -> Result<Self, LoadFailure> {
        // Every other rule depends on the form.
        let form = document.get_member("form");
        if matches!(document, Value::Object(_)) && form != Some(&Value::String("canonical".into()))
        {
            return Err(invalid("/form", "missing, or not source or canonical").into());
        }
        for failed in check_definition(document) {
            found.before(invalid(&failed.path, failed.message));
        }
        let loader = Loader {
            nested,
            host: Some(nest.resolver),
            errors: found,
            ..Loader::default()
        };
        loader.load(document, digest(bytes.as_bytes()))
    }

    /// Loads a source-form definition document (`form: source`): expression positions hold
    /// `=`-prefixed text or JSON values, lowered by position (`spec/grammar-and-lowering.md`,
    /// Lowering and JSON values). Every string but expression text is normalised to NFC and
    /// string enum members are written as `{id}`, as lowering writes them. Returns the definition, whose
    /// expressions keep the spans of their text, and the bytes of its canonical form. The
    /// canonical form loads in full here, its uses resolved by `nest` as the source's were, so
    /// its digests are this definition's; a caller reloads it with [`Definition::load_with`] and
    /// the same resolver, since [`Definition::load`] leaves a `use` unresolved.
    /// Errors inside an expression carry a [`SourceSpan`].
    fn load_source_in(
        document: Value,
        nest: &mut nest::Nest<'_>,
    ) -> Result<(Self, String, Value), LoadFailure> {
        // Each form is dropped once the next is made: a document can take 100 times its bytes.
        let source = normalise_source(&document);
        drop(document);
        let found = names::check(&source, true)?;
        // Both loads below read the nested definitions resolved here.
        let nested = nest.prepare(&source);
        let loader = Loader {
            source: true,
            nested: nested.clone(),
            host: Some(nest.resolver),
            errors: found,
            ..Loader::default()
        };
        // The digests are taken from the canonical form below.
        let (def, lowered) = loader.load_lowered(&source)?;
        let mut canonical = canonical_form(&source, &lowered);
        drop((source, lowered));
        if let Value::Object(m) = &mut canonical {
            m.insert("form".into(), Value::String("canonical".into()));
        }
        let bytes = canonical_string(&canonical).map_err(LoadError::from_json)?;
        drop(canonical);
        // The canonical form loads in full: its schema check is the only one the lowered
        // document gets, and its digests are the definition's.
        let parsed = parse_document(&bytes).map_err(LoadError::from_json)?;
        let stored = Self::load_prepared(&bytes, &parsed, nested, nest, Found::default())?;
        Ok((
            Self {
                evaluation_digest: stored.evaluation_digest,
                document_digest: stored.document_digest,
                reads_handedness: stored.reads_handedness,
                // Read from the lowered expressions too: those of the source are text.
                named: stored.named,
                ..def
            },
            bytes,
            parsed,
        ))
    }

    /// The `bakeProfileDigest` that the derived record of an instance of this definition has under the bake
    /// profile `requested`, the `representations` of the project's `ifcxparam::bakeProfile`, or `["Body"]`
    /// for a file without one. A record with another one was baked under another effective profile, so the
    /// instance is stale, which a reader sees without evaluating it (`spec/hashes-records.md`, Bake profile
    /// digest).
    pub fn bake_profile_digest(&self, requested: &[String]) -> String {
        self.bake_profile_digest_at(requested, None)
    }

    /// As [`Definition::bake_profile_digest`], under a bake profile with the `cutHeight` given (1.1), which
    /// counts for a definition that declares a view cut.
    pub fn bake_profile_digest_at(&self, requested: &[String], cut_height: Option<f64>) -> String {
        let profile = self.profile_value(&self.effective_profile(requested), cut_height);
        crate::hash::bake_profile_digest(&profile).expect("a profile has no number")
    }

    /// The effective bake profile of `representations` as `ifcxparam::bakeProfile` holds one.
    fn profile_value(&self, representations: &[String], cut_height: Option<f64>) -> Value {
        let list = representations.iter().cloned().map(Value::String);
        let list = ("representations".to_string(), Value::Array(list.collect()));
        let mut out = BTreeMap::from([list]);
        if let Some(height) = cut_height.filter(|h| h.is_finite() && self.reads_view_cut()) {
            out.insert("cutHeight".to_string(), Value::Number(height));
        }
        Value::Object(out)
    }

    /// The effective bake profile of a requested one: `Body` plus each requested identifier
    /// the definition declares (`Clearance` when it has envelopes), sorted.
    fn effective_profile(&self, requested: &[String]) -> Vec<String> {
        let declared = |r: &str| {
            self.entries.iter().any(|e| e.identifier == r)
                || self.element_reps.contains(r)
                || (r == "Clearance" && !self.envelopes.is_empty())
        };
        let mut out: BTreeSet<String> = requested.iter().filter(|r| declared(r)).cloned().collect();
        out.insert("Body".into());
        out.into_iter().collect()
    }
}

/// A definition that fails to load: its errors, and the Uses(d), Cost(d) and Booleans(d) its load
/// reached, lower bounds that a use of it adds to its parent's (`spec/limits.md`). None reached is 0.
pub(crate) struct LoadFailure {
    pub(crate) errors: LoadErrors,
    bounds: Box<cost::Bounds>,
}

impl From<LoadErrors> for LoadFailure {
    fn from(errors: LoadErrors) -> Self {
        Self {
            errors,
            bounds: Box::default(),
        }
    }
}

impl From<LoadError> for LoadFailure {
    fn from(e: LoadError) -> Self {
        LoadErrors::from(e).into()
    }
}

#[derive(Default)]
struct Loader<'r> {
    /// The caller, asked whether a watchdog stops the load.
    host: Option<&'r Host<'r>>,
    /// Whether the document is in source form: expression positions hold text or JSON values,
    /// lowered by position, rather than AST nodes.
    source: bool,
    /// In source form, each expression position lowered, by [`address`], to its AST.
    lowered: BTreeMap<usize, Value>,
    scope: Scope,
    env: TypeEnv,
    enums: BTreeMap<String, BTreeSet<String>>,
    op_ids: BTreeSet<String>,
    /// The expression nodes lowered so far, for `limitAstNodes`.
    nodes: usize,
    /// The release the document's `language` names, such as `"1.0"`.
    release: &'static str,
    /// The load errors found so far (E2). Each method reports into it and goes on with the
    /// members beside the failing one; the document loads only when it stays empty.
    errors: Found,
    /// Names whose declaration failed or is unsupported: enums, inputs, derived values and
    /// tables. An expression that reads one is not checked further, so a failed declaration is
    /// reported once and not again at every reader.
    broken: BTreeSet<String>,
    /// The contexts declared (1.1).
    contexts: BTreeMap<String, context::Declared>,
    /// Why a host context cannot be passed to a pinned child, by document digest and context name.
    context_fits: BTreeMap<(String, String), Option<String>>,
    /// Whether the document is a package loaded by itself, so its enums are not known.
    alone: bool,
    /// For a lookup package, checked once for all that pin it: what it leaves to each definition.
    waiting: Option<table::Waiting>,
    /// The first catalog table.
    catalog: Option<CatalogTable>,
    /// The evaluation and document digests of each pinned lookup package that loaded.
    packages: BTreeMap<String, (String, String)>,
    /// The inline and pinned tables that loaded, whose `lookup` columns `lookup` reads.
    lookup_tables: BTreeMap<String, Arc<TableRows>>,
    /// How each lookup package its tables pin fits the document, by the package's digest.
    fits: BTreeMap<String, table::Fit>,
    /// The op graph so far; a slot stays empty when its op failed to load, which reports an
    /// error.
    graph: Vec<Option<Op>>,
    /// Where the op of each graph slot stands, for `of`.
    places: Vec<boolean::Place>,
    /// Each representation entry so far, of the definition and of its elements.
    arounds: Vec<element::Around>,
    /// The representation identifiers of the entries of its elements.
    element_reps: BTreeSet<String>,
    /// Where the ops being queued stand.
    place: boolean::Place,
    /// The `of` scopes given out so far.
    of_scopes: usize,
    /// The slots of the entries with a boolean, each op after those it holds and names.
    ranked: Vec<usize>,
    /// Work counted by `limitDrawn` across every entry of the definition.
    drawn: usize,
    /// What the ops of each record-set key hold.
    holds: BTreeMap<String, boolean::Holds>,
    /// The scope of each `repeat` body, entry 0 the document's, created at the first `repeat`.
    /// The entry in use is held in `scope` and its place here is empty.
    scopes: Vec<Scoped>,
    /// The entry of `scopes` in use.
    scope_id: usize,
    /// What each pin of the document's `use` ops resolved to, and its Depth(d).
    nested: nest::Prepared,
    /// The uses that fail to load, by slot.
    past: BTreeMap<usize, cost::Past>,
    /// What the op being loaded adds to `past`, if it is such a use.
    use_past: Option<cost::Past>,
    /// The expression nodes lowered so far as Cost(d) counts them.
    weight: u64,
    /// What the `use` ops naming each slot input bind, in any branch, for `slotBound` and the enum
    /// part of `slotRequires`.
    slot_bound: BTreeMap<String, slot::Bound>,
    /// The first member id of an enum here that an enum of a nested definition lacks, by the enum's
    /// name here, the address of that definition and the name there, so that each pair is compared
    /// once.
    enum_lacks: BTreeMap<(String, usize, String), Option<String>>,
    /// For Cost(d): the part of `weight` each graph slot's own members hold.
    own_weight: BTreeMap<usize, u64>,
    /// The axis of each datum that loaded, 0 for x.
    datum_axis: BTreeMap<String, usize>,
}

impl Loader<'_> {
    fn report(&mut self, e: LoadError) {
        self.errors.push(e);
    }

    /// Whether a watchdog stops the load, reported at `path`.
    fn stopped(&mut self, path: &str) -> bool {
        let stopped = self.host.is_some_and(Host::exhausted);
        if stopped {
            self.report(LoadError::Pending {
                path: path.to_string(),
            });
        }
        stopped
    }

    /// The value of `r`, or None with its error reported.
    fn keep<T>(&mut self, r: Result<T, LoadError>) -> Option<T> {
        r.map_err(|e| self.report(e)).ok()
    }

    /// What the load reports.
    fn finish(self) -> LoadErrors {
        self.errors.finish()
    }

    /// Whether `node` reads a broken name, an enum's through its literals included.
    fn reads_broken(&self, node: &Node) -> bool {
        !self.broken.is_empty() && node.reads_any(&|name| self.broken.contains(name))
    }

    /// Whether `v`, in a position that takes an object of a fixed shape (a frame, a property
    /// with a display unit) or an expression, is the expression: an AST node, or in source form
    /// any value but a plain object (Member kinds: a typed literal and a JSON array are
    /// expressions there too).
    fn expression(&self, v: &Value) -> bool {
        match v {
            Value::Object(m) if is_expr(m) => true,
            Value::Object(m) => {
                let pair = |a, b| m.len() == 2 && m.contains_key(a) && m.contains_key(b);
                self.source && (pair("q", "u") || pair("enum", "member"))
            }
            // `null` is no expression (G3): the shape's own check rejects it.
            Value::Null => false,
            _ => self.source,
        }
    }

    /// Reports each member of `m` outside `allowed` as unknown.
    fn only(&mut self, m: &BTreeMap<String, Value>, allowed: &[&str], path: &str) {
        for k in m.keys().filter(|k| !allowed.contains(&k.as_str())) {
            self.report(invalid(&format!("{path}/{}", token(k)), "unknown member"));
        }
    }

    /// Reports `id`, a key at `path`, when it is outside the id grammar (Annex C item 46).
    fn id(&mut self, id: &str, path: &str) {
        if !is_id(id) {
            self.report(invalid(path, format!("{id:?} is outside the id grammar")));
        }
    }

    fn load(self, doc: &Value, document_digest: String) -> Result<Definition, LoadFailure> {
        let (mut def, _) = self.load_lowered(doc)?;
        def.document_digest = document_digest;
        Ok(def)
    }

    /// Loads `doc`, and returns with the definition the ASTs of the expression positions a
    /// source document holds. The document digest is left empty.
    fn load_lowered(
        mut self,
        doc: &Value,
    ) -> Result<(Definition, BTreeMap<usize, Value>), LoadFailure> {
        let top = obj(doc, "")?;
        // Every release rule reads the language: without one, loading stops here.
        let language = match str_member(top, "language", "") {
            Ok(l) => l.to_string(),
            Err(e) => {
                self.report(e);
                return Err(self.finish().into());
            }
        };
        let Some(&known) = LANGUAGES.iter().find(|l| **l == language) else {
            self.report(invalid(
                "/language",
                format!("{language:?} is not a release"),
            ));
            return Err(self.finish().into());
        };
        self.release = release_of(known);
        self.scope.in_release(self.release);
        const READ: &[&str] = &[
            "form",
            "kind",
            "id",
            "version",
            "language",
            "enums",
            "inputs",
            "tables",
            "context",
            "derived",
            "datums",
            "checks",
            "representations",
            "interface",
            "properties",
            "ifc",
        ];
        for k in top.keys() {
            let k = k.as_str();
            if ["context", "datums"].contains(&k) && after("1.1", self.release) {
                let e = self.beyond("1.1", &format!("/{k}"), format!("member {k:?}"));
                self.report(e);
                // The names it declares are not checked: an expression that reads one is not
                // checked either.
                if let Some(Value::Object(names)) = top.get(k) {
                    let kind = if k == "context" {
                        NameKind::Context
                    } else {
                        NameKind::Datum
                    };
                    for name in names.keys() {
                        let _ = self.scope.declare(name, kind);
                        self.broken.insert(name.clone());
                    }
                }
            } else if !READ.contains(&k) && !NOT_READ.contains(&k) {
                self.report(invalid(&format!("/{}", token(k)), "unknown member"));
            }
        }
        self.enums(top.get("enums"));
        let tables = self.tables(top.get("tables"));
        let inputs = self.inputs(top.get("inputs"));
        let properties = match top.get("properties") {
            Some(Value::Object(properties)) => Some(properties),
            _ => None,
        };
        let rows = self.rows(&tables, &inputs, properties);
        let datums = match after("1.1", self.release) {
            true => None,
            false => top.get("datums"),
        };
        if !after("1.1", self.release) {
            self.contexts = self.contexts(top.get("context"));
        }
        let (derived, datums) = self.derived(top.get("derived"), datums);
        let derived_order = acyclic(&derived, &mut self.errors);
        let datums = self.datum_axes(datums, &derived_order);
        let ui = self.ui(top.get("inputs"));
        let checks = self.checks(top.get("checks"));
        self.flex_contexts(top);
        let class = match top.get("class") {
            Some(Value::String(c)) => Some(c.as_str()),
            _ => None,
        };
        let ifc = top.get("ifc");
        let outputs = self.outputs(top.get("properties"), ifc, class, &inputs, &derived);
        let declared_ifc = (["type", "occurrence"].into_iter())
            .filter(|member| ifc.is_some_and(|ifc| ifc.get_member(member).is_some()))
            .collect();
        self.ifc_properties(top);
        let derived: BTreeMap<_, _> = derived.into_iter().map(|(k, d)| (k, d.node)).collect();
        let mut entries = Vec::new();
        // The `Clearance` entries, whether they load or not, for the check below.
        let mut clearance = Vec::new();
        match top.get("representations") {
            None => {}
            Some(Value::Array(list)) => {
                for (i, entry) in list.iter().enumerate() {
                    let path = format!("/representations/{i}");
                    if entry.get_member("identifier") == Some(&Value::String("Clearance".into())) {
                        clearance.push(format!("{path}/identifier"));
                    }
                    entries.extend(self.entry(entry, &path, &inputs));
                }
                self.child_names(list, "/representations");
            }
            Some(_) => self.report(invalid("/representations", "not an array")),
        }
        let interface = top.get("interface");
        let declares_ports = interface.and_then(|i| i.get_member("ports")).is_some();
        // Declared, not loaded: an envelope with its own load error still reserves `Clearance`.
        let declares_envelopes = matches!(
            interface.and_then(|i| i.get_member("envelopes")),
            Some(Value::Object(e)) if !e.is_empty()
        );
        let (envelopes, ports, interface_outputs) = self.interface(interface, &inputs);
        for port in &ports {
            for (member, value) in &port.members {
                if let PortMember::Frame(Frame {
                    origin: Some(origin),
                    ..
                }) = value
                {
                    self.datum_point(origin, &format!("{}/{member}/origin", port.path));
                }
            }
        }
        self.slot_defaults(&inputs);
        // `Clearance` is reserved for envelopes (Annex C item 56). Identifiers are an enum, so
        // only a `Clearance` entry can give a child name an envelope's could collide with.
        if declares_envelopes {
            for path in clearance {
                self.report(invalid(
                    &path,
                    "Clearance is reserved for the envelopes this definition declares",
                ));
            }
        }
        let voids = self.voids(interface, &inputs);
        let envelope_ops: Vec<usize> = envelopes.iter().map(|(_, slot)| *slot).collect();
        // The ops of a void count as those of an entry.
        let entry_ops: Vec<usize> = (entries.iter().chain(&voids))
            .flat_map(|e| e.ops.iter().copied())
            .collect();
        self.datum_slots(&envelope_ops);
        self.datum_slots(&entry_ops);
        let mut bounds = cost::bounds(
            &self.graph,
            &self.own_weight,
            &self.past,
            self.weight,
            (&envelope_ops, &entry_ops, &self.ranked),
            |_, target| cost::at_load(target),
        );
        // A slot counts 1 until step 4 knows the slot values nested in its own.
        let reps = body_key::reps(&self.graph, &entries);
        bounds.slots = body_key::paths(
            &self.graph,
            &reps,
            |slot| {
                let past = self.past.get(&slot);
                past.map(|p| p.bounds.slots).unwrap_or_default()
            },
            |_| body_key::Paths::default(),
            |_, d| d.slots,
        );
        // In the order step 4 charges them (`spec/limits.md`, Rules), all at `#`.
        let costly = bounds.cost > cost::MAX_COST;
        if self.nested.depth > nest::MAX_USE_DEPTH {
            let max = nest::MAX_USE_DEPTH;
            let message = format!("uses nest deeper than limitUseDepth ({max})");
            self.report(coded("limitUseDepth", "", message));
        }
        for (code, n, what, max) in [
            (
                "limitUseCount",
                bounds.uses,
                "use occurrences",
                nest::MAX_USE_COUNT,
            ),
            (
                "limitSlotBytes",
                bounds.slot_bytes(),
                "bytes of slots by path",
                nest::MAX_SLOT_BYTES,
            ),
        ] {
            if n > max {
                let message = format!("at least {n} {what}, past {code} ({max})");
                self.report(coded(code, "", message));
            }
        }
        if costly {
            let (n, max) = (bounds.cost, cost::MAX_COST);
            let message = format!("a cost of at least {n} units, past limitCost ({max})");
            self.report(coded("limitCost", "", message));
        }
        let failed = |slot: usize| self.past.get(&slot).map(|p| p.bounds.booleans);
        let at_load = |_: usize, target: &Target| boolean::at_load(target);
        bounds.booleans = boolean::depth(&self.graph, &self.ranked, failed, at_load);
        if bounds.booleans > boolean::MAX_BOOLEAN_DEPTH {
            let max = boolean::MAX_BOOLEAN_DEPTH;
            let message = format!("booleans nest deeper than limitBooleanDepth ({max})");
            self.report(coded("limitBooleanDepth", "", message));
        }
        // A failed use reports its definition's errors at its `ref`, but one whose definition
        // passes a limit of the recurrence by its own bounds, where the bounds count it, has made
        // this one pass it too, reported at `#` above. Slots(d, R) counts every op of an entry for
        // R and Booleans(d) every op, the others those `cost::counted` gives.
        let past = std::mem::take(&mut self.past);
        let counted = if past.is_empty() {
            Vec::new()
        } else {
            cost::counted(&self.graph, &past, &entry_ops)
        };
        for (slot, past) in past {
            let covered = |code| match code {
                "limitUseCount" => counted[slot] && past.bounds.uses > nest::MAX_USE_COUNT,
                "limitSlotBytes" => {
                    let own = reps[slot].map_or(0, |rep| past.bounds.slots[rep].bytes);
                    let placed = if counted[slot] { past.bounds.placed } else { 0 };
                    own.saturating_add(placed) > nest::MAX_SLOT_BYTES
                }
                "limitCost" => counted[slot] && past.bounds.cost > cost::MAX_COST,
                "limitBooleanDepth" => past.bounds.booleans > boolean::MAX_BOOLEAN_DEPTH,
                _ => false,
            };
            for e in past.errors {
                if !covered(e.registry_code()) {
                    self.report(e);
                }
            }
        }
        // Over the ops that loaded, so it is reported beside the other load errors (E2).
        if let Some(e) = mixed_solids(&self.graph, &entries) {
            self.report(e);
        }
        let elements: Vec<LoadError> = (self.graph.iter().flatten())
            .filter_map(|op| match &op.kind {
                OpKind::Element(element) => mixed_solids(&self.graph, &element.entries),
                _ => None,
            })
            .collect();
        elements.into_iter().for_each(|e| self.report(e));
        // A slot stays empty only when its op reported an error.
        let graph = std::mem::take(&mut self.graph)
            .into_iter()
            .collect::<Option<Vec<_>>>();
        let graph = match graph {
            Some(graph) if self.errors.is_empty() => graph,
            _ => {
                if self.errors.is_empty() {
                    self.report(invalid("", "an op failed to load without an error"));
                }
                return Err(LoadFailure {
                    errors: self.finish(),
                    bounds: Box::new(bounds),
                });
            }
        };
        // Keep the full order for flex. Other callers only need to run
        // expressions, with literal values already in scope. Both pay
        // the same static cost, computed above from all declarations.
        let mut literals = Vec::new();
        let mut dynamic_derived = Vec::new();
        for (i, name) in derived_order.iter().enumerate() {
            match &derived[name].kind {
                NodeKind::Lit(lit) => literals.push((name.as_str(), lit)),
                _ => dynamic_derived.push(i),
            }
        }
        let input_defaults = inputs.iter().map(|(id, input)| {
            let uri = || input.default_uri.clone().map(Val::String);
            // A slot input's value is only a presence marker, which `isSet` reads.
            let slot = || {
                input
                    .slot_default
                    .as_ref()
                    .map(|v| Val::String(v.pin.0.clone()))
            };
            (
                id.as_str(),
                input
                    .default
                    .as_ref()
                    .map(Val::from_lit)
                    .or_else(uri)
                    .or_else(slot),
            )
        });
        let defaults = Defaults::new(input_defaults, literals)
            .with_tables(std::mem::take(&mut self.lookup_tables));
        let compared = |at: &usize| rows[*at].index.inputs().count();
        let comparing: Vec<usize> = (0..rows.len()).filter(|at| compared(at) > 0).collect();
        let columns = comparing.iter().map(compared);
        let placed = cost::placed(inputs.len(), self.packages.len(), columns);
        let reads = body_key::reads(&graph, &entries, &envelopes, &derived);
        let def = Definition {
            defaults,
            evaluation_digest: value_digest(&evaluation_projection(doc))
                .expect("a parsed document is finite"),
            document_digest: String::new(),
            packages: self.packages,
            language,
            env: self.env,
            enums: self.enums,
            enum_scope: std::sync::OnceLock::new(),
            pin: nest::pin_of(doc).unwrap_or_default(),
            class: match doc.get_member("class") {
                Some(Value::String(c)) => c.clone(),
                _ => String::new(),
            },
            slot_bound: std::mem::take(&mut self.slot_bound),
            reaches_slots: inputs.values().any(|input| input.slot.is_some())
                || self.nested.uses.values().any(|n| match n {
                    nest::Nested::Loaded(d) => d.reaches_slots,
                    _ => false,
                }),
            recurrence: cost::Recurrence {
                own: std::mem::take(&mut self.own_weight),
                weight: self.weight,
                envelopes: envelope_ops,
                entries: entry_ops,
                reps,
                placed,
            },
            inputs,
            derived,
            derived_order,
            dynamic_derived,
            datums,
            checks,
            ui,
            ifc: declared_ifc,
            outputs,
            graph,
            entries,
            voids,
            element_reps: self.element_reps,
            element_depth: self.nested.elements,
            envelopes,
            ports,
            declares_ports,
            named: context::named(doc, &self.contexts),
            kinds: context::Kinds::of(&self.contexts),
            contexts: self.contexts,
            interface_outputs,
            // A nested definition's expressions evaluate in this instance.
            reads_handedness: names_handedness(doc)
                || self.nested.uses.values().any(|n| match n {
                    nest::Nested::Loaded(d) => d.reads_handedness,
                    _ => false,
                }),
            uses: bounds.uses,
            cost: bounds.cost,
            slots: bounds.slots,
            reads,
            placed: bounds.placed,
            boolean_depth: bounds.booleans,
            ranked: self.ranked,
            holds: self.holds,
            key: match top.get("id") {
                Some(Value::String(id)) => crate::hash::definition_key(id),
                _ => String::new(),
            },
            rows,
            comparing,
            catalog: self.catalog,
            release: self.release,
            meshes: self.nested.meshes,
        };
        Ok((def, self.lowered))
    }

    /// The load checks of each slot input's `default` against the candidate document it names
    /// (`spec/value-resolution.md`, Slots and nested values), once every `use` naming the slot
    /// has loaded. A candidate that does not resolve is not checked here: evaluation resolves it
    /// again and reports it.
    fn slot_defaults(&mut self, inputs: &BTreeMap<String, Input>) {
        let mut compared = slot::Compared::new();
        for (id, input) in inputs {
            let (Some(spec), Some(value)) = (&input.slot, &input.slot_default) else {
                continue;
            };
            let Some(Some(candidate)) = self.nested.candidates.get(&value.pin).cloned() else {
                continue;
            };
            let at = format!("/inputs/{}/default", token(id));
            if self.stopped(&at) {
                return;
            }
            let bound = self.slot_bound.get(id);
            let named = (&value.pin, &*candidate);
            let lacks = slot::lacks_member(spec, bound, (0, &self.enums), named, &mut compared);
            let found = slot::check(spec, value, &candidate, bound, lacks.as_deref());
            for (code, message, pointer) in found {
                let path = format!("{at}{}", pointer.unwrap_or_default());
                self.report(coded(code, &path, message));
            }
        }
    }

    /// The checks in id order, each typed as a boolean.
    fn checks(&mut self, checks: Option<&Value>) -> Vec<(String, Node, bool)> {
        let mut out = Vec::new();
        let Some(c) = checks else { return out };
        let Some(c) = self.keep(obj(c, "/checks")) else {
            return out;
        };
        for (name, check) in utf16_order(c) {
            let path = format!("/checks/{}", token(name));
            self.id(name, &path);
            let Some(c) = self.keep(obj(check, &path)) else {
                continue;
            };
            self.only(
                c,
                &["expr", "severity", "message", "label", "description"],
                &path,
            );
            if !c.contains_key("message") {
                self.report(invalid(&format!("{path}/message"), "missing"));
            }
            let node = self.expr(c.get("expr"), &format!("{path}/expr"), &Type::Boolean);
            let error = match c.get("severity") {
                Some(Value::String(s)) if s == "error" => Some(true),
                Some(Value::String(s)) if s == "warning" => Some(false),
                _ => {
                    self.report(invalid(&path, "severity is not error or warning"));
                    None
                }
            };
            if let (Some(node), Some(error)) = (node, error) {
                out.push((name.clone(), node, error));
            }
        }
        out
    }

    /// Each input's `ui.enabled` and `ui.visible`, typed as booleans. They steer an editor and not the
    /// records, so [`Document::flex`](crate::document::Document::flex) alone evaluates them.
    fn ui(&mut self, inputs: Option<&Value>) -> Vec<(String, &'static str, Node)> {
        let mut out = Vec::new();
        let Some(Value::Object(inputs)) = inputs else {
            return out;
        };
        for (name, decl) in inputs {
            let Some(ui) = decl.get_member("ui") else {
                continue;
            };
            let path = format!("/inputs/{}/ui", token(name));
            let Some(ui) = self.keep(obj(ui, &path)) else {
                continue;
            };
            for k in ["enabled", "visible"] {
                if let Some(e) = ui.get(k) {
                    let node =
                        self.typed(Some(e), &format!("{path}/{k}"), Some(&Type::Boolean), false);
                    out.extend(node.map(|node| (name.clone(), k, node)));
                }
            }
        }
        out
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

    /// The names each flex case's `context` binds: `handedness`, or from 1.1 a context the
    /// definition declares, reported as unsupported there (`spec/wire-schemas.md`, Member kinds).
    /// The schema checks the shapes.
    fn flex_contexts(&mut self, top: &BTreeMap<String, Value>) {
        let Some(Value::Array(cases)) = top.get("flex") else {
            return;
        };
        for (i, case) in cases.iter().enumerate() {
            let Some(Value::Object(bound)) = case.get_member("context") else {
                continue;
            };
            for name in bound.keys().filter(|n| *n != "handedness") {
                let declared = top.get("context").and_then(|c| c.get_member(name));
                let why = match declared {
                    None => "not a context a flex case binds",
                    Some(_) if after("1.1", self.release) => "a declared context is 1.1",
                    Some(_) => continue,
                };
                let path = format!("/flex/{i}/context/{}", token(name));
                self.report(invalid(&path, why));
            }
        }
    }

    /// An op's `id`: the id grammar, and unique among the definition's op ids.
    fn op_id(&mut self, m: &BTreeMap<String, Value>, path: &str) {
        let Some(id) = m.get("id") else { return };
        match id {
            Value::String(s) if is_id(s) => {
                if !self.op_ids.insert(s.clone()) {
                    self.report(invalid(
                        &format!("{path}/id"),
                        format!("a second op with the id {s:?}"),
                    ));
                }
            }
            _ => self.report(invalid(&format!("{path}/id"), "not an op id")),
        }
    }

    /// Reports each input, in id order, then each property, in key order, whose `ifcProperty`
    /// names the set and name of one before it. The wire schema checks its shape.
    fn ifc_properties(&mut self, top: &BTreeMap<String, Value>) {
        let member = |name: &str| (format!("/{name}"), top.get(name));
        self.same_properties(&["inputs", "properties"].map(member));
    }

    /// As [`Self::ifc_properties`], over the members given with their paths.
    fn same_properties(&mut self, members: &[(String, Option<&Value>)]) {
        let mut seen = BTreeSet::new();
        for (at, values) in members {
            let Some(Value::Object(values)) = values else {
                continue;
            };
            for (key, v) in utf16_order(values) {
                let Some(pair) = standard_property(v) else {
                    continue;
                };
                if !seen.insert(pair) {
                    self.report(invalid(
                        &format!("{at}/{}/ifcProperty", token(key)),
                        "another input or property names this set and name",
                    ));
                }
            }
        }
    }

    /// The properties in key order, then the `ifc.occurrence` attributes in name order, typed;
    /// generated children also evaluate their own `ifc.type` attributes last.
    fn outputs(
        &mut self,
        properties: Option<&Value>,
        ifc: Option<&Value>,
        class: Option<&str>,
        inputs: &BTreeMap<String, Input>,
        derived: &BTreeMap<String, Derived>,
    ) -> Vec<Output> {
        let mut out = self.property_outputs(properties, "/properties");
        let Some(ifc) = ifc.and_then(|i| self.keep(obj(i, "/ifc"))) else {
            return out;
        };
        // A class that is wrong has its own error, and allows nothing to check against.
        if self.errors.found_at("/class") {
            return out;
        }
        self.only(ifc, &["type", "occurrence"], "/ifc");
        for node in ["occurrence", "type"] {
            let Some(attrs) = ifc.get(node) else { continue };
            let at = format!("/ifc/{node}");
            let Some(attrs) = self.keep(obj(attrs, &at)) else {
                continue;
            };
            let reads = Some((inputs, derived));
            out.extend(self.attribute_outputs(attrs, &at, (class, node), reads));
        }
        out
    }

    /// The properties at `at`, in key order.
    fn property_outputs(&mut self, properties: Option<&Value>, at: &str) -> Vec<Output> {
        let mut out = Vec::new();
        if let Some(p) = properties.and_then(|p| self.keep(obj(p, at))) {
            for (key, v) in utf16_order(p) {
                // One field path for either form (`spec/evaluation.md`, Field paths).
                let path = format!("{at}/{}", token(key));
                // The schema's check reports the first of them, and a source document meets it last.
                if !pattern::property_target(key) {
                    let message = format!("{key:?} is no key a property may have");
                    self.report(invalid(&path, message));
                }
                let (expr, when, shown, pointer) = match v {
                    Value::Object(m) if !self.expression(v) => {
                        self.only(m, &["expr", "displayUnit", "ifcProperty", "when"], &path);
                        let when = m
                            .get("when")
                            .map(|w| self.expr(Some(w), &format!("{path}/when"), &Type::Boolean));
                        let shown = m.get("displayUnit");
                        (m.get("expr"), when, shown, format!("{path}/expr"))
                    }
                    v => (Some(v), None, None, path.clone()),
                };
                let node = self.typed_at(expr, &path, &pointer, None, true);
                if let (Some(node), Some(_)) = (&node, shown) {
                    if let Ok(Some(typed)) = typecheck(node, &self.env) {
                        self.display_unit(shown, &typed.ty, &path);
                    }
                }
                if let (Some(node), Some(when)) = (node, present(when)) {
                    out.push(Output {
                        property: Some(key.clone()),
                        path: format!("#{path}"),
                        pointer,
                        node,
                        when,
                        bound: Bound::None,
                    });
                }
            }
        }
        out
    }

    /// The attributes `attrs` at `at`, in name order, which the list allows on the `node` of a `class`.
    /// `reads` gives what those of a type node may not read.
    #[allow(clippy::type_complexity)]
    fn attribute_outputs(
        &mut self,
        attrs: &BTreeMap<String, Value>,
        at: &str,
        (class, node): (Option<&str>, &str),
        reads: Option<(&BTreeMap<String, Input>, &BTreeMap<String, Derived>)>,
    ) -> Vec<Output> {
        let mut out = Vec::new();
        for (name, v) in utf16_order(attrs) {
            if name == "label" || name == "description" {
                continue;
            }
            let path = format!("{at}/{}", token(name));
            // A key the class does not allow is reported once, its value not typed.
            let Some((ty, bound)) = self.keep(settable::attribute(class, node, name, &path)) else {
                continue;
            };
            let Some(typed) = self.typed(Some(v), &path, Some(&ty), node == "occurrence") else {
                continue;
            };
            if let Some((inputs, derived)) = reads.filter(|_| node == "type") {
                if let Some(name) = instance_read(&typed, inputs, derived, &self.contexts) {
                    self.report(invalid(
                        &path,
                        format!("ifc.type reads {name:?}, an instance-scoped input or a context"),
                    ));
                }
            }
            // A literal outside its IFC type; a computed value is tested at evaluation.
            if let NodeKind::Lit(lit) = &typed.kind {
                if !bound.holds(&Val::from_lit(lit)) {
                    let (code, reason) = bound.load_error();
                    self.report(LoadError::Invalid {
                        code,
                        message: format!("ifc.{node}.{name} is {reason}"),
                        source: SourceSpan::of(path.clone(), typed.span),
                        path,
                    });
                    continue;
                }
            }
            out.push(Output {
                property: None,
                path: format!("#{path}"),
                pointer: path,
                node: typed,
                when: None,
                bound,
            });
        }
        out
    }

    fn enums(&mut self, enums: Option<&Value>) {
        let Some(enums) = enums.and_then(|e| self.keep(obj(e, "/enums"))) else {
            return;
        };
        for (name, members) in enums {
            let path = format!("/enums/{}", token(name));
            let before = self.errors.pushed();
            let ids = match members {
                Value::Array(members) => members
                    .iter()
                    .enumerate()
                    .filter_map(|(i, m)| {
                        let path = format!("{path}/{i}");
                        let Value::Object(o) = m else {
                            self.report(invalid(
                                &path,
                                "a member that is not an object, as canonical form writes it",
                            ));
                            return None;
                        };
                        self.only(o, &["id", "code", "label", "description"], &path);
                        self.keep(str_member(o, "id", &path).map(str::to_string))
                    })
                    .collect::<Vec<_>>(),
                _ => {
                    self.report(invalid(&path, "not an array"));
                    Vec::new()
                }
            };
            if self.errors.pushed() == before {
                let declared = self.scope.declare_enum(name, ids.iter().cloned());
                if self
                    .keep(declared.map_err(|e| expr_error(&path, e)))
                    .is_some()
                {
                    self.enums.insert(name.clone(), ids.into_iter().collect());
                    continue;
                }
            }
            if self.source {
                // Text that names a member of a broken enum must still lower, so that its reader
                // is skipped as a canonical one is; the members that are ids stand in. An enum
                // whose name is no id stays undeclared, and its readers report that too.
                let _ = self
                    .scope
                    .declare_enum(name, ids.into_iter().filter(|i| is_id(i)));
            }
            self.broken.insert(name.clone());
        }
    }

    /// A catalog table gives the family of its packages, and a definition has one at most, since
    /// a type node pins one package. Inline tables and pinned packages enter the expression
    /// environment, where `lookup` reads their `lookup` columns. Each inline table is also
    /// returned to [`Loader::rows`], which checks its `input` columns once the inputs are known.
    fn tables<'v>(&mut self, tables: Option<&'v Value>) -> Vec<RowTable<'v>> {
        let mut out = Vec::new();
        let Some(tables) = tables.and_then(|t| self.keep(obj(t, "/tables"))) else {
            return out;
        };
        for (name, t) in utf16_order(tables) {
            let path = format!("/tables/{}", token(name));
            if self.stopped(&path) {
                break;
            }
            let declared = self.scope.declare(name, NameKind::Table);
            if self
                .keep(declared.map_err(|e| expr_error(&path, e)))
                .is_none()
            {
                self.broken.insert(name.clone());
            }
            let Some(t) = self.keep(obj(t, &path)) else {
                self.broken.insert(name.clone());
                continue;
            };
            self.only(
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
            );
            let has = |ks: &[&str]| ks.iter().any(|k| t.contains_key(*k));
            let all = |ks: &[&str]| ks.iter().all(|k| t.contains_key(*k));
            // The three exclusive forms: catalog, inline, pinned package.
            if t.contains_key("catalog") && !has(&["package", "digest", "columns", "rows", "keys"])
            {
                if self.catalog.is_some() {
                    self.report(invalid(&path, "a second catalog table"));
                } else if let Some(Value::String(family)) = t.get("catalog") {
                    self.catalog = Some(CatalogTable {
                        name: name.to_string(),
                        family: family.clone(),
                        must_match: t.get("mustMatchRow") == Some(&Value::Bool(true)),
                    });
                }
            } else if all(&["columns", "rows"]) && !has(&["catalog", "package", "digest"]) {
                let (Some(Value::Object(columns)), Some(Value::Object(rows))) =
                    (t.get("columns"), t.get("rows"))
                else {
                    self.report(invalid(&path, "columns and rows are not objects"));
                    self.broken.insert(name.clone());
                    continue;
                };
                self.lookups(name, |l| {
                    table::load(l, t.get("keys"), columns, None, rows, &path)
                });
                out.push(RowTable {
                    name,
                    must_match: t.get("mustMatchRow"),
                    columns,
                    rows,
                });
            } else if all(&["package", "digest"])
                && !has(&["catalog", "columns", "rows", "keys", "mustMatchRow"])
            {
                self.lookups(name, |l| l.package_table(name, &path));
            } else {
                self.report(invalid(&path, "not a catalog, inline or package table"));
                self.broken.insert(name.clone());
            }
        }
        out
    }

    /// Adds the table `load` gives to those `lookup` reads, or marks `name` as broken.
    fn lookups(&mut self, name: &str, load: impl FnOnce(&mut Self) -> Option<table::LookupTable>) {
        match load(self) {
            Some(lookup) => {
                self.env.shared_table(name, lookup.table);
                self.lookup_tables.insert(name.to_string(), lookup.rows);
            }
            None => {
                self.broken.insert(name.to_string());
            }
        }
    }

    /// Checks what [`Loader::tables`] left of the inline tables (`spec/value-resolution.md`,
    /// Rows): `mustMatchRow` is a boolean, each `input` column names a declared input, and each
    /// of its cells fits that input ([`table::input_cell`]) and is set when the input has a
    /// default. No `property` column writes one of
    /// the definition's `properties`. Returns each table's rows, which value resolution compares a
    /// type node with.
    fn rows(
        &mut self,
        tables: &[RowTable<'_>],
        inputs: &BTreeMap<String, Input>,
        properties: Option<&BTreeMap<String, Value>>,
    ) -> Vec<Rows> {
        let mut out = Vec::new();
        for table in tables {
            let path = format!("/tables/{}", token(table.name));
            if !matches!(table.must_match, None | Some(Value::Bool(_))) {
                self.report(invalid(&format!("{path}/mustMatchRow"), "not a boolean"));
            }
            let must_match = table.must_match == Some(&Value::Bool(true));
            let mut index = row_index::RowIndex::default();
            let mut held = type_node::RowCells::new(table.columns, None);
            let mut of = BTreeMap::new();
            let mut targets = BTreeSet::new();
            for (column, c) in table.columns {
                // A second column of one property has its error already.
                let target = table::target_of(c).filter(|key| targets.insert(*key));
                let target = target.zip(properties);
                if target.is_some_and(|(key, properties)| properties.contains_key(key)) {
                    let at = format!("{path}/columns/{}", token(column));
                    self.report(table::declared_target(&at));
                }
                if table::role_of(c) != Some("input") {
                    continue;
                }
                match inputs.get(column) {
                    Some(input) => {
                        of.insert(column.as_str(), (input, index.column(column, input)));
                    }
                    None if self.broken.contains(column) => {}
                    None => {
                        let at = format!("{path}/columns/{}", token(column));
                        self.report(invalid(&at, "an input column that names no input"));
                    }
                }
            }
            let needed: Vec<&str> = (of.iter().filter(|(_, (input, _))| input.has_default))
                .map(|(column, _)| *column)
                .collect();
            // The cells a row leaves out are no text, so a table past `limitTable` is not searched.
            let search = table::fits(table.columns, table.rows);
            for (row, cells) in table.rows {
                if self.stopped(&path) {
                    return out;
                }
                held.push(cells);
                let mut set = Vec::new();
                // Only the cells a row holds, so a table past `limitTable` costs its text.
                if let (Value::Object(cells), false) = (cells, of.is_empty()) {
                    let mut written = 0;
                    for (column, cell) in cells {
                        let Some((input, place)) = of.get(column.as_str()) else {
                            continue;
                        };
                        let at = || format!("{path}/rows/{}/{}", token(row), token(column));
                        if input.has_default {
                            if *cell != Value::Null {
                                written += 1;
                            } else if !search {
                                self.report(table::empty_cell(&at(), row, column));
                            }
                        }
                        let value = table::input_cell(cell, input, &self.scope, at);
                        if let (Some(Some(v)), Some(place)) = (self.keep(value), *place) {
                            set.push((place, index.number(place, &v)));
                        }
                    }
                    if search {
                        table::empty_cells(&mut self.errors, &path, row, cells, &needed, written);
                    }
                }
                index.row(row, set);
            }
            index.finish();
            out.push(Rows {
                name: table.name.to_string(),
                must_match,
                index,
                cells: held,
            });
        }
        out
    }

    fn inputs(&mut self, inputs: Option<&Value>) -> BTreeMap<String, Input> {
        let mut out = BTreeMap::new();
        let Some(inputs) = inputs.and_then(|i| self.keep(obj(i, "/inputs"))) else {
            return out;
        };
        for (name, decl) in inputs {
            let path = format!("/inputs/{}", token(name));
            // A `layerSet` or `profileSet` input takes a field path in text (rule 5.4).
            let kind = match decl.get_member("type") {
                Some(Value::String(t)) => NameKind::input(t),
                _ => NameKind::Input,
            };
            let declared = self.scope.declare(name, kind);
            if self
                .keep(declared.map_err(|e| expr_error(&path, e)))
                .is_none()
            {
                self.broken.insert(name.clone());
            }
        }
        for (name, decl) in inputs {
            let path = format!("/inputs/{}", token(name));
            if self.stopped(&path) {
                break;
            }
            match self.input(decl, &path) {
                Some(input) if !self.broken.contains(name) => {
                    self.env.input(name, Some(input.ty.clone()));
                    out.insert(name.clone(), input);
                }
                _ => {
                    self.broken.insert(name.clone());
                }
            }
        }
        out
    }

    /// One input declaration; None when its type is not known, so nothing that reads it can be
    /// typed.
    fn input(&mut self, decl: &Value, path: &str) -> Option<Input> {
        let decl = self.keep(obj(decl, path))?;
        self.only(decl, INPUT_MEMBERS, path);
        let ty_json = decl.get("type").unwrap_or(&Value::Null);
        let ty = match Type::declared(ty_json) {
            Some(Type::Enum(e)) if self.broken.contains(&e) => return None,
            Some(Type::Enum(e)) if !self.enums.contains_key(&e) => {
                self.report(invalid(&format!("{path}/type"), format!("no enum {e:?}")));
                return None;
            }
            Some(ty) => ty,
            None if later_type(ty_json) => {
                let e = self.beyond("1.2", &format!("{path}/type"), "an input type");
                self.report(e);
                return None;
            }
            None => {
                self.report(invalid(&format!("{path}/type"), "not an input type"));
                return None;
            }
        };
        let mut flag = |k: &str| match decl.get(k) {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                self.report(invalid(&format!("{path}/{k}"), "not a boolean"));
                false
            }
        };
        let optional = flag("optional");
        if flag("schedulable") && !decl.contains_key("uri") {
            self.report(invalid(
                &format!("{path}/uri"),
                "a schedulable input without a uri",
            ));
        }
        let slot = match ty {
            Type::Slot => match slot::SlotSpec::parse(ty_json) {
                Ok(spec) => Some(spec),
                Err((at, bad)) => {
                    let at = format!("{path}/type{at}");
                    let e = match bad {
                        slot::BadSpec::Invalid(message) => invalid(&at, message),
                        slot::BadSpec::Later => self.beyond("1.2", &at, "an input type"),
                    };
                    self.report(e);
                    return None;
                }
            },
            _ => None,
        };
        let mut default = None;
        let mut default_uri = None;
        let mut slot_default = None;
        match (decl.get("default"), &ty) {
            (None, _) if optional => {}
            (None, _) => self.report(invalid(path, "no default and not optional")),
            (Some(d), Type::Slot) => match slot::SlotValue::parse(d, slot::Form::Literal) {
                Some(v) => slot_default = Some(v),
                None => self.report(invalid(&format!("{path}/default"), "not a slot value")),
            },
            (Some(Value::Object(d)), Type::Material)
                if d.len() == 1 && matches!(d.get("uri"), Some(Value::String(_))) =>
            {
                if let Some(Value::String(uri)) = d.get("uri") {
                    default_uri = Some(uri.clone());
                }
            }
            (Some(_), Type::Material) => {
                self.report(invalid(&format!("{path}/default"), "not a {uri}"));
            }
            (Some(d), _) => {
                let lit = input_literal(d, &ty, &self.scope)
                    .map_err(|e| expr_error(&format!("{path}/default"), e));
                default = self.keep(lit);
            }
        }
        self.display_unit(decl.get("displayUnit"), &ty, path);
        let test = self.value_test(decl, &ty, default.as_ref(), path);
        let instance = match decl.get("scope") {
            None => false,
            Some(Value::String(s)) if s == "type" => false,
            Some(Value::String(s)) if s == "instance" => true,
            Some(_) => {
                self.report(invalid(&format!("{path}/scope"), "not type or instance"));
                false
            }
        };
        Some(Input {
            ty,
            instance,
            has_default: decl.contains_key("default"),
            default,
            default_uri,
            slot,
            slot_default,
            test,
        })
    }

    fn derived(
        &mut self,
        derived: Option<&Value>,
        datums: Option<&Value>,
    ) -> (BTreeMap<String, Derived>, datum::Written) {
        let mut out = BTreeMap::new();
        let none = BTreeMap::new();
        let derived = derived.and_then(|d| self.keep(obj(d, "/derived")));
        let derived = derived.unwrap_or(&none);
        let mut types = BTreeMap::new();
        for (name, d) in derived {
            let path = format!("/derived/{}", token(name));
            let declared = self.scope.declare(name, NameKind::Derived);
            let declared = self.keep(declared.map_err(|e| expr_error(&path, e)));
            let Some(d) = self.keep(obj(d, &path)) else {
                self.broken.insert(name.clone());
                continue;
            };
            self.only(d, &["type", "expr", "label", "description"], &path);
            let ty = self.value_type(d.get("type"), &format!("{path}/type"));
            match (declared, ty) {
                (Some(()), Some(ty)) => {
                    self.env.value(name, ty.clone());
                    types.insert(name.clone(), ty);
                }
                _ => {
                    self.broken.insert(name.clone());
                }
            }
        }
        let datums = self.datum_names(datums);
        let mut declared: BTreeSet<String> = types.keys().cloned().collect();
        declared.extend(datums.keys().map(|id| id.to_string()));
        for (name, ty) in &types {
            let path = format!("/derived/{}/expr", token(name));
            let Some(node) = self.expr(derived[name].get_member("expr"), &path, ty) else {
                continue;
            };
            let mut reads = BTreeSet::new();
            refs(&node, &mut reads);
            let reads = reads.into_iter().filter(|r| declared.contains(r)).collect();
            out.insert(name.clone(), Derived { node, reads, path });
        }
        let written = self.datums(&datums, &declared, &mut out);
        // One whose expression failed is not in `out`; the cycle check skips it.
        let loaded: BTreeSet<String> = out.keys().cloned().collect();
        for d in out.values_mut() {
            d.reads.retain(|r| loaded.contains(r));
        }
        (out, written)
    }

    /// Lowers and types one expression member, which must fit `want`.
    fn expr(&mut self, v: Option<&Value>, path: &str, want: &Type) -> Option<Node> {
        self.typed(v, path, Some(want), true)
    }

    /// Lowers and types one expression member, which must fit `want` when given. Typing that
    /// stays pending (a 1.2 builtin, a field path) is unsupported for a member the slice
    /// evaluates, and for one it only types (`evaluated` false) where it calls `flatten`, whose
    /// elements would go uncounted; no obstacle there otherwise. An expression that
    /// reads a broken name is lowered and counted, then gives None with nothing more reported.
    fn typed(
        &mut self,
        v: Option<&Value>,
        path: &str,
        want: Option<&Type>,
        evaluated: bool,
    ) -> Option<Node> {
        self.typed_at(v, path, path, want, evaluated)
    }

    /// As [`Loader::typed`], for an expression at `pointer` in the document, which differs
    /// from its field path `path` for a property written as an object. In source form the
    /// expression is lowered from its text or JSON value, and an error in its text carries a
    /// [`SourceSpan`].
    fn typed_at(
        &mut self,
        v: Option<&Value>,
        path: &str,
        pointer: &str,
        want: Option<&Type>,
        evaluated: bool,
    ) -> Option<Node> {
        // Of an object that holds an expression, its `expr` is missing.
        let Some(v) = v else {
            self.report(invalid(pointer, "missing"));
            return None;
        };
        if self.stopped(path) {
            return None;
        }
        let node = if self.source {
            match lower_item(v, &self.scope) {
                Ok(node) => {
                    self.lowered.insert(address(v), node.to_json());
                    node
                }
                Err((e, item)) => {
                    let source = SourceSpan::of(format!("{pointer}{item}"), e.span);
                    self.report(located_error(path, e, source));
                    return None;
                }
            }
        } else {
            let node = Node::from_json_in(v, self.release).map_err(|e| expr_error(path, e));
            self.keep(node)?
        };
        let reads_broken = self.reads_broken(&node);
        // Names and releases are checked whether typing covers the expression or not (lowering
        // rules 5 and 10).
        if !reads_broken {
            self.keep(resolve_names(&node, &self.scope).map_err(|e| expr_error(path, e)))?;
        }
        if let Some(op) = later_op(&node, self.release) {
            let e = Error::not_in(op, self.release);
            // The call is somewhere in the text: the span of the whole string that holds it.
            let release = self.release;
            let (at, text) = item_node(&node, |n| later_op(n, release).is_some());
            let source = SourceSpan::of(format!("{pointer}{at}"), text.span);
            self.report(located_error(path, e, source));
            return None;
        }
        let was_within = self.nodes <= MAX_AST_NODES;
        self.nodes += count(&node);
        self.weight += cost::nodes(&node);
        if self.nodes > MAX_AST_NODES {
            // Reported once, where the count first passes the limit.
            if was_within {
                self.report(LoadError::Invalid {
                    code: "limitAstNodes",
                    path: path.to_string(),
                    message: format!("more than {MAX_AST_NODES} expression nodes in the document"),
                    source: None,
                });
            }
            return None;
        }
        // The broken declaration is already reported: nothing more to say about this reader.
        if reads_broken {
            return None;
        }
        let typed = match typecheck(&node, &self.env) {
            Ok(t) => t,
            Err(e) => {
                let env = &self.env;
                let (at, text) = match e.code {
                    ErrorCode::ListLengthLimit => past_list_length(&node, env),
                    _ => item_node(&node, |n| typecheck(n, env).is_err()),
                };
                // Only the combined length of several items can leave a
                // flatten error without a single expression to point to.
                // Other errors keep their span even if an item types alone.
                let span = e
                    .span
                    .filter(|_| e.code != ErrorCode::ListLengthLimit || text.span.is_some());
                let source = SourceSpan::of(format!("{pointer}{at}"), span);
                self.report(located_error(path, e, source));
                return None;
            }
        };
        if let Some(typed) = &typed {
            self.weight += cost::flattened(typed);
        }
        match (typed, want) {
            (Some(t), Some(want)) if t.ty.fits(want) => {}
            (Some(_), None) => {}
            (None, _) if calls_flatten(&node) => {
                self.report(unsupported(path, UNCOUNTED));
                return None;
            }
            (None, _) if !evaluated => {}
            (None, _) => {
                self.report(unsupported(path, UNTYPED));
                return None;
            }
            _ => {
                self.report(LoadError::Invalid {
                    code: ErrorCode::Type.registry_code().unwrap_or("load"),
                    path: path.to_string(),
                    message: match want {
                        Some(want) => format!("not of type {want:?}"),
                        None => "not typed".into(),
                    },
                    // The whole text, when the member is one string.
                    source: SourceSpan::of(pointer.to_string(), node.span),
                });
                return None;
            }
        }
        Some(node)
    }

    /// Reports the `displayUnit` `stated` of a value at `path` that is no quantity or has another
    /// dimension (`spec/types-numerics.md`, The unit a value is shown in; Annex C item
    /// 198). The schema's check reports one that is no unit.
    fn display_unit(&mut self, stated: Option<&Value>, ty: &Type, path: &str) {
        let Some(Value::String(u)) = stated else {
            return;
        };
        let Ok(unit) = Unit::parse(u) else { return };
        let message = match ty {
            Type::Quantity(dim) if *dim == unit.dim => return,
            Type::Quantity(_) => "a unit of another dimension than the value",
            Type::Integer => "an integer is a count and has no unit",
            _ => "a value that is no quantity has no unit",
        };
        self.report(invalid(&format!("{path}/displayUnit"), message));
    }

    /// A polygon's `points`: a list of 2D points, each a list of two lengths, at most
    /// `limitPoints` of them. The length is part of the list's type, so it is known here.
    fn points(&mut self, v: Option<&Value>, path: &str) -> Option<Node> {
        let node = self.typed(v, path, None, true)?;
        let ty = typecheck(&node, &self.env).ok().flatten()?.ty;
        let point = Type::List(vec![length(); 2].into());
        let n = match &ty {
            Type::List(items) if items.iter().all(|t| t.fits(&point)) => items.len(),
            _ => {
                self.report(LoadError::Invalid {
                    code: ErrorCode::Type.registry_code().unwrap_or("load"),
                    path: path.to_string(),
                    message: "not a list of 2D points".into(),
                    source: SourceSpan::of(path.to_string(), node.span),
                });
                return None;
            }
        };
        if n > MAX_POINTS {
            self.report(coded(
                "limitPoints",
                path,
                format!("{n} points, more than {MAX_POINTS}"),
            ));
            return None;
        }
        Some(node)
    }

    /// A list of `n` members of type `want`.
    fn list(&mut self, v: Option<&Value>, path: &str, n: usize, want: Type) -> Option<Node> {
        self.expr(v, path, &Type::List(vec![want; n].into()))
    }

    /// Refuses the entries whose baked child name could not be stored or be taken twice (Annex C item 151).
    /// A name is `<identifier>[@<view>][.<part>]` and a part is an input id, here or in a nested definition. So
    /// only a view can bring in a `/`, and two names are equal only where one entry's view is another's, a dot
    /// and an id.
    /// `at` is the path of the list.
    fn child_names(&mut self, entries: &[Value], at: &str) {
        let view = |entry: &Value| match (
            entry.get_member("identifier"),
            entry.get_member("targetView"),
        ) {
            (Some(Value::String(i)), Some(Value::String(v))) if structural(v) => {
                Some((i.clone(), v.clone()))
            }
            _ => None,
        };
        let views: Vec<Option<(String, String)>> = entries.iter().map(view).collect();
        let known: BTreeSet<(&str, &str)> = views
            .iter()
            .flatten()
            .map(|(i, v)| (i.as_str(), v.as_str()))
            .collect();
        for (n, view) in views.iter().enumerate() {
            let Some((identifier, view)) = view else {
                continue;
            };
            let message = match view.rsplit_once('.') {
                _ if view.contains('/') => "a baked child name holds no '/'".to_string(),
                Some((other, part))
                    if is_id(part) && known.contains(&(identifier.as_str(), other)) =>
                {
                    format!("the baked child of part {part} of the view {other:?} would have the same name")
                }
                _ => continue,
            };
            self.report(invalid(&format!("{at}/{n}/targetView"), message));
        }
    }

    fn entry(&mut self, v: &Value, path: &str, inputs: &BTreeMap<String, Input>) -> Option<Entry> {
        let (entry, ops) = self.entry_parts(v, path)?;
        if ops.is_empty() && entry.when.is_none() {
            self.weight += cost::LEAST;
        }
        let (identifier, key) = (entry.identifier.clone(), entry.key.clone());
        let ops = self.op_tree(
            (ops, false),
            &format!("{path}/ops"),
            inputs,
            identifier,
            key,
        );
        entry.complete(ops)
    }

    /// A representation entry, of the definition or of an `element`, and its ops, still to load. None when
    /// it has no list of them, or when they are of a later release or milestone, and not checked.
    fn entry_parts<'v>(
        &mut self,
        v: &'v Value,
        path: &str,
    ) -> Option<(element::EntryParts, &'v [Value])> {
        let m = self.keep(obj(v, path))?;
        let mut later = false;
        let identifier = match self.keep(str_member(m, "identifier", path)) {
            Some(i @ ("Body" | "Clearance")) => Some(i.to_string()),
            Some(i @ ("FootPrint" | "Annotation")) if !after("1.1", self.release) => {
                if !matches!(m.get("targetView"), Some(Value::String(v)) if matches!(v.as_str(), "PLAN_VIEW" | "ELEVATION_VIEW" | "SECTION_VIEW"))
                {
                    self.report(invalid(
                        &format!("{path}/targetView"),
                        "a 2D entry needs a plan, elevation or section view",
                    ));
                }
                Some(i.to_string())
            }
            Some(i @ ("FootPrint" | "Annotation" | "Axis")) => {
                let since = if i == "Axis" { "1.2" } else { "1.1" };
                let e = self.beyond(since, &format!("{path}/identifier"), i);
                self.report(e);
                later = true;
                None
            }
            Some(_) => {
                self.report(invalid(
                    &format!("{path}/identifier"),
                    "not a representation identifier",
                ));
                None
            }
            None => None,
        };
        let key = match (m.get("targetView"), &identifier) {
            (None, Some(i)) => Some(i.clone()),
            (Some(Value::String(v)), Some(i)) if structural(v) => Some(format!("{i}@{v}")),
            (Some(Value::String(v)), None) if structural(v) => None,
            (None, None) => None,
            (Some(_), _) => {
                self.report(invalid(
                    &format!("{path}/targetView"),
                    "not a structural string",
                ));
                None
            }
        };
        self.only(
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
        );
        let when = m
            .get("when")
            .map(|w| self.expr(Some(w), &format!("{path}/when"), &Type::Boolean));
        // The ops of a later release's or a later milestone's entry are not checked.
        if later {
            return None;
        }
        let Some(Value::Array(ops)) = m.get("ops") else {
            self.report(invalid(&format!("{path}/ops"), "missing or not an array"));
            return None;
        };
        let entry = element::EntryParts {
            path: path.to_string(),
            identifier,
            key,
            when,
        };
        Some((entry, ops))
    }

    /// Loads the ops of `list`, at `<path>/<i>` or with `single` the one op at `path`, and every op they hold into the graph, depth
    /// first in document order, and returns their slots. `identifier` and `key`, its record-set key, are
    /// the entry's.
    /// Iterative, since ops nest as deep as the document does.
    fn op_tree(
        &mut self,
        (list, single): (&[Value], bool),
        path: &str,
        inputs: &BTreeMap<String, Input>,
        identifier: Option<String>,
        key: Option<String>,
    ) -> Vec<usize> {
        let mut work = Vec::new();
        let base = self.graph.len();
        self.arounds.push(element::Around {
            identifier,
            key,
            within: None,
        });
        self.place = boolean::Place {
            entry: self.arounds.len() - 1,
            ..self.of_scope(None)
        };
        let slots = match list {
            [op] if single => {
                let slot = self.slot(None);
                work.push((slot, op, Position(path.into(), None), 0));
                vec![slot]
            }
            list => self.reserve(list, path, 0, &mut work),
        };
        // Every op in document order, for the booleans once all have loaded.
        let mut written = Vec::new();
        let mut stopped = false;
        let mut path = String::new();
        let mut prefix: Option<Arc<str>> = None;
        while let Some((slot, v, position, scope)) = work.pop() {
            // The same allocation means the same prefix. An equal
            // string elsewhere simply starts another run of siblings.
            if prefix.as_ref().is_some_and(|s| Arc::ptr_eq(s, &position.0)) {
                path.truncate(position.0.len());
            } else {
                #[cfg(test)]
                boolean::tests::PREFIXES.with(|n| n.set(n.get() + 1));
                path.clear();
                path.push_str(&position.0);
                prefix = Some(Arc::clone(&position.0));
            }
            if let Some(i) = position.1 {
                write!(path, "/{i}").expect("writing to a string");
            }
            if self.stopped(&path) {
                stopped = true;
                break;
            }
            self.use_scope(scope);
            written.push(boolean::Written {
                slot,
                value: v,
                path: boolean::keeps_path(v).then(|| position.clone()),
            });
            self.place = boolean::Place {
                holder: Some(slot),
                ..self.places[slot]
            };
            let weight = self.weight;
            self.graph[slot] = self.op(v, &path, inputs, &mut work).map(|mut op| {
                op.path.position = position;
                op
            });
            self.own_weight.insert(slot, self.weight - weight);
            if let Some(past) = self.use_past.take() {
                self.past.insert(slot, past);
            }
        }
        self.use_scope(0);
        self.place = boolean::Place::default();
        if !stopped {
            self.booleans(base, &written);
        }
        slots
    }

    /// A new `of` scope, for ops that the op in slot `holder` holds.
    fn of_scope(&mut self, holder: Option<usize>) -> boolean::Place {
        self.of_scopes += 1;
        boolean::Place {
            holder,
            scope: self.of_scopes,
            entry: self.place.entry,
        }
    }

    /// Makes entry `id` of [`Loader::scopes`] the scope expressions lower and resolve in.
    fn use_scope(&mut self, id: usize) {
        if id != self.scope_id {
            std::mem::swap(&mut self.scope, &mut self.scopes[self.scope_id].scope);
            std::mem::swap(&mut self.scope, &mut self.scopes[id].scope);
            self.scope_id = id;
        }
    }

    /// A new entry of [`Loader::scopes`], for a `repeat` body.
    fn new_scope(&mut self, scoped: Scoped) -> usize {
        if self.scopes.is_empty() {
            // The document's scope, held in `scope` while it is in use.
            self.scopes.push(Scoped::default());
        }
        self.scopes.push(scoped);
        self.scopes.len() - 1
    }

    /// The innermost enclosing `repeat` without a `key`, in the scope in use.
    fn keyless(&self) -> Option<&String> {
        self.scopes.get(self.scope_id)?.keyless.as_ref()
    }

    /// The innermost enclosing `repeat`, in the scope in use.
    fn in_repeat(&self) -> Option<&String> {
        self.scopes.get(self.scope_id)?.repeat.as_ref()
    }

    /// A slot in the graph for `op`, or for an op still to load.
    fn slot(&mut self, op: Option<Op>) -> usize {
        self.graph.push(op);
        self.places.push(self.place);
        self.graph.len() - 1
    }

    /// The slots of a member holding one op or a list (a `switch` case, a `repeat` body),
    /// queued in `work` to lower in scope `scope`: a list's ops at `path/<i>`, a single op at
    /// `path` itself. Each is an `of` scope of its own.
    fn body<'v>(
        &mut self,
        v: &'v Value,
        path: String,
        scope: usize,
        work: &mut Work<'v>,
    ) -> Vec<usize> {
        let around = self.place;
        self.place = self.of_scope(around.holder);
        let slots = match v {
            Value::Array(ops) => self.reserve(ops, &path, scope, work),
            op => {
                let slot = self.slot(None);
                work.push((slot, op, Position(path.into(), None), scope));
                vec![slot]
            }
        };
        self.place = around;
        slots
    }

    /// A graph slot for each op of `list`, at `<path>/<i>`, queued to load in list order in
    /// scope `scope`.
    fn reserve<'v>(
        &mut self,
        list: &'v [Value],
        path: &str,
        scope: usize,
        work: &mut Work<'v>,
    ) -> Vec<usize> {
        let first = self.graph.len();
        self.graph.extend(list.iter().map(|_| None));
        self.places.resize(self.graph.len(), self.place);
        let prefix: Arc<str> = path.into();
        for (i, v) in list.iter().enumerate().rev() {
            // The watchdog is asked here too, since each path repeats the names above it.
            if self.stopped(path) {
                break;
            }
            work.push((first + i, v, Position(Arc::clone(&prefix), Some(i)), scope));
        }
        (first..self.graph.len()).collect()
    }

    /// An op of a representation entry, a `group` or a `switch` case. An op it holds gets a
    /// slot and is queued in `work`.
    fn op<'v>(
        &mut self,
        v: &'v Value,
        path: &str,
        inputs: &BTreeMap<String, Input>,
        work: &mut Work<'v>,
    ) -> Option<Op> {
        let m = self.keep(obj(v, path))?;
        let name = self.keep(str_member(m, "op", path))?;
        if self.planar() {
            match name {
                "line" | "arc" | "polyline" => return self.curve(name, m, path),
                "group" | "switch" | "repeat" | "place" | "mirror" => {}
                _ => {
                    self.report(invalid(
                        &format!("{path}/op"),
                        "only curves and their placements in a 2D entry",
                    ));
                    return None;
                }
            }
        } else if matches!(name, "line" | "arc" | "polyline") && !after("1.1", self.release) {
            self.report(invalid(&format!("{path}/op"), "a curve outside a 2D entry"));
            return None;
        }
        if self.in_void() && ["use", "element", "mesh"].contains(&name) {
            let message = format!("a {name} in a void");
            self.report(invalid(&format!("{path}/op"), message));
            return None;
        }
        match name {
            "group" | "switch" | "repeat" => self.structure(name, m, path, work),
            "place" | "mirror" if !after("1.1", self.release) => {
                self.structure(name, m, path, work)
            }
            "use" | "element" => match self.keyless().cloned() {
                Some(repeat) => {
                    self.op_id(m, path);
                    self.report(invalid(
                        &format!("{path}/op"),
                        format!("a {name} in the body of the repeat at {repeat}, which has no key"),
                    ));
                    None
                }
                None if name == "use" => self.use_op(m, path, inputs),
                None if !after("1.1", self.release) => self.element(m, path, inputs, work),
                None => self.solid(name, m, path, inputs, false),
            },
            _ => self.solid(name, m, path, inputs, false),
        }
    }

    /// A solid op, or with `envelope` an envelope's `block` or a cutOut's `extrude`, which
    /// [`Self::envelope`] has matched to its kind; any other op name is reported.
    fn solid(
        &mut self,
        name: &str,
        m: &BTreeMap<String, Value>,
        path: &str,
        inputs: &BTreeMap<String, Input>,
        envelope: bool,
    ) -> Option<Op> {
        let p = |k: &str| format!("{path}/{k}");
        let (solid, members): (_, &[&str]) = match name {
            "block" => {
                let [x, y, z] = ["x", "y", "z"].map(|k| self.list(m.get(k), &p(k), 2, length()));
                let solid = match (x, y, z) {
                    (Some(x), Some(y), Some(z)) => Some(Solid::Block([x, y, z])),
                    _ => None,
                };
                // An envelope takes no solid member.
                let members: &[&str] = match envelope {
                    true => &["x", "y", "z"],
                    false => &["x", "y", "z", "clips"],
                };
                (solid, members)
            }
            "extrude" => {
                let mut profile = self.profile(m.get("profile"), &p("profile"));
                if envelope && profile.as_ref().is_some_and(|c| c.op != "circle") {
                    self.report(invalid(&p("profile/op"), "a cutOut profile not a circle"));
                    profile = None;
                }
                let depth = self.expr(m.get("depth"), &p("depth"), &length());
                let solid = match (profile, depth) {
                    (Some(profile), Some(depth)) => Some(Solid::Extrude { profile, depth }),
                    _ => None,
                };
                let members: &[&str] = match envelope {
                    true => &["profile", "depth"],
                    false => &["profile", "depth", "clips"],
                };
                (solid, members)
            }
            "revolve" if !envelope => {
                let profile = self.profile(m.get("profile"), &p("profile"));
                let angle = self.expr(m.get("angle"), &p("angle"), &angle());
                let solid = match (profile, angle) {
                    (Some(profile), Some(angle)) => Some(Solid::Revolve { profile, angle }),
                    _ => None,
                };
                (solid, &["profile", "angle", "clips"])
            }
            "mesh" if !envelope => (self.mesh_digest(m, &p("digest")), &["digest"]),
            "difference" | "union" if !envelope => {
                let boolean = self.boolean(name, m.get("of"), path);
                (boolean.map(Solid::Boolean), &["of", "clips"])
            }
            _ if !envelope && PROFILES.iter().any(|(n, _)| *n == name) => {
                // Its id still takes part in the uniqueness check.
                self.op_id(m, path);
                self.report(invalid(
                    &p("op"),
                    format!("the profile {name:?} outside a profile member (O5)"),
                ));
                return None;
            }
            _ => {
                let known = OPS.iter().find(|(op, _)| *op == name).filter(|_| !envelope);
                let e = match known {
                    Some((_, since)) => self.beyond(since, &p("op"), format!("the op {name:?}")),
                    None => invalid(&p("op"), format!("{name:?} is not an op here")),
                };
                self.report(e);
                return None;
            }
        };
        let own: &[&str] = if envelope { &[] } else { &["material", "part"] };
        let common = self.common(m, path, &[own, members].concat(), envelope);
        if members.contains(&"clips") && m.contains_key("clips") {
            let e = self.beyond("1.2", &p("clips"), "clips (Annex C item 37)");
            self.report(e);
        }
        // The child of a void has no material and is one solid, so nothing names a part of it.
        let void = !envelope && self.in_void();
        for k in ["material", "part"] {
            if void && m.contains_key(k) {
                self.report(invalid(&p(k), format!("a {k} in a void")));
            }
        }
        // An envelope's `part`, `emit` and `material` are reported as unknown members only.
        let get = |k: &str| m.get(k).filter(|_| !envelope && (!void || k == "emit"));
        let part = get("part");
        if matches!(part, Some(v) if !matches!(v, Value::String(s) if structural(s))) {
            self.report(invalid(&p("part"), "not a structural string"));
        }
        // A solid with a `part` and no `material` is a load error, and one with neither takes
        // the object's material: its records have no `part` (Annex C item 47). No v1.0
        // expression gives a material, so a `material` is a bare reference to a material input,
        // which also names the part (Annex C item 147).
        let material = match get("material") {
            None if part.is_some() => {
                self.report(invalid(&p("material"), "a part without a material"));
                None
            }
            None => Some(None),
            Some(v) => self.material_input(v, &p("material"), inputs).map(Some),
        };
        let (when, at) = common?;
        Some(Op {
            // The op tree installs positions for every non-envelope.
            path: if envelope {
                OpPath {
                    position: Position(path.into(), None),
                    ..Default::default()
                }
            } else {
                OpPath::default()
            },
            when,
            at,
            // An op that an `of` names is marked consumed once the entry has loaded.
            fate: Fate::of(get("emit")),
            rank: 0,
            kind: OpKind::Solid {
                material: material?,
                solid: solid?,
            },
        })
    }

    /// A `mesh` op's `digest`, a string. A literal that is a mesh digest must be on the pin list,
    /// wherever the op stands, an untaken branch included: `notPinned` (Annex C item 51). Any
    /// other literal, and a digest chosen by value, is checked when step 6 evaluates it.
    fn mesh_digest(&mut self, m: &BTreeMap<String, Value>, path: &str) -> Option<Solid> {
        let node = self.expr(m.get("digest"), path, &Type::String)?;
        if let NodeKind::Lit(Lit::String(d)) = &node.kind {
            if pattern::digest(d) && !self.nested.meshes.pinned(d) {
                let e = coded("notPinned", path, format!("{d} is not on the pin list"));
                self.report(e);
            }
        }
        Some(Solid::Mesh(node))
    }

    /// The members every op takes (`spec/ops.md`, Common members) beside `members`, its own:
    /// its `id`, `emit`, and the `when` and `at` this returns, or None when either failed. An
    /// envelope takes `kind` in place of `emit`. Any other member is unknown.
    fn common(
        &mut self,
        m: &BTreeMap<String, Value>,
        path: &str,
        members: &[&str],
        envelope: bool,
    ) -> Option<(Option<Node>, Option<Frame>)> {
        let p = |k: &str| format!("{path}/{k}");
        let common: &[&str] = &[
            "op",
            "id",
            "when",
            "at",
            "label",
            "description",
            if envelope { "kind" } else { "emit" },
        ];
        self.op_id(m, path);
        self.only(m, &[common, members].concat(), path);
        match m.get("emit").filter(|_| !envelope) {
            None | Some(Value::Bool(_)) => {}
            Some(_) => self.report(invalid(&p("emit"), "not a boolean")),
        }
        let when = m
            .get("when")
            .map(|w| self.expr(Some(w), &p("when"), &Type::Boolean));
        let at = m.get("at").map(|at| {
            if envelope || !self.planar() {
                return self.frame(at, &p("at"));
            }
            let f = self.keep(obj(at, &p("at")))?;
            self.only(f, &["origin"], &p("at"));
            let origin = f
                .get("origin")
                .map(|v| self.list(Some(v), &p("at/origin"), 2, length()));
            Some(Frame {
                origin: present(origin)?,
                axes: None,
            })
        });
        Some((present(when)?, present(at)?))
    }

    fn profile(&mut self, v: Option<&Value>, path: &str) -> Option<Profile> {
        let Some(v) = v else {
            self.report(invalid(path, "missing"));
            return None;
        };
        let m = self.keep(obj(v, path))?;
        let name = self.keep(str_member(m, "op", path))?;
        let Some(&(op, lengths)) = PROFILES.iter().find(|(n, _)| *n == name) else {
            self.report(invalid(
                &format!("{path}/op"),
                format!("{name:?} is not a profile"),
            ));
            return None;
        };
        // No `emit`: a profile is never drawn on its own (Annex C item 148).
        // A polygon has no `origin`: its points place it.
        let origin: &[&str] = if op == "polygon" { &[] } else { &["origin"] };
        self.only(
            m,
            &[
                &["op", "id", "label", "description", "when", "at"],
                origin,
                lengths,
            ]
            .concat(),
            path,
        );
        self.op_id(m, path);
        let when = m
            .get("when")
            .map(|w| self.expr(Some(w), &format!("{path}/when"), &Type::Boolean));
        let at = m.get("at").map(|at| self.frame(at, &format!("{path}/at")));
        let origin = m
            .get("origin")
            .map(|o| self.list(Some(o), &format!("{path}/origin"), 2, length()));
        let members: Vec<_> = lengths
            .iter()
            .map(|&k| {
                let p = format!("{path}/{k}");
                let node = match k {
                    "points" => self.points(m.get(k), &p),
                    _ => self.expr(m.get(k), &p, &length()),
                };
                (k, node)
            })
            .collect();
        let mut members = members
            .into_iter()
            .map(|(k, node)| node.map(|n| (k, n)))
            .collect::<Option<Vec<_>>>()?;
        members.sort_by_key(|(k, _)| *k);
        Some(Profile {
            op,
            when: present(when)?,
            at: present(at)?.map(Box::new),
            origin: present(origin)?,
            members,
        })
    }

    /// A frame (an op's `at`, a port's `frame`): `origin`, `axis` and `refDirection`, each
    /// optional, `axis` and `refDirection` both or neither (Annex C item 72): one alone is a load
    /// error at the missing one. A frame written as one expression is 1.2, since no earlier type is
    /// a frame (Annex C item 149). `rotate` is 1.3: a load error in an earlier document. From 1.3
    /// the frame's own members are typed (the schema's member set), `rotate`'s get name and
    /// release checks only, then the frame is unsupported.
    fn frame(&mut self, v: &Value, path: &str) -> Option<Frame> {
        if self.expression(v) {
            let e = self.beyond("1.2", path, "a frame written as an expression");
            self.report(e);
            return None;
        }
        let m = self.keep(obj(v, path))?;
        let mut rotate = m.get("rotate");
        if rotate.is_some() && after("1.3", self.release) {
            // A load error; the frame's other members are still checked.
            let e = self.beyond("1.3", &format!("{path}/rotate"), "a rotated frame");
            self.report(e);
            rotate = None;
        }
        self.only(m, &["origin", "axis", "refDirection", "rotate"], path);
        match (m.contains_key("axis"), m.contains_key("refDirection")) {
            (true, false) => self.report(invalid(
                &format!("{path}/refDirection"),
                "axis without refDirection",
            )),
            (false, true) => self.report(invalid(
                &format!("{path}/axis"),
                "refDirection without axis",
            )),
            _ => {}
        }
        let triple = |t: Type| Type::List(vec![t; 3].into());
        let mut typed = BTreeMap::new();
        for (k, t) in [
            ("origin", length()),
            ("axis", Type::dimensionless()),
            ("refDirection", Type::dimensionless()),
        ] {
            if let Some(v) = m.get(k) {
                typed.insert(k, self.expr(Some(v), &format!("{path}/{k}"), &triple(t)));
            }
        }
        if let Some(r) = rotate {
            let rp = format!("{path}/rotate");
            // `rotate` may be an expression (wire-schemas.md, Member kinds): its names and
            // releases are checked like any other expression's. The spec gives `rotate`'s
            // members no types yet: names and releases only.
            if self.expression(r) {
                self.typed(Some(r), &rp, None, false);
            } else if let Some(rm) = self.keep(obj(r, &rp)) {
                self.only(rm, &["axis", "angle"], &rp);
                self.typed(rm.get("axis"), &format!("{rp}/axis"), None, false);
                self.typed(rm.get("angle"), &format!("{rp}/angle"), None, false);
            }
            self.report(unsupported(&rp, "a rotated frame"));
            return None;
        }
        let origin = present(typed.remove("origin"))?;
        let axes = match (typed.remove("axis"), typed.remove("refDirection")) {
            (None, None) => None,
            (Some(a), Some(r)) => Some((a?, r?)),
            _ => return None,
        };
        Some(Frame { origin, axes })
    }

    /// `interface.outputs` (1.1, `spec/context.md`, Outputs) in id order, each an expression of a value type.
    fn interface_outputs(&mut self, v: &Value) -> Published {
        let mut out = Published::default();
        let Some(m) = self.keep(obj(v, "/interface/outputs")) else {
            return out;
        };
        for (id, d) in utf16_order(m) {
            let path = format!("/interface/outputs/{}", token(id));
            self.id(id, &path);
            let Some(d) = self.keep(obj(d, &path)) else {
                continue;
            };
            self.only(d, &["type", "expr", "label", "description"], &path);
            let Some(ty) = self.value_type(d.get("type"), &format!("{path}/type")) else {
                continue;
            };
            let pointer = format!("{path}/expr");
            if let Some(node) = self.expr(d.get("expr"), &pointer, &ty) {
                out.types.insert(id.clone(), ty);
                out.ordered.push(Output {
                    property: Some(id.clone()),
                    path: format!("#{pointer}"),
                    pointer,
                    node,
                    when: None,
                    bound: Bound::None,
                });
            }
        }
        out
    }

    /// A type a value can have that is computed, `type` at `at`.
    fn value_type(&mut self, ty: Option<&Value>, at: &str) -> Option<Type> {
        match Type::declared(ty.unwrap_or(&Value::Null)) {
            Some(
                t @ (Type::Quantity(_)
                | Type::Integer
                | Type::Boolean
                | Type::String
                | Type::Enum(_)),
            ) => Some(t),
            _ => {
                self.report(invalid(at, "not a value type"));
                None
            }
        }
    }

    fn interface(
        &mut self,
        v: Option<&Value>,
        inputs: &BTreeMap<String, Input>,
    ) -> (Envelopes, Vec<Port>, Option<Published>) {
        let mut envelopes = Vec::new();
        let mut ports = Vec::new();
        let mut outputs = None;
        let Some(m) = v.and_then(|v| self.keep(obj(v, "/interface"))) else {
            return (envelopes, ports, outputs);
        };
        for k in ["outputs", "voids"] {
            if m.contains_key(k) && after("1.1", self.release) {
                let e = self.beyond("1.1", &format!("/interface/{k}"), format!("interface {k}"));
                self.report(e);
            }
        }
        if !after("1.1", self.release) {
            outputs = m.get("outputs").map(|o| self.interface_outputs(o));
        }
        if let Some(p) = m.get("ports") {
            if let Some(p) = self.keep(obj(p, "/interface/ports")) {
                for (id, port) in utf16_order(p) {
                    let path = format!("/interface/ports/{}", token(id));
                    self.id(id, &path);
                    ports.extend(self.port(id, port, &path));
                }
            }
        }
        self.only(
            m,
            &[
                "anchors",
                "ports",
                "envelopes",
                "label",
                "description",
                "outputs",
                "voids",
            ],
            "/interface",
        );
        // Anchors are not stored or evaluated; each `point` is typed, as step 3 does.
        if let Some(a) = m.get("anchors") {
            if let Some(a) = self.keep(obj(a, "/interface/anchors")) {
                for (id, anchor) in utf16_order(a) {
                    let path = format!("/interface/anchors/{}", token(id));
                    self.id(id, &path);
                    let Some(am) = self.keep(obj(anchor, &path)) else {
                        continue;
                    };
                    self.only(am, &["point", "label", "description"], &path);
                    let point = Type::List(vec![length(); 3].into());
                    let point = self.typed(
                        am.get("point"),
                        &format!("{path}/point"),
                        Some(&point),
                        false,
                    );
                    if let Some(point) = point {
                        self.datum_point(&point, &format!("{path}/point"));
                    }
                }
            }
        }
        if let Some(e) = m.get("envelopes") {
            if let Some(e) = self.keep(obj(e, "/interface/envelopes")) {
                for (id, env) in utf16_order(e) {
                    let path = format!("/interface/envelopes/{}", token(id));
                    self.id(id, &path);
                    let weight = self.weight;
                    if let Some(op) = self.envelope(env, &path, inputs) {
                        let slot = self.slot(Some(op));
                        self.own_weight.insert(slot, self.weight - weight);
                        envelopes.push((id.clone(), slot));
                    }
                }
            }
        }
        (envelopes, ports, outputs)
    }

    /// The voids of `interface` (1.1, `spec/cuts.md`, Voids), in id order: each one op or a list of them. A definition
    /// that declares one has no `cutOut` beside it.
    fn voids(&mut self, interface: Option<&Value>, inputs: &BTreeMap<String, Input>) -> Vec<Entry> {
        let Some(Value::Object(m)) = interface.filter(|_| !after("1.1", self.release)) else {
            return Vec::new();
        };
        let Some(voids) = m.get("voids") else {
            return Vec::new();
        };
        let Some(voids) = self.keep(obj(voids, "/interface/voids")) else {
            return Vec::new();
        };
        if let (false, Some(Value::Object(envelopes))) = (voids.is_empty(), m.get("envelopes")) {
            for (id, envelope) in utf16_order(envelopes) {
                if envelope.get_member("kind") == Some(&Value::String("cutOut".into())) {
                    self.report(invalid(
                        &format!("/interface/envelopes/{}/kind", token(id)),
                        "a cutOut beside interface.voids, which takes its place",
                    ));
                }
            }
        }
        let mut entries = Vec::new();
        for (id, ops) in utf16_order(voids) {
            let path = format!("/interface/voids/{}", token(id));
            self.id(id, &path);
            let key = match voids.len() {
                1 => VOID.to_string(),
                _ => format!("{VOID}.{id}"),
            };
            let (list, single) = match ops {
                Value::Array(list) => (list.as_slice(), false),
                op => (std::slice::from_ref(op), true),
            };
            if list.is_empty() {
                self.weight += cost::LEAST;
            }
            let (identifier, name) = (Some(VOID.to_string()), Some(key.clone()));
            let ops = self.op_tree((list, single), &path, inputs, identifier, name);
            entries.push(Entry {
                path: format!("#{path}"),
                identifier: VOID.to_string(),
                key,
                when: None,
                ops,
            });
        }
        entries
    }

    fn planar(&self) -> bool {
        matches!(
            self.arounds
                .get(self.place.entry)
                .and_then(|a| a.identifier.as_deref()),
            Some("FootPrint" | "Annotation")
        )
    }

    fn curve(&mut self, name: &str, m: &BTreeMap<String, Value>, path: &str) -> Option<Op> {
        let (kind, fields): (_, &[&str]) = match name {
            "line" => ("line", &["from", "to"]),
            "arc" => ("arc", &["center", "end", "radius", "start"]),
            _ => ("polyline", &["closed", "points"]),
        };
        let (when, at) =
            self.common(m, path, &[&["class", "style"][..], fields].concat(), false)?;
        let class = self.keep(str_member(m, "class", path))?;
        if !matches!(class, "cut" | "projection") {
            self.report(invalid(
                &format!("{path}/class"),
                "expected cut or projection",
            ));
        }
        let style = self.keep(str_member(m, "style", path))?;
        if !style
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            || !style
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
            || style.len() > 64
        {
            self.report(invalid(&format!("{path}/style"), "expected a style role of up to 64 ASCII letters, digits, underscores or hyphens, starting with a letter"));
        }
        let mut closed = false;
        let mut members = Vec::new();
        for &k in fields {
            let p = format!("{path}/{k}");
            let v = m.get(k);
            let node = match k {
                "closed" => {
                    match v {
                        Some(Value::Bool(b)) => closed = *b,
                        None => {}
                        _ => self.report(invalid(&p, "expected a boolean")),
                    }
                    continue;
                }
                "points" => self.points(v, &p),
                "start" | "end" => self.expr(v, &p, &angle()),
                "radius" => self.expr(v, &p, &length()),
                _ => self.list(v, &p, 2, length()),
            }?;
            members.push((k, node));
        }
        Some(Op {
            path: OpPath::default(),
            when,
            at,
            fate: Fate::of(m.get("emit")),
            rank: 0,
            kind: OpKind::Solid {
                material: None,
                solid: Solid::Curve {
                    kind,
                    class: class.into(),
                    style: style.into(),
                    closed,
                    members,
                },
            },
        })
    }

    /// Whether the op being loaded is one of a void.
    fn in_void(&self) -> bool {
        let around = self.arounds.get(self.place.entry);
        around.is_some_and(|around| around.identifier.as_deref() == Some(VOID))
    }

    /// An envelope: a cutOut is one extrude of a circle, any other kind one block.
    fn envelope(
        &mut self,
        env: &Value,
        path: &str,
        inputs: &BTreeMap<String, Input>,
    ) -> Option<Op> {
        let e = self.keep(obj(env, path))?;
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
                self.report(invalid(
                    &format!("{path}/kind"),
                    "missing or not an envelope kind",
                ));
                ""
            }
        };
        match (kind, e.get("op")) {
            ("cutOut", Some(Value::String(op))) if op == "extrude" => {
                self.solid(op, e, path, inputs, true)
            }
            ("cutOut", _) => {
                self.report(invalid(
                    &format!("{path}/op"),
                    "a cutOut that is not an extrude",
                ));
                None
            }
            (_, Some(Value::String(op))) if op == "extrude" => {
                self.report(invalid(
                    &format!("{path}/op"),
                    "an envelope extrude that is not a cutOut",
                ));
                None
            }
            _ => {
                let name = self.keep(str_member(e, "op", path))?;
                self.solid(name, e, path, inputs, true)
            }
        }
    }

    /// One port (spec sketch, Ports): `frame`, `domain` and `flow` required, `size` too unless
    /// the domain is `CABLE` and there is no `height` (Annex C item 78), and the cable fields only on a `CABLE` port.
    /// `domain`, `flow` and `system` are each in a closed set (item 42), and so is a literal
    /// `voltageType` (item 70). A literal `size` or `height` is above zero, else `portSize` (item 143).
    /// An optional member that is an expression may be `{expr, when}` (item 165).
    fn port(&mut self, id: &str, v: &Value, path: &str) -> Option<Port> {
        let m = self.keep(obj(v, path))?;
        let weight = self.weight;
        self.only(m, PORT_MEMBERS, path);
        let p = |k: &str| format!("{path}/{k}");
        let mut labels = Vec::new();
        for (k, set, required) in [
            ("domain", "portDomain", true),
            ("flow", "portFlow", true),
            ("system", "portSystem", false),
        ] {
            match m.get(k) {
                Some(v @ Value::String(s)) if listed(set, v) => {
                    labels.push((k.to_string(), s.clone()));
                }
                None if !required => {}
                None => self.report(invalid(&p(k), "missing")),
                Some(_) => self.report(invalid(&p(k), format!("not in the set of a port's {k}"))),
            }
        }
        let cable = m.get("domain") == Some(&Value::String("CABLE".into()));
        if !m.contains_key("frame") {
            self.report(invalid(&p("frame"), "missing"));
        }
        let sized = !cable || m.contains_key("height");
        if !m.contains_key("size") && sized {
            let message = match cable {
                true => "missing on a port with a height",
                false => "missing on a port that is not CABLE",
            };
            self.report(invalid(&p("size"), message));
        }
        let when = m
            .get("when")
            .map(|w| self.expr(Some(w), &p("when"), &Type::Boolean));
        let mut members = Vec::new();
        for (k, v) in utf16_order(m) {
            let want = match k.as_str() {
                "frame" => {
                    if let Some(f) = self.frame(v, &p(k)) {
                        members.push((k.clone(), PortMember::Frame(f)));
                    }
                    continue;
                }
                "voltage" | "voltageType" | "phases" | "crossSection" if !cable => {
                    self.report(invalid(&p(k), "only on a CABLE port"));
                    continue;
                }
                "code" | "nominalSize" | "voltageType" => Some(Type::String),
                "size" | "height" => Some(length()),
                "voltage" => Some(Type::Quantity(dimension(VOLTAGE))),
                "phases" => Some(Type::Integer),
                "crossSection" => Some(Type::Quantity(dimension(AREA))),
                // A list of URIs: every element must type as a string, checked below. Whether
                // each is a URI is not checked in v1.0 (Annex C item 199).
                "connectionTypes" => None,
                _ => continue,
            };
            // An object that is neither an expression nor has these members is one bad expression.
            let (expr, when, pointer) = match v {
                Value::Object(g)
                    if !self.expression(v)
                        && (g.contains_key("expr") || g.contains_key("when")) =>
                {
                    // One without either member is that error first.
                    if k == "size" && sized && g.contains_key("expr") && g.contains_key("when") {
                        self.report(invalid(&p(k), "a size that is required has no when"));
                        continue;
                    }
                    self.only(g, &["expr", "when"], &p(k));
                    let when = self.expr(g.get("when"), &format!("{}/when", p(k)), &Type::Boolean);
                    (g.get("expr"), Some(when), format!("{}/expr", p(k)))
                }
                v => (Some(v), None, p(k)),
            };
            let node = self.typed_at(expr, &p(k), &pointer, want.as_ref(), true);
            let (Some(node), Some(when)) = (node, present(when)) else {
                continue;
            };
            if k == "connectionTypes" {
                let strings = typecheck(&node, &self.env).ok().flatten().is_some_and(
                    |t| matches!(&t.ty, Type::List(items) if items.iter().all(|i| *i == Type::String)),
                );
                if !strings {
                    let message = "not a list of strings";
                    self.report(expr_error(&p(k), Error::new(ErrorCode::Type, message)));
                    continue;
                }
            }
            // A literal is tested here; a computed value, and any `phases`, at evaluation. A literal
            // outside a closed set is `load`, as in `domain`.
            if let NodeKind::Lit(lit) = &node.kind {
                let fault = match port_fault(k, &Val::from_lit(lit)) {
                    Some("portSize") => Some(("portSize", "not above zero")),
                    Some("portVoltageType") => Some(("load", "not AC, DC or ACDC")),
                    _ => None,
                };
                if let Some((code, message)) = fault {
                    self.report(LoadError::Invalid {
                        code,
                        message: message.into(),
                        source: SourceSpan::of(pointer, node.span),
                        path: p(k),
                    });
                    continue;
                }
            }
            members.push((k.clone(), PortMember::Value { node, when }));
        }
        self.weight = self.weight.max(weight + cost::LEAST);
        Some(Port {
            id: id.to_string(),
            path: format!("#{path}"),
            when: present(when)?,
            labels,
            members,
        })
    }
}

pub(crate) trait Member {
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
    match &node.kind {
        // A context field as `host.thickness`.
        NodeKind::Ref(path) => {
            out.insert(match path.get(1) {
                Some(field) => crate::expr::field_name(&path[0], field),
                None => path[0].clone(),
            });
        }
        NodeKind::Call { args, .. } | NodeKind::List(args) => {
            args.iter().for_each(|a| refs(a, out))
        }
        NodeKind::Get(inner, _) => refs(inner, out),
        NodeKind::Lambda(var, inner) => {
            let mut body = BTreeSet::new();
            refs(inner, &mut body);
            body.remove(var);
            out.extend(body);
        }
        NodeKind::Lit(_) => {}
    }
}

/// An instance-scoped input or a context (`handedness`) that `node` reads, directly or through
/// derived values. Each derived value is visited once.
fn instance_read(
    node: &Node,
    inputs: &BTreeMap<String, Input>,
    derived: &BTreeMap<String, Derived>,
    contexts: &BTreeMap<String, context::Declared>,
) -> Option<String> {
    let mut names = BTreeSet::new();
    refs(node, &mut names);
    let mut stack: Vec<String> = names.into_iter().collect();
    let mut seen = BTreeSet::new();
    while let Some(name) = stack.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let context = name.split('.').next().unwrap_or_default();
        if name == "handedness"
            || contexts.contains_key(context)
            || inputs.get(&name).is_some_and(|i| i.instance)
        {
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

/// The first of the definition's own solids that mixes split and unsplit in its record-set key,
/// as a load error at that solid (`spec/hashes-records.md`, Material partition; Annex C item 47).
/// A key's own solids are those of its entries, in `representations` order and depth first in
/// document order, through `group`, `switch` and `repeat`; a `use` adds none of them, since a
/// mix it merges in is the evaluation error `mixedPartition`. Only drawn solids count: an operand,
/// an op with `emit: false` and what either holds do not (Annex C item 129, ruled 2026-12-22). An op
/// that failed to load, and what it holds, is skipped. One that only a `place` or `mirror` names counts
/// where that draws it.
fn mixed_solids(graph: &[Option<Op>], entries: &[Entry]) -> Option<LoadError> {
    let mut split_of: BTreeMap<&str, bool> = BTreeMap::new();
    for entry in entries {
        let mut stack: Vec<usize> = entry.ops.iter().rev().copied().collect();
        // Those that a `place` or `mirror` draws, each walked once.
        let mut placed: BTreeSet<usize> = BTreeSet::new();
        while let Some(slot) = stack.pop() {
            let Some(op) = &graph[slot] else { continue };
            let held: &[usize] = match &op.kind {
                _ if op.fate != Fate::Drawn && !placed.contains(&slot) => &[],
                OpKind::Solid { material, .. } => {
                    let split = material.is_some();
                    if *split_of.entry(&entry.key).or_insert(split) != split {
                        let path = op.path.trim_start_matches('#');
                        return Some(invalid(
                            path,
                            "split and unsplit solids in one representation",
                        ));
                    }
                    &[]
                }
                OpKind::Group(ops) => ops,
                OpKind::Repeat { body, .. } => body,
                OpKind::Switch { cases, .. } => {
                    stack.extend(cases.values().rev().flat_map(|ops| ops.iter().rev()));
                    &[]
                }
                OpKind::Place { of, .. } => {
                    let new = of.iter().rev().map(|drawn| drawn.op);
                    stack.extend(new.filter(|&op| placed.insert(op)));
                    &[]
                }
                OpKind::Use { .. } | OpKind::Element(_) => &[],
            };
            stack.extend(held.iter().rev());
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

/// A cycle among derived values is a load error (step 3), reported at the derived value whose
/// read closes it: one error per back edge of the depth-first walk, so every cyclic document
/// fails, though a cycle that shares its back edge with another gets no error of its own. The
/// derived values, each after those it reads, are returned.
/// An iterative depth-first walk with a visited set: it visits each derived value once, so it
/// ends on any input.
fn acyclic(derived: &BTreeMap<String, Derived>, errors: &mut Found) -> Vec<String> {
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
                    if chain.insert(to.as_str()) {
                        stack.push((to.as_str(), 0));
                    } else {
                        errors.push(invalid(
                            &derived[name].path,
                            format!("a cycle through {to:?}"),
                        ));
                    }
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
    order
}
