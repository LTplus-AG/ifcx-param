// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The per-file limits (`spec/limits.md`, Watchdogs and per-file limits) beyond what
//! `spec/vectors/file-limits.json` holds: supplied meshes, flex cases, composed nodes, what a
//! failed instance leaves charged, equal paths, kept results, and how a host cancels.

use std::collections::BTreeMap;

use ifcx_param::carrier::{Composition, Node, NodeFailure};
use ifcx_param::definition::{
    BakeError, Context, Failure, FileLimit, FileLimits, FileRun, Given, Instance, InstanceFailure,
    Meshes, Resolve,
};
use ifcx_param::document::Document;
use ifcx_param::hash::digest;
use ifcx_param::jcs::Value;
use ifcx_param::kernel::{spec_mesh, Kernel, KernelFailure, Mesh, Outline};

mod common;
use common::{load, object, resolver, ZEROS};

const BLOCK: &str =
    r#"{"op": "block", "id": "b", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}"#;

/// `example.org/test/<name>@1.0.0` with `ops` in `Body`, `members` before them, and a table `t`
/// of two rows, so that [`LOOKUP`] charges 2 units.
fn definition(name: &str, members: &str, ops: &str) -> String {
    format!(
        r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
        "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
        "tables": {{"t": {{"keys": ["k"], "columns": {{"k": {{"role": "lookup", "type": "integer"}},
            "v": {{"role": "lookup", "type": "integer"}}}}, "rows": {{"r": {{"k": 1, "v": 1}}, "s": {{"k": 2, "v": 2}}}}}}}},
        {members} "representations": [{{"identifier": "Body", "ops": [{ops}]}}]}}"#
    )
}

const LOOKUP: &str = r#"lookup(t, [1], \"v\", \"exact\")"#;

/// A check of severity `error`.
fn check(expr: &str) -> String {
    format!(
        r#""checks": {{"c": {{"expr": "= {expr}", "severity": "error", "message": {{"en": "c"}}}}}},"#
    )
}

/// Two shared uses of `leaf`, which read the same.
fn pair() -> Document {
    let site = |id: &str| {
        format!(
            r#"{{"op": "use", "id": "{id}", "shared": true, "ref": {{"definition": "example.org/test/leaf@1.0.0", "digest": "{ZEROS}"}}}}"#
        )
    };
    let root = definition("pair", "", &format!("{}, {}", site("a"), site("b")));
    load(&root, &[("leaf", definition("leaf", "", BLOCK))]).expect("loads")
}

fn one(members: &str) -> Document {
    Document::load(&definition("one", members, BLOCK)).expect("loads")
}

/// The kernel of the rules for `calls` calls, then what `then` gives.
struct After<F> {
    calls: usize,
    then: F,
}

impl<F: Fn() -> Result<Mesh, KernelFailure>> Kernel for After<F> {
    fn extrude(&mut self, outline: &Outline, levels: [f64; 2]) -> Result<Mesh, KernelFailure> {
        if self.calls == 0 {
            return (self.then)();
        }
        self.calls -= 1;
        spec_mesh(outline, levels)
    }
}

fn rules() -> impl Kernel {
    After {
        calls: usize::MAX,
        then: || Err(KernelFailure::Pending),
    }
}

/// Evaluates an instance of each document, given its values, at the paths `0`, `1`, ...: the
/// vertices of each or why it has none.
fn evaluate(
    run: &mut FileRun,
    instances: &[(&Document, &str)],
    kernel: &mut dyn Kernel,
) -> Vec<Result<(), InstanceFailure>> {
    let context = Context::default();
    let given: Vec<(String, BTreeMap<String, Value>)> = instances
        .iter()
        .enumerate()
        .map(|(i, (_, values))| (i.to_string(), object(values)))
        .collect();
    let instances = instances.iter().zip(&given);
    let instances = instances.map(|((document, _), (path, values))| Instance {
        path,
        definition: document.definition(),
        given: Given::Values(values, &context),
    });
    run.evaluate(instances.collect(), &[], &resolver(&[]), kernel)
        .map(|(_, result)| result.map(|_| ()))
        .collect()
}

fn limits(edit: impl FnOnce(&mut FileLimits)) -> FileRun {
    let mut limits = FileLimits::default();
    edit(&mut limits);
    FileRun::new(limits)
}

/// A reused placement charges `limitOutput` at its own use site.
#[test]
fn each_placement_charges_the_output() {
    let pair = pair();
    let bake = |points: usize| {
        // The second placement's mesh, metered before it is checked.
        let mut kernel = After {
            calls: 1,
            then: || {
                Ok(Mesh {
                    points: vec![[0.0; 3]; points],
                    triangles: Vec::new(),
                })
            },
        };
        let mut run = FileRun::new(FileLimits::default());
        evaluate(&mut run, &[(&pair, "{}")], &mut kernel).remove(0)
    };
    assert_eq!(
        bake(1_000_000 - 8 + 1),
        Err(InstanceFailure::Bake(BakeError::LimitOutput))
    );
    // At the limit the mesh is metered, then rejected as not the rules' mesh.
    assert!(matches!(
        bake(1_000_000 - 8),
        Err(InstanceFailure::Bake(BakeError::Rejected { .. }))
    ));
}

/// A definition that places the supplied mesh `bytes` `n` times, n at most 100, its origin at
/// 1234.567891 m on each axis.
fn placing(bytes: &str) -> Document {
    struct Supplied(Meshes);
    impl Resolve for Supplied {
        fn resolve(&self, _: &str, _: &str) -> Option<String> {
            None
        }
        fn meshes(&self) -> Option<&Meshes> {
            Some(&self.0)
        }
    }
    let digest = digest(bytes.as_bytes());
    let mut meshes = Meshes::new();
    meshes.pin(digest.as_str());
    meshes
        .insert(digest.as_str(), bytes)
        .expect("within the intake limits");
    let ops = format!(
        r#"{{"op": "repeat", "id": "r", "index": "i", "count": "= n", "max": 100,
            "body": {{"op": "mesh", "id": "m", "digest": "= \"{digest}\"",
                "at": {{"origin": "= [1234.567891 m, 1234.567891 m, 1234.567891 m]"}}}}}}"#
    );
    let inputs = r#""inputs": {"n": {"type": "integer", "scope": "instance", "default": 1}},"#;
    Document::load_with(&definition("placing", inputs, &ops), &Supplied(meshes)).expect("loads")
}

/// A supplied mesh charges its points to the file, at each placement.
#[test]
fn a_supplied_mesh_charges_the_file() {
    let placing = placing(r#"{"faceVertexIndices":[0,1,2],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#);
    let run = |vertices| {
        let mut run = limits(|l| l.vertices = vertices);
        let result = evaluate(&mut run, &[(&placing, r#"{"n": 2}"#)], &mut rules()).remove(0);
        (result, run.stopped().map(|s| s.limit))
    };
    assert_eq!(run(6), (Ok(()), None));
    assert_eq!(
        run(5),
        (Err(InstanceFailure::Stopped), Some(FileLimit::Vertices))
    );
}

/// `limitOutput` counts bytes mesh by mesh, next to the vertices: an instance past 64 MiB at one
/// mesh does not reach the per-file limit its later meshes would exceed. Where one mesh exceeds
/// both, the per-file limit applies.
#[test]
fn an_instance_past_its_bytes_charges_no_further_mesh() {
    // 60,000 points and 500,000 triangles; the sixth placement passes 64 MiB.
    let placing = placing(&format!(
        r#"{{"faceVertexIndices":[0{}],"points":[[0,0,0]{}]}}"#,
        ",0".repeat(1_500_000 - 1),
        ",[0,0,0]".repeat(60_000 - 1)
    ));
    let run = |n: u32, vertices| {
        let mut run = limits(|l| l.vertices = vertices);
        let values = format!(r#"{{"n": {n}}}"#);
        let result = evaluate(&mut run, &[(&placing, &values)], &mut rules()).remove(0);
        (result.unwrap_err(), run.stopped().map(|s| s.limit))
    };
    let failed = (InstanceFailure::Bake(BakeError::LimitOutput), None);
    assert_eq!(run(6, 400_000), failed);
    assert_eq!(run(10, 400_000), failed);
    assert_eq!(run(10, 360_000), failed);
    assert_eq!(
        run(10, 359_999),
        (InstanceFailure::Stopped, Some(FileLimit::Vertices))
    );
}

/// A flex case charges its cost and lookup units to the file, and no instance for itself or the
/// children it generates. One a limit interrupts gives no result, nor does anything after it.
#[test]
fn a_flex_case_charges_the_file() {
    let (pair, read) = (pair(), one(&check(&format!("{LOOKUP} == 1"))));
    let body = ["Body".to_string()];
    let none = resolver(&[]);
    let flex = |run: &mut FileRun, document: &Document| {
        run.flex(document, &BTreeMap::new(), &body, &none)
            .map(|f| f.evaluation().is_some())
    };
    let mut run = limits(|l| (l.instances, l.lookup) = (1, 5));
    assert_eq!(flex(&mut run, &pair), Some(true));
    assert_eq!(flex(&mut run, &read), Some(true));
    assert_eq!(evaluate(&mut run, &[(&read, "{}")], &mut rules()), [Ok(())]);
    // The third lookup passes 5 units: no check fails, the case has no result.
    assert_eq!(flex(&mut run, &read), None);
    let stop = run.stopped().expect("stopped");
    assert_eq!((stop.limit, &stop.path), (FileLimit::Lookup, &None));
    assert!(stop.to_string().ends_with("lookup units, at a flex case"));
    assert_eq!(flex(&mut run, &pair), None);
    assert_eq!(
        evaluate(&mut run, &[(&pair, "{}")], &mut rules()),
        [Err(InstanceFailure::Stopped)]
    );
    // `pair` costs 22: 2 × (1 + 0 + 10).
    let mut run = limits(|l| l.cost = 43);
    assert_eq!(flex(&mut run, &pair), Some(true));
    assert_eq!(flex(&mut run, &pair), None);
}

/// Lookup units reach the file as `limitLookup` counts them: a derived value's on its first
/// read, and none for one nothing reads.
#[test]
fn a_derived_lookup_charges_the_file_on_first_read() {
    let derived = format!(
        r#""derived": {{"read": {{"type": "integer", "expr": "= {LOOKUP}"}}, "unread": {{"type": "integer", "expr": "= {LOOKUP}"}}}}, {}"#,
        check("read + read == 2")
    );
    let document = one(&derived);
    let run = |lookup| {
        let mut run = limits(|l| l.lookup = lookup);
        evaluate(&mut run, &[(&document, "{}")], &mut rules()).remove(0)
    };
    assert_eq!(run(2), Ok(()));
    assert_eq!(run(1), Err(InstanceFailure::Stopped));
}

/// An instance that fails keeps its charges, and one that is not evaluable counts as evaluated
/// and charges no cost (both provisional, `spec/limits.md`).
#[test]
fn a_failed_instance_keeps_its_charges() {
    let (good, bad) = (one(""), one(&check(&format!("{LOOKUP} == 2"))));
    let failed = || {
        Err(InstanceFailure::Evaluation(NodeFailure::Evaluation(
            Failure::Check("c".into()),
        )))
    };
    let mut run = limits(|l| l.lookup = 3);
    assert_eq!(
        evaluate(&mut run, &[(&bad, "{}"), (&bad, "{}")], &mut rules()),
        [failed(), Err(InstanceFailure::Stopped)]
    );
    // `good` costs 10.
    let mut run = limits(|l| (l.instances, l.cost) = (2, 10));
    let three = [(&good, r#"{"x": 1}"#), (&good, "{}"), (&good, "{}")];
    let results = evaluate(&mut run, &three, &mut rules());
    assert!(matches!(
        &results[0],
        Err(InstanceFailure::Evaluation(NodeFailure::Evaluation(
            Failure::Validation(_)
        )))
    ));
    assert_eq!(results[1..], [Ok(()), Err(InstanceFailure::Stopped)]);
    let stop = run.stopped().expect("stopped");
    assert_eq!(
        (stop.limit, stop.path.as_deref()),
        (FileLimit::Instances, Some("2"))
    );
}

/// A composed occurrence evaluates as `evaluate_node_with` and `bake` give it, by the order of
/// the paths.
#[test]
fn a_composed_node_evaluates_as_it_does_alone() {
    let document = one("");
    let pin = format!(
        r#"{{"ifcxparam::ref": {{"definition": "example.org/test/one@1.0.0", "digest": "{ZEROS}"}}}}"#
    );
    let node = Node {
        attributes: object(&pin),
        inherits: BTreeMap::new(),
    };
    let nodes = BTreeMap::from([("b".to_string(), node.clone()), ("a".to_string(), node)]);
    let compose = |path| Composition::new(&nodes, path).expect("composes");
    let (a, b) = (compose("a"), compose("b"));
    let instance = |path, node| Instance {
        path,
        definition: document.definition(),
        given: Given::Node(node),
    };
    let none = resolver(&[]);
    let alone = document
        .definition()
        .evaluate_node_with(&a, &[], &none)
        .expect("evaluates");
    let bake = alone.bake(&mut rules()).expect("bakes");
    let mut run = FileRun::new(FileLimits::default());
    let mut kernel = rules();
    let results: Vec<_> = run
        .evaluate(
            vec![instance("b", &b), instance("a", &a)],
            &[],
            &none,
            &mut kernel,
        )
        .collect();
    let want = Ok((alone, bake));
    assert_eq!(results, [("a", want.clone()), ("b", want)]);
    assert_eq!(run.stopped(), None);
}

/// A host cancels within an instance through its kernel, and the file by dropping the iterator.
#[test]
fn a_host_cancels_through_its_kernel_and_the_iterator() {
    let document = one("");
    let (values, context, none) = (BTreeMap::new(), Context::default(), resolver(&[]));
    let instances = ["a", "b", "c"].map(|path| Instance {
        path,
        definition: document.definition(),
        given: Given::Values(&values, &context),
    });
    // The time runs out in the second instance.
    let mut kernel = After {
        calls: 1,
        then: || Err(KernelFailure::Pending),
    };
    let mut run = FileRun::new(FileLimits::default());
    let mut done = Vec::new();
    for (path, result) in run.evaluate(instances.to_vec(), &[], &none, &mut kernel) {
        match result {
            Ok(_) => done.push(path),
            Err(e) => {
                assert!(matches!(
                    e,
                    InstanceFailure::Bake(BakeError::Pending { .. })
                ));
                break;
            }
        }
    }
    assert_eq!(done, ["a"]);
    // No per-file limit stopped it.
    assert_eq!(run.stopped(), None);
}

/// Results a host keeps borrow the instances' paths, not the run: it can read the diagnostic,
/// evaluate a flex case and evaluate again while it holds them. Equal paths are two instances,
/// in the order given.
#[test]
fn kept_results_leave_the_run_free() {
    let (good, bad) = (one(""), one(&check("1 == 2")));
    let (values, context, none) = (BTreeMap::new(), Context::default(), resolver(&[]));
    let instance = |document| Instance {
        path: "a",
        definition: Document::definition(document),
        given: Given::Values(&values, &context),
    };
    let mut kernel = rules();
    let mut run = limits(|l| l.instances = 3);
    let mut kept: Vec<_> = run
        .evaluate(
            vec![instance(&bad), instance(&good)],
            &[],
            &none,
            &mut kernel,
        )
        .collect();
    assert_eq!(run.stopped(), None);
    assert!(run.flex(&good, &values, &[], &none).is_some());
    kept.extend(run.evaluate(
        vec![instance(&good), instance(&good)],
        &[],
        &none,
        &mut kernel,
    ));
    let ok: Vec<_> = kept.iter().map(|(p, r)| (*p, r.is_ok())).collect();
    assert_eq!(ok, [("a", false), ("a", true), ("a", true), ("a", false)]);
    assert!(run.stopped().is_some());
}
