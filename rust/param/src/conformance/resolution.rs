// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Value resolution and evaluation order vectors (`spec/evaluation.md`, Vectors). A flex case
//! runs through [`crate::definition::Definition`]'s flex evaluation under the bake profile
//! `Body`; a node case composes its occurrence ([`crate::carrier`]) and resolves its values
//! through [`crate::definition::Definition::evaluate_node`]. Either loads its definition with the
//! file's supplied meshes, its `pins` and `meshes`. A case whose definition, or one it
//! uses, loads as unsupported waits on the subset.

use super::*;
use crate::carrier::{
    missing_materials, Composition, CompositionError, Node, NodeFailure, CATALOG, REF,
};
use crate::definition::{Catalogs, Failure, Host, LoadError, OtherRow, Resolve, Trace};
use crate::document::{checks_json, Diagnostic, Document};
use crate::schema::pattern::decimal;

const DIAGNOSTIC: Shape = Shape::Object(
    &[
        ("kind", Shape::Str),
        ("code", Shape::Str),
        ("path", Shape::Str),
        ("at", Shape::Str),
        ("check", Shape::Str),
        ("node", Shape::Str),
        ("attribute", Shape::Str),
        ("pointer", Shape::Str),
    ],
    &["kind"],
);

const MISSING: Shape = Shape::Object(
    &[
        ("node", Shape::Str),
        ("attribute", Shape::Str),
        ("pointer", Shape::Str),
        ("material", Shape::Str),
    ],
    &["node", "attribute", "material"],
);

const EXPECT: Shape = Shape::Object(
    &[
        ("status", Shape::Str),
        ("values", Shape::Map(&Shape::Any)),
        ("uses", Shape::Map(&Shape::Map(&Shape::Any))),
        ("checks", Shape::Map(&Shape::Str)),
        (
            "otherRow",
            Shape::Object(
                &[("path", Shape::Str), ("row", Shape::Str)],
                &["path", "row"],
            ),
        ),
        ("childValues", Shape::List(&DIAGNOSTIC)),
        ("missingMaterials", Shape::List(&MISSING)),
        ("diagnostic", DIAGNOSTIC),
        ("diagnostics", Shape::List(&DIAGNOSTIC)),
        ("attributes", Shape::Map(&Shape::Any)),
    ],
    &["status"],
);

const CASE: Shape = Shape::Object(
    &[
        ("id", Shape::Str),
        ("section", Shape::Str),
        ("note", Shape::Str),
        ("definition", Shape::Str),
        (
            "flex",
            Shape::Object(
                &[
                    ("values", Shape::Map(&Shape::Any)),
                    ("context", Shape::Map(&Shape::Any)),
                ],
                &["values"],
            ),
        ),
        (
            "row",
            Shape::Object(
                &[
                    ("id", Shape::Str),
                    ("package", Shape::Str),
                    ("digest", Shape::Str),
                    ("values", Shape::Map(&Shape::Any)),
                ],
                &["id"],
            ),
        ),
        ("nodes", Shape::Map(&Shape::Any)),
        ("instance", Shape::Str),
        ("expect", EXPECT),
    ],
    &["id", "section", "expect"],
);

pub(super) fn run(file: &Value, case: &Value) -> Outcome {
    if let Err(e) = check_case(file, case, CASE, Shape::Any, &["definition", "nodes"]) {
        return Outcome::Fail(e);
    }
    // `expect` holds only its status's members (`spec/evaluation.md`, Vectors), checked before a
    // case waits, so a malformed vector never hides behind a wait.
    let expect = get(case, "expect").unwrap_or(&Value::Null);
    let status = string(get(expect, "status")).unwrap_or_default();
    let (members, required): (&[&str], _) = match status {
        "current" => (
            match get(case, "nodes") {
                Some(_) => &[
                    "status",
                    "values",
                    "uses",
                    "checks",
                    "otherRow",
                    "childValues",
                    "missingMaterials",
                ],
                None => &["status", "values", "uses", "checks", "otherRow"],
            },
            "values",
        ),
        "failed" => (&["status", "diagnostic", "values", "checks"], "diagnostic"),
        "notEvaluable" => (&["status", "diagnostics"], "diagnostics"),
        "written" => (&["status", "attributes", "values"], "attributes"),
        _ => return Outcome::Fail(format!("an expect status {status:?}")),
    };
    if get(expect, required).is_none() {
        return Outcome::Fail(format!("a {status} case without expect.{required}"));
    }
    if let Some((k, _)) = entries(Some(expect))
        .into_iter()
        .find(|(k, _)| !members.contains(&k.as_str()))
    {
        return Outcome::Fail(format!("expect.{k} is not a member of a {status} case"));
    }
    if get(case, "nodes").is_none() && get(case, "flex").is_some() == get(case, "row").is_some() {
        return Outcome::Fail("a case with a definition needs exactly one of flex and row".into());
    }
    match (get(case, "nodes"), get(case, "row")) {
        (Some(nodes), _) => node_case(file, case, nodes),
        (None, Some(row)) => type_node(file, case, row),
        (None, None) => flex(file, case),
    }
    .unwrap_or_else(Outcome::Fail)
}

/// The definition `pin` names, loaded from the bundle, or the outcome of a case when it loads
/// as unsupported; an error when it does not load.
fn load(resolve: &dyn Resolve, pin: &str) -> Result<Result<Document, Outcome>, String> {
    let text =
        (resolve.resolve(pin, "")).ok_or_else(|| format!("no definition {pin} in the bundle"))?;
    match Document::load_with(&text, resolve) {
        Ok(doc) => Ok(Ok(doc)),
        Err(ds) if ds.iter().any(|d| d.code == Some("unsupported")) => {
            Ok(Err(Outcome::NotYet(NotYet::Subset)))
        }
        Err(ds) => {
            let ds: Vec<String> = ds.iter().map(|d| d.message.clone()).collect();
            Err(format!("{pin} does not load: {}", ds.join("; ")))
        }
    }
}

/// A node case: the occurrence at `instance` composed among `nodes`, its values resolved
/// against the definition its `ifcxparam::ref` pins, evaluated, and compared with `expect`.
fn node_case(file: &Value, case: &Value, nodes: &Value) -> Result<Outcome, String> {
    let Some(instance) = string(get(case, "instance")) else {
        return Err("a node case without a string instance".into());
    };
    // The nodes the instance reaches. No other is read, but for a generated child below.
    let mut todo = vec![instance];
    let mut reached: BTreeMap<String, Node> = BTreeMap::new();
    while let Some(name) = todo.pop() {
        if reached.contains_key(name) {
            continue;
        }
        match get(nodes, name) {
            Some(n) => {
                let edges = entries(get(n, "inherits")).into_iter();
                todo.extend(edges.filter_map(|(_, target)| string(Some(target))));
                reached.insert(name.to_string(), node_of(name, n)?);
            }
            None if name == instance => return Err(format!("no node {name}")),
            None => {}
        }
    }
    let composition = match Composition::new(&reached, instance) {
        Ok(c) => c,
        Err(CompositionError::Outside) => return Err("outside value resolution".into()),
        Err(CompositionError::Invalid(errors)) => {
            let expect = get(case, "expect").unwrap_or(&Value::Null);
            let got: Vec<Value> = errors.iter().map(node_error).collect();
            return same_diagnostics(&got, get(expect, "diagnostics")).map(|()| Outcome::Pass);
        }
    };
    let expect = get(case, "expect").unwrap_or(&Value::Null);
    let status = string(get(expect, "status")).unwrap_or_default();
    let mut trace = Trace {
        values: Some(BTreeMap::new()),
        uses: Some(BTreeMap::new()),
        ..Trace::default()
    };
    let result = match composition.pin() {
        Err(errors) => Err(NodeFailure::NotEvaluable(errors)),
        Ok(pin) => match load(&Bundle::of(file)?, pin)? {
            Ok(doc) => doc.definition().evaluate_node_traced(
                &composition,
                &["Body".to_string()],
                &crate::definition::Context::default(),
                &Host::new(&Bundle::of(file)?),
                &mut trace,
            ),
            Err(outcome) => return Ok(outcome),
        },
    };
    let values = Value::Object(trace.values.take().unwrap_or_default());
    match (result, status) {
        (Err(NodeFailure::Evaluation(Failure::Unsupported { .. })), _) => {
            return Ok(Outcome::NotYet(NotYet::Subset))
        }
        (Err(NodeFailure::Evaluation(Failure::Pending { .. })), _) => {
            return Ok(Outcome::NotYet(NotYet::Limit))
        }
        (Ok(evaluation), "current") => {
            current(expect, &values, &mut trace)?;
            other_row(expect, evaluation.other_row())?;
            let errors = match evaluation.shared_children().is_empty() {
                true => Vec::new(),
                false => evaluation.check_children(instance, &stored_nodes(file, nodes)?),
            };
            let got: Vec<Value> = errors.iter().map(node_error).collect();
            let none = Value::Array(Vec::new());
            same_diagnostics(&got, Some(get(expect, "childValues").unwrap_or(&none)))
                .map_err(|e| format!("childValues: {e}"))?;
            if let Some(want) = get(expect, "missingMaterials") {
                let got = missing(&stored_nodes(file, nodes)?);
                same_diagnostics(&got, Some(want)).map_err(|e| format!("missingMaterials: {e}"))?;
            }
        }
        (Err(NodeFailure::NotEvaluable(errors)), "notEvaluable") => {
            let got: Vec<Value> = errors.iter().map(node_error).collect();
            same_diagnostics(&got, get(expect, "diagnostics"))?;
        }
        (Err(NodeFailure::Catalog(e)), "notEvaluable") => {
            let got: Vec<Value> = e.errors.iter().map(|x| catalog_error(&e.node, x)).collect();
            same_diagnostics(&got, get(expect, "diagnostics"))?;
        }
        // A load error step 6 finds, `meshUnresolved`, leaves the instance not evaluable.
        (Err(NodeFailure::Evaluation(f @ Failure::Load { .. })), "notEvaluable") => {
            same_diagnostics(&diagnostics(&f), get(expect, "diagnostics"))?;
        }
        (Err(f), "failed") => {
            let got = match &f {
                NodeFailure::Value(e) => Some(node_error(&**e)),
                NodeFailure::Evaluation(f) => diagnostic(f),
                _ => None,
            };
            let got = got.ok_or_else(|| format!("failed with {f}"))?;
            let step4 = match &f {
                NodeFailure::Evaluation(f) => at_step_4(f),
                _ => true,
            };
            failed(expect, &got, &values, step4)?;
        }
        (Ok(_), _) => return Err(format!("evaluates, expected {status}")),
        (Err(f), _) => return Err(format!("{f}, expected {status}")),
    }
    if let Some(want) = get(expect, "checks") {
        same("checks", &checks_json(&trace.checks), Some(want))?;
    }
    Ok(Outcome::Pass)
}

/// Whether `f` is a value test failing at step 4, at `#/inputs/<id>`.
fn at_step_4(f: &Failure) -> bool {
    matches!(f, Failure::Evaluation { path, .. } if path.starts_with("#/inputs/"))
}

/// An error for a bare number that is not a safe integer: a vector writes a real as
/// `{"real": "<decimal>"}`.
fn bare(v: &Value) -> Result<(), String> {
    match v {
        Value::Number(x) if x.fract() != 0.0 || x.abs() > 9_007_199_254_740_991.0 => Err(format!(
            "bare number {x:?}: write {{\"real\": \"<decimal>\"}}"
        )),
        Value::Object(m) if m.len() == 1 && matches!(m.get("real"), Some(Value::String(_))) => {
            Ok(())
        }
        Value::Object(m) => m.values().try_for_each(bare),
        Value::Array(a) => a.iter().try_for_each(bare),
        _ => Ok(()),
    }
}

/// Every node of a case as a file holds them: the 64 zeros a vector writes for the digest of a
/// definition in `ifcxparam::ref` are the digest of the one `definitions` holds under that pin.
fn stored_nodes(file: &Value, nodes: &Value) -> Result<BTreeMap<String, Node>, String> {
    let bundle = Bundle::of(file)?;
    let zeros = format!("sha256-{}", "0".repeat(64));
    let mut stored = BTreeMap::new();
    for (name, n) in entries(Some(nodes)) {
        let mut node = node_of(name, n)?;
        if let Some(Value::Object(pin)) = node.attributes.get_mut(REF) {
            let zero = string(pin.get("digest")) == Some(&zeros);
            let definition = string(pin.get("definition")).filter(|_| zero);
            // The digest is that of the canonical form, and the file may hold the source form.
            if let Some(Ok(Ok(doc))) = definition.map(|d| load(&bundle, d)) {
                let digest = crate::hash::digest(doc.canonical().as_bytes());
                pin.insert("digest".into(), Value::String(digest));
            }
        }
        stored.insert(name.clone(), node);
    }
    Ok(stored)
}

/// The node `n` of a case at `name`: its members are objects, its edges name nodes, and its attributes
/// write each real as `{"real": "<decimal>"}`.
fn node_of(name: &str, n: &Value) -> Result<Node, String> {
    if !matches!(n, Value::Object(_)) {
        return Err(format!("node {name}: not an object"));
    }
    let object = |member| match get(n, member) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Object(m)) => Ok(m.iter().collect()),
        Some(_) => Err(format!("node {name}: {member} that are not an object")),
    };
    // A node's members in the order check-resolution.mjs checks them. Both tools fail the same
    // vectors; with several defects, the first one each names may differ.
    let (attributes, edges) = (object("attributes")?, object("inherits")?);
    let mut inherits = BTreeMap::new();
    for (edge, target) in edges {
        let target = string(Some(target))
            .ok_or_else(|| format!("node {name}: an edge {edge} that names no node"))?;
        inherits.insert(edge.clone(), target.to_string());
    }
    let attributes = (attributes.into_iter())
        .map(|(k, v)| {
            bare(v)?;
            Ok((k.clone(), real(v)?))
        })
        .collect::<Result<_, String>>()?;
    Ok(Node {
        attributes,
        inherits,
    })
}

/// A node diagnostic as `spec/evaluation.md` writes it.
fn node_error<'e, E>(e: &'e E) -> Value
where
    Diagnostic: From<&'e E>,
{
    let json = Diagnostic::from(e).to_json();
    get(&json, "diagnostic").cloned().unwrap_or(Value::Null)
}

/// The materials among `nodes` whose node is missing, as `spec/evaluation.md` writes them.
fn missing(nodes: &BTreeMap<String, Node>) -> Vec<Value> {
    let json = |m: crate::carrier::MissingMaterial| {
        let mut json = BTreeMap::from([
            ("node".to_string(), Value::String(m.node)),
            ("attribute".to_string(), Value::String(m.attribute)),
            ("material".to_string(), Value::String(m.material)),
        ]);
        json.extend(m.pointer.map(|p| ("pointer".into(), Value::String(p))));
        Value::Object(json)
    };
    missing_materials(nodes).into_iter().map(json).collect()
}

/// Compares the warning of an occurrence whose values are another row's, which `expect` always
/// tells.
fn other_row(expect: &Value, got: Option<&OtherRow>) -> Result<(), String> {
    let got = got.map(|o| {
        Value::Object(BTreeMap::from([
            (
                "path".into(),
                Value::String(format!("#/tables/{}", o.table)),
            ),
            ("row".into(), Value::String(o.row.clone())),
        ]))
    });
    match got.as_ref() == get(expect, "otherRow") {
        true => Ok(()),
        false => Err(format!("otherRow: {got:?}")),
    }
}

/// A load error of the catalog package that `node` pins, as `spec/evaluation.md` writes it (Data
/// packages).
fn catalog_error(node: &str, e: &LoadError) -> Value {
    let code = e.registry_code();
    let mut m = BTreeMap::from([
        ("kind".to_string(), Value::String("load".into())),
        ("code".to_string(), Value::String(code.into())),
        ("node".to_string(), Value::String(node.into())),
        ("attribute".to_string(), Value::String(CATALOG.into())),
    ]);
    if !["unresolved", "pinMismatch"].contains(&code) {
        m.insert("path".into(), Value::String(format!("#{}", e.path())));
    }
    Value::Object(m)
}

/// Compares a current case's values and uses.
fn current(expect: &Value, values: &Value, trace: &mut Trace) -> Result<(), String> {
    same("values", values, get(expect, "values"))?;
    let uses = Value::Object(
        trace
            .uses
            .take()
            .unwrap_or_default()
            .into_iter()
            .map(|(site, v)| (site, Value::Object(v)))
            .collect(),
    );
    let none = Value::Object(BTreeMap::new());
    same("uses", &uses, Some(get(expect, "uses").unwrap_or(&none)))
}

/// Compares a failed case's diagnostic, and its values when it pins them. A case that failed a
/// value test at step 4 evaluated no check, so it cannot expect `checks`.
fn failed(expect: &Value, got: &Value, values: &Value, step4: bool) -> Result<(), String> {
    same("diagnostic", got, get(expect, "diagnostic"))?;
    if step4 && get(expect, "checks").is_some() {
        return Err("checks expected, but the case failed at its inputs, before its checks".into());
    }
    match get(expect, "values") {
        Some(want) => same("values", values, Some(want)),
        None => Ok(()),
    }
}

/// A flex case: its definition loaded from the bundle, evaluated with its values over the
/// defaults, and compared with `expect`.
fn flex(file: &Value, case: &Value) -> Result<Outcome, String> {
    let bundle = Bundle::of(file)?;
    let pin = string(get(case, "definition")).unwrap_or_default();
    let doc = match load(&bundle, pin)? {
        Ok(doc) => doc,
        Err(outcome) => return Ok(outcome),
    };
    let member = |name| get(case, "flex").and_then(|f| get(f, name));
    let given = owned(member("values"));
    let context = doc.context(member("context").unwrap_or(&Value::Null));
    let context = context.map_err(|at| format!("/flex/context{at} binds nothing"))?;
    let mut trace = Trace {
        values: Some(BTreeMap::new()),
        uses: Some(BTreeMap::new()),
        ..Trace::default()
    };
    let result =
        doc.definition()
            .flex_traced(&given, &["Body".to_string()], &context, &bundle, &mut trace);
    let expect = get(case, "expect").unwrap_or(&Value::Null);
    let status = string(get(expect, "status")).unwrap_or_default();
    let values = Value::Object(trace.values.take().unwrap_or_default());
    match (result, status) {
        (Err(Failure::Unsupported { .. }), _) => return Ok(Outcome::NotYet(NotYet::Subset)),
        // A watchdog is not conformance-tested (`spec/limits.md`): a trip decides nothing.
        (Err(Failure::Pending { .. }), _) => return Ok(Outcome::NotYet(NotYet::Limit)),
        // A slot candidate the vectors do not hold waits, as a `use` of one does.
        (
            Err(Failure::Slot {
                code: "unresolved", ..
            }),
            _,
        ) => return Ok(Outcome::NotYet(NotYet::Definition)),
        (Ok(evaluation), "current") => {
            current(expect, &values, &mut trace)?;
            other_row(expect, evaluation.other_row())?;
        }
        // A value refused, or a load error step 6 finds, `meshUnresolved`, leaves the instance
        // not evaluable.
        (Err(f @ (Failure::Validation(_) | Failure::Load { .. })), "notEvaluable") => {
            same_diagnostics(&diagnostics(&f), get(expect, "diagnostics"))?;
        }
        (Err(f), "failed") => {
            let got = diagnostic(&f).ok_or_else(|| format!("failed with {f}"))?;
            failed(expect, &got, &values, at_step_4(&f))?;
        }
        (Ok(_), _) => return Err(format!("evaluates, expected {status}")),
        (Err(f), _) => return Err(format!("{f}, expected {status}")),
    }
    if let Some(want) = get(expect, "checks") {
        same("checks", &checks_json(&trace.checks), Some(want))?;
    }
    Ok(Outcome::Pass)
}

/// A row case: the type node [`Document::type_nodes`] gives for its row, compared with `expect`. The
/// digest of its definition is written as the zeros every pin of one has in the bundle.
fn type_node(file: &Value, case: &Value, row: &Value) -> Result<Outcome, String> {
    let bundle = Bundle::of(file)?;
    let pin = string(get(case, "definition")).unwrap_or_default();
    let doc = match load(&bundle, pin)? {
        Ok(doc) => doc,
        Err(outcome) => return Ok(outcome),
    };
    let package = match (string(get(row, "package")), string(get(row, "digest"))) {
        (Some(package), Some(digest)) => Some((package, digest)),
        (None, None) => None,
        _ => return Err("a row with one of package and digest".into()),
    };
    let catalogs = Catalogs::default();
    let id = string(get(row, "id")).unwrap_or_default();
    let node = doc
        .type_nodes(package, &owned(get(row, "values")), &bundle, &catalogs)
        .and_then(|rows| rows.row(id, &bundle));
    let expect = get(case, "expect").unwrap_or(&Value::Null);
    let status = string(get(expect, "status")).unwrap_or_default();
    match (node, status) {
        (Ok(node), "written") => {
            let mut attributes = node.attributes;
            if let Some(Value::Object(pin)) = attributes.get_mut(REF) {
                let zeros = format!("sha256-{}", "0".repeat(64));
                pin.insert("digest".into(), Value::String(zeros));
            }
            let attributes = Value::Object(attributes);
            same("attributes", &attributes, get(expect, "attributes"))?;
            if let Some(want) = get(expect, "values") {
                same("values", &Value::Object(node.values), Some(want))?;
            }
        }
        (Err(errors), "notEvaluable") => {
            let got: Vec<Value> = errors
                .iter()
                .filter_map(|d| get(&d.to_json(), "diagnostic").cloned())
                .collect();
            same_diagnostics(&got, get(expect, "diagnostics"))?;
        }
        (Ok(_), _) => return Err(format!("gives a type node, expected {status}")),
        (Err(errors), _) => {
            let messages: Vec<_> = errors.iter().map(|d| d.message.as_str()).collect();
            return Err(format!("{}, expected {status}", messages.join("; ")));
        }
    }
    Ok(Outcome::Pass)
}

/// A failure as `spec/evaluation.md` writes its diagnostic, for a failed case: `None` for one
/// that writes no marker, which leaves the instance not evaluable.
fn diagnostic(f: &Failure) -> Option<Value> {
    f.marker()?;
    diagnostics(f).into_iter().next()
}

/// Compares the diagnostics `got` with the expected list `want` as sets (`spec/evaluation.md`,
/// Vectors).
fn same_diagnostics(got: &[Value], want: Option<&Value>) -> Result<(), String> {
    let Some(Value::Array(want)) = want else {
        return Err(format!("no expected diagnostics, but {got:?}"));
    };
    let sorted = |v: &[Value]| {
        let mut v: Vec<String> = v.iter().map(canon).collect();
        v.sort();
        v
    };
    let (got, want) = (sorted(got), sorted(want));
    if got != want {
        return Err(format!("diagnostics {got:?}, expected {want:?}"));
    }
    Ok(())
}

/// A failure's diagnostics as `spec/evaluation.md` writes them.
fn diagnostics(f: &Failure) -> Vec<Value> {
    Diagnostic::evaluation(f)
        .iter()
        .filter_map(|d| get(&d.to_json(), "diagnostic").cloned())
        .collect()
}

/// Compares `got` with `want`, each `{"real": "<decimal>"}` in it read as its double.
fn same(what: &str, got: &Value, want: Option<&Value>) -> Result<(), String> {
    let want = want.ok_or_else(|| format!("no expected {what}"))?;
    let want = real(want)?;
    match differ(got, &want, "") {
        None => Ok(()),
        Some(at) => Err(format!(
            "{what} {}, expected {}: {at}",
            canon(got),
            canon(&want)
        )),
    }
}

/// `v` with every `{"real": "<decimal>"}` replaced by the double it rounds to.
fn real(v: &Value) -> Result<Value, String> {
    Ok(match v {
        Value::Object(m) if m.len() == 1 && m.contains_key("real") => match &m["real"] {
            // An exact decimal, as check-resolution.mjs reads it: an exact zero is `+0`, a
            // negative one that rounds to zero `-0`, and one past the largest finite double an
            // error.
            Value::String(d) => match d.parse::<f64>() {
                Ok(x) if decimal(d) && x.is_finite() => {
                    let zero = d.bytes().all(|b| matches!(b, b'-' | b'0' | b'.'));
                    Value::Number(if zero { 0.0 } else { x })
                }
                _ => return Err(format!("{{\"real\": {d:?}}}: not a finite decimal")),
            },
            other => return Err(format!("a real that is not a string: {}", canon(other))),
        },
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| Ok((k.clone(), real(x)?)))
                .collect::<Result<_, String>>()?,
        ),
        Value::Array(a) => Value::Array(a.iter().map(real).collect::<Result<_, _>>()?),
        other => other.clone(),
    })
}
