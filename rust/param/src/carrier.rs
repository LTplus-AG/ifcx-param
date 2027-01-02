// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The IFCX carrier as value resolution reads it (`spec/value-resolution.md`, Terms and
//! Composition): nodes with their own attributes and `inherits` edges, composed.
//!
//! [`Composition::new`] composes an occurrence and its type node, the node its `*Type` edge
//! targets; [`Composition::pin`] reads the composed `ifcxparam::ref`, which names the definition
//! to load. [`crate::definition::Definition::evaluate_node`] then resolves the occurrence's
//! values against that definition and evaluates it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::definition::{token, Failure, LoadErrors};
use crate::jcs::Value;
use crate::schema::pattern;

/// The key that pins an object's definition.
pub const REF: &str = "ifcxparam::ref";
/// The key that names the row a writer expanded into a type node.
pub const ROW: &str = "ifcxparam::row";
/// The key that pins a type node's catalog package.
pub const CATALOG: &str = "ifcxparam::catalog";
/// The prefix of every key of ours.
const PREFIX: &str = "ifcxparam::";
/// The prefixes of the value and slot keys.
const VALUE: &str = "ifcxparam::value::";
const SLOT: &str = "ifcxparam::slot::";
/// The key of the IFC attributes a node evaluates to.
pub(crate) const IFC: &str = "ifcxparam::ifc";
/// The key a type node's name is stored under, the row id of one written from a row.
pub(crate) const TYPE_NAME: &str = "bsi::ifc::prop::TypeName";

/// `limitInherits`: how many `inherits` edges deep a composition goes.
pub(crate) const MAX_DEPTH: usize = 8;

/// A node: its own attributes after layer composition, and its `inherits` edges, each an edge
/// name mapped to the path of the node it targets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    /// Its own attributes.
    pub attributes: BTreeMap<String, Value>,
    /// Its `inherits` edges.
    pub inherits: BTreeMap<String, String>,
}

/// A diagnostic value resolution reports on a node (`spec/evaluation.md`, Diagnostics).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct NodeError {
    /// `validation`, or `evaluation` for a value test at step 4.
    pub kind: &'static str,
    /// The registry code.
    pub code: &'static str,
    /// For a value test at step 4, `#/inputs/<id>`, and for `rowNoMatch` `#/tables/<name>`.
    pub path: Option<String>,
    /// The path of the node that holds the key as an own attribute.
    pub node: String,
    /// The key.
    pub attribute: String,
    /// JSON Pointer within the key's value: to the failing member of a stored slot value, or for
    /// `catalogField` to the member that differs, which may be missing.
    pub pointer: Option<String>,
    /// For `rowNoMatch`, when `node` does not hold every value the table compares: the node that
    /// supplies the first of the others, and its key.
    pub inherited: Option<(String, String)>,
    /// For `rowMismatch`, the first row by id that has the values, when one has.
    pub row: Option<String>,
}

impl NodeError {
    pub(crate) fn validation(code: &'static str, node: &str, attribute: &str) -> Self {
        NodeError {
            kind: "validation",
            code,
            path: None,
            node: node.to_string(),
            attribute: attribute.to_string(),
            pointer: None,
            inherited: None,
            row: None,
        }
    }
}

/// Why an occurrence did not evaluate.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum NodeFailure {
    /// Value resolution found these validation errors, in no particular order: the instance is
    /// not evaluable.
    NotEvaluable(Vec<NodeError>),
    /// A value an own key of the occurrence holds failed its value test at step 4.
    Value(Box<NodeError>),
    /// The catalog package the type node pins did not load: the instance is not evaluable.
    Catalog(CatalogError),
    /// Evaluation failed.
    Evaluation(Failure),
    /// The composition pins another definition, or another version, than the one asked to
    /// resolve it: this pin.
    OtherDefinition(String),
}

/// Why the catalog package a type node pins did not load (`spec/evaluation.md`, Data packages).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct CatalogError {
    /// The path of the node that holds the pin, [`CATALOG`], as an own attribute.
    pub node: String,
    /// Its load errors, one list for every occurrence of the type node. The pointer is into the
    /// package, and a package that is `unresolved` or `pinMismatch` has none.
    pub errors: Arc<LoadErrors>,
}

impl std::fmt::Display for NodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} on {} {}", self.code, self.node, self.attribute)?;
        if let Some(pointer) = &self.pointer {
            write!(f, " at {pointer}")?;
        }
        if let Some(row) = &self.row {
            write!(f, ": the values are those of row {row}")?;
        }
        if self.code == "notNfc" {
            write!(f, ": {}", crate::expr::NOT_NFC)?;
        }
        match &self.inherited {
            Some((node, key)) => write!(f, ", with {key} from {node}"),
            None => Ok(()),
        }
    }
}

impl std::fmt::Display for NodeFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotEvaluable(errors) => {
                f.write_str("not evaluable:")?;
                errors.iter().try_for_each(|e| write!(f, " {e};"))
            }
            Self::Value(e) => write!(f, "{e}, at {}", e.path.as_deref().unwrap_or("")),
            Self::Catalog(CatalogError { node, errors }) => {
                write!(f, "the catalog package of {node} does not load:")?;
                errors.iter().try_for_each(|e| write!(f, " {e};"))
            }
            Self::Evaluation(failure) => failure.fmt(f),
            Self::OtherDefinition(pin) => write!(f, "the composition pins {pin}"),
        }
    }
}

impl std::error::Error for NodeFailure {}

/// Why [`Composition::new`] composed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CompositionError {
    /// No node in the occurrence's composition holds `ifcxparam::ref`, so it is outside value
    /// resolution.
    Outside,
    /// The `inherits` edges break a rule (`spec/value-resolution.md`, Composition): these
    /// validation errors, by code and node. The instance is not evaluable, and nothing of it
    /// resolves.
    Invalid(Vec<EdgeError>),
}

/// A validation error of a node's `inherits` edges. Its diagnostic has `kind`, `code` and `node`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub struct EdgeError {
    /// The registry code: `inheritsMissing`, `typeAmbiguous` or `limitInherits`.
    pub code: &'static str,
    /// The path of the node that has the edges; for `limitInherits` of the occurrence.
    pub node: String,
    /// The first edge by name that names no node, or the second `*Type` edge. `None` for
    /// `limitInherits`.
    pub edge: Option<String>,
}

impl std::fmt::Display for EdgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} on {}", self.code, self.node)?;
        match (self.code, &self.edge) {
            ("inheritsMissing", Some(edge)) => write!(f, ": the edge {edge} names no node"),
            (_, Some(edge)) => write!(f, ": {edge} is a second *Type edge"),
            (_, None) => write!(f, ": inherits edges go more than {MAX_DEPTH} deep"),
        }
    }
}

impl std::error::Error for EdgeError {}

/// A stored material whose `ref` names no node (`spec/value-resolution.md`, Material nodes): a
/// warning, which has no registry code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub struct MissingMaterial {
    /// The path of the node that holds the key as an own attribute.
    pub node: String,
    /// The value or slot key.
    pub attribute: String,
    /// For a material in a slot value, the JSON Pointer to it within the key's value.
    pub pointer: Option<String>,
    /// The `ref`, the path that names no node.
    pub material: String,
}

impl std::fmt::Display for MissingMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} on {}", self.attribute, self.node)?;
        if let Some(pointer) = &self.pointer {
            write!(f, " at {pointer}")?;
        }
        write!(f, ": no node {} for the material", self.material)
    }
}

/// The stored materials whose `ref` names none of `nodes`, sorted, one for each key that holds one,
/// however many nodes inherit it. `nodes` are those of all layers the reader opens, composed: in one
/// layer alone a missing node may be in another. None of them changes how an occurrence evaluates.
pub fn missing_materials(nodes: &BTreeMap<String, Node>) -> Vec<MissingMaterial> {
    let mut missing = Vec::new();
    for (path, node) in nodes {
        for (key, value) in &node.attributes {
            let mut report = |pointer: Option<String>, material: &str| {
                if !nodes.contains_key(material) {
                    missing.push(MissingMaterial {
                        node: path.clone(),
                        attribute: key.clone(),
                        pointer,
                        material: material.to_string(),
                    });
                }
            };
            if key.starts_with(VALUE) {
                if let Some(material) = material_ref(value) {
                    report(None, material);
                }
            } else if key.starts_with(SLOT) {
                // A slot value's `values` may hold slot values.
                let mut slots = vec![(String::new(), value)];
                while let Some((at, slot)) = slots.pop() {
                    let Value::Object(slot) = slot else { continue };
                    let Some(Value::Object(values)) = slot.get("values") else {
                        continue;
                    };
                    for (id, value) in values {
                        let at = format!("{at}/values/{}", token(id));
                        match material_ref(value) {
                            Some(material) => report(Some(at), material),
                            None => slots.push((at, value)),
                        }
                    }
                }
            }
        }
    }
    missing.sort();
    missing
}

/// The path of a material in stored form, an object whose one member `ref` is a string.
fn material_ref(v: &Value) -> Option<&str> {
    match v {
        Value::Object(m) if m.len() == 1 => match m.get("ref") {
            Some(Value::String(path)) => Some(path),
            _ => None,
        },
        _ => None,
    }
}

impl std::fmt::Display for CompositionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Outside => f.write_str("no node in the composition holds ifcxparam::ref"),
            Self::Invalid(errors) => {
                f.write_str("not evaluable:")?;
                errors.iter().try_for_each(|e| write!(f, " {e};"))
            }
        }
    }
}

impl std::error::Error for CompositionError {}

/// A node composed through its `inherits` edges.
#[derive(Debug, Clone, Default)]
pub(crate) struct Composed<'n> {
    /// The layer writer borrows table properties directly from a type
    /// node with no parents. All other reads use the composed map.
    direct: Option<&'n BTreeMap<String, Value>>,
    /// Its own attributes.
    pub(crate) own: BTreeMap<&'n str, &'n Value>,
    /// The inherited attributes with the own ones over them, a conflicted key left out.
    pub(crate) attrs: BTreeMap<&'n str, &'n Value>,
    /// The node that holds each key of `attrs` as an own attribute.
    pub(crate) holder: BTreeMap<&'n str, &'n str>,
    /// Each node of the composition, this one included, and a key two of its edges supply.
    pub(crate) conflicts: Conflicts<'n>,
}

impl<'n> Composed<'n> {
    pub(crate) fn property(&self, key: &str) -> Option<&'n Value> {
        match self.direct {
            Some(attrs) => attrs.get(key),
            None => self.attrs.get(key).copied(),
        }
    }
}

/// A set of keys of a composition, as the places of its keys among all keys, sorted: 64 places to a word, and
/// only the words that are not zero, each after its number. So a set takes at most 16 bytes for each of its keys,
/// however many keys the composition has.
type Keys = [(usize, u64)];

/// A set of keys that grows, by the number of the word.
type Growing = BTreeMap<usize, u64>;

/// Calls `f` with the place of each key in `set`, in key order.
fn each_key(set: impl IntoIterator<Item = (usize, u64)>, mut f: impl FnMut(usize)) {
    for (i, mut word) in set {
        while word != 0 {
            f(i * 64 + word.trailing_zeros() as usize);
            word &= word - 1;
        }
    }
}

/// Whether `set` has the key at place `i`.
fn has(set: &Keys, i: usize) -> bool {
    let at = set.binary_search_by_key(&(i / 64), |(n, _)| *n);
    at.is_ok_and(|at| set[at].1 >> (i % 64) & 1 == 1)
}

/// The nodes of a composition and the keys two edges of each supply.
#[derive(Debug, Clone, Default)]
pub(crate) struct Conflicts<'n> {
    /// Every key of the composition, sorted.
    keys: Arc<Vec<&'n str>>,
    nodes: BTreeMap<&'n str, Arc<Keys>>,
}

impl<'n> Conflicts<'n> {
    /// Each node and key where `wanted` holds of the key, sorted.
    pub(crate) fn among(&self, wanted: impl Fn(&str) -> bool) -> Vec<(&'n str, &'n str)> {
        let mut out = Vec::new();
        if self.nodes.is_empty() {
            return out;
        }
        let mut mask = vec![0; self.keys.len().div_ceil(64)];
        for (i, _) in self.keys.iter().enumerate().filter(|(_, k)| wanted(k)) {
            mask[i / 64] |= 1 << (i % 64);
        }
        for (node, twice) in &self.nodes {
            let found = twice.iter().map(|(i, word)| (*i, word & mask[*i]));
            each_key(found, |i| out.push((*node, self.keys[i])));
        }
        out
    }

    /// The keys of all nodes.
    pub(crate) fn keys(&self) -> BTreeSet<&'n str> {
        let mut all = Growing::new();
        for (i, word) in self.nodes.values().flat_map(|twice| twice.iter()) {
            *all.entry(*i).or_default() |= word;
        }
        let mut out = BTreeSet::new();
        each_key(all, |i| {
            out.insert(self.keys[i]);
        });
        out
    }
}

/// An occurrence's composition, and its type node's.
#[derive(Debug, Clone)]
pub struct Composition<'n> {
    pub(crate) instance: &'n str,
    pub(crate) occurrence: Composed<'n>,
    /// The type node's path and composition, when the occurrence has a `*Type` edge.
    pub(crate) type_node: Option<(&'n str, Composed<'n>)>,
    /// Whether another edge of the occurrence supplies a `TypeName` that differs from the type
    /// node's.
    pub(crate) other_name: bool,
}

/// Composes the node at `path` among `nodes`, whatever it is. `None` for one that is not among them or
/// whose edges go too deep.
#[cfg(all(test, feature = "layer"))]
pub(crate) fn composed<'n>(
    nodes: &'n BTreeMap<String, Node>,
    path: &'n str,
) -> Option<Composed<'n>> {
    nodes.get(path)?;
    let composer = Composer::of(nodes, path, false).ok()?;
    Some(composer.composed(path))
}

impl<'n> Composition<'n> {
    /// Composes the occurrence at `instance` among `nodes`, and the node its `*Type` edge targets.
    pub fn new(
        nodes: &'n BTreeMap<String, Node>,
        instance: &'n str,
    ) -> Result<Self, CompositionError> {
        Self::build(nodes, instance, false)
    }

    /// Value resolution reads carrier keys, TypeName and the properties
    /// of a named row. Generated types have no parents, so the row check
    /// can borrow those properties. A supplied type with an inherited
    /// row or properties needs the full composition for their origins.
    #[cfg(feature = "layer")]
    pub(crate) fn for_layer(
        nodes: &'n BTreeMap<String, Node>,
        instance: &'n str,
    ) -> Result<Self, CompositionError> {
        let mut result = Self::build(nodes, instance, true)?;
        if let Some((name, ty)) = &mut result.type_node {
            let node = &nodes[*name];
            if node.inherits.is_empty() {
                ty.direct = Some(&node.attributes);
            } else if ty.attrs.contains_key(ROW) {
                return Self::new(nodes, instance);
            }
        }
        Ok(result)
    }

    fn build(
        nodes: &'n BTreeMap<String, Node>,
        instance: &'n str,
        narrow: bool,
    ) -> Result<Self, CompositionError> {
        let Some(node) = nodes.get(instance) else {
            return Err(CompositionError::Outside);
        };
        let Ok(composer) = Composer::of(nodes, instance, narrow) else {
            return Err(match near(nodes, instance) {
                true => CompositionError::Invalid(vec![EdgeError {
                    code: "limitInherits",
                    node: instance.to_string(),
                    edge: None,
                }]),
                false => CompositionError::Outside,
            });
        };
        let edges = &node.inherits;
        let mut types = edges.iter().filter(|(edge, _)| edge.ends_with("Type"));
        let target = types.next().map(|(_, target)| target.as_str());
        let error = |code, node: &str, edge: &str| EdgeError {
            code,
            node: node.to_string(),
            edge: Some(edge.to_string()),
        };
        let mut errors: Vec<EdgeError> = (composer.missing.iter())
            .map(|(node, edge)| error("inheritsMissing", node, edge))
            .collect();
        errors.extend(
            types
                .next()
                .map(|(e, _)| error("typeAmbiguous", instance, e)),
        );
        // A missing node may be the one with the `ref`.
        let within = match composer.missing.is_empty() {
            true => composer.supplies(instance, |k| k == REF),
            false => composer.supplies(instance, |k| k.starts_with(PREFIX)),
        };
        if !within {
            return Err(CompositionError::Outside);
        }
        if !errors.is_empty() {
            return Err(CompositionError::Invalid(errors));
        }
        let type_name = |node: &str| composer.done[node].type_name;
        let other_name = target.and_then(type_name).is_some_and(|name| {
            let mut names = edges.values().filter_map(|n| type_name(n.as_str()));
            names.any(|other| other != name)
        });
        let type_node = target.map(|t| (t, composer.composed(t)));
        let occurrence = composer.composed(instance);
        Ok(Composition {
            instance,
            occurrence,
            type_node,
            other_name,
        })
    }

    /// The `<id>@<version>` the composed `ifcxparam::ref` pins. Without a well-formed one, value
    /// resolution stops with the `inheritsConflict` of each `ref` conflict, and `valueType` on
    /// the node that holds the `ref` when there is one and no `ref` conflict names it.
    pub fn pin(&self) -> Result<&'n str, Vec<NodeError>> {
        let occ = &self.occurrence;
        let reference = occ.attrs.get(REF).copied();
        if let Some(pin) = reference.and_then(pinned) {
            return Ok(pin);
        }
        let conflicts = occ.conflicts.among(|k| k == REF);
        let conflicts: Vec<&str> = conflicts.into_iter().map(|(node, _)| node).collect();
        let mut errors: Vec<NodeError> = conflicts
            .iter()
            .map(|node| NodeError::validation("inheritsConflict", node, REF))
            .collect();
        if let Some(holder) = occ.holder.get(REF) {
            if !conflicts.contains(holder) {
                errors.push(NodeError::validation("valueType", holder, REF));
            }
        }
        Err(errors)
    }
}

/// The pin of a well-formed `ifcxparam::ref`: `{definition, digest}`, a pin and a document
/// digest, and no other member.
pub(crate) fn pinned(v: &Value) -> Option<&str> {
    let Value::Object(m) = v else { return None };
    match (m.get("definition"), m.get("digest")) {
        (Some(Value::String(d)), Some(Value::String(g)))
            if m.len() == 2 && pattern::pin(d) && pattern::digest(g) =>
        {
            Some(d)
        }
        _ => None,
    }
}

/// The `package` and `digest` a well-formed `ifcxparam::catalog` pins, or `None` when it has
/// neither: an object with both, a pin and a document digest, or without either. `Err` for any
/// other value.
pub(crate) fn catalog_pin(v: &Value) -> Result<Option<(&str, &str)>, ()> {
    let Value::Object(m) = v else { return Err(()) };
    match (m.get("package"), m.get("digest")) {
        (None, None) => Ok(None),
        (Some(Value::String(p)), Some(Value::String(g)))
            if pattern::pin(p) && pattern::digest(g) =>
        {
            Ok(Some((p, g)))
        }
        _ => Err(()),
    }
}

/// The composition goes more than [`MAX_DEPTH`] edges deep.
struct TooDeep;

/// A node that is composed: which keys it has, and not yet from where.
struct Done<'n> {
    /// The keys of its composed node, shared with the node it inherits them all from.
    attrs: Arc<Keys>,
    /// The keys two of its edges supply, when there are any.
    twice: Option<Arc<Keys>>,
    /// Its composed `TypeName`.
    type_name: Option<&'n Value>,
}

/// Composes each node once, however many edges reach it.
///
/// With N nodes and E edges in reach, A own attributes on them, and S the keys that each edge supplies, summed over
/// the edges:
/// - Time is O((N + E + A + S) log (N + A)), and S counts a word once for up to 64 keys next to each other. An edge
///   that supplies nothing new to a node with no other keys costs no S, since the set is shared.
/// - Memory is O(N + A) and 16 bytes for each word of the sets that are not shared. A node has a set of its own only
///   when its own attributes or a second edge change the keys, and that set has at most a word for each of its keys.
///
/// So neither grows faster, for any shape, than writing each composed node out with all its keys. Nothing here may be
/// as wide as all keys for each node or edge; one such list for the whole composition is fine.
struct Composer<'n> {
    nodes: &'n BTreeMap<String, Node>,
    narrow: bool,
    /// How many edges deep the composition of each node in reach goes below it.
    heights: BTreeMap<&'n str, usize>,
    /// The nodes in reach, each after those it inherits.
    order: Vec<&'n str>,
    /// The first edge of each node that names a node not given.
    missing: BTreeMap<&'n str, &'n str>,
    /// Every key of the nodes in reach, sorted.
    keys: Arc<Vec<&'n str>>,
    /// The nodes of `order`, composed.
    done: BTreeMap<&'n str, Done<'n>>,
}

/// Range lookup skips unrelated attributes even when a node is shared
/// by every occurrence. The next code point after ':' is ';'.
fn attributes(node: &Node, narrow: bool) -> impl Iterator<Item = (&String, &Value)> {
    use std::ops::Bound::{Excluded, Included, Unbounded};
    let range = if narrow {
        (Included(PREFIX), Excluded("ifcxparam:;"))
    } else {
        (Unbounded, Unbounded)
    };
    let name = if narrow {
        node.attributes.get_key_value(TYPE_NAME)
    } else {
        None
    };
    let entries = node.attributes.range::<str, _>(range).chain(name);
    #[cfg(test)]
    let entries = entries.inspect(|_| tests::ATTRS.with(|n| n.set(n.get() + 1)));
    entries
}

impl<'n> Composer<'n> {
    /// Composes the node at `instance` and all it reaches. No attribute is read before the depth is known to be
    /// within the limit.
    fn of(
        nodes: &'n BTreeMap<String, Node>,
        instance: &'n str,
        narrow: bool,
    ) -> Result<Self, TooDeep> {
        let mut composer = Composer {
            nodes,
            narrow,
            heights: BTreeMap::new(),
            order: Vec::new(),
            missing: BTreeMap::new(),
            keys: Arc::default(),
            done: BTreeMap::new(),
        };
        composer.reach(instance, 0)?;
        let given = composer.order.iter().filter_map(|name| nodes.get(*name));
        let mut keys: Vec<&str> = given
            .flat_map(|node| attributes(node, narrow).map(|(key, _)| key.as_str()))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        composer.keys = Arc::new(keys);
        for i in 0..composer.order.len() {
            let name = composer.order[i];
            let done = composer.compose(name);
            composer.done.insert(name, done);
        }
        Ok(composer)
    }

    /// Puts the node at `name`, reached `depth` edges below the occurrence, and all below it into `order`.
    fn reach(&mut self, name: &'n str, depth: usize) -> Result<(), TooDeep> {
        if depth > MAX_DEPTH {
            return Err(TooDeep);
        }
        let height = match self.heights.get(name) {
            Some(height) => *height,
            None => self.reach_new(name, depth)?,
        };
        // A node reached again deeper than before: its composition may now go too deep.
        match depth + height > MAX_DEPTH {
            true => Err(TooDeep),
            false => Ok(()),
        }
    }

    /// The same for a node not in `order` yet, and gives its height.
    fn reach_new(&mut self, name: &'n str, depth: usize) -> Result<usize, TooDeep> {
        let mut height = 0;
        let node = self.nodes.get(name);
        for (edge, target) in node.iter().flat_map(|node| &node.inherits) {
            self.reach(target, depth + 1)?;
            if !self.nodes.contains_key(target) {
                self.missing.entry(name).or_insert(edge);
            }
            height = height.max(1 + self.heights[target.as_str()]);
        }
        self.heights.insert(name, height);
        self.order.push(name);
        Ok(height)
    }

    /// Composes the node at `name`, whose targets are all in `done`. One that is not given composes to nothing.
    fn compose(&self, name: &str) -> Done<'n> {
        let mut attrs: Arc<Keys> = Arc::new([]);
        // The keys once they are not those of one target.
        let mut all: Option<Growing> = None;
        // Keys two edges supply: read from neither.
        let mut twice = Growing::new();
        let mut type_name = None;
        let node = self.nodes.get(name);
        // A second edge to one target conflicts on every key that
        // target supplies. A third cannot remove or restore any key.
        let mut counts = BTreeMap::new();
        for target in node.iter().flat_map(|node| node.inherits.values()) {
            let count = counts.entry(target).or_insert(0);
            if *count == 2 {
                continue;
            }
            *count += 1;
            let sub = &self.done[target.as_str()];
            type_name = type_name.or(sub.type_name);
            if all.is_none() && attrs.is_empty() {
                attrs = sub.attrs.clone();
                continue;
            }
            if sub.attrs.is_empty() {
                continue;
            }
            let all = all.get_or_insert_with(|| attrs.iter().copied().collect());
            for (i, word) in sub.attrs.iter() {
                #[cfg(test)]
                tests::WORDS.with(|n| n.set(n.get() + 1));
                let held = all.entry(*i).or_default();
                if *held & word != 0 {
                    *twice.entry(*i).or_default() |= *held & word;
                }
                *held = (*held | word) & !twice.get(i).copied().unwrap_or(0);
            }
        }
        for i in node
            .iter()
            .flat_map(|node| attributes(node, self.narrow))
            .filter_map(|(k, _)| self.place(k))
        {
            if all.is_some() || !has(&attrs, i) {
                let all = all.get_or_insert_with(|| attrs.iter().copied().collect());
                *all.entry(i / 64).or_default() |= 1 << (i % 64);
            }
        }
        if let Some(all) = all {
            attrs = all.into_iter().filter(|(_, word)| *word != 0).collect();
        }
        type_name = type_name.filter(|_| self.place(TYPE_NAME).is_some_and(|i| has(&attrs, i)));
        if let Some(own) = node.and_then(|node| node.attributes.get(TYPE_NAME)) {
            type_name = Some(own);
        }
        Done {
            attrs,
            twice: (!twice.is_empty()).then(|| twice.into_iter().collect()),
            type_name,
        }
    }

    /// The place of `key` among the keys.
    fn place(&self, key: &str) -> Option<usize> {
        self.keys.binary_search(&key).ok()
    }

    /// Whether the node at `name`, whose composition is all of `done`, has a key where `wanted` holds,
    /// one that two edges supply included.
    fn supplies(&self, name: &str, wanted: impl Fn(&str) -> bool) -> bool {
        let mut all = Growing::new();
        let twice = self.done.values().filter_map(|done| done.twice.as_ref());
        for (i, word) in twice
            .chain([&self.done[name].attrs])
            .flat_map(|set| set.iter())
        {
            *all.entry(*i).or_default() |= word;
        }
        let mut found = false;
        each_key(all, |i| found = found || wanted(self.keys[i]));
        found
    }

    /// The composed node at `name`, one of `done`. Each key it inherits is followed down the one edge that
    /// supplies it, all keys at once.
    fn composed(&self, name: &'n str) -> Composed<'n> {
        let mut out = Composed::default();
        let node = self.nodes.get(name);
        out.own = node
            .iter()
            .flat_map(|node| attributes(node, self.narrow))
            .map(|(k, v)| (k.as_str(), v))
            .collect();
        // The keys still to find, by the node to look on next: each key at one node at a time.
        let start: Growing = self.done[name].attrs.iter().copied().collect();
        let mut open = BTreeMap::from([(name, start)]);
        for &name in self.order.iter().rev() {
            let Some(mut wanted) = open.remove(name) else {
                continue;
            };
            out.conflicts
                .nodes
                .extend(self.done[name].twice.clone().map(|twice| (name, twice)));
            let Some(node) = self.nodes.get(name) else {
                continue;
            };
            for (k, v) in attributes(node, self.narrow) {
                let Some(i) = self.place(k) else { continue };
                let Some(word) = wanted.get_mut(&(i / 64)) else {
                    continue;
                };
                if *word >> (i % 64) & 1 == 1 {
                    *word &= !(1 << (i % 64));
                    out.attrs.insert(k, v);
                    out.holder.insert(k, name);
                }
            }
            wanted.retain(|_, word| *word != 0);
            // Finding the source of a surviving key is a union. Each
            // target receives the same request on all of its edges.
            let mut seen = BTreeSet::new();
            for target in node.inherits.values() {
                if !seen.insert(target) {
                    continue;
                }
                let below = open.entry(target).or_default();
                if wanted.is_empty() {
                    continue;
                }
                for (i, held) in self.done[target.as_str()].attrs.iter() {
                    #[cfg(test)]
                    tests::WORDS.with(|n| n.set(n.get() + 1));
                    let found = wanted.get(i).map_or(0, |word| word & held);
                    if found != 0 {
                        *below.entry(*i).or_default() |= found;
                    }
                }
            }
        }
        out.conflicts.keys = self.keys.clone();
        out
    }
}

/// Whether a node at most [`MAX_DEPTH`] edges below `instance`, itself included, holds a key of ours.
fn near(nodes: &BTreeMap<String, Node>, instance: &str) -> bool {
    let mut seen = BTreeSet::from([instance]);
    let mut level = vec![instance];
    for _ in 0..=MAX_DEPTH {
        let found: Vec<&Node> = level.iter().filter_map(|name| nodes.get(*name)).collect();
        let mut keys = found.iter().flat_map(|node| node.attributes.keys());
        if keys.any(|k| k.starts_with(PREFIX)) {
            return true;
        }
        level = (found.iter().flat_map(|node| node.inherits.values()))
            .map(String::as_str)
            .filter(|target| seen.insert(target))
            .collect();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A composed node by the words of `spec/value-resolution.md`, Composition: every key of every node
    /// written out.
    #[derive(Clone, Default)]
    struct Plain<'n> {
        attrs: BTreeMap<&'n str, (&'n str, &'n Value)>,
        conflicts: BTreeSet<(&'n str, &'n str)>,
    }

    fn plain<'n>(
        nodes: &'n BTreeMap<String, Node>,
        name: &'n str,
        depth: usize,
    ) -> Option<Plain<'n>> {
        if depth > MAX_DEPTH {
            return None;
        }
        let (mut out, mut twice) = (Plain::default(), BTreeSet::new());
        let node = nodes.get(name);
        for target in node.iter().flat_map(|node| node.inherits.values()) {
            let sub = plain(nodes, target, depth + 1)?;
            out.conflicts.extend(sub.conflicts);
            for (k, v) in sub.attrs {
                if twice.contains(k) || out.attrs.remove(k).is_some() {
                    twice.insert(k);
                } else {
                    out.attrs.insert(k, v);
                }
            }
        }
        out.conflicts.extend(twice.into_iter().map(|k| (name, k)));
        let own = node.iter().flat_map(|node| &node.attributes);
        out.attrs.extend(own.map(|(k, v)| (k.as_str(), (name, v))));
        Some(out)
    }

    thread_local! {
        pub(super) static ATTRS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        pub(super) static WORDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    #[cfg(feature = "layer")]
    #[test]
    fn occurrence_reads_only_carrier_keys_and_requested_properties() {
        for size in [16, 32] {
            for edge in ["base", "wallType"] {
                let mut base = Node::default();
                base.attributes.insert(REF.into(), Value::Null);
                base.attributes.insert(TYPE_NAME.into(), Value::Bool(true));
                for i in 0..size {
                    base.attributes
                        .insert(format!("k{i}"), Value::Number(i as f64));
                }
                let mut nodes = BTreeMap::from([("base".to_string(), base)]);
                for i in 0..size {
                    let mut node = Node::default();
                    node.inherits.insert(edge.to_string(), "base".into());
                    nodes.insert(i.to_string(), node);
                }
                ATTRS.with(|n| n.set(0));
                for i in 0..size {
                    let path = i.to_string();
                    let result = Composition::for_layer(&nodes, &path).unwrap();
                    assert_eq!(result.occurrence.attrs[REF], &Value::Null);
                    assert_eq!(result.occurrence.holder[TYPE_NAME], "base");
                    if let Some((_, ty)) = result.type_node {
                        assert_eq!(ty.property("k1"), Some(&Value::Number(1.0)));
                    }
                }
                assert!(ATTRS.with(std::cell::Cell::get) <= 10 * size);
            }
        }
    }

    #[cfg(feature = "layer")]
    #[test]
    fn a_row_on_an_inherited_type_keeps_the_property_holder() {
        let mut base = Node::default();
        base.attributes.insert(REF.into(), Value::Null);
        base.attributes
            .insert(ROW.into(), Value::String("r".into()));
        base.attributes.insert("prop".into(), Value::Bool(true));
        let mut ty = Node::default();
        ty.inherits.insert("base".into(), "base".into());
        let mut item = Node::default();
        item.inherits.insert("wallType".into(), "ty".into());
        let nodes = BTreeMap::from([
            ("base".into(), base),
            ("ty".into(), ty),
            ("item".into(), item),
        ]);
        let result = Composition::for_layer(&nodes, "item").unwrap();
        let (_, ty) = result.type_node.unwrap();
        assert_eq!(ty.property("prop"), Some(&Value::Bool(true)));
        assert_eq!(ty.holder["prop"], "base");
    }

    #[test]
    fn repeated_targets_supply_conflicts_once() {
        for size in [16, 32] {
            let mut root = Node::default();
            let mut base = Node::default();
            let mut other = Node::default();
            for i in 0..size {
                root.inherits.insert(format!("edge{i}"), "base".into());
            }
            root.inherits.insert("last".into(), "other".into());
            other.attributes.insert("extra".into(), Value::Null);
            for i in 0..64 * size {
                base.attributes.insert(format!("k{i}"), Value::Null);
            }
            root.attributes.insert("k0".into(), Value::Bool(true));
            let nodes = BTreeMap::from([
                ("root".into(), root),
                ("base".into(), base),
                ("other".into(), other),
            ]);
            WORDS.with(|n| n.set(0));
            let Ok(composer) = Composer::of(&nodes, "root", false) else {
                panic!("one level")
            };
            let result = composer.composed("root");
            assert_eq!(result.attrs.len(), 2);
            assert_eq!(result.attrs["k0"], &Value::Bool(true));
            assert_eq!(result.holder["extra"], "other");
            assert_eq!(result.conflicts.keys().len(), size * 64);
            assert!(WORDS.with(std::cell::Cell::get) <= 3 * (size + 1));
        }
    }

    /// Random graphs of up to 12 nodes, some with a missing node, a cycle or too many levels, and more keys
    /// than one word of a key set holds.
    #[test]
    fn a_composition_is_that_of_every_key_written_out() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let (mut composed, mut deep, mut conflicts) = (0, 0, 0);
        for round in 0..4000 {
            let (count, keys) = (2 + random(11), [3, 70, 200][round % 3]);
            let forward = random(4) > 0;
            let mut nodes = BTreeMap::new();
            for i in 0..count {
                let mut node = Node::default();
                for _ in 0..random(if keys == 3 { 3 } else { 40 }) {
                    let k = random(keys);
                    let key = if k == 0 {
                        TYPE_NAME.to_string()
                    } else {
                        format!("k{k}")
                    };
                    node.attributes.insert(key, Value::Number(random(3) as f64));
                }
                for e in 0..random(4) {
                    // Mostly to a later node, so that most graphs have no cycle; `n<count>` is missing.
                    let to = if forward {
                        i + 1 + random(count - i)
                    } else {
                        random(count + 1)
                    };
                    node.inherits.insert(format!("e{e}"), format!("n{to}"));
                }
                nodes.insert(format!("n{i}"), node);
            }
            let composer = Composer::of(&nodes, "n0", false);
            let Some(want) = plain(&nodes, "n0", 0) else {
                assert!(composer.is_err());
                deep += 1;
                continue;
            };
            let Ok(composer) = composer else {
                panic!("round {round}: too deep");
            };
            composed += 1;
            // Every node in reach is composed, and each is that of its own graph.
            for name in composer.order.clone() {
                let want = match name {
                    "n0" => want.clone(),
                    name => plain(&nodes, name, 0).unwrap(),
                };
                let got = composer.composed(name);
                let attrs: BTreeMap<_, _> = (got.attrs.iter())
                    .map(|(k, v)| (*k, (got.holder[k], *v)))
                    .collect();
                assert_eq!(attrs, want.attrs);
                assert_eq!(got.holder.len(), want.attrs.len());
                let all: Vec<_> = want.conflicts.iter().copied().collect();
                assert_eq!(got.conflicts.among(|_| true), all);
                assert_eq!(got.conflicts.keys(), all.iter().map(|(_, k)| *k).collect());
                let named = want.attrs.get(TYPE_NAME).map(|(_, v)| *v);
                assert_eq!(composer.done[name].type_name, named);
                conflicts += all.len();
            }
            for k in composer.keys.iter() {
                let held = want.attrs.contains_key(k) || want.conflicts.iter().any(|(_, c)| c == k);
                assert_eq!(composer.supplies("n0", |key| key == *k), held);
            }
        }
        assert!(composed > 1000 && deep > 100 && conflicts > 1000);
    }

    /// Guards that the layer composition matches the full composition on errors,
    /// carrier keys, type names, pins and row properties across random graphs.
    #[cfg(feature = "layer")]
    #[test]
    fn layer_composition_matches_full_composition_on_random_graphs() {
        fn keep(key: &str) -> bool {
            key.starts_with(PREFIX) || key == TYPE_NAME
        }

        fn kept<'n, T: Copy>(map: &BTreeMap<&'n str, T>) -> BTreeMap<&'n str, T> {
            map.iter()
                .filter(|(&k, _)| keep(k))
                .map(|(&k, &v)| (k, v))
                .collect()
        }

        fn check_composed(got: &Composed<'_>, want: &Composed<'_>, round: usize) {
            assert_eq!(kept(&got.attrs), kept(&want.attrs), "round {round}");
            assert_eq!(kept(&got.holder), kept(&want.holder), "round {round}");
            assert_eq!(
                got.conflicts.among(keep),
                want.conflicts.among(keep),
                "round {round}"
            );
            assert_eq!(kept(&got.own), kept(&want.own), "round {round}");
            for (&k, &v) in &got.own {
                assert_eq!(want.own.get(k), Some(&v), "round {round}");
            }
        }

        let valid_ref = Value::Object(BTreeMap::from([
            (
                "definition".to_string(),
                Value::String("example.org/part@1.0.0".into()),
            ),
            (
                "digest".to_string(),
                Value::String(format!("sha256-{}", "0".repeat(64))),
            ),
        ]));
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let mut ok_rounds = 0;
        let mut err_rounds = 0;
        let mut repeated_targets = 0;
        let mut null_values = 0;
        let mut conflicts = 0;
        let mut unrelated_attrs = 0;
        let mut plain_type_with_row = 0;
        let mut inherited_type_with_row = 0;
        let mut type_without_row = 0;
        let mut nodes_with_inherits = 0;
        let mut nodes_without_inherits = 0;
        let mut other_name_true = 0;
        let mut pin_ok = 0;
        let mut pin_err = 0;

        for round in 0..2000_usize {
            let count = 2 + random(8);
            let keys = if round % 5 == 0 { 70 } else { 12 };
            let forward = random(5) > 0;
            let missing_ok = random(6) == 0;
            let mut nodes = BTreeMap::new();
            for i in 0..count {
                let mut node = Node::default();
                for _ in 0..random(if keys == 12 { 10 } else { 30 }) {
                    let key = match random(keys) {
                        0 => REF.to_string(),
                        1 => ROW.to_string(),
                        2 => CATALOG.to_string(),
                        3 => TYPE_NAME.to_string(),
                        4 => "ifcxparam::value::a".to_string(),
                        5 => "ifcxparam::value::b".to_string(),
                        6 => "ifcxparam::slot::s".to_string(),
                        7 => "ifcxparam:;".to_string(),
                        8 => "prop0".to_string(),
                        9 => "prop1".to_string(),
                        10 => "prop2".to_string(),
                        11 => "other::attr".to_string(),
                        k if k % 2 == 0 => format!("ifcxparam::value::v{k}"),
                        k => format!("prop{k}"),
                    };
                    let value = if key == REF && random(2) == 0 {
                        valid_ref.clone()
                    } else {
                        match random(5) {
                            0 => Value::Null,
                            1 => Value::String("r".into()),
                            2 => Value::String("s".into()),
                            3 => Value::Number(0.0),
                            _ => Value::Number(1.0),
                        }
                    };
                    node.attributes.insert(key, value);
                }
                let edge_count = random(5);
                let mut prev: Option<u64> = None;
                for e in 0..edge_count {
                    let to = if let Some(last) = prev.filter(|_| random(3) == 0) {
                        last
                    } else if forward {
                        let remaining = count - i - 1 + u64::from(missing_ok);
                        if remaining == 0 {
                            break;
                        }
                        i + 1 + random(remaining)
                    } else {
                        random(count + u64::from(missing_ok))
                    };
                    prev = Some(to);
                    let edge = if i == 0 && e == 0 && random(4) > 0 {
                        "wallType".to_string()
                    } else if i == 0 && e > 0 && random(12) == 0 {
                        format!("t{e}Type")
                    } else {
                        format!("e{e}")
                    };
                    node.inherits.insert(edge, format!("n{to}"));
                }
                nodes.insert(format!("n{i}"), node);
            }

            let mut all_keys: BTreeSet<&str> = nodes
                .values()
                .flat_map(|node| node.attributes.keys().map(String::as_str))
                .collect();
            all_keys.insert("absent");

            match (
                Composition::for_layer(&nodes, "n0"),
                Composition::new(&nodes, "n0"),
            ) {
                (Err(got), Err(want)) => {
                    assert_eq!(got, want, "round {round}");
                    assert_eq!(got.to_string(), want.to_string(), "round {round}");
                    err_rounds += 1;
                }
                (Ok(got), Ok(want)) => {
                    ok_rounds += 1;
                    assert_eq!(got.instance, want.instance, "round {round}");
                    assert_eq!(got.other_name, want.other_name, "round {round}");
                    assert_eq!(got.pin(), want.pin(), "round {round}");
                    if got.other_name {
                        other_name_true += 1;
                    }
                    if got.pin().is_ok() {
                        pin_ok += 1;
                    } else {
                        pin_err += 1;
                    }
                    check_composed(&got.occurrence, &want.occurrence, round);
                    match (&got.type_node, &want.type_node) {
                        (Some((got_name, got_ty)), Some((want_name, want_ty))) => {
                            assert_eq!(got_name, want_name, "round {round}");
                            check_composed(got_ty, want_ty, round);
                            if want_ty.attrs.contains_key(ROW) {
                                let inherited_type = !nodes[*want_name].inherits.is_empty();
                                if inherited_type {
                                    inherited_type_with_row += 1;
                                } else {
                                    plain_type_with_row += 1;
                                }
                                for &key in &all_keys {
                                    assert_eq!(
                                        got_ty.property(key),
                                        want_ty.property(key),
                                        "round {round}"
                                    );
                                    let got_holder =
                                        got_ty.holder.get(key).copied().unwrap_or(*got_name);
                                    let want_holder =
                                        want_ty.holder.get(key).copied().unwrap_or(*want_name);
                                    assert_eq!(got_holder, want_holder, "round {round}");
                                    if inherited_type {
                                        assert_eq!(
                                            got_ty.holder.get(key),
                                            want_ty.holder.get(key),
                                            "round {round}"
                                        );
                                    }
                                }
                            } else {
                                type_without_row += 1;
                            }
                        }
                        (None, None) => {}
                        _ => panic!("round {round}: type node presence differed"),
                    }
                    let root = &nodes["n0"];
                    let unique_targets: BTreeSet<&str> =
                        root.inherits.values().map(String::as_str).collect();
                    if unique_targets.len() < root.inherits.len() {
                        repeated_targets += 1;
                    }
                    if root.inherits.is_empty() {
                        nodes_without_inherits += 1;
                    } else {
                        nodes_with_inherits += 1;
                    }
                    let has_null = got.occurrence.attrs.values().any(|v| **v == Value::Null)
                        || got
                            .type_node
                            .as_ref()
                            .is_some_and(|(_, ty)| ty.attrs.values().any(|v| **v == Value::Null));
                    if has_null {
                        null_values += 1;
                    }
                    conflicts += got.occurrence.conflicts.among(keep).len()
                        + got
                            .type_node
                            .as_ref()
                            .map_or(0, |(_, ty)| ty.conflicts.among(keep).len());
                    let has_unrelated = want.occurrence.attrs.keys().any(|&k| !keep(k))
                        || want
                            .type_node
                            .as_ref()
                            .is_some_and(|(_, ty)| ty.attrs.keys().any(|&k| !keep(k)));
                    if has_unrelated {
                        unrelated_attrs += 1;
                    }
                }
                (got, want) => panic!("round {round}: layer={got:?}, full={want:?}"),
            }
        }

        assert!(ok_rounds > 0);
        assert!(err_rounds > 0);
        assert!(repeated_targets > 0);
        assert!(null_values > 0);
        assert!(conflicts > 0);
        assert!(unrelated_attrs > 0);
        assert!(plain_type_with_row > 0);
        assert!(inherited_type_with_row > 0);
        assert!(type_without_row > 0);
        assert!(nodes_with_inherits > 0);
        assert!(nodes_without_inherits > 0);
        assert!(other_name_true > 0);
        assert!(pin_ok > 0);
        assert!(pin_err > 0);
    }
}
