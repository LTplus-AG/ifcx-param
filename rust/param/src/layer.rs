// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Writes an IFCX layer: definitions, type nodes and occurrences with their baked geometry
//! (`docs/spec-sketch.md`, IFCX carrier).
//!
//! Unstable: behind the `layer` feature, off by default, outside the API snapshot, and free to change
//! in any release. The bindings and tools of this repository use it.
//!
//! [`write`] takes one JSON object:
//!
//! | Member | Value |
//! |---|---|
//! | `header` | `{id, dataVersion, author, timestamp}`, each a string. The crate reads no clock |
//! | `project` | the path of the project node, one of `nodes` |
//! | `bakeProfile` | `{representations, cutHeight?}`, `Body` and `Clearance` in v1.0. `["Body"]` when left out. `cutHeight` (1.1) is the height of a plan cut above the storey, in metres |
//! | `nodes` | the host's nodes `{path, attributes?, inherits?, children?}`, written as they are: the project, storeys, materials |
//! | `types` | type nodes `{path, ref, row?, package?, name?, values?, attributes?}` |
//! | `occurrences` | occurrences `{path, type or ref, values?, attributes?, inherits?, children?}` |
//! | `schemas` | the descriptor, by key, of each `bsi::`, `usd::` or publisher key the file uses, and of every property of a definition that a type node or an occurrence pins. The writer knows those it writes itself |
//!
//! `ref` and `package` are pins: `{definition, digest}` and `{package, digest}`. `type` is the path of
//! one of `types`. A type node without a `row` has a `name`. `values` go by input id, as
//! [`Document::type_nodes`] takes them. A material is `{ref}`, the path of one of
//! `nodes` that has a `bsi::ifc::material`, or `{uri}`, the URI in that attribute.
//!
//! An occurrence whose definition declares a host (1.1) is a child of it: of the node or the
//! occurrence that lists it in its `children`. Its host is evaluated before it.
//!
//! An opening is a child whose definition declares a void (1.1), an occurrence or one that its host generates. Once all are
//! evaluated, an occurrence with openings is written cut by their voids (`spec/cuts.md`, The cut), after the openings in
//! it, which can be hosts themselves: its stamp names the voids that are in the file. One that cannot be cut is written without a
//! result, with the marker of what failed; its own void is then in no file and cuts nothing. Where nothing cuts there is an
//! issue: at a plain node, at a host whose definition is of 1.0 or that draws no `Body`, and at a child that a cut host
//! draws as a node of its own.
//!
//! The file is written in one piece, in RFC 8785 form. It embeds every document and supplied mesh the
//! evaluation read, and imports nothing.

use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

#[cfg(test)]
use crate::carrier::composed;
use crate::carrier::{Composition, Node, NodeError, NodeFailure, IFC, REF, TYPE_NAME};
use crate::cut::{first_unfinished, CutError, CutHost, HostVoid};
use crate::definition::{
    input_key, utf16_cmp, utf16_order, write_geometry, Bake, BakeError, BakedChild, Catalogs, Cut,
    ElementChild, Evaluation, Failure, FileLimits, FileRun, FileStop, Given, HostNode, Instance,
    InstanceFailure, Member, Meshes, Resolve, Stamp, Surroundings,
};
use crate::document::{checks_json, report, Diagnostic, Document, Flex};
use crate::hash::{definition_key, digest, identity_uuid, inputs_hash};
use crate::identity::GeneratedChild;
use crate::jcs::{canonical_string, parse, write_string, write_value, Value};
use crate::kernel::{Kernel, Mesh};
use crate::schema::descriptor::published;

const CLASS: &str = "bsi::ifc::class";
const MATERIAL: &str = "bsi::ifc::material";
const XFORM: &str = "usd::xformop";
const DERIVED: &str = "ifcxparam::derived";
const STALE: &str = "ifcxparam::stale";
const DEFINITION: &str = "ifcxparam::definition";
const MESH: &str = "ifcxparam::mesh";
const BAKE_PROFILE: &str = "ifcxparam::bakeProfile";
/// What stands before the code in the URI of a class. The writer names IFC 4.3 for now; which release
/// it should name is open (Annex C item 200).
const CLASS_URI: &str = "https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/";
/// The `evaluator` of the derived records.
const EVALUATOR: &str = concat!("ifcx-param@", env!("CARGO_PKG_VERSION"));

type Attributes = BTreeMap<String, Value>;

/// A layer written.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Layer {
    /// The IFCX file, RFC 8785 JSON.
    pub json: String,
    /// The occurrences that have no result in it, each with why, the hosts and the children of hosts that openings do not
    /// cut (`spec/cuts.md`, Which host is cut, and when), and two warnings: for an occurrence
    /// that a value its type node leaves open makes another row than the one named, and for each part whose material is a default URI
    /// that its use site left as it is, whose baked node names no material (`spec/hashes-records.md`,
    /// H7). An occurrence that failed has the `ifcxparam::stale` marker, and a pending one, such as one
    /// whose boolean had no kernel, has none.
    pub issues: Vec<Issue>,
}

/// A diagnostic, and the node it is about.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Issue {
    /// The node's path; `None` for one on the input or the whole file.
    pub node: Option<String>,
    /// What is wrong. Without a kind and a code it is about the input given to [`write`], and its
    /// `pointer` is a JSON Pointer into that.
    pub diagnostic: Box<Diagnostic>,
}

impl Issue {
    /// [`Diagnostic::to_json`], with `node` beside `diagnostic` and `message`, and `pending: true` for
    /// an instance that was stopped.
    pub fn to_json(&self) -> Value {
        let mut out = match self.diagnostic.to_json() {
            Value::Object(m) => m,
            _ => BTreeMap::new(),
        };
        out.extend(self.node.as_ref().map(|n| ("node".to_string(), text(n))));
        if self.diagnostic.pending {
            out.insert("pending".to_string(), Value::Bool(true));
        }
        Value::Object(out)
    }

    fn input(at: &str, message: impl Into<String>) -> Self {
        let diagnostic = Diagnostic {
            pointer: Some(at.to_string()),
            ..Diagnostic::new(None, None, message.into())
        };
        Self {
            node: None,
            diagnostic: Box::new(diagnostic),
        }
    }

    fn node(path: &str, kind: &'static str, code: &'static str, message: String) -> Self {
        Self::on(path)(Diagnostic::new(Some(kind), Some(code), message))
    }

    fn plain(path: &str, message: String) -> Self {
        Self::on(path)(Diagnostic::new(None, None, message))
    }

    fn on(path: &str) -> impl Fn(Diagnostic) -> Self {
        let node = Some(path.to_string());
        move |diagnostic| Self {
            node: node.clone(),
            diagnostic: Box::new(diagnostic),
        }
    }

    /// A watchdog stopped the work before anything was evaluated.
    fn stopped() -> Self {
        let message = "pending: the work was stopped before an occurrence was evaluated";
        Self {
            node: None,
            diagnostic: Box::new(pending(message.to_string())),
        }
    }

    /// Whether the instance is not evaluable: its node is invalid or a document does not load.
    fn refuses(&self) -> bool {
        matches!(self.diagnostic.kind, Some("load" | "validation"))
    }
}

/// Evaluates and bakes the occurrences of `input` and writes the layer (see the
/// [module](self)). `resolver` finds the definitions and packages it pins, in canonical form, and the
/// supplied meshes. `kernel` is for booleans. `limits` are those of the file.
///
/// Fails, with nothing written, when the input is wrong, a document does not load, or a type node or an
/// occurrence is invalid, and when [`Resolve::exhausted`] stops the work before an occurrence is
/// evaluated. The occurrences are composed and evaluated one at a time, in the order of their paths, and the
/// host of one that reads it before it. One
/// whose evaluation fails or is stopped is written without a result and is one of [`Layer::issues`]: all of
/// it is written, its generated children included, or none (`spec/evaluation.md`, No partial writes).
pub fn write(
    input: &Value,
    resolver: &dyn Resolve,
    limits: FileLimits,
    kernel: &mut dyn Kernel,
) -> Result<Layer, Vec<Issue>> {
    let input = Input::read(input).map_err(one)?;
    let source = Source::new(resolver);
    let documents = load(&input, &source)?;
    let mut found = Vec::new();
    let openings = documents
        .values()
        .any(|d| d.document.definition().declares_voids());
    let parents = Parents::new(&input, openings);
    let mut writer = Writer::new(&input, &source);

    // The nodes the values are composed over, by path.
    let mut nodes: BTreeMap<String, Node> = BTreeMap::new();
    for node in &input.nodes {
        let own = Node {
            attributes: node.attributes.clone(),
            inherits: node.inherits.clone(),
        };
        add(&mut nodes, node.path, own, &mut found);
    }
    let catalogs = Catalogs::default();
    for ty in &input.types {
        match type_node(ty, &documents[&ty.pin], &writer, &source, &catalogs) {
            Ok(attributes) => {
                let inherits = BTreeMap::new();
                let node = Node {
                    attributes,
                    inherits,
                };
                add(&mut nodes, ty.path, node, &mut found);
            }
            Err(issues) => found.extend(issues),
        }
    }
    for occurrence in &input.occurrences {
        if source.exhausted() {
            return Err(one(Issue::stopped()));
        }
        let pin = input.pin(occurrence);
        match own_node(occurrence, pin, &documents[&pin], &writer, &nodes) {
            Ok(node) => add(&mut nodes, occurrence.path, node, &mut found),
            Err(issues) => found.extend(issues),
        }
    }
    if !found.is_empty() {
        return Err(found);
    }
    // What is wrong with the edges and the descriptors is known before anything is evaluated. A
    // composition is dropped before the next is made, here and below.
    found.extend(writer.undescribed(&nodes, &documents));
    let order = (parents.order(&input, &documents)).map_err(one)?;
    for occurrence in &order {
        if source.exhausted() {
            return Err(one(Issue::stopped()));
        }
        if let Err(e) = Composition::for_layer(&nodes, occurrence.path) {
            found.push(Issue::plain(occurrence.path, e.to_string()));
        }
    }
    if !found.is_empty() {
        return Err(found);
    }

    for node in &input.nodes {
        if node.path != input.project {
            let children = node.children.clone();
            (writer.node(node.path, &node.attributes, &node.inherits, children)).map_err(one)?;
        }
    }
    for ty in &input.types {
        writer.pinned.insert(ty.pin.digest.to_string());
        let node = &nodes[ty.path];
        (writer.node(ty.path, &node.attributes, &node.inherits, BTreeMap::new())).map_err(one)?;
    }

    // Computed properties cannot write CLASS or XFORM, so elevations
    // remain valid as each occurrence publishes its properties.
    let (mut elevations, mut heights) = (BTreeMap::new(), BTreeMap::new());
    let mut run = FileRun::new(limits);
    // The outputs of every occurrence with a result so far.
    let mut outputs: BTreeMap<&str, (&crate::definition::Definition, Option<Value>)> =
        BTreeMap::new();
    let evaluated: BTreeSet<&str> = order.iter().map(|o| o.path).collect();
    let mut hosts = Hosted::new(&input, &order, &documents).map_err(one)?;
    let mut fields = Hosts::default();
    'occurrences: for occurrence in order {
        let path = occurrence.path;
        let node = &nodes[path];
        let document = &documents[&input.pin(occurrence)].document;
        let definition = document.definition();
        let sources = if definition.reads_host() {
            parents.all(path)
        } else {
            &[]
        };
        // Without the result of every host it reads it has none yet.
        let waits = sources
            .iter()
            .any(|host| evaluated.contains(host) && !outputs.contains_key(host));
        // One that would not be evaluated is not composed either.
        if let Some(failure) = halted(&run, source.exhausted() || waits) {
            writer.unevaluated(occurrence, node, &failure, run.stopped())?;
            continue;
        }
        let composition = Composition::for_layer(&nodes, path)
            .map_err(|e| one(Issue::plain(path, e.to_string())))?;
        let elevation = if !definition.reads_view_cut() || input.cut_height.is_none() {
            None
        } else if definition.declares_voids() {
            parents
                .opening_height(&nodes, path, &mut heights, &fields)
                .map_err(one)?
        } else {
            parents.elevation(&nodes, path, &mut elevations, &fields)
        };
        let mut bind = |parent: Option<&str>, comparison| {
            let attrs = parent.and_then(|host| HostAttributes::new(&nodes, host, &fields));
            let host = attrs.as_ref().map(|node| HostNode {
                class: match node.get(CLASS).and_then(|c| c.get_member("code")) {
                    Some(Value::String(code)) => Some(code),
                    _ => None,
                },
                outputs: parent.and_then(|host| outputs.get(host)?.1.as_ref()),
                definition: parent
                    .and_then(|host| outputs.get(host))
                    .map(|(def, _)| *def),
                attributes: BTreeMap::new(),
            });
            run.bind_host(
                path,
                definition,
                &Surroundings {
                    host,
                    cut_height: input.cut_height,
                    elevation,
                },
                comparison,
                |name| attrs.as_ref()?.get(name),
            )
            .map_err(|failure| (failure, run.stopped().cloned()))
        };
        let context = match bind(sources.first().copied(), false) {
            Ok(context) => context,
            Err((failure, stop)) => {
                writer.unevaluated(occurrence, node, &failure, stop.as_ref())?;
                continue;
            }
        };
        for &other in sources.iter().skip(1) {
            match bind(Some(other), true) {
                Ok(given) if given == context => {}
                Ok(_) => return Err(one(Parents::conflict(path))),
                Err((failure, stop)) => {
                    writer.unevaluated(occurrence, node, &failure, stop.as_ref())?;
                    continue 'occurrences;
                }
            }
        }
        let instance = Instance {
            path,
            definition,
            given: Given::NodeWithin(&composition, &context),
        };
        // One at a time: the run keeps what is left of the limits.
        let result = run
            .evaluate(vec![instance], &input.profile, &source, kernel)
            .next();
        let (_, result) = result.expect("one instance gives one result");
        match result {
            Ok((evaluation, bake)) => {
                (writer.issues).extend(evaluation.other_row().map(|other| {
                    let (table, row) = (&other.table, &other.row);
                    let message = format!("the values are those of row {row} of table {table}");
                    Issue::plain(path, message)
                }));
                // A host that no opening can change does not wait for those in it.
                let opened = hosts.openings.contains_key(path);
                let waits = opened && not_cut(&evaluation, &bake).is_none();
                let mut written_whole = true;
                if !waits {
                    let written = Written {
                        occurrence,
                        node,
                        composition: &composition,
                        document,
                    };
                    let baked = (&evaluation, &bake);
                    let hosted = opened.then_some(&hosts);
                    match writer.settle(&written, baked, hosted, &mut run, kernel) {
                        Ok(true) => {}
                        // The openings in a host that cannot be cut keep their results.
                        Ok(false) if opened => written_whole = false,
                        Ok(false) => continue,
                        Err(issue) => found.push(issue),
                    }
                }
                outputs.insert(path, (definition, evaluation.outputs().cloned()));
                let before = waits.then(|| node.clone());
                // Later hosted occurrences compose the properties just written.
                let own = &mut nodes.get_mut(path).expect("occurrence node").attributes;
                fields.published(path, own, evaluation.properties());
                own.extend(evaluation.properties().clone());
                match before {
                    Some(node) => {
                        let held = (occurrence, node, evaluation, bake);
                        hosts.held.insert(path, held);
                    }
                    None if written_whole => {
                        found.extend(hosts.keep(&nodes, path, bake, &fields).err());
                    }
                    None => {}
                }
            }
            Err(failure) => {
                if let Err(why) = writer.unevaluated(occurrence, node, &failure, run.stopped()) {
                    found.extend(why);
                }
            }
        }
    }
    for path in std::mem::take(&mut hosts.order) {
        let openings = || hosts.openings.get(path).into_iter().flatten().copied();
        if let Some(notices) = writer.opened.remove(path) {
            if openings().any(|o| hosts.known.contains_key(o) || writer.unfinished.contains(o)) {
                writer.issues.extend(notices);
            }
            continue;
        }
        let Some((occurrence, node, evaluation, bake)) = hosts.held.remove(path) else {
            continue;
        };
        let opening = first_unfinished(openings(), &writer.unfinished);
        if let (Some(opening), None) = (opening, run.stopped()) {
            writer.waits(occurrence, &node, opening).map_err(one)?;
            continue;
        }
        // A host has nothing left to do whose openings all failed or take nothing away.
        if let Some(failure) = halted(&run, source.exhausted()) {
            let known = |o: &str| hosts.known.contains_key(o);
            if opening.is_some() || openings().any(known) || generates_voids(&bake) {
                writer.unevaluated(occurrence, &node, &failure, run.stopped())?;
                continue;
            }
        }
        let composition = Composition::for_layer(&nodes, path)
            .map_err(|e| one(Issue::plain(path, e.to_string())))?;
        let written = Written {
            occurrence,
            node: &node,
            composition: &composition,
            document: &documents[&input.pin(occurrence)].document,
        };
        let result = writer.settle(
            &written,
            (&evaluation, &bake),
            Some(&hosts),
            &mut run,
            kernel,
        );
        match result {
            Ok(true) => found.extend(hosts.keep(&nodes, path, bake, &fields).err()),
            Ok(false) => {}
            Err(issue) => found.push(issue),
        }
    }
    let mut plain: Vec<_> = hosts.plain.iter().collect();
    plain.sort_by(|(a, _), (b, _)| utf16_cmp(a, b));
    for (host, openings) in plain {
        if (openings.iter()).any(|o| hosts.known.contains_key(o) || writer.unfinished.contains(*o))
        {
            let message = "it is no occurrence, so it is not cut here: what the openings in it take away is still there";
            (writer.issues).push(Issue::plain(host, message.to_string()));
        }
    }
    if !found.is_empty() {
        return Err(found);
    }
    let issues = std::mem::take(&mut writer.issues);
    let json = writer.finish()?;
    Ok(Layer { json, issues })
}

/// Inheritance is fixed for the entire write. A result can add or
/// shadow a property, so discard the suppliers of just those keys.
#[derive(Default)]
struct Hosts {
    heights: std::cell::RefCell<BTreeMap<String, usize>>,
    inherited: std::cell::RefCell<BTreeSet<String>>,
    suppliers: std::cell::RefCell<BTreeMap<String, Suppliers>>,
}

type Suppliers = BTreeMap<String, Option<String>>;

impl Hosts {
    fn published(&mut self, path: &str, own: &Attributes, properties: &Attributes) {
        // No cached fork can depend on a node reached only as a root.
        // An overwrite changes the value but keeps the same supplier.
        if self.inherited.get_mut().contains(path) {
            for key in properties.keys().filter(|k| !own.contains_key(*k)) {
                self.suppliers.get_mut().remove(key);
            }
        }
    }
}

/// Look up only requested fields. Cache the supplying node at a fork,
/// including an absent or ambiguous result. A chain takes at most
/// MAX_DEPTH edges and needs no attribute map.
struct HostAttributes<'a> {
    nodes: &'a BTreeMap<String, Node>,
    path: &'a str,
    hosts: &'a Hosts,
}

impl<'a> HostAttributes<'a> {
    fn new(nodes: &'a BTreeMap<String, Node>, path: &'a str, hosts: &'a Hosts) -> Option<Self> {
        nodes.get(path)?;
        let host = Self { nodes, path, hosts };
        host.height(path, 0, &mut hosts.heights.borrow_mut())?;
        Some(host)
    }

    fn height(
        &self,
        path: &str,
        depth: usize,
        heights: &mut BTreeMap<String, usize>,
    ) -> Option<usize> {
        use crate::carrier::MAX_DEPTH;
        if depth > MAX_DEPTH {
            return None;
        }
        if let Some(&h) = heights.get(path) {
            return (depth + h <= MAX_DEPTH).then_some(h);
        }
        let mut height = 0;
        if let Some(node) = self.nodes.get(path) {
            for target in node.inherits.values() {
                let mut inherited = self.hosts.inherited.borrow_mut();
                if !inherited.contains(target) {
                    inherited.insert(target.clone());
                }
                drop(inherited);
                height = height.max(1 + self.height(target, depth + 1, heights)?);
            }
        }
        heights.insert(path.into(), height);
        Some(height)
    }

    fn get(&self, key: &str) -> Option<&'a Value> {
        let source = self.supplier(self.path, key)?;
        self.nodes.get(source)?.attributes.get(key)
    }

    fn supplier(&self, path: &'a str, key: &str) -> Option<&'a str> {
        let node = self.nodes.get(path)?;
        if node.attributes.contains_key(key) {
            return Some(path);
        }
        if node.inherits.len() <= 1 {
            return self.supplier(node.inherits.values().next()?, key);
        }
        let cache = &self.hosts.suppliers;
        if let Some(known) = cache.borrow().get(key).and_then(|map| map.get(path)) {
            return Some(self.nodes.get_key_value(known.as_deref()?)?.0);
        }
        #[cfg(test)]
        work_tests::COMPOSED.with(|n| n.set(n.get() + 1));
        let mut sources = node.inherits.values().filter_map(|p| self.supplier(p, key));
        let first = sources.next();
        let result = if sources.next().is_some() {
            None
        } else {
            first
        };
        let mut fields = cache.borrow_mut();
        if !fields.contains_key(key) {
            fields.insert(key.into(), Suppliers::new());
        }
        fields
            .get_mut(key)?
            .insert(path.into(), result.map(str::to_owned));
        result
    }
}

type Held<'i> = (&'i InputOccurrence<'i>, Node, Evaluation, Bake);
/// The placement of an opening and its voids by name.
type Placed = ([[f64; 4]; 4], BTreeMap<String, BakedChild>);

/// The nodes that openings are in, and what the openings take away.
struct Hosted<'i> {
    /// Each occurrence with openings and its openings, each once however many names it has there.
    openings: BTreeMap<&'i str, BTreeSet<&'i str>>,
    /// The same of each plain node.
    plain: BTreeMap<&'i str, BTreeSet<&'i str>>,
    /// The occurrences of `openings`, each after those of its openings that are in it too.
    order: Vec<&'i str>,
    /// Those evaluated and not yet written, each with its node as it was before.
    held: BTreeMap<&'i str, Held<'i>>,
    /// The place and the voids of each opening that is written with its result. Every host reads the one mesh.
    known: BTreeMap<&'i str, Placed>,
}

impl<'i> Hosted<'i> {
    /// Fails for an opening that is in itself, through others.
    fn new(
        input: &'i Input<'i>,
        order: &[&'i InputOccurrence<'i>],
        documents: &BTreeMap<Pin<'_>, Loaded>,
    ) -> Result<Self, Issue> {
        let all: BTreeSet<&str> = order.iter().map(|o| o.path).collect();
        let declares = |o: &&&InputOccurrence<'_>| {
            let document = &documents[&input.pin(o)].document;
            document.definition().declares_voids()
        };
        let declaring: BTreeSet<&str> = order.iter().filter(declares).map(|o| o.path).collect();
        let mut hosts = Self {
            openings: BTreeMap::new(),
            plain: BTreeMap::new(),
            order: Vec::new(),
            held: BTreeMap::new(),
            known: BTreeMap::new(),
        };
        for (host, child) in Parents::edges(input).filter(|(_, c)| declaring.contains(c)) {
            let of = match all.contains(host) {
                true => &mut hosts.openings,
                false => &mut hosts.plain,
            };
            of.entry(host).or_default().insert(child);
        }
        // Whether each host is done; one entered and not done is around the one looked at.
        let mut done: BTreeMap<&str, bool> = BTreeMap::new();
        for first in order {
            let mut next = vec![(first.path, false)];
            while let Some((path, leave)) = next.pop() {
                let Some(own) = hosts.openings.get(path) else {
                    continue;
                };
                if leave {
                    done.insert(path, true);
                    hosts.order.push(path);
                    continue;
                }
                match done.insert(path, false) {
                    None => {}
                    Some(true) => {
                        done.insert(path, true);
                        continue;
                    }
                    Some(false) => {
                        let message = "it is an opening in itself, through the openings in it";
                        return Err(Issue::plain(path, message.to_string()));
                    }
                }
                next.push((path, true));
                let mut own: Vec<&str> = own.iter().copied().collect();
                own.sort_by(|a, b| utf16_cmp(b, a));
                next.extend(own.into_iter().map(|opening| (opening, false)));
            }
        }
        Ok(hosts)
    }

    /// Keeps the voids of the occurrence at `path`, which is written with the result `bake`, when it is an opening.
    fn keep(
        &mut self,
        nodes: &BTreeMap<String, Node>,
        path: &'i str,
        bake: Bake,
        fields: &Hosts,
    ) -> Result<(), Issue> {
        let voids = bake.into_voids();
        if voids.is_empty() {
            return Ok(());
        }
        let placement = HostAttributes::new(nodes, path, fields).and_then(|node| node.get(XFORM));
        let transform = matrix(placement)
            .ok_or_else(|| Issue::plain(path, "its usd::xformop holds no matrix".to_string()))?;
        self.known.insert(path, (transform, voids));
        Ok(())
    }

    /// The voids that the openings in the occurrence at `host` are written with.
    fn plan_voids<'a>(&'a self, host: &str, plan: &mut CutPlan<'a>) -> Result<(), CutError> {
        for &path in self.openings.get(host).into_iter().flatten() {
            if let Some((transform, voids)) = self.known.get(path) {
                for (name, child) in voids {
                    plan.add((path, name, child, *transform))?;
                }
            }
        }
        Ok(())
    }
}

// Keep paths and geometry borrowed until the entire stamp fits, including
// generated openings. The path of one opening may occur in many entries.
type Planned<'a> = (&'a str, &'a str, &'a BakedChild, [[f64; 4]; 4]);

#[derive(Default)]
struct CutPlan<'a> {
    size: crate::cut::StampSize,
    entries: Vec<Planned<'a>>,
}

impl<'a> CutPlan<'a> {
    fn add(&mut self, entry: Planned<'a>) -> Result<(), CutError> {
        let (child, name, void, transform) = entry;
        self.size
            .add(child, name, &void.output_digest, &transform)?;
        self.entries.push(entry);
        Ok(())
    }

    fn materialize(self) -> Vec<HostVoid<'a>> {
        self.entries
            .into_iter()
            .map(|(child, name, void, transform)| HostVoid {
                cut: Cut {
                    child: child.to_string(),
                    void: name.to_string(),
                    digest: void.output_digest.clone(),
                    transform,
                },
                mesh: &void.mesh,
            })
            .collect()
    }
}

/// Why the openings in an instance do not cut it, `None` for one that they cut. Its result does not depend on them.
fn not_cut(evaluation: &Evaluation, bake: &Bake) -> Option<&'static str> {
    let language = evaluation.source_preimage().get_member("language");
    let is_body = |name: &String| name.split(['.', '@']).next() == Some("Body");
    if evaluation.element().is_some() {
        Some("it is an element, which is not cut: what the openings in it take away is still there")
    } else if language == Some(&text("ifcx-param/1.0")) {
        // A record of 1.0 has no `cuts`.
        Some("its definition is of 1.0, whose objects are not cut: what the openings in it take away is still there")
    } else if !bake.children().keys().any(is_body) {
        Some("it draws no Body of its own, so the openings in it cut nothing")
    } else {
        None
    }
}

/// Whether `bake` holds a generated child with a void, at any depth.
fn generates_voids(bake: &Bake) -> bool {
    #[cfg(test)]
    work_tests::WALKED.with(|n| n.set(n.get() + 1));
    let mut children = bake.shared_children().values();
    children.any(|child| child.voids().next().is_some() || generates_voids(child))
}

/// Adds to `out` the path of each generated child of `evaluation`, which is at `path`, that has a void, at any depth.
fn generated_openings(
    path: &str,
    evaluation: &Evaluation,
    bake: &Bake,
    out: &mut BTreeSet<String>,
) {
    let generated = evaluation.generated_children(path);
    for (site, (_, child)) in evaluation.shared_children() {
        let (at, drawn) = (&generated[site].path, &bake.shared_children()[site]);
        if drawn.voids().next().is_some() {
            out.insert(at.clone());
        }
        generated_openings(at, child, drawn, out);
    }
}

/// What an instance and the generated children in it were cut to.
#[derive(Default)]
struct Cuts {
    /// The instance cut, `None` for one without openings or that is not cut.
    host: Option<CutHost>,
    /// Those of its generated children by use site.
    children: BTreeMap<String, Cuts>,
    /// Whether it draws something that is seen, itself or through its generated children.
    draws: bool,
    /// What there is to say if it is not cut and an opening occurrence in it has a void or is not finished.
    opened: Vec<Issue>,
}

/// The `transform` of a `usd::xformop`, the identity for a node without one.
fn matrix(placement: Option<&Value>) -> Option<[[f64; 4]; 4]> {
    let Some(placement) = placement else {
        return Some([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]);
    };
    let Some(Value::Array(rows)) = placement.get_member("transform") else {
        return None;
    };
    let row = |row: &Value| -> Option<[f64; 4]> {
        let Value::Array(cells) = row else {
            return None;
        };
        let cells = cells.iter().map(|cell| match cell {
            Value::Number(x) => Some(*x),
            _ => None,
        });
        cells.collect::<Option<Vec<_>>>()?.try_into().ok()
    };
    let rows = rows.iter().map(row).collect::<Option<Vec<_>>>()?;
    rows.try_into().ok()
}

/// The supplied child edges, in host path order where there is a choice.
struct Parents<'i> {
    first: BTreeMap<&'i str, &'i str>,
    shared: BTreeMap<&'i str, Vec<&'i str>>,
}

impl<'i> Parents<'i> {
    fn new(input: &'i Input<'_>, openings: bool) -> Self {
        let mut first = BTreeMap::new();
        let mut shared = BTreeMap::new();
        for (path, child) in Self::edges(input) {
            let parent = *first.entry(child).or_insert(path);
            if openings && parent != path {
                shared
                    .entry(child)
                    .or_insert_with(|| vec![parent])
                    .push(path);
            }
        }
        for paths in shared.values_mut() {
            paths.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            paths.dedup();
        }
        Self { first, shared }
    }

    fn edges(input: &'i Input<'_>) -> impl Iterator<Item = (&'i str, &'i str)> {
        let nodes = input.nodes.iter().map(|n| (n.path, &n.children));
        let occurrences = input.occurrences.iter().map(|o| (o.path, &o.children));
        (nodes.chain(occurrences))
            .flat_map(|(path, children)| children.values().map(move |c| (path, c.as_str())))
    }

    /// The first host by UTF-16 code units of each node that a supplied edge names.
    fn first_hosts(input: &'i Input<'_>) -> BTreeMap<&'i str, &'i str> {
        let mut first = BTreeMap::new();
        for (host, child) in Self::edges(input) {
            #[cfg(test)]
            work_tests::EDGES.with(|n| n.set(n.get() + 1));
            let known = first.entry(child).or_insert(host);
            if utf16_cmp(host, known).is_lt() {
                *known = host;
            }
        }
        first
    }

    fn of(&self, path: &str) -> Option<&'i str> {
        self.first.get(path).copied()
    }

    fn all(&self, path: &str) -> &[&'i str] {
        match self.shared.get(path) {
            Some(hosts) => hosts,
            None => self.first.get(path).map_or(&[], std::slice::from_ref),
        }
    }

    fn conflict(path: &str) -> Issue {
        let why = "its parents give the opening different contexts".to_string();
        Issue::node(path, "validation", "openingContext", why)
    }

    /// The occurrences in the order they are evaluated (`spec/limits.md`, Watchdogs and per-file limits): by
    /// path, by UTF-16 code units, and before one that reads its host the host. Fails for one that
    /// reads its host and has two parents (except openings), or is its own host through others.
    fn order(
        &self,
        input: &'i Input<'i>,
        documents: &BTreeMap<Pin<'_>, Loaded>,
    ) -> Result<Vec<&'i InputOccurrence<'i>>, Issue> {
        let mut sorted: Vec<_> = input.occurrences.iter().collect();
        sorted.sort_by(|a, b| a.path.encode_utf16().cmp(b.path.encode_utf16()));
        let by_path: BTreeMap<&str, _> = sorted.iter().map(|o| (o.path, *o)).collect();
        let def = |o: &InputOccurrence<'i>| documents[&input.pin(o)].document.definition();
        for (path, child) in Self::edges(input) {
            if self.of(child) != Some(path)
                && by_path
                    .get(child)
                    .is_some_and(|o| def(o).reads_host() && !def(o).declares_voids())
            {
                let message = "it reads its host, and is a child of two nodes";
                return Err(Issue::plain(child, message.to_string()));
            }
        }
        // Visit every host before an opening that reads it. A common
        // ancestor is evaluated once, even when many paths reach it.
        let (mut out, mut done) = (Vec::new(), BTreeMap::new());
        let mut next = Vec::new();
        for first in sorted {
            if !def(first).reads_host() {
                if done.insert(first.path, true).is_none() {
                    out.push(first);
                }
                continue;
            }
            next.push((first, false));
            while let Some((o, leave)) = next.pop() {
                if leave {
                    done.insert(o.path, true);
                    out.push(o);
                    continue;
                }
                match done.get(o.path) {
                    Some(true) => continue,
                    Some(false) => return Err(Issue::plain(o.path, "it is its own host".into())),
                    None => {}
                }
                done.insert(o.path, false);
                next.push((o, true));
                if def(o).reads_host() {
                    for &host in self.all(o.path).iter().rev() {
                        if let Some(&parent) = by_path.get(host) {
                            next.push((parent, false));
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// Work out a shared opening's height along every route to a storey.
    /// Fold heights from the storey down, as for a single route. `heights` keeps
    /// each node for the openings after this one, so shared ancestors are walked
    /// once. A node in a cycle has none from wherever it is reached, and a
    /// conflict ends the file.
    fn opening_height(
        &self,
        nodes: &BTreeMap<String, Node>,
        path: &'i str,
        heights: &mut BTreeMap<&'i str, Option<f64>>,
        hosts: &Hosts,
    ) -> Result<Option<f64>, Issue> {
        let mut next = vec![(path, None::<f64>)];
        while let Some((at, delta)) = next.pop() {
            if let Some(z) = delta {
                let mut values = self.all(at).iter().map(|p| heights[p].map(|h: f64| h + z));
                let height = values.next().flatten();
                if values.any(|other| other != height) {
                    return Err(Self::conflict(path));
                }
                heights.insert(at, height);
                continue;
            }
            // No storey above a missing node, tilt or cycle.
            if heights.contains_key(at) {
                continue;
            }
            heights.insert(at, None);
            #[cfg(test)]
            elevation_tests::VISITS.with(|v| v.set(v.get() + 1));
            let Some(node) = HostAttributes::new(nodes, at, hosts) else {
                continue;
            };
            if node.get(CLASS).and_then(|c| c.get_member("code"))
                == Some(&text("IfcBuildingStorey"))
            {
                heights.insert(at, Some(0.0));
                continue;
            }
            let z = match node.get(XFORM) {
                Some(placement) => upright(placement),
                None => Some(0.0),
            };
            if let Some(z) = z {
                next.push((at, Some(z)));
                next.extend(self.all(at).iter().rev().map(|&p| (p, None)));
            }
        }
        Ok(heights[path])
    }

    /// How far the origin of the node at `path` lies above its storey ([`Surroundings::elevation`]).
    fn elevation(
        &self,
        nodes: &BTreeMap<String, Node>,
        path: &'i str,
        cache: &mut BTreeMap<&'i str, Option<f64>>,
        hosts: &Hosts,
    ) -> Option<f64> {
        let mut heights = Vec::new();
        let mut at = path;
        let mut elevation = loop {
            if let Some(&known) = cache.get(at) {
                break known?;
            }
            // A second visit on the way up is a cycle. An unresolved
            // chain stays unknown, including any prefix leading into it.
            cache.insert(at, None);
            #[cfg(test)]
            elevation_tests::VISITS.with(|v| v.set(v.get() + 1));
            let node = HostAttributes::new(nodes, at, hosts)?;
            let class = node.get(CLASS).and_then(|c| c.get_member("code"));
            if class == Some(&text("IfcBuildingStorey")) {
                cache.insert(at, Some(0.0));
                break 0.0;
            }
            let z = match node.get(XFORM) {
                Some(placement) => upright(placement)?,
                None => 0.0,
            };
            heights.push((at, z));
            at = self.of(at)?;
        };
        // Add in storey-to-child order to preserve floating point rounding.
        for (path, z) in heights.into_iter().rev() {
            elevation += z;
            cache.insert(path, Some(elevation));
        }
        Some(elevation)
    }
}

/// The z translation of the `usd::xformop` `placement`, `None` unless it turns about z only.
fn upright(placement: &Value) -> Option<f64> {
    let Value::Array(rows) = placement.get_member("transform")? else {
        return None;
    };
    let cell = |row: usize, column: usize| match rows.get(row)? {
        Value::Array(cells) => match cells.get(column)? {
            Value::Number(x) => Some(*x),
            _ => None,
        },
        _ => None,
    };
    if rows.len() != 4 || rows.iter().any(|r| !matches!(r, Value::Array(v) if v.len() == 4 && v.iter().all(|x| matches!(x, Value::Number(n) if n.is_finite())))) {
        return None;
    }
    // Allow roundoff in the unit rotation coefficients after composition and decimal storage.
    let close = |a: f64, b: f64| (a - b).abs() <= 1e-12;
    let (c, s) = (cell(0, 0)?, cell(0, 1)?);
    if !close(c * c + s * s, 1.0) || !close(cell(1, 0)?, -s) || !close(cell(1, 1)?, c) {
        return None;
    }
    for (row, column) in [(0, 2), (1, 2), (2, 0), (2, 1), (0, 3), (1, 3), (2, 3)] {
        if cell(row, column)? != 0.0 {
            return None;
        }
    }
    if cell(2, 2)? != 1.0 || cell(3, 3)? != 1.0 {
        return None;
    }
    cell(3, 2)
}

/// Why an occurrence is left pending before any work on it: a limit of the file, or `spent`, the time of the caller or a
/// host it waits for.
fn halted(run: &FileRun, spent: bool) -> Option<InstanceFailure> {
    if run.stopped().is_some() {
        return Some(InstanceFailure::Stopped);
    }
    spent.then(|| {
        let path = "#".to_string();
        InstanceFailure::Evaluation(NodeFailure::Evaluation(Failure::Pending { path }))
    })
}

fn one(issue: Issue) -> Vec<Issue> {
    vec![issue]
}

fn pending(message: String) -> Diagnostic {
    Diagnostic {
        pending: true,
        ..Diagnostic::new(None, None, message)
    }
}

/// Every instance that is pending for a limit of the file says which, and where it was passed.
fn halt(stop: Option<&FileStop>) -> Diagnostic {
    pending(match stop {
        Some(stop) => format!("pending: {stop}"),
        None => InstanceFailure::Stopped.to_string(),
    })
}

/// Why an instance did not bake.
fn bake_diagnostic(e: &BakeError) -> Diagnostic {
    let evaluation = |code| Diagnostic::new(Some("evaluation"), Some(code), e.to_string());
    match e {
        BakeError::Evaluation { code, path } => Diagnostic {
            path: Some(path.clone()),
            ..evaluation(code)
        },
        BakeError::Rejected { path, .. } => Diagnostic {
            path: Some(path.clone()),
            ..evaluation("kernelBoolean")
        },
        BakeError::LimitOutput => evaluation("limitOutput"),
        BakeError::Pending { path } => Diagnostic {
            path: Some(path.clone()),
            ..pending(e.to_string())
        },
        BakeError::Internal(_) => Diagnostic::new(None, None, e.to_string()),
    }
}

/// The marker of an occurrence that did not evaluate or bake, and why.
fn explain(
    path: &str,
    failure: &InstanceFailure,
    stop: Option<&FileStop>,
) -> (Option<Value>, Vec<Issue>) {
    let on = Issue::on(path);
    let node_error = |e: &NodeError| {
        Issue::on(&e.node)(Diagnostic {
            node: None,
            ..e.into()
        })
    };
    let failure = match failure {
        InstanceFailure::Evaluation(failure) => failure,
        InstanceFailure::Bake(e) => {
            return (e.marker(), vec![on(bake_diagnostic(e))]);
        }
        InstanceFailure::Stopped => return (None, vec![on(halt(stop))]),
    };
    match failure {
        NodeFailure::NotEvaluable(errors) => (None, errors.iter().map(node_error).collect()),
        NodeFailure::Value(e) => {
            let marker = object([("status", text("failed")), ("reason", text(e.code))]);
            (Some(marker), vec![node_error(e)])
        }
        NodeFailure::Catalog(e) => {
            let errors = e.errors.iter();
            let on = Issue::on(&e.node);
            (
                None,
                errors.map(|e| on(Diagnostic::load(e.clone()))).collect(),
            )
        }
        NodeFailure::Evaluation(f) => {
            let why = Diagnostic::evaluation(f).into_iter().map(on).collect();
            (f.marker(), why)
        }
        NodeFailure::OtherDefinition(_) => (None, vec![Issue::plain(path, failure.to_string())]),
    }
}

/// A pin, `<id>@<version>` and a digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Pin<'i> {
    name: &'i str,
    digest: &'i str,
}

/// One of `nodes`.
struct InputNode<'i> {
    path: &'i str,
    attributes: Attributes,
    inherits: BTreeMap<String, String>,
    children: BTreeMap<String, String>,
}

/// One of `types`.
struct InputType<'i> {
    path: &'i str,
    pin: Pin<'i>,
    package: Option<Pin<'i>>,
    row: Option<&'i str>,
    name: Option<&'i str>,
    values: Attributes,
    attributes: Attributes,
}

/// One of `occurrences`.
struct InputOccurrence<'i> {
    path: &'i str,
    of: InputOf<'i>,
    values: Attributes,
    attributes: Attributes,
    inherits: BTreeMap<String, String>,
    children: BTreeMap<String, String>,
}

/// What an occurrence is one of.
#[derive(Clone, Copy)]
enum InputOf<'i> {
    /// The type node at this place in `types`.
    Type(usize),
    /// The definition it pins itself.
    Definition(Pin<'i>),
}

/// The input, its members read.
struct Input<'i> {
    header: Attributes,
    project: &'i str,
    profile: Vec<String>,
    /// The `cutHeight` of the bake profile.
    cut_height: Option<f64>,
    nodes: Vec<InputNode<'i>>,
    types: Vec<InputType<'i>>,
    occurrences: Vec<InputOccurrence<'i>>,
    schemas: Attributes,
}

/// An object of the input, and where it stands.
struct Members<'i> {
    at: String,
    members: &'i BTreeMap<String, Value>,
}

impl<'i> Members<'i> {
    /// The object `v` at `at`, which has only the members `known`.
    fn of(v: &'i Value, at: String, known: &[&str]) -> Result<Self, Issue> {
        let Value::Object(members) = v else {
            return Err(Issue::input(&at, "an object is expected"));
        };
        match members.keys().find(|k| !known.contains(&k.as_str())) {
            Some(k) => Err(Issue::input(&at, format!("{k:?} is no member of it"))),
            None => Ok(Self { at, members }),
        }
    }

    fn at(&self, member: &str) -> String {
        format!("{}/{}", self.at, crate::definition::token(member))
    }

    fn text(&self, member: &str) -> Result<Option<&'i str>, Issue> {
        match self.members.get(member) {
            None => Ok(None),
            Some(Value::String(s)) => Ok(Some(s)),
            Some(_) => Err(Issue::input(&self.at(member), "a string is expected")),
        }
    }

    fn required(&self, member: &str) -> Result<&'i str, Issue> {
        let text = self.text(member)?;
        text.ok_or_else(|| Issue::input(&self.at(member), "it is missing"))
    }

    fn object(&self, member: &str) -> Result<Attributes, Issue> {
        match self.members.get(member) {
            None => Ok(BTreeMap::new()),
            Some(Value::Object(m)) => Ok(m.clone()),
            Some(_) => Err(Issue::input(&self.at(member), "an object is expected")),
        }
    }

    /// The paths of an `inherits` or a `children`, by name.
    fn paths(&self, member: &str) -> Result<BTreeMap<String, String>, Issue> {
        let paths = self.object(member)?.into_iter();
        let path = |(name, v): (String, Value)| match v {
            Value::String(path) if !name.contains('/') => Ok((name, path)),
            Value::String(_) => Err(format!("the name {name:?} holds a /")),
            _ => Err(format!("{name:?} is no path")),
        };
        (paths.map(path).collect::<Result<_, _>>())
            .map_err(|message| Issue::input(&self.at(member), message))
    }

    fn pin(&self, member: &str, name: &str) -> Result<Option<Pin<'i>>, Issue> {
        let Some(v) = self.members.get(member) else {
            return Ok(None);
        };
        let pin = Members::of(v, self.at(member), &[name, "digest"])?;
        Ok(Some(Pin {
            name: pin.required(name)?,
            digest: pin.required("digest")?,
        }))
    }

    /// Reads each item of the list `member`.
    fn list<T>(
        &self,
        member: &str,
        known: &[&str],
        read: impl Fn(Members<'i>) -> Result<T, Issue>,
    ) -> Result<Vec<T>, Issue> {
        let at = self.at(member);
        let items = match self.members.get(member) {
            None => return Ok(Vec::new()),
            Some(Value::Array(items)) => items,
            Some(_) => return Err(Issue::input(&at, "a list is expected")),
        };
        (items.iter().enumerate())
            .map(|(i, v)| read(Members::of(v, format!("{at}/{i}"), known)?))
            .collect()
    }

    /// `attributes`, none of them one that the writer writes.
    fn own_attributes(&self) -> Result<Attributes, Issue> {
        let attributes = self.object("attributes")?;
        let written =
            |k: &&String| k.starts_with("ifcxparam::") || [CLASS, TYPE_NAME].contains(&k.as_str());
        match attributes.keys().find(written) {
            Some(k) => Err(Issue::input(
                &self.at("attributes"),
                format!("the writer writes {k}"),
            )),
            None => Ok(attributes),
        }
    }
}

impl<'i> Input<'i> {
    fn read(input: &'i Value) -> Result<Self, Issue> {
        let top = Members::of(
            input,
            String::new(),
            &[
                "header",
                "project",
                "bakeProfile",
                "nodes",
                "types",
                "occurrences",
                "schemas",
            ],
        )?;
        let of_header = ["id", "dataVersion", "author", "timestamp"];
        let header = match input.get_member("header") {
            Some(header) => Members::of(header, top.at("header"), &of_header)?,
            None => return Err(Issue::input("/header", "it is missing")),
        };
        for member in of_header {
            header.required(member)?;
        }
        let mut header = header.members.clone();
        header.insert("ifcxVersion".to_string(), text("ifcx_alpha"));

        let nodes = top.list(
            "nodes",
            &["path", "attributes", "inherits", "children"],
            |node| {
                Ok(InputNode {
                    path: node.required("path")?,
                    attributes: node.object("attributes")?,
                    inherits: node.paths("inherits")?,
                    children: node.paths("children")?,
                })
            },
        )?;
        let project = top.required("project")?;
        if !nodes.iter().any(|node| node.path == project) {
            return Err(Issue::input("/project", "no node of /nodes has this path"));
        }
        let types = top.list(
            "types",
            &[
                "path",
                "ref",
                "package",
                "row",
                "name",
                "values",
                "attributes",
            ],
            |ty| {
                let (row, name) = (ty.text("row")?, ty.text("name")?);
                if row.is_some() == name.is_some() {
                    let message = "a type node has either a row, which names it, or a name";
                    return Err(Issue::input(&ty.at, message));
                }
                let pin = ty.pin("ref", "definition")?;
                Ok(InputType {
                    path: ty.required("path")?,
                    pin: pin.ok_or_else(|| Issue::input(&ty.at("ref"), "it is missing"))?,
                    package: ty.pin("package", "package")?,
                    row,
                    name,
                    values: ty.object("values")?,
                    attributes: ty.own_attributes()?,
                })
            },
        )?;
        let places: BTreeMap<&str, usize> = (types.iter().enumerate())
            .map(|(i, ty)| (ty.path, i))
            .collect();
        let occurrences = top.list(
            "occurrences",
            &[
                "path",
                "type",
                "ref",
                "values",
                "attributes",
                "inherits",
                "children",
            ],
            |occurrence| {
                let of = match (
                    occurrence.text("type")?,
                    occurrence.pin("ref", "definition")?,
                ) {
                    (Some(ty), None) => match places.get(ty) {
                        Some(&place) => InputOf::Type(place),
                        None => {
                            let message = "no type node of /types has this path";
                            return Err(Issue::input(&occurrence.at("type"), message));
                        }
                    },
                    (None, Some(pin)) => InputOf::Definition(pin),
                    _ => {
                        let message = "an occurrence has either a type or a ref";
                        return Err(Issue::input(&occurrence.at, message));
                    }
                };
                Ok(InputOccurrence {
                    path: occurrence.required("path")?,
                    of,
                    values: occurrence.object("values")?,
                    attributes: occurrence.own_attributes()?,
                    inherits: occurrence.paths("inherits")?,
                    children: occurrence.paths("children")?,
                })
            },
        )?;
        Ok(Self {
            header,
            project,
            profile: Self::profile(input.get_member("bakeProfile"))?,
            cut_height: Self::cut_height(input.get_member("bakeProfile"))?,
            nodes,
            types,
            occurrences,
            schemas: top.object("schemas")?,
        })
    }

    /// The representations of the bake profile, `Body` when there is none (Annex C item 49).
    fn profile(profile: Option<&Value>) -> Result<Vec<String>, Issue> {
        let Some(profile) = profile else {
            return Ok(vec!["Body".to_string()]);
        };
        let at = "/bakeProfile".to_string();
        let members = Members::of(profile, at, &["representations", "cutHeight"])?.members;
        let wrong = || {
            Issue::input(
                "/bakeProfile/representations",
                "expected Body, Clearance, FootPrint or Annotation",
            )
        };
        let Some(Value::Array(listed)) = members.get("representations") else {
            return Err(wrong());
        };
        let known = |v: &Value| match v {
            Value::String(s)
                if ["Body", "Clearance", "FootPrint", "Annotation"].contains(&s.as_str()) =>
            {
                Some(s.clone())
            }
            _ => None,
        };
        let listed: Option<Vec<_>> = listed.iter().map(known).collect();
        listed.ok_or_else(wrong)
    }

    /// The `cutHeight` of a bake profile that [`Input::profile`] has read.
    fn cut_height(profile: Option<&Value>) -> Result<Option<f64>, Issue> {
        match profile.and_then(|p| p.get_member("cutHeight")) {
            None => Ok(None),
            Some(Value::Number(height)) => Ok(Some(*height)),
            Some(_) => Err(Issue::input(
                "/bakeProfile/cutHeight",
                "a number is expected",
            )),
        }
    }

    /// The definition an occurrence is one of.
    fn pin(&self, occurrence: &InputOccurrence<'i>) -> Pin<'i> {
        match occurrence.of {
            InputOf::Type(place) => self.types[place].pin,
            InputOf::Definition(pin) => pin,
        }
    }
}

/// The caller's resolver, which keeps every document read, by its digest: those a reader needs to
/// evaluate the file again.
struct Source<'r> {
    resolver: &'r dyn Resolve,
    read: RefCell<BTreeMap<String, String>>,
}

impl<'r> Source<'r> {
    fn new(resolver: &'r dyn Resolve) -> Self {
        Self {
            resolver,
            read: RefCell::default(),
        }
    }
}

impl Resolve for Source<'_> {
    fn resolve(&self, definition: &str, digest: &str) -> Option<String> {
        if let Some(text) = self.read.borrow().get(digest) {
            return Some(text.clone());
        }
        let text = self.resolver.resolve(definition, digest)?;
        // One with other bytes fails where it is loaded, and is not written.
        if crate::hash::digest(text.as_bytes()) == digest {
            (self.read.borrow_mut()).insert(digest.to_string(), text.clone());
        }
        Some(text)
    }

    fn meshes(&self) -> Option<&Meshes> {
        self.resolver.meshes()
    }

    fn exhausted(&self) -> bool {
        self.resolver.exhausted()
    }
}

/// A definition that a node pins.
struct Loaded {
    document: Document,
    json: Value,
    /// The default of each slot input, as a node stores it, by input id.
    slots: BTreeMap<String, Value>,
}

/// Loads each definition that a type node or an occurrence pins.
fn load<'i>(
    input: &Input<'i>,
    source: &Source<'_>,
) -> Result<BTreeMap<Pin<'i>, Loaded>, Vec<Issue>> {
    let mut documents = BTreeMap::new();
    let mut found = Vec::new();
    let types = input.types.iter().map(|ty| (ty.path, ty.pin));
    let occurrences = input.occurrences.iter().map(|o| (o.path, input.pin(o)));
    let mut seen = BTreeSet::new();
    for (path, pin) in types.chain(occurrences) {
        if !seen.insert(pin) {
            continue;
        }
        let wrong = |code, message| {
            Issue::on(path)(Diagnostic {
                attribute: Some(REF.to_string()),
                ..Diagnostic::new(Some("load"), Some(code), message)
            })
        };
        let Some(json) = source.resolve(pin.name, pin.digest) else {
            let message = format!("{} is not found under its digest", pin.name);
            found.push(wrong("unresolved", message));
            continue;
        };
        if digest(json.as_bytes()) != pin.digest {
            let message = format!("the document found for {} has another digest", pin.name);
            found.push(wrong("pinMismatch", message));
            continue;
        }
        match Document::load_with(&json, source) {
            Ok(document) => {
                let json = document_json(document.canonical());
                if name_of(&json) == pin.name {
                    let slots = document.definition().slot_defaults(source);
                    let loaded = Loaded {
                        document,
                        json,
                        slots,
                    };
                    documents.insert(pin, loaded);
                } else {
                    let message = format!("the document under the digest is not {}", pin.name);
                    found.push(wrong("pinMismatch", message));
                }
            }
            Err(errors) => found.extend(errors.iter().cloned().map(Issue::on(path))),
        }
    }
    match found.is_empty() {
        true => Ok(documents),
        false => Err(found),
    }
}

/// A canonical document that has loaded, parsed.
fn document_json(canonical: &str) -> Value {
    parse(canonical).expect("a canonical document is JSON")
}

/// The string member `member` of a document, which its load checked.
fn string<'d>(document: &'d Value, member: &str) -> &'d str {
    match document.get_member(member) {
        Some(Value::String(s)) => s,
        _ => "",
    }
}

/// `<id>@<version>`.
fn name_of(document: &Value) -> String {
    format!("{}@{}", string(document, "id"), string(document, "version"))
}

fn text(s: &str) -> Value {
    Value::String(s.to_string())
}

fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(members.map(|(k, v)| (k.to_string(), v)).into())
}

fn texts(map: BTreeMap<String, String>) -> Value {
    let member = |(k, v)| (k, Value::String(v));
    Value::Object(map.into_iter().map(member).collect())
}

/// The `bsi::ifc::class` of the node at `path`, which has the class of `document`.
fn class(path: &str, document: &Value) -> Result<Value, Issue> {
    match string(document, "class") {
        "" => {
            let message = format!("{} has no class", name_of(document));
            Err(Issue::plain(path, message))
        }
        code => Ok(class_of(code)),
    }
}

fn class_of(code: &str) -> Value {
    object([
        ("code", text(code)),
        ("uri", text(&format!("{CLASS_URI}{code}"))),
    ])
}

fn reference(document: &Value, digest: &str) -> Value {
    object([
        ("definition", text(&name_of(document))),
        ("digest", text(digest)),
    ])
}

/// The edge an occurrence of `class` inherits its type node through: `IfcSanitaryTerminal` gives
/// `sanitaryTerminalType`.
fn type_edge(class: &str) -> String {
    let name = class.strip_prefix("Ifc").unwrap_or(class);
    let mut letters = name.chars();
    let first = letters.next().map(|c| c.to_ascii_lowercase());
    first
        .into_iter()
        .chain(letters)
        .chain("Type".chars())
        .collect()
}

/// The attributes of a type node (`docs/spec-sketch.md`, Expanding a type node).
fn type_node(
    ty: &InputType<'_>,
    Loaded {
        document,
        json,
        slots,
    }: &Loaded,
    writer: &Writer<'_>,
    source: &Source<'_>,
    catalogs: &Catalogs,
) -> Result<Attributes, Vec<Issue>> {
    let every = |found: Vec<Diagnostic>| -> Vec<Issue> {
        found.into_iter().map(Issue::on(ty.path)).collect()
    };
    let definition = document.definition();
    let of_occurrence = |id: &&String| definition.scoped_to_instance(id) == Some(true);
    if let Some(id) = ty.values.keys().find(of_occurrence) {
        let message = format!("{id} is instance-scoped: its value goes on the occurrences");
        return Err(vec![Issue::plain(ty.path, message)]);
    }
    let package = ty.package.map(|pin| (pin.name, pin.digest));
    let rows = (document.type_nodes(package, &ty.values, source, catalogs)).map_err(every)?;
    let node = match ty.row {
        Some(row) => rows.row(row, source),
        None => rows.without_row(),
    }
    .map_err(every)?;
    let named = |v: &Value| {
        writer
            .named(v)
            .map_err(|message| vec![no_material(ty.path, message)])
    };
    let mut values = BTreeMap::new();
    for (id, v) in &node.values {
        values.insert(id.clone(), named(v)?);
    }
    for (id, v) in slots.iter().filter(|(id, _)| !of_occurrence(id)) {
        values.entry(id.clone()).or_insert_with(|| v.clone());
    }
    let lacking: Vec<_> = (definition.type_materials())
        .filter(|id| !values.contains_key(*id))
        .map(|id| {
            let message = format!("the type node needs a material for {id}");
            Issue::node(ty.path, "validation", "missingMaterial", message)
        })
        .collect();
    if !lacking.is_empty() {
        return Err(lacking);
    }
    let outputs = (definition.type_outputs(&values, true, source)).map_err(every)?;
    let mut attributes = ty.attributes.clone();
    attributes.extend(outputs.properties);
    attributes.extend(node.attributes);
    attributes.extend(definition.stored_values(&values).map_err(every)?);
    attributes.extend(ty.name.map(|name| (TYPE_NAME.to_string(), text(name))));
    attributes.insert(CLASS.to_string(), class(ty.path, json).map_err(one)?);
    attributes.extend(outputs.ifc.map(|ifc| (IFC.to_string(), ifc)));
    Ok(attributes)
}

/// Adds a node whose path must be new.
fn add(nodes: &mut BTreeMap<String, Node>, path: &str, node: Node, found: &mut Vec<Issue>) {
    if nodes.insert(path.to_string(), node).is_some() {
        let message = format!("two nodes have the path {path}");
        found.push(Issue::plain(path, message));
    }
}

fn no_material(path: &str, message: String) -> Issue {
    Issue::node(path, "validation", "missingMaterial", message)
}

/// An occurrence before it is evaluated: its class, values and edges. `nodes` has its type node.
fn own_node(
    occurrence: &InputOccurrence<'_>,
    pin: Pin<'_>,
    Loaded {
        document,
        json,
        slots,
    }: &Loaded,
    writer: &Writer<'_>,
    nodes: &BTreeMap<String, Node>,
) -> Result<Node, Vec<Issue>> {
    let path = occurrence.path;
    let mut attributes = occurrence.attributes.clone();
    let mut inherits = occurrence.inherits.clone();
    let code = string(json, "class");
    attributes.insert(CLASS.to_string(), class(path, json).map_err(one)?);
    let mut on_type = None;
    match occurrence.of {
        InputOf::Type(place) => {
            let ty = writer.input.types[place].path;
            on_type = nodes.get(ty);
            if inherits.insert(type_edge(code), ty.to_string()).is_some() {
                let message = "the writer writes the edge to the type node".to_string();
                return Err(vec![Issue::plain(path, message)]);
            }
        }
        InputOf::Definition(_) => {
            attributes.insert(REF.to_string(), reference(json, pin.digest));
        }
    }
    let values = (document.definition().stored_values(&occurrence.values))
        .map_err(|found| found.into_iter().map(Issue::on(path)).collect::<Vec<_>>())?;
    for (key, v) in values {
        let v = (writer.named(&v)).map_err(|message| vec![no_material(path, message)])?;
        attributes.insert(key, v);
    }
    let definition = definition_key(string(json, "id"));
    for (id, v) in slots {
        let key = input_key(&definition, id, true);
        if !on_type.is_some_and(|ty| ty.attributes.contains_key(&key)) {
            attributes.entry(key).or_insert_with(|| v.clone());
        }
    }
    Ok(Node {
        attributes,
        inherits,
    })
}

/// An occurrence that evaluated.
struct Written<'w, 'i> {
    occurrence: &'w InputOccurrence<'i>,
    node: &'w Node,
    composition: &'w Composition<'w>,
    document: &'w Document,
}

/// The nodes written so far, and what they need beside them.
struct Writer<'w> {
    input: &'w Input<'w>,
    source: &'w Source<'w>,
    /// The file, up to the last node written.
    json: String,
    /// The path of every node written, and of every baked one, which equal bakes share.
    paths: BTreeSet<String>,
    baked: BTreeSet<String>,
    /// The attribute keys used.
    used: BTreeSet<String>,
    /// The digest of each definition a node pins, whose inputs have descriptors in the file.
    pinned: BTreeSet<String>,
    /// The documents parsed so far, by digest.
    documents: BTreeMap<String, Rc<Value>>,
    /// What [`Layer::issues`] will hold.
    issues: Vec<Issue>,
    /// The path of every occurrence written with neither a result nor a `failed` marker, whatever the reason.
    unfinished: BTreeSet<String>,
    /// What there is to say of each host that is not cut and is written before the openings in it are settled, if one of them has a
    /// void or is not finished.
    opened: BTreeMap<String, Vec<Issue>>,
    /// The path of every node of the input with a material, and of the first with each URI.
    material_nodes: BTreeSet<&'w str>,
    materials: BTreeMap<&'w str, &'w str>,
    /// The supplied meshes the evaluations resolved, by digest.
    meshes: BTreeMap<String, Arc<Mesh>>,
    /// [`Parents::first_hosts`], once an instance generates an opening.
    first_hosts: OnceCell<BTreeMap<&'w str, &'w str>>,
}

impl<'w> Writer<'w> {
    fn new(input: &'w Input<'w>, source: &'w Source<'w>) -> Self {
        let (mut material_nodes, mut materials) = (BTreeSet::new(), BTreeMap::new());
        for node in &input.nodes {
            let Some(material) = node.attributes.get(MATERIAL) else {
                continue;
            };
            material_nodes.insert(node.path);
            if let Some(Value::String(uri)) = material.get_member("uri") {
                materials.entry(uri.as_str()).or_insert(node.path);
            }
        }
        Self {
            input,
            source,
            json: String::from("{\"data\":["),
            paths: BTreeSet::new(),
            baked: BTreeSet::new(),
            used: BTreeSet::new(),
            pinned: BTreeSet::new(),
            documents: BTreeMap::new(),
            issues: Vec::new(),
            unfinished: BTreeSet::new(),
            opened: BTreeMap::new(),
            material_nodes,
            materials,
            meshes: BTreeMap::new(),
            first_hosts: OnceCell::new(),
        }
    }

    /// The value `v` of an input with each material in it a node: `{uri}` as the `{ref}` of the node
    /// that has the URI, in a slot value at any depth too. Fails with why when no node has the URI, or when
    /// the node of a `{ref}` is none of the input with a material.
    fn named(&self, v: &Value) -> Result<Value, String> {
        let Value::Object(members) = v else {
            return Ok(v.clone());
        };
        let only = |key: &str| match members.get(key) {
            Some(Value::String(s)) if members.len() == 1 => Some(s.as_str()),
            _ => None,
        };
        if let Some(uri) = only("uri") {
            let path = self.materials.get(uri);
            return path
                .map(|path| object([("ref", text(path))]))
                .ok_or_else(|| format!("no node of the input has the material {uri}"));
        }
        if let Some(path) = only("ref") {
            return match self.material_nodes.contains(path) {
                true => Ok(v.clone()),
                false => Err(format!("no node of the input at {path} has a {MATERIAL}")),
            };
        }
        match members.get("values") {
            Some(Value::Object(values)) => {
                let mut named = BTreeMap::new();
                for (id, v) in values {
                    named.insert(id.clone(), self.named(v)?);
                }
                let mut out = members.clone();
                out.insert("values".to_string(), Value::Object(named));
                Ok(Value::Object(out))
            }
            _ => Ok(v.clone()),
        }
    }

    /// The canonical document of `digest`, which an evaluation read.
    fn document(&mut self, digest: &str) -> Rc<Value> {
        if let Some(document) = self.documents.get(digest) {
            return Rc::clone(document);
        }
        let read = self.source.read.borrow();
        let json = read.get(digest).map_or("null", String::as_str);
        let document = Rc::new(document_json(json));
        (self.documents).insert(digest.to_string(), Rc::clone(&document));
        document
    }

    /// Starts the node at `path`, whose path must be new.
    fn open(&mut self, path: &str) -> Result<(), Issue> {
        if !self.paths.insert(path.to_string()) {
            let message = format!("two nodes have the path {path}");
            return Err(Issue::plain(path, message));
        }
        if self.paths.len() > 1 {
            self.json.push(',');
        }
        Ok(())
    }

    /// Writes a node.
    fn node(
        &mut self,
        path: &str,
        attributes: &Attributes,
        inherits: &BTreeMap<String, String>,
        children: BTreeMap<String, String>,
    ) -> Result<(), Issue> {
        self.open(path)?;
        self.used.extend(attributes.keys().cloned());
        let mut node = BTreeMap::from([("path".to_string(), text(path))]);
        let maps = [("children", children), ("inherits", inherits.clone())];
        for (member, map) in maps {
            if !map.is_empty() {
                node.insert(member.to_string(), texts(map));
            }
        }
        if !attributes.is_empty() {
            let attributes = Value::Object(attributes.clone());
            node.insert("attributes".to_string(), attributes);
        }
        write_value(&mut self.json, &Value::Object(node))
            .map_err(|e| Issue::plain(path, e.to_string()))
    }

    /// Writes a baked node straight from its packed mesh, unless an equal one is written.
    fn baked(&mut self, child: &BakedChild) -> Result<(), Issue> {
        if !self.baked.insert(child.path.clone()) {
            return Ok(());
        }
        self.open(&child.path)?;
        let geometry = if child.curve_counts.is_empty() {
            "usd::usdgeom::mesh"
        } else {
            "usd::usdgeom::basiscurves"
        };
        for key in ["ifcxparam::baked", geometry] {
            self.used.insert(key.to_string());
        }
        if child.envelope {
            self.used.insert("usd::usdgeom::visibility".to_string());
        }
        self.json.push_str("{\"attributes\":");
        (child.write_attributes(&mut self.json)).expect("a baked mesh has only finite points");
        if !child.inherits.is_empty() {
            self.json.push_str(",\"inherits\":");
            write_value(&mut self.json, &texts(child.inherits.clone())).expect("strings");
        }
        self.json.push_str(",\"path\":");
        write_string(&mut self.json, &child.path);
        self.json.push('}');
        Ok(())
    }

    /// Cuts an occurrence by the voids `hosted` of the openings in it and by those of its generated children, and writes it. Writes it
    /// without a result, and gives false, when it or a child that it generates cannot be cut.
    fn settle(
        &mut self,
        written: &Written<'_, '_>,
        (evaluation, bake): (&Evaluation, &Bake),
        hosted: Option<&Hosted<'_>>,
        run: &mut FileRun,
        kernel: &mut dyn Kernel,
    ) -> Result<bool, Issue> {
        let path = written.occurrence.path;
        // Of nodes that are in the file only with the result.
        let mut notices = Vec::new();
        // Asked once, here: `cuts` takes every generated child once and looks into none of them.
        let cuts = match hosted.is_some() || generates_voids(bake) {
            true => self.cuts(path, (evaluation, bake), hosted, run, kernel, &mut notices),
            false => Ok(Cuts::default()),
        };
        match cuts {
            Ok(mut cuts) => {
                self.issues.append(&mut notices);
                if !cuts.opened.is_empty() {
                    let opened = std::mem::take(&mut cuts.opened);
                    self.opened.insert(path.to_string(), opened);
                }
                self.occurrence(written, evaluation, bake, &cuts)
                    .map(|()| true)
            }
            Err(e) => {
                let why = match e.code() {
                    Some(code) => Diagnostic::new(Some("evaluation"), Some(code), e.to_string()),
                    None if run.stopped().is_some() => halt(run.stopped()),
                    None => pending(e.to_string()),
                };
                self.issues.push(Issue::on(path)(why));
                let marker = |code| object([("status", text("failed")), ("reason", text(code))]);
                let marker = e.code().map(marker);
                self.unwritten(written.occurrence, written.node, marker)
                    .map(|()| false)
            }
        }
    }

    /// The cuts of the instance at `path` and of the generated children in it, those first. Adds to `notices` what there is to say of
    /// those that are not cut.
    fn cuts(
        &self,
        path: &str,
        (evaluation, bake): (&Evaluation, &Bake),
        hosted: Option<&Hosted<'_>>,
        run: &mut FileRun,
        kernel: &mut dyn Kernel,
        notices: &mut Vec<Issue>,
    ) -> Result<Cuts, CutError> {
        #[cfg(test)]
        work_tests::WALKED.with(|n| n.set(n.get() + 1));
        let mut cuts = Cuts {
            draws: bake.children().values().any(|child| !child.envelope),
            ..Cuts::default()
        };
        let not_cut = not_cut(evaluation, bake);
        let mut plan = CutPlan::default();
        // Whether a host that is not cut generates an opening. It gets no stamp, so none is planned.
        let mut whole = false;
        if let (Some(hosts), None) = (hosted, not_cut) {
            hosts.plan_voids(path, &mut plan)?;
        }
        let mut beside = Vec::new();
        let generated = evaluation.generated_children(path);
        for (site, (_, child)) in utf16_order(evaluation.shared_children()) {
            let (at, drawn) = (&generated[site].path, &bake.shared_children()[site]);
            let inner = self.cuts(at, (child, drawn), None, run, kernel, notices)?;
            cuts.draws |= inner.draws;
            // A placement that is not finite is refused where the child is written.
            let placement = evaluation.shared_transform(site);
            let transform = placement.and_then(|placement| matrix(Some(&placement)));
            if drawn.voids().next().is_none() {
                beside.extend(inner.draws.then_some(at));
            } else if not_cut.is_some() {
                whole = true;
            } else if let Some(transform) = transform {
                for (name, void) in drawn.voids() {
                    plan.add((at, name, void, transform))?;
                }
            }
            cuts.children.insert(site.clone(), inner);
        }
        let opened = hosted.is_some() && not_cut.is_some();
        if plan.entries.is_empty() && !whole && !opened {
            return Ok(cuts);
        }
        let mut own = Vec::new();
        for at in beside {
            let message = "it is a node of its own in a host with openings, which do not cut it";
            own.push(Issue::plain(at, message.to_string()));
        }
        own.extend(not_cut.map(|message| Issue::plain(path, message.to_string())));
        if not_cut.is_some() {
            match whole {
                true => notices.append(&mut own),
                false => cuts.opened = own,
            }
            return Ok(cuts);
        }
        notices.append(&mut own);
        if self.source.exhausted() {
            let part = "#".to_string();
            return Err(CutError::Pending { part });
        }
        cuts.host = Some(run.cut(path, bake, &plan.materialize(), kernel)?);
        Ok(cuts)
    }

    /// Writes an occurrence, its baked nodes and its generated children.
    fn occurrence(
        &mut self,
        written: &Written<'_, '_>,
        evaluation: &Evaluation,
        bake: &Bake,
        cuts: &Cuts,
    ) -> Result<(), Issue> {
        let Written {
            occurrence,
            node,
            composition,
            document,
        } = written;
        let path = occurrence.path;
        // A generated opening belongs to its product. Another host that names it is in no cut plan.
        if generates_voids(bake) {
            let mut openings = BTreeSet::new();
            generated_openings(path, evaluation, bake, &mut openings);
            // One index for the file, and none for a file without such openings.
            let hosts = (self.first_hosts).get_or_init(|| Parents::first_hosts(self.input));
            let edges = openings
                .iter()
                .filter_map(|o| Some((*hosts.get(o.as_str())?, o)));
            let first = edges.min_by(|a, b| utf16_cmp(a.0, b.0).then_with(|| utf16_cmp(a.1, b.1)));
            if let Some((host, opening)) = first {
                let why = format!("opening {opening} belongs to its generating product");
                return Err(Issue::node(host, "validation", "generatedOpening", why));
            }
        }
        evaluation.supplied_meshes(&mut self.meshes);
        let json = self.document(evaluation.document_digest());
        self.pinned.insert(evaluation.document_digest().to_string());

        let mut attributes = node.attributes.clone();
        // What reads only the type node's values is on the type node, where there is one.
        let on_type = match occurrence.of {
            InputOf::Type(_) => document.definition().type_properties(),
            InputOf::Definition(_) => BTreeSet::new(),
        };
        let own = evaluation.properties().iter();
        attributes.extend(
            own.filter(|(key, _)| !on_type.contains(key.as_str()))
                .map(|(key, v)| (key.clone(), v.clone())),
        );
        attributes.extend(evaluation.ifc().map(|ifc| (IFC.to_string(), ifc)));
        let composed = composition.occurrence.attrs.iter();
        let composed = composed
            .filter(|(key, _)| key.starts_with("ifcxparam::"))
            .map(|(key, v)| (key.to_string(), (*v).clone()))
            .collect();
        let derived = record(path, &json, &composed, evaluation, (bake, cuts))?;
        attributes.insert(DERIVED.to_string(), derived);

        let mut children = self.outputs(path, evaluation, (bake, cuts))?;
        for (name, child) in &occurrence.children {
            if children.insert(name.clone(), child.clone()).is_some() {
                let message = format!("the writer writes the child {name}");
                return Err(Issue::plain(path, message));
            }
        }
        self.node(path, &attributes, &node.inherits, children)
    }

    /// Writes an occurrence without a result, marked if it failed. `stop` is the limit that stopped the file. Fails with why, and nothing written,
    /// when it is not evaluable.
    fn unevaluated(
        &mut self,
        occurrence: &InputOccurrence<'_>,
        node: &Node,
        failure: &InstanceFailure,
        stop: Option<&FileStop>,
    ) -> Result<(), Vec<Issue>> {
        let (marker, why) = explain(occurrence.path, failure, stop);
        if why.iter().any(Issue::refuses) {
            return Err(why);
        }
        self.issues.extend(why);
        self.unwritten(occurrence, node, marker).map_err(one)
    }

    /// Writes a host without a result, since its opening at `opening` is not finished.
    fn waits(
        &mut self,
        occurrence: &InputOccurrence<'_>,
        node: &Node,
        opening: &str,
    ) -> Result<(), Issue> {
        let why = pending(format!(
            "pending: the opening {opening} in it is not finished"
        ));
        self.issues.push(Issue::on(occurrence.path)(why));
        self.unwritten(occurrence, node, None)
    }

    /// Writes an occurrence with no outputs. One without a marker is unfinished, and so may be a host that waits for it.
    fn unwritten(
        &mut self,
        occurrence: &InputOccurrence<'_>,
        node: &Node,
        marker: Option<Value>,
    ) -> Result<(), Issue> {
        if marker.is_none() {
            self.unfinished.insert(occurrence.path.to_string());
        }
        let mut attributes = node.attributes.clone();
        attributes.extend(marker.map(|m| (STALE.to_string(), m)));
        if let InputOf::Definition(pin) = occurrence.of {
            self.pinned.insert(pin.digest.to_string());
        }
        let children = occurrence.children.clone();
        self.node(occurrence.path, &attributes, &node.inherits, children)
    }

    /// Writes the baked nodes and the generated children of the instance at `path`, and gives the
    /// children it has of them.
    fn outputs(
        &mut self,
        path: &str,
        evaluation: &Evaluation,
        (bake, cuts): (&Bake, &Cuts),
    ) -> Result<BTreeMap<String, String>, Issue> {
        let mut children = BTreeMap::new();
        let defaults = evaluation.default_materials();
        for (name, child) in (cuts.host.as_ref()).map_or(bake.children(), |host| &host.children) {
            if let Some(uri) = defaults.get(name) {
                let message = format!(
                    "{name} has the default material {uri}: its baked node names no material"
                );
                self.issues.push(Issue::plain(path, message));
            }
            self.baked(child)?;
            children.insert(name.clone(), child.path.clone());
        }
        let generated = evaluation.generated_children(path);
        // By UTF-8, and not by UTF-16 as in `cuts`: it is the order of the nodes in `data`, for which the specification has no rule,
        // and another one would change the bytes of files of 1.0.
        for (site, (_, child)) in evaluation.shared_children() {
            let at = &generated[site];
            if children.contains_key(&at.child_name) {
                let message = format!("duplicate child name {}", at.child_name);
                return Err(Issue::plain(path, message));
            }
            let Some(placement) = evaluation.shared_transform(site) else {
                let message = "its placement in its parent is not finite".to_string();
                return Err(Issue::plain(&at.path, message));
            };
            let none = Cuts::default();
            let cuts = cuts.children.get(site).unwrap_or(&none);
            self.generated(at, placement, child, (&bake.shared_children()[site], cuts))?;
            children.insert(at.child_name.clone(), at.path.clone());
        }
        Ok(children)
    }

    /// Writes the child of an `element`, which has no definition and no derived record: the record of the
    /// instance lists its baked nodes.
    fn element(
        &mut self,
        at: &GeneratedChild,
        placement: Value,
        (evaluation, element): (&Evaluation, &ElementChild),
        baked: (&Bake, &Cuts),
    ) -> Result<(), Issue> {
        let mut attributes = evaluation.properties().clone();
        attributes.insert(CLASS.to_string(), class_of(&element.class));
        attributes.insert(XFORM.to_string(), placement);
        attributes.extend(evaluation.ifc().map(|ifc| (IFC.to_string(), ifc)));
        let mut inherits = BTreeMap::new();
        if let Some(Value::Object(material)) = &element.material {
            if let Some(Value::String(path)) = material.get("ref") {
                inherits.insert("material".to_string(), path.clone());
            }
            if let Some(Value::String(uri)) = material.get("uri") {
                let message =
                    format!("it has the default material {uri}: its node names no material");
                self.issues.push(Issue::plain(&at.path, message));
            }
        }
        let children = self.outputs(&at.path, evaluation, baked)?;
        self.node(&at.path, &attributes, &inherits, children)
    }

    /// Writes a generated child, which has no type node and holds the resolved value of every input
    /// (`docs/spec-sketch.md`, `use` and slots), with its own baked nodes and children.
    fn generated(
        &mut self,
        at: &GeneratedChild,
        placement: Value,
        evaluation: &Evaluation,
        baked: (&Bake, &Cuts),
    ) -> Result<(), Issue> {
        if let Some(element) = evaluation.element() {
            return self.element(at, placement, (evaluation, element), baked);
        }
        let pinned = evaluation.document_digest();
        let json = self.document(pinned);
        self.pinned.insert(pinned.to_string());
        let key = definition_key(string(&json, "id"));
        let mut attributes = evaluation.properties().clone();
        attributes.insert(CLASS.to_string(), class(&at.path, &json)?);
        attributes.insert(REF.to_string(), reference(&json, pinned));
        attributes.insert(XFORM.to_string(), placement);
        for (id, v) in evaluation.input_values() {
            let v = (self.named(&v)).map_err(|message| no_material(&at.path, message))?;
            let slot = row_of(&json, &id) == Some("slot");
            attributes.insert(input_key(&key, &id, slot), v);
        }
        attributes.extend(evaluation.ifc().map(|ifc| (IFC.to_string(), ifc)));
        let derived = record(&at.path, &json, &attributes, evaluation, baked)?;
        attributes.insert(DERIVED.to_string(), derived);
        let children = self.outputs(&at.path, evaluation, baked)?;
        self.node(&at.path, &attributes, &BTreeMap::new(), children)
    }

    /// Writes the documents, the meshes and the project node, then the header and the schemas.
    fn finish(mut self) -> Result<String, Vec<Issue>> {
        let project = (self.input.nodes.iter())
            .find(|node| node.path == self.input.project)
            .expect("the input was read with its project");
        let mut children = project.children.clone();
        let mut list = |family: &str, digest: &str, path: &str| {
            let hex = digest.trim_start_matches("sha256-");
            children.insert(format!("{family}:{hex}"), path.to_string());
        };
        let none = BTreeMap::new();
        // The schemas read them after the texts are gone.
        for digest in self.pinned.clone() {
            self.document(&digest);
        }
        for (digest, json) in self.source.read.take() {
            let path = identity_uuid(&format!("definition/{digest}"));
            let attributes = Attributes::from([(DEFINITION.to_string(), Value::String(json))]);
            list("definition", &digest, &path);
            (self.node(&path, &attributes, &none, BTreeMap::new())).map_err(one)?;
        }
        for (digest, mesh) in std::mem::take(&mut self.meshes) {
            let path = identity_uuid(&format!("mesh/{digest}"));
            // Its digest is that of these bytes, so writing it anew gives them again.
            let mut json = String::new();
            write_geometry(&mut json, &mesh).expect("a supplied mesh has only finite points");
            let attributes = Attributes::from([(MESH.to_string(), Value::String(json))]);
            list("mesh", &digest, &path);
            (self.node(&path, &attributes, &none, BTreeMap::new())).map_err(one)?;
        }
        let mut attributes = project.attributes.clone();
        let profile = self.input.profile.iter().map(|r| text(r)).collect();
        let mut profile = BTreeMap::from([("representations".to_string(), Value::Array(profile))]);
        let cut_height = self.input.cut_height.map(Value::Number);
        profile.extend(cut_height.map(|h| ("cutHeight".to_string(), h)));
        attributes.insert(BAKE_PROFILE.to_string(), Value::Object(profile));
        (self.node(project.path, &attributes, &project.inherits, children)).map_err(one)?;

        let schemas = self.schemas()?;
        self.json.push_str("],\"header\":");
        let header = Value::Object(self.input.header.clone());
        let write = |json: &mut String, v: &Value| {
            write_value(json, v).map_err(|e| vec![Issue::input("/schemas", e.to_string())])
        };
        write(&mut self.json, &header)?;
        self.json.push_str(",\"imports\":[],\"schemas\":");
        write(&mut self.json, &Value::Object(schemas))?;
        self.json.push('}');
        Ok(self.json)
    }

    /// The descriptor of a key other than an input's.
    fn descriptor(&self, key: &str) -> Option<&Value> {
        let given = || self.input.schemas.get(key).or_else(|| stock().get(key));
        published().core_descriptor(key).or_else(given)
    }

    /// Each key without a descriptor that `nodes` hold or that is a property of one of `documents`,
    /// whether an occurrence will have it or not. What only a generated child has is found in
    /// [`Self::schemas`].
    fn undescribed(
        &self,
        nodes: &BTreeMap<String, Node>,
        documents: &BTreeMap<Pin<'_>, Loaded>,
    ) -> Vec<Issue> {
        let held = nodes.values().flat_map(|node| node.attributes.keys());
        let held = held.map(String::as_str);
        let properties =
            (documents.values()).flat_map(|loaded| loaded.document.definition().property_keys());
        let keys: BTreeSet<&str> = held
            .filter(|key| !key.starts_with("ifcxparam::"))
            .chain(properties)
            .collect();
        (keys.into_iter())
            .filter(|key| self.descriptor(key).is_none())
            .map(no_descriptor)
            .collect()
    }

    /// The descriptor of every key used, and of every input of a definition that a node pins.
    fn schemas(&mut self) -> Result<Attributes, Vec<Issue>> {
        let mut schemas = Attributes::new();
        for digest in self.pinned.clone() {
            let document = self.document(&digest);
            let key = definition_key(string(&document, "id"));
            let Some(Value::Object(inputs)) = document.get_member("inputs") else {
                continue;
            };
            for id in inputs.keys() {
                let row = row_of(&document, id);
                if let Some(v) = row.and_then(|row| published().input_descriptor(row)) {
                    schemas.insert(input_key(&key, id, row == Some("slot")), v.clone());
                }
            }
        }
        let mut lacking = Vec::new();
        for key in &self.used {
            if schemas.contains_key(key) {
                continue;
            }
            match self.descriptor(key) {
                Some(v) => {
                    schemas.insert(key.clone(), v.clone());
                }
                None => lacking.push(no_descriptor(key)),
            }
        }
        match lacking.is_empty() {
            true => Ok(schemas),
            false => Err(lacking),
        }
    }
}

fn no_descriptor(key: &str) -> Issue {
    let message = format!("the file uses {key}, whose descriptor is missing");
    Issue::input("/schemas", message)
}

/// The row of the generated-schema projection that the input `id` of `document` takes.
fn row_of<'d>(document: &'d Value, id: &str) -> Option<&'d str> {
    match document
        .get_member("inputs")?
        .get_member(id)?
        .get_member("type")?
    {
        Value::String(name) => Some(name),
        Value::Object(m) if m.contains_key("slot") => Some("slot"),
        Value::Object(m) if m.contains_key("enum") => Some("enum"),
        _ => None,
    }
}

/// The derived record of the instance at `path`, with `composed` its composed attributes.
fn record(
    path: &str,
    document: &Value,
    composed: &Attributes,
    evaluation: &Evaluation,
    (bake, cuts): (&Bake, &Cuts),
) -> Result<Value, Issue> {
    let inputs = inputs_hash(document, composed);
    let inputs = inputs.map_err(|e| Issue::plain(path, e.to_string()))?;
    let stamp = Stamp {
        inputs_hash: &inputs,
        evaluator: EVALUATOR,
    };
    Ok(match &cuts.host {
        Some(host) => evaluation.derived_cut(bake, host, stamp),
        None => evaluation.derived(bake, stamp),
    })
}

/// The descriptors of the stock keys the writer itself writes, as `ifc@v5a.ifcx`, `prop@v5a.ifcx` and
/// `usd@v1.ifcx` of ifcx.dev have them. They state no licence (`docs/README.md`,
/// Licence), so the package of this crate leaves the file out, and only `.cargo/config.toml` of the
/// repository names it. For basiscurves the 1.1 descriptor adds the run lengths, type and wrap
/// to the points of usd@v1 (Annex C item 215).
fn stock() -> &'static Attributes {
    static STOCK: OnceLock<Attributes> = OnceLock::new();
    STOCK.get_or_init(|| {
        match parse(include_str!(env!(
            "IFCX_PARAM_STOCK_SCHEMAS",
            "the feature `layer` needs the stock schemas, which the published crate leaves out \
        because their licence is unclear: build it in a checkout of \
        https://github.com/LTplus-AG/ifcx-param"
        ))) {
            Ok(Value::Object(schemas)) => schemas,
            _ => unreachable!("the stock schemas are an object"),
        }
    })
}

/// [`write`] with the input as JSON text, and what it gives as the JSON a binding returns:
/// `{ok: true, issues}` and the file, or `{ok: false, issues}`.
pub fn write_json(
    input: &str,
    resolver: &dyn Resolve,
    limits: FileLimits,
    kernel: &mut dyn Kernel,
) -> (Option<String>, String) {
    let result = match crate::jcs::parse_document(input) {
        Ok(input) => write(&input, resolver, limits, kernel),
        Err(e) => Err(vec![Issue::input("", e.to_string())]),
    };
    let (json, issues) = match result {
        Ok(layer) => (Some(layer.json), layer.issues),
        Err(issues) => (None, issues),
    };
    let report = object([
        ("ok", Value::Bool(json.is_some())),
        (
            "issues",
            Value::Array(issues.iter().map(Issue::to_json).collect()),
        ),
    ]);
    let report = canonical_string(&report).expect("a report has only finite numbers");
    (json, report)
}

/// Bakes the evaluation of `flex` and gives what a binding returns, as JSON text: the lists of
/// [`report`], and for an instance that baked also `checks` and `sourceHash` as [`Flex::to_json`] gives them,
/// `children` and `sharedChildren`. A baked child has its `attributes`, its `inherits` unless it is an
/// envelope or its material is a URI, its `outputDigest` and its `path`. A shared child has `children`,
/// `sharedChildren` and `sourceHash` of its own, and its `placement`, the value of `usd::xformop`. The child
/// of an `element` stands there too, with its `class` and `material` in place of `sourceHash`.
///
/// The text is written straight from the packed meshes.
pub fn bake_json(flex: &Flex, kernel: &mut dyn Kernel) -> String {
    let refused = |found: &[Diagnostic]| {
        canonical_string(&report(found)).expect("a report has only finite numbers")
    };
    let Some(evaluation) = flex.evaluation() else {
        return refused(&flex.diagnostics());
    };
    let bake = match evaluation.bake(kernel) {
        Ok(bake) => bake,
        Err(e) => return refused(&[bake_diagnostic(&e)]),
    };
    let mut out = String::from("{\"checks\":");
    write_value(&mut out, &checks_json(flex.checks())).expect("strings");
    baked_members(&mut out, evaluation, &bake);
    out.push_str(",\"diagnostics\":[],\"unsupported\":[]}");
    out
}

/// Writes the members of an instance that baked, each after a comma.
fn baked_members(out: &mut String, evaluation: &Evaluation, bake: &Bake) {
    out.push_str(",\"children\":{");
    for (i, (name, child)) in bake.children().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_string(out, name);
        out.push_str(":{\"attributes\":");
        (child.write_attributes(out)).expect("a baked mesh has only finite points");
        if !child.inherits.is_empty() {
            out.push_str(",\"inherits\":");
            write_value(out, &texts(child.inherits.clone())).expect("strings");
        }
        out.push_str(",\"outputDigest\":");
        write_string(out, &child.output_digest);
        out.push_str(",\"path\":");
        write_string(out, &child.path);
        out.push('}');
    }
    out.push('}');
    if !evaluation.shared_children().is_empty() {
        out.push_str(",\"sharedChildren\":{");
        for (i, (site, (_, child))) in evaluation.shared_children().iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            write_string(out, site);
            out.push_str(":{\"placement\":");
            let placement = evaluation.shared_transform(site).unwrap_or(Value::Null);
            write_value(out, &placement).expect("a transform has only finite numbers");
            baked_members(out, child, &bake.shared_children()[site]);
            out.push('}');
        }
        out.push('}');
    }
    match evaluation.element() {
        Some(element) => {
            out.push_str(",\"class\":");
            write_string(out, &element.class);
            if let Some(material) = &element.material {
                out.push_str(",\"material\":");
                write_value(out, material).expect("strings");
            }
        }
        None => {
            out.push_str(",\"sourceHash\":");
            write_string(out, evaluation.source_hash());
        }
    }
}

#[cfg(test)]
mod work_tests;

#[cfg(test)]
mod elevation_tests {
    use super::work_tests::COMPOSED;
    use super::{parse, BTreeMap, Node, Parents, CLASS, XFORM};
    use std::cell::Cell;

    thread_local! {
        pub(super) static VISITS: Cell<usize> = const { Cell::new(0) };
    }

    #[test]
    fn direct_hosts_need_no_attribute_map_per_child() {
        let mut host = Node::default();
        host.attributes.insert(CLASS.into(), super::text("wall"));
        let nodes = BTreeMap::from([("host".to_string(), host)]);
        let hosts = super::Hosts::default();
        COMPOSED.with(|v| v.set(0));
        for _ in 0..16 {
            let host = super::HostAttributes::new(&nodes, "host", &hosts).unwrap();
            assert_eq!(host.get(CLASS), Some(&super::text("wall")));
        }
        assert_eq!(COMPOSED.with(Cell::get), 0);
    }

    #[test]
    fn host_lookups_follow_composition() {
        let mut nodes = BTreeMap::new();
        for i in 0..=crate::carrier::MAX_DEPTH + 1 {
            let mut node = Node::default();
            if i != 0 {
                node.inherits.insert("base".into(), (i - 1).to_string());
            }
            if i == 0 || i == 3 {
                node.attributes
                    .insert("Width".into(), super::text(&i.to_string()));
            }
            nodes.insert(i.to_string(), node);
        }
        let mut branch = Node::default();
        branch.inherits.insert("one".into(), "1".into());
        branch.inherits.insert("two".into(), "2".into());
        nodes.insert("both".into(), branch);
        let mut duplicate = Node::default();
        duplicate.inherits.insert("one".into(), "0".into());
        duplicate.inherits.insert("two".into(), "0".into());
        nodes.insert("duplicate".into(), duplicate);
        let mut shadow = Node::default();
        shadow.inherits.insert("base".into(), "0".into());
        shadow.attributes.insert("Width".into(), super::Value::Null);
        nodes.insert("shadow".into(), shadow);
        for (name, target) in [("x", "y"), ("y", "x")] {
            let mut node = Node::default();
            node.inherits.insert("base".into(), target.into());
            nodes.insert(name.into(), node);
        }
        for i in 1..=crate::carrier::MAX_DEPTH + 1 {
            let mut node = Node::default();
            node.inherits.insert("base".into(), format!("d{}", i - 1));
            nodes.insert(format!("d{i}"), node);
        }
        let hosts = super::Hosts::default();
        for path in nodes.keys() {
            let expected = super::composed(&nodes, path);
            let host = super::HostAttributes::new(&nodes, path, &hosts);
            assert_eq!(expected.is_some(), host.is_some());
            assert_eq!(
                host.as_ref().and_then(|h| h.get("Width")),
                expected.and_then(|n| n.attrs.get("Width").copied())
            );
        }
    }

    #[test]
    fn shared_hosts_resolve_each_requested_field_once() {
        for size in [16, 32] {
            let mut nodes = BTreeMap::new();
            let mut host = Node::default();
            for i in 0..size {
                let name = format!("p{i}");
                let mut parent = Node::default();
                parent.attributes.insert(name.clone(), super::text(&name));
                host.inherits.insert(name.clone(), name.clone());
                nodes.insert(name, parent);
            }
            nodes.insert("host".into(), host);
            let mut hosts = super::Hosts::default();
            let added = BTreeMap::from([("p0".to_string(), super::text("another"))]);
            COMPOSED.with(|n| n.set(0));
            for i in 0..size {
                let host = super::HostAttributes::new(&nodes, "host", &hosts).unwrap();
                assert_eq!(host.get("p0"), Some(&super::text("p0")));
                let child = format!("child{i}");
                let own = &mut nodes.entry(child.clone()).or_default().attributes;
                hosts.published(&child, own, &added);
                own.extend(added.clone());
            }
            assert_eq!(COMPOSED.with(Cell::get), 1);
            hosts.published("p1", &nodes["p1"].attributes, &added);
            nodes.get_mut("p1").unwrap().attributes.extend(added);
            let host = super::HostAttributes::new(&nodes, "host", &hosts).unwrap();
            assert_eq!(host.get("p0"), None);
            assert_eq!(COMPOSED.with(Cell::get), 2);
        }
    }

    #[test]
    fn view_cuts_share_the_walk_to_the_storey() {
        let parents = Parents {
            first: BTreeMap::from([
                ("a", "level"),
                ("b", "a"),
                ("c", "b"),
                ("d", "b"),
                ("x", "y"),
                ("y", "x"),
                ("z", "x"),
            ]),
            shared: BTreeMap::new(),
        };
        let mut nodes = BTreeMap::new();
        let mut storey = Node::default();
        storey.attributes.insert(
            CLASS.into(),
            parse(r#"{"code":"IfcBuildingStorey"}"#).unwrap(),
        );
        nodes.insert(String::from("level"), storey);
        for (name, z) in [
            ("a", "1e16"),
            ("b", "-1e16"),
            ("c", "1"),
            ("d", "2"),
            ("x", "1"),
            ("y", "1"),
            ("z", "1"),
        ] {
            let mut node = Node::default();
            let transform =
                format!(r#"{{"transform":[[1,0,0,0],[0,1,0,0],[0,0,1,0],[0,0,{z},1]]}}"#);
            node.attributes
                .insert(XFORM.into(), parse(&transform).unwrap());
            nodes.insert(name.into(), node);
        }
        let mut cache = BTreeMap::new();
        let hosts = super::Hosts::default();
        VISITS.with(|v| v.set(0));
        for (name, expected) in [
            ("c", Some(1.0)),
            ("d", Some(2.0)),
            ("b", Some(0.0)),
            ("z", None),
            ("y", None),
        ] {
            assert_eq!(
                parents.elevation(&nodes, name, &mut cache, &hosts),
                expected
            );
        }
        assert_eq!(VISITS.with(Cell::get), nodes.len());

        // Openings walk the same way up, whichever of them comes first.
        for order in [["c", "d", "b", "z", "y"], ["y", "z", "b", "d", "c"]] {
            let mut heights = BTreeMap::new();
            VISITS.with(|v| v.set(0));
            for name in order {
                let height = parents.opening_height(&nodes, name, &mut heights, &hosts);
                assert_eq!(height.ok(), Some(cache[name]), "{name}");
            }
            assert_eq!(VISITS.with(Cell::get), nodes.len());
        }
    }
}
