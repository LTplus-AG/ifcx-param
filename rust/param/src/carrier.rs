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
const MAX_DEPTH: usize = 8;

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
    /// Its own attributes.
    pub(crate) own: BTreeMap<&'n str, &'n Value>,
    /// The inherited attributes with the own ones over them, a conflicted key left out.
    pub(crate) attrs: BTreeMap<&'n str, &'n Value>,
    /// The node that holds each key of `attrs` as an own attribute.
    pub(crate) holder: BTreeMap<&'n str, &'n str>,
    /// Each node of the composition, this one included, and a key two of its edges supply.
    pub(crate) conflicts: BTreeSet<(&'n str, &'n str)>,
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
#[cfg(feature = "layer")]
pub(crate) fn composed<'n>(
    nodes: &'n BTreeMap<String, Node>,
    path: &'n str,
) -> Option<Composed<'n>> {
    nodes.get(path)?;
    let mut composer = Composer {
        nodes,
        done: BTreeMap::new(),
        missing: BTreeMap::new(),
    };
    composer.compose(path, 0).ok()?;
    composer.done.remove(path).map(|(c, _)| c)
}

impl<'n> Composition<'n> {
    /// Composes the occurrence at `instance` among `nodes`, and the node its `*Type` edge targets.
    pub fn new(
        nodes: &'n BTreeMap<String, Node>,
        instance: &'n str,
    ) -> Result<Self, CompositionError> {
        let mut composer = Composer {
            nodes,
            done: BTreeMap::new(),
            missing: BTreeMap::new(),
        };
        let Some(node) = nodes.get(instance) else {
            return Err(CompositionError::Outside);
        };
        if composer.compose(instance, 0).is_err() {
            return Err(match near(nodes, instance) {
                true => CompositionError::Invalid(vec![EdgeError {
                    code: "limitInherits",
                    node: instance.to_string(),
                    edge: None,
                }]),
                false => CompositionError::Outside,
            });
        }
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
        let composed = &composer.done[instance].0;
        let mut keys = (composed.attrs.keys()).chain(composed.conflicts.iter().map(|(_, k)| k));
        // A missing node may be the one with the `ref`.
        let within = match composer.missing.is_empty() {
            true => keys.any(|k| *k == REF),
            false => keys.any(|k| k.starts_with(PREFIX)),
        };
        if !within {
            return Err(CompositionError::Outside);
        }
        if !errors.is_empty() {
            return Err(CompositionError::Invalid(errors));
        }
        let type_name = |node: &str| composer.done[node].0.attrs.get(TYPE_NAME).copied();
        let other_name = target.and_then(type_name).is_some_and(|name| {
            let mut names = edges.values().filter_map(|n| type_name(n.as_str()));
            names.any(|other| other != name)
        });
        // Distinct nodes: an edge from the occurrence to itself is a cycle, which goes too deep.
        let mut take = |name| {
            composer
                .done
                .remove(name)
                .map(|(c, _)| c)
                .unwrap_or_default()
        };
        let type_node = target.map(|t| (t, take(t)));
        let occurrence = take(instance);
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
        let conflicts: Vec<&str> = occ
            .conflicts
            .iter()
            .filter(|(_, k)| *k == REF)
            .map(|(node, _)| *node)
            .collect();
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

/// Composes each node once, however many edges reach it.
struct Composer<'n> {
    nodes: &'n BTreeMap<String, Node>,
    /// Each node composed so far, and how many edges deep its composition goes below it.
    done: BTreeMap<&'n str, (Composed<'n>, usize)>,
    /// The first edge of each node that names a node not given.
    missing: BTreeMap<&'n str, &'n str>,
}

impl<'n> Composer<'n> {
    /// Composes the node at `name`, reached `depth` edges below the occurrence, into `done`. One that
    /// is not given composes to nothing.
    fn compose(&mut self, name: &'n str, depth: usize) -> Result<(), TooDeep> {
        if depth > MAX_DEPTH {
            return Err(TooDeep);
        }
        let height = match self.done.get(name) {
            Some((_, height)) => *height,
            None => self.compose_new(name, depth)?,
        };
        // A node reached again deeper than before: its composition may now go too deep.
        match depth + height > MAX_DEPTH {
            true => Err(TooDeep),
            false => Ok(()),
        }
    }

    /// Composes the node at `name`, not composed yet, and gives its height.
    fn compose_new(&mut self, name: &'n str, depth: usize) -> Result<usize, TooDeep> {
        let mut out = Composed::default();
        let mut height = 0;
        // Keys two edges supply: read from neither.
        let mut twice = BTreeSet::new();
        let node = self.nodes.get(name);
        for (edge, target) in node.iter().flat_map(|node| &node.inherits) {
            self.compose(target, depth + 1)?;
            if !self.nodes.contains_key(target) {
                self.missing.entry(name).or_insert(edge);
            }
            let (sub, below) = &self.done[target.as_str()];
            height = height.max(1 + below);
            out.conflicts.extend(&sub.conflicts);
            for (&k, &v) in &sub.attrs {
                if twice.contains(k) || out.attrs.contains_key(k) {
                    twice.insert(k);
                    out.attrs.remove(k);
                    out.holder.remove(k);
                } else {
                    out.attrs.insert(k, v);
                    out.holder.insert(k, sub.holder[k]);
                }
            }
        }
        out.conflicts.extend(twice.into_iter().map(|k| (name, k)));
        for (k, v) in node.iter().flat_map(|node| &node.attributes) {
            out.own.insert(k, v);
            out.attrs.insert(k, v);
            out.holder.insert(k, name);
        }
        self.done.insert(name, (out, height));
        Ok(height)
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
