// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! JavaScript bindings of [`ifcx_param::document`], the document API of ADR 0020 (D1, D16).
//! Every value crosses as JSON text, which the npm package's wrapper parses: the crate's JSON
//! is RFC 8785, so numbers read back as the same doubles. No kernel: flex returns records.

use std::alloc::System;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;

use cap::Cap;
use ifcx_param::carrier::Node;
use ifcx_param::definition::{Catalogs, Context, Evaluation, Handedness, Meshes, Resolve};
use ifcx_param::document::{report, report_within, Diagnostic, Document, Form};
use ifcx_param::jcs::{canonical_string, parse, Value};
use wasm_bindgen::prelude::*;

/// A loaded definition document, the documents given with it, and the catalog packages it has read
/// from them.
#[wasm_bindgen]
pub struct ParamDocument(Document, Documents, Catalogs);

/// Documents and supplied meshes by digest, every mesh given on the pin list, and the live bytes
/// past which the call in progress is pending.
#[derive(Default)]
struct Documents(BTreeMap<String, String>, Meshes, Cell<usize>);

/// Counts the live bytes of the module, so that a call is measured by what it uses itself and not
/// by the linear memory, which never shrinks.
#[global_allocator]
static LIVE: Cap<System> = Cap::new(System, usize::MAX);

/// The live bytes a load or an evaluation may add. The JSON values of its result take about as much
/// again and [`FRAME`] for each frame, at most 135 MiB (`limitFrames`). Its text is written once the
/// evaluation is freed. That keeps a call at about 1 GiB (`spec/limits.md`, Watchdogs).
const LIMIT: usize = 402_653_184;

/// The bytes of the JSON values of one frame with both axes, the largest.
const FRAME: usize = 565;

/// The live bytes past which every call is pending, whatever it adds: what is left of the 4 GiB a
/// wasm module can address is about what one call can take.
const FULL: usize = 3_221_225_472;

/// Reads the tables the crate keeps once it has used them, so that no call counts them as its own:
/// the schemas and the settable attributes.
const TABLES: &str = r#"{"form": "canonical", "kind": "definition", "id": "a.org/b",
    "version": "1.0.0", "language": "ifcx-param/1.0", "ifc": {"type": {"Name": 1}}}"#;

/// Makes sure that `ahead` bytes are free, in one step. The allocator grows the linear memory by 64 KiB
/// where it runs out, and in Node each growth costs a few tenths of a millisecond, whatever its size,
/// which came to most of the time of a large evaluation.
fn grow(ahead: usize) {
    let mut room: Vec<u8> = Vec::new();
    // Where there is no such room, the allocator still finds what it can.
    let _ = room.try_reserve_exact(ahead);
    // Used, so that the compiler keeps the allocation. Freed, it stays part of the linear memory.
    std::hint::black_box(&room);
}

/// Keeps a quarter of the live bytes free, at least 1 MiB, asked again once half of that is used.
fn keep_ahead() {
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    let live = LIVE.allocated();
    if live >= ASKED.load(Ordering::Relaxed) {
        let ahead = (live / 4).max(1 << 20);
        grow(ahead);
        ASKED.store(live + ahead / 2, Ordering::Relaxed);
    }
}

impl Documents {
    /// Starts a call that may add [`LIMIT`] live bytes.
    fn start(&self) -> &Self {
        static READ: Once = Once::new();
        READ.call_once(|| drop(Document::load(TABLES)));
        self.2.set(FULL.min(LIVE.allocated().saturating_add(LIMIT)));
        self
    }
}

impl Resolve for Documents {
    fn resolve(&self, _: &str, digest: &str) -> Option<String> {
        self.0.get(digest).cloned()
    }

    fn meshes(&self) -> Option<&Meshes> {
        Some(&self.1)
    }

    /// Asked at each step of a load or an evaluation, so the memory grows here too.
    fn exhausted(&self) -> bool {
        keep_ahead();
        let past = LIVE.allocated() > self.2.get();
        if past {
            // Stopped work is dropped and leaves room again, so nothing fits until the next call.
            self.2.set(0);
        }
        past
    }
}

#[wasm_bindgen]
impl ParamDocument {
    /// Loads a definition document from JSON text, in source or canonical form. Throws, as a
    /// string, the JSON report `{"diagnostics", "unsupported"}` when it does not load.
    pub fn load(text: &str) -> Result<ParamDocument, String> {
        Self::load_with(text, Vec::new(), Vec::new(), None)
    }

    /// Local canonical definitions and lookup packages, and supplied meshes, indexed by their
    /// computed digest. Keep the same resolver for slot candidates when the document is flexed.
    /// Each list of a thrown report holds about `max_bytes` of JSON at most.
    pub fn load_with(
        text: &str,
        documents: Vec<String>,
        meshes: Vec<String>,
        max_bytes: Option<usize>,
    ) -> Result<ParamDocument, String> {
        let mut found = Documents::default();
        for bytes in documents {
            let value =
                ifcx_param::jcs::parse_document(&bytes).map_err(|e| format!("documents: {e}"))?;
            let canonical = json(&value)?;
            found
                .0
                .insert(ifcx_param::hash::digest(canonical.as_bytes()), canonical);
        }
        for bytes in meshes {
            let value =
                ifcx_param::jcs::parse_document(&bytes).map_err(|e| format!("meshes: {e}"))?;
            let canonical = json(&value)?;
            let digest = ifcx_param::hash::digest(canonical.as_bytes());
            found.1.pin(digest.clone());
            (found.1.insert(digest, &canonical)).map_err(|code| format!("meshes: {code}"))?;
        }
        Document::load_with(text, found.start())
            .map(|doc| Self(doc, found, Catalogs::default()))
            .map_err(|e| {
                json(&e.report_within(max_bytes.unwrap_or(usize::MAX))).unwrap_or_else(|e| e)
            })
    }

    /// `source` or `canonical`: the form the document was written in.
    pub fn form(&self) -> String {
        match self.0.form() {
            Form::Source => "source",
            _ => "canonical",
        }
        .into()
    }

    /// The canonical form, in the bytes a writer stores.
    pub fn canonical(&self) -> String {
        self.0.canonical().into()
    }

    /// The inputs, derived values, checks and representations, as JSON text.
    pub fn describe(&self) -> Result<String, String> {
        json(&self.0.describe())
    }

    /// Evaluates with `values`, a JSON object of input ids to values over the defaults, under
    /// the bake profile `representations` and the context `handedness` (`normal` when absent),
    /// and returns the result as JSON text. Throws, as a string, when `values` is not a JSON
    /// object or `handedness` is neither `normal` nor `mirrored`. `context` binds the contexts the definition
    /// declares, a JSON object as `Document::context` takes it; `handedness` goes over its own.
    ///
    /// `part` is `values` or `geometry` for that part only, as `Flex::values_json` and
    /// `Flex::geometry_json` give it, with each list and map at about `max_bytes` at most, and
    /// absent for the whole result.
    pub fn flex(
        &self,
        values: &str,
        representations: Vec<String>,
        handedness: Option<String>,
        part: Option<String>,
        max_bytes: Option<usize>,
        context: Option<String>,
    ) -> Result<String, String> {
        let values = object("values", values)?;
        let context = bound(&self.0, handedness, context)?;
        let max = max_bytes.unwrap_or(usize::MAX);
        let before = LIVE.allocated();
        let flex = (self.0).flex_in(&values, &representations, &context, self.1.start());
        // The JSON values take about as much memory as the evaluation holds, and each record lists all
        // its frames, which the evaluation holds once.
        if part.as_deref() != Some("values") {
            let frames = flex.evaluation().map_or(0, Evaluation::frame_count);
            grow(LIVE.allocated().saturating_sub(before) + frames * FRAME);
        }
        let result = match part.as_deref() {
            None => flex.to_json(),
            Some("values") => flex.values_json(max),
            Some("geometry") => flex.geometry_json(max),
            Some(_) => return Err("part: not values or geometry".into()),
        };
        // Freed first: the text takes memory of its own.
        drop(flex);
        json(&result)
    }

    /// Checks the generated children that `nodes` holds of the instance at `path`, as
    /// `Evaluation::check_children` does, where the instance is evaluated as [`ParamDocument::flex`]
    /// does with its `values` in stored form. `nodes` is a JSON object of node paths to
    /// `{"attributes"?, "inherits"?}`. Gives the report `{"diagnostics", "unsupported"}` as JSON text, each list of it
    /// at about `max_bytes` at most: the errors found, or why the instance has no result. Throws, as a string, when
    /// `values` or `nodes` is not such an object.
    #[allow(clippy::too_many_arguments)]
    pub fn check_children(
        &self,
        path: &str,
        nodes: &str,
        values: &str,
        representations: Vec<String>,
        handedness: Option<String>,
        max_bytes: Option<usize>,
        context: Option<String>,
    ) -> Result<String, String> {
        let values = object("values", values)?;
        let context = bound(&self.0, handedness, context)?;
        let nodes = nodes_of(nodes)?;
        let max = max_bytes.unwrap_or(usize::MAX);
        let flex = (self.0).flex_in(&values, &representations, &context, self.1.start());
        let Some(evaluation) = flex.evaluation() else {
            return json(&report_within(&flex.diagnostics(), max));
        };
        let errors = evaluation.check_children(path, &nodes);
        let errors: Vec<Diagnostic> = errors.iter().map(Diagnostic::from).collect();
        json(&report_within(&errors, max))
    }

    /// The type node a writer writes from the row `row`, as `TypeNodes::evaluated` gives it, with
    /// `values` as [`ParamDocument::flex`] takes them given beside it: `{"attributes", "values",
    /// "unchecked"}` as JSON text, or the report `{"diagnostics", "unsupported"}` without one, each list of it at about
    /// `max_bytes` at most. `package` and `digest` pin the catalog package the row is in, one of the
    /// documents the definition was loaded with, which is read once. `part` is `values` for the
    /// `values` and `unchecked` alone, as `TypeNodes::values` gives them, or nothing for all. Throws, as a string, when
    /// `values` is not a JSON object, only one of `package` and `digest` is given or `part` is another.
    pub fn type_node(
        &self,
        row: &str,
        values: &str,
        package: Option<String>,
        digest: Option<String>,
        part: Option<String>,
        max_bytes: Option<usize>,
    ) -> Result<String, String> {
        let values = object("values", values)?;
        let whole = match part.as_deref() {
            None => true,
            Some("values") => false,
            Some(_) => return Err("part: not values".into()),
        };
        let pin = match (&package, &digest) {
            (Some(package), Some(digest)) => Some((package.as_str(), digest.as_str())),
            (None, None) => None,
            _ => return Err("package: needs a package and its digest".into()),
        };
        let rows = (self.0).type_nodes(pin, &values, self.1.start(), &self.2);
        let node = rows.and_then(|rows| {
            let (attributes, values) = match whole {
                true => {
                    let node = rows.evaluated(row, &self.1)?;
                    (Some(node.attributes), node.values)
                }
                false => (None, rows.values(row, &self.1)?),
            };
            let open = unchecked(rows.unchecked(&values));
            Ok((attributes, values, open))
        });
        let result = match node {
            Ok((attributes, values, open)) => {
                let mut node = BTreeMap::from([
                    ("unchecked".to_string(), Value::Object(open)),
                    ("values".to_string(), Value::Object(values)),
                ]);
                node.extend(attributes.map(|a| ("attributes".to_string(), Value::Object(a))));
                Value::Object(node)
            }
            Err(errors) => report_within(&errors, max_bytes.unwrap_or(usize::MAX)),
        };
        json(&result)
    }

    /// Checks the data package `text` for this definition, as `Document::check_package` does:
    /// `{"catalog"}` as JSON text, false for a lookup package, or the report `{"diagnostics",
    /// "unsupported"}` without it, each list of it at about `max_bytes` at most.
    pub fn check_package(&self, text: &str, max_bytes: Option<usize>) -> Result<String, String> {
        let result = match self.0.check_package(text, self.1.start()) {
            Ok(found) => Value::Object(BTreeMap::from([(
                "catalog".into(),
                Value::Bool(found.is_some()),
            )])),
            Err(errors) => errors.report_within(max_bytes.unwrap_or(usize::MAX)),
        };
        json(&result)
    }

    /// The source form as JSON text, or nothing when an expression has no text form.
    pub fn source(&self) -> Result<Option<String>, String> {
        // Nothing for a pending reload would read as no text form; the document loaded within
        // the limit before.
        self.1 .2.set(usize::MAX);
        self.0.to_source(&self.1).map(|v| json(&v)).transpose()
    }

    /// The number of flex cases the definition holds.
    pub fn case_count(&self) -> usize {
        self.0.case_count()
    }

    /// Flex case `index` run and compared, as JSON text, or nothing past the last. Each list
    /// and map of it holds about `max_bytes` of JSON at most.
    pub fn run_case(
        &self,
        index: usize,
        max_bytes: Option<usize>,
    ) -> Result<Option<String>, String> {
        let max = max_bytes.unwrap_or(usize::MAX);
        (self
            .0
            .run_case(index, self.1.start(), max)
            .map(|v| json(&v)))
        .transpose()
    }
}

/// The JSON form of `TypeNodes::unchecked`.
fn unchecked(tables: BTreeMap<String, Vec<String>>) -> BTreeMap<String, Value> {
    let ids = |ids: Vec<String>| Value::Array(ids.into_iter().map(Value::String).collect());
    tables.into_iter().map(|(t, open)| (t, ids(open))).collect()
}

/// `text`, the JSON text of an object that the caller names `name`.
fn object(name: &str, text: &str) -> Result<BTreeMap<String, Value>, String> {
    match parse(text) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err(format!("{name}: not a JSON object")),
        Err(e) => Err(format!("{name}: {e}")),
    }
}

/// The evaluation context of `document` that `context`, a JSON object, and `handedness` over it give.
fn bound(
    document: &Document,
    handedness: Option<String>,
    context: Option<String>,
) -> Result<Context, String> {
    let given = match context {
        Some(text) => Value::Object(object("context", &text)?),
        None => Value::Null,
    };
    let bound = document.context(&given);
    let mut bound = bound.map_err(|at| format!("context: {at} binds nothing"))?;
    if let Some(side) = handedness {
        bound.handedness = Handedness::parse(&side).ok_or("handedness: not normal or mirrored")?;
    }
    Ok(bound)
}

/// The nodes of a file by path, from a JSON object of `{"attributes"?, "inherits"?}`.
fn nodes_of(text: &str) -> Result<BTreeMap<String, Node>, String> {
    (object("nodes", text)?.into_iter())
        .map(|(path, v)| Ok((path, node(v).ok_or("nodes: not a node")?)))
        .collect()
}

/// A node, `{"attributes"?, "inherits"?}`; its other members, such as `children`, are not read.
fn node(v: Value) -> Option<Node> {
    let member = |name| match &v {
        Value::Object(m) => match m.get(name) {
            None => Some(BTreeMap::new()),
            Some(Value::Object(x)) => Some(x.clone()),
            Some(_) => None,
        },
        _ => None,
    };
    let (attributes, edges) = (member("attributes")?, member("inherits")?);
    let mut inherits = BTreeMap::new();
    for (edge, target) in edges {
        let Value::String(target) = target else {
            return None;
        };
        inherits.insert(edge, target);
    }
    Some(Node {
        attributes,
        inherits,
    })
}

/// The document digest of canonical JSON text in any bytes. Throws, as a string, the JSON
/// report when the text does not parse.
#[wasm_bindgen]
pub fn digest(text: &str) -> Result<String, String> {
    ifcx_param::document::digest(text).map_err(|d| json(&report(&d)).unwrap_or_else(|e| e))
}

/// The stored materials whose `ref` names none of `nodes`, as `carrier::missing_materials` gives them:
/// `[{"node", "attribute", "pointer"?, "material"}]` as JSON text. `nodes` is as
/// [`ParamDocument::check_children`] takes it. Throws, as a string, when it is no such object.
#[wasm_bindgen]
pub fn missing_materials(nodes: &str) -> Result<String, String> {
    let missing = ifcx_param::carrier::missing_materials(&nodes_of(nodes)?);
    let entry = |m: ifcx_param::carrier::MissingMaterial| {
        let mut entry = BTreeMap::from([
            ("node".to_string(), Value::String(m.node)),
            ("attribute".to_string(), Value::String(m.attribute)),
            ("material".to_string(), Value::String(m.material)),
        ]);
        entry.extend(m.pointer.map(|p| ("pointer".into(), Value::String(p))));
        Value::Object(entry)
    };
    json(&Value::Array(missing.into_iter().map(entry).collect()))
}

/// Runs a vector file of the conformance suite, as `conformance::run_json` does. Throws, as a string, when it
/// is none.
#[cfg(feature = "conformance")]
#[wasm_bindgen]
pub fn run_vectors(name: &str, source: &str, carriers: Vec<String>) -> Result<String, String> {
    let carriers: Vec<&str> = carriers.iter().map(String::as_str).collect();
    ifcx_param::conformance::run_json(name, source, &carriers)
}

/// The version of `ifcx-param` these bindings carry.
#[wasm_bindgen]
pub fn version() -> String {
    ifcx_param::VERSION.into()
}

/// `v` as RFC 8785 text; an error message when it holds a number JSON cannot write.
fn json(v: &Value) -> Result<String, String> {
    canonical_string(v).map_err(|e| e.to_string())
}
