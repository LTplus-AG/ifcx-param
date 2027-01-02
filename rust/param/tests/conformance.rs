// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The conformance runner over every file of `spec/vectors`.
//!
//! `VECTORS` registers each file with its kind; `every_vector_file_is_registered` fails on a file
//! it does not list. The files are read at compile time, so the run works on wasm32-wasip1
//! without file access. `cargo test --test conformance -- --nocapture` prints the summary.

use std::collections::BTreeMap;

use ifcx_param::conformance::{embedded_documents, run, run_json, run_with, Kind, NotYet, Outcome};
use ifcx_param::document::Document;
use ifcx_param::jcs::{canonical_string, parse, Value};
use Outcome::{Fail, NotYet as Wait, Pass};

/// A registered vector file.
struct Vectors {
    file: &'static str,
    kind: Kind,
    /// The fewest cases the file holds, so a truncated file fails.
    cases: usize,
    /// The fewest cases that must pass, so a case this crate decided cannot fall back to not yet
    /// decidable unnoticed.
    pass: usize,
    source: &'static str,
}

macro_rules! vectors {
    ($(($file:literal, $kind:ident, $cases:literal, $pass:literal)),* $(,)?) => {
        &[$(Vectors {
            file: $file,
            kind: Kind::$kind,
            cases: $cases,
            pass: $pass,
            source: include_str!(concat!("../../../spec/vectors/", $file)),
        }),*]
    };
}

/// Every vector file: its name, its kind, and its case and pass floors.
const VECTORS: &[Vectors] = vectors![
    ("builtins.json", Expressions, 179, 179),
    ("cuts.json", Cuts, 157, 157),
    ("file-limits.json", FileLimits, 117, 117),
    ("hashes.json", Hashes, 305, 305),
    ("identity.json", Identity, 23, 23),
    ("intake.json", Intake, 128, 114),
    ("limits.json", Limits, 181, 181),
    ("load.json", Load, 185, 185),
    ("lowering.json", Lowering, 257, 257),
    ("meshes.json", Meshes, 139, 139),
    ("numerics.json", Expressions, 185, 185),
    ("records.json", Records, 29, 29),
    ("resolution.json", Resolution, 547, 547),
    ("transforms.json", Transforms, 46, 46),
];

/// The example carriers, read at compile time like the vectors.
const CARRIERS: &[&str] = &[
    include_str!("../../../docs/examples/catalog-products.ifcx"),
    include_str!("../../../docs/examples/casement-in-wall.ifcx"),
];

/// Every document the carriers embed: the definitions the hash and record vectors name by pin or
/// digest.
fn carrier_documents() -> Vec<String> {
    let documents = |c: &&str| embedded_documents(c).expect("a carrier parses");
    CARRIERS.iter().flat_map(documents).collect()
}

#[test]
fn conformance_vectors() {
    let mut failures = Vec::new();
    let documents = carrier_documents();
    let documents: Vec<&str> = documents.iter().map(String::as_str).collect();
    for v in VECTORS {
        let file = v.file;
        let report = match run_with(v.kind, v.source, &documents) {
            Ok(r) => r,
            Err(e) => {
                failures.push(format!("{file}: {e}"));
                continue;
            }
        };
        let tally = report.tally();
        println!("{file:<16} {tally}");
        failures.extend(report.failures().into_iter().map(|f| format!("{file} {f}")));
        if report.cases.len() < v.cases {
            failures.push(format!(
                "{file}: {} cases, at least {} expected",
                report.cases.len(),
                v.cases
            ));
        }
        if tally.pass < v.pass {
            failures.push(format!(
                "{file}: {} cases pass, at least {} must",
                tally.pass, v.pass
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// v1.0 has no construct the crate leaves out (`spec/error-codes.md`, Not implemented): no document of
/// `ifcx-param/1.0` in the vectors is unsupported, whether it loads or not.
#[test]
fn no_document_of_1_0_is_unsupported() {
    fn documents<'v>(v: &'v Value, found: &mut Vec<&'v Value>) {
        match v {
            Value::Object(m) => {
                let is = |k: &str, want: &str| m.get(k) == Some(&Value::String(want.into()));
                if is("language", "ifcx-param/1.0") && is("kind", "definition") {
                    found.push(v);
                }
                m.values().for_each(|v| documents(v, found));
            }
            Value::Array(items) => items.iter().for_each(|v| documents(v, found)),
            _ => {}
        }
    }
    let mut read = 0;
    for v in VECTORS {
        let file = parse(v.source).expect("the file parses");
        let mut found = Vec::new();
        documents(&file, &mut found);
        read += found.len();
        for document in found {
            let text = canonical_string(document).expect("canonical");
            // Without the documents and packages it names, which are `unresolved`.
            if let Err(errors) = Document::load(&text) {
                let unsupported = errors.iter().find(|d| d.code == Some("unsupported"));
                assert_eq!(unsupported, None, "{}: {text:.200}", v.file);
            }
        }
    }
    assert!(read > 400, "{read} documents");
}

/// Only a case with a `useSite`, a generated child, waits for a handedness the evaluator does
/// not state; the same case without it fails, so a missed handedness cannot hide as not-yet.
#[test]
fn an_unstated_handedness_fails_unless_generated() {
    let documents = carrier_documents();
    let documents: Vec<&str> = documents.iter().map(String::as_str).collect();
    let outcome = |source: &str| generated_outcome(source, &documents);
    let plain = |text: &str| {
        edit_case(text, |case| {
            case.remove("useSite");
            // A node must state its material; one of this path gives the same value.
            let Some(Value::Object(pre)) = case.get("preimage") else {
                panic!("a preimage")
            };
            let Some(Value::Object(values)) = pre.get("values") else {
                panic!("values")
            };
            let steel = values.get("material").expect("a material").clone();
            let steel = BTreeMap::from([("ref".into(), steel)]);
            let Some(Value::Object(given)) = case.get_mut("given") else {
                panic!("given")
            };
            given.insert("material".into(), Value::Object(steel));
        })
    };
    assert_eq!(outcome(HASHES), Pass);
    assert!(matches!(outcome(&plain(HASHES)), Fail(_)));
    // The rest of a generated child's preimage still compares: a wrong value fails.
    let wrong = edit_child(HASHES, |pre| {
        let Some(Value::Object(values)) = pre.get_mut("values") else {
            panic!("values")
        };
        values.insert("leverLength".into(), Value::Number(0.5));
    });
    assert!(
        matches!(outcome(&wrong), Fail(why) if why.contains("the preimage")),
        "{:?}",
        outcome(&wrong)
    );
    // A useSite case must state `normal` or `mirrored`; changing only preimage fails against
    // the case input, while updating both case context and preimage evaluates mirrored.
    let handed = |h: Option<Value>, lever: f64| {
        edit_child(HASHES, |pre| {
            let Some(Value::Object(c)) = pre.get_mut("context") else {
                panic!("a context")
            };
            match h {
                Some(h) => c.insert("handedness".into(), h),
                None => c.remove("handedness"),
            };
            let Some(Value::Object(values)) = pre.get_mut("values") else {
                panic!("values")
            };
            values.insert("leverLength".into(), Value::Number(lever));
        })
    };
    let s = |h: &str| Some(Value::String(h.into()));
    let fails = |text: &str, why: &str| matches!(outcome(text), Fail(w) if w.contains(why));
    assert!(fails(&handed(None, 0.12), "no handedness"));
    assert!(fails(
        &handed(s("Mirrored"), 0.12),
        "not normal or mirrored"
    ));
    assert!(fails(
        &handed(Some(Value::Bool(true)), 0.12),
        "not normal or mirrored"
    ));
    assert!(fails(&handed(s("mirrored"), 0.12), "the preimage"));
    let both_mirrored = edit_case(&handed(s("mirrored"), 0.12), |case| {
        let Some(Value::Object(c)) = case.get_mut("context") else {
            panic!("case context")
        };
        c.insert("handedness".into(), Value::String("mirrored".into()));
    });
    assert_eq!(outcome(&both_mirrored), Pass);
    assert!(fails(&handed(s("mirrored"), 0.5), "the preimage"));
    // Handedness is checked before comparing an invented package read.
    let waiting = |h: Option<Value>| {
        let text = handed(h, 0.12);
        edit_child(&text, |pre| {
            pre.insert(
                "packages".into(),
                Value::Object(BTreeMap::from([(
                    "x".into(),
                    Value::String("sha256-0".into()),
                )])),
            );
        })
    };
    assert!(fails(&waiting(s("normal")), "the preimage"));
    assert!(fails(&waiting(s("Mirrored")), "not normal or mirrored"));
    assert!(fails(&waiting(None), "no handedness"));
    assert!(fails(&waiting(s("mirrored")), "the preimage"));
    let bare = edit_child(HASHES, |pre| {
        pre.remove("context");
    });
    assert!(fails(&bare, "context is not an object"));
    for h in ["normal", "mirrored"] {
        let text = edit_case(&handed(s(h), 0.12), |case| {
            let Some(Value::Object(c)) = case.get_mut("context") else {
                panic!("case context")
            };
            c.insert("handedness".into(), Value::String(h.into()));
            let Some(Value::Object(given)) = case.get_mut("given") else {
                panic!("given")
            };
            given.insert("leverLength".into(), Value::String("long".into()));
        });
        assert!(fails(&text, "leverLength"), "{h} {:?}", outcome(&text));
    }
    // A stated handedness is checked in any case, generated or not.
    assert!(fails(
        &plain(&handed(s("Mirrored"), 0.12)),
        "not normal or mirrored"
    ));
    // Values given as anything but an object fail; they never read as none given.
    let listed = edit_case(HASHES, |case| {
        case.insert("given".into(), Value::Array(vec![Value::Number(1.0)]));
    });
    assert!(fails(&listed, "not an object"));
    let flat = edit_child(HASHES, |pre| {
        pre.insert("context".into(), Value::String("mirrored".into()));
    });
    assert!(fails(&flat, "context is not an object"));
}

/// A mirrored generated child whose definition names `handedness` waits when its evaluation
/// fails, since the slice evaluates it as `normal`; invalid given values still fail it.
/// (`mirrored` names no real use here: the case only drives the runner.)
#[test]
fn a_mirrored_child_fails_on_invalid_values() {
    // A lever handle 9.0.0 with a property that names `handedness`.
    let lever = "example.org/hardware/lever-handle";
    let mut documents = carrier_documents();
    let mut doc = documents
        .iter()
        .map(|t| parse(t).expect("parses"))
        .find(
            |d| matches!(d, Value::Object(m) if m.get("id") == Some(&Value::String(lever.into()))),
        )
        .expect("the lever handle");
    let Value::Object(m) = &mut doc else {
        unreachable!()
    };
    let handed = parse(r#"{"x::Handed": {"op": "ref", "args": ["handedness"]}}"#);
    m.insert("properties".into(), handed.expect("parses"));
    m.insert("version".into(), Value::String("9.0.0".into()));
    documents.push(canonical_string(&doc).expect("canonical"));
    let documents: Vec<&str> = documents.iter().map(String::as_str).collect();
    let outcome = |hand: &str, length: Value| {
        let handed = edit_child(HASHES, |pre| {
            let Some(Value::Object(c)) = pre.get_mut("context") else {
                panic!("a context")
            };
            c.insert("handedness".into(), Value::String(hand.into()));
        });
        let text = edit_case(&handed, |case| {
            let Some(Value::Object(c)) = case.get_mut("context") else {
                panic!("case context")
            };
            c.insert("handedness".into(), Value::String(hand.into()));
            let Some(Value::Object(given)) = case.get_mut("given") else {
                panic!("given")
            };
            given.insert("leverLength".into(), length);
            let pin = Value::String(format!("{lever}@9.0.0"));
            case.insert("definition".into(), pin);
        });
        generated_outcome(&text, &documents)
    };
    let invalid = outcome("mirrored", Value::String("long".into()));
    assert!(
        matches!(&invalid, Fail(w) if w.contains("leverLength")),
        "{invalid:?}"
    );
    for hand in ["mirrored", "normal"] {
        let err = outcome(hand, Value::Number(-0.12));
        assert!(
            matches!(&err, Fail(w) if w.starts_with("interval at")),
            "{hand}: {err:?}"
        );
    }
}

const HASHES: &str = include_str!("../../../spec/vectors/hashes.json");

/// The outcome of the generated child, the `sourceHash` case with a `useSite`.
fn generated_outcome(source: &str, documents: &[&str]) -> Outcome {
    let name = "generated child handle:sash1, handedness in context (casement-in-wall.ifcx)";
    let report = run_with(Kind::Hashes, source, documents).expect("runs");
    report
        .cases
        .into_iter()
        .find(|c| c.id.ends_with(name))
        .map(|c| c.outcome)
        .expect("the case is reported")
}

/// `hashes` with the generated child's preimage edited, its bytes and digest following, so only
/// the runner's comparison can fail.
fn edit_child(hashes: &str, edit: impl FnOnce(&mut BTreeMap<String, Value>)) -> String {
    edit_case(hashes, |case| {
        let Some(Value::Object(pre)) = case.get_mut("preimage") else {
            panic!("a preimage")
        };
        edit(pre);
        let edited = Value::Object(pre.clone());
        let bytes = canonical_string(&edited).expect("canonical");
        let digest = ifcx_param::hash::value_digest(&edited).expect("finite");
        case.insert("bytes".into(), Value::String(bytes));
        case.insert("digest".into(), Value::String(digest));
    })
}

/// `hashes` with the generated child, the `sourceHash` case with a `useSite`, edited.
fn edit_case(hashes: &str, edit: impl FnOnce(&mut BTreeMap<String, Value>)) -> String {
    let mut file = parse(hashes).expect("parses");
    let Value::Object(top) = &mut file else {
        panic!("an object")
    };
    let Some(Value::Array(cases)) = top.get_mut("sourceHash") else {
        panic!("sourceHash")
    };
    let case = cases
        .iter_mut()
        .find_map(|c| match c {
            Value::Object(m) if m.contains_key("useSite") => Some(m),
            _ => None,
        })
        .expect("a generated child");
    edit(case);
    canonical_string(&file).expect("canonical")
}

#[cfg(not(target_os = "wasi"))]
#[test]
fn every_vector_file_is_registered() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../spec/vectors");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|f| f.ends_with(".json"))
        .collect();
    on_disk.sort();
    let listed: Vec<&str> = VECTORS.iter().map(|v| v.file).collect();
    assert_eq!(
        listed, on_disk,
        "register every file of spec/vectors in VECTORS with its kind"
    );
}

/// The runners of the packages find the kind of a file by its name.
#[test]
fn a_file_name_gives_its_kind() {
    for v in VECTORS {
        assert_eq!(Kind::of_file(v.file), Some(v.kind), "{}", v.file);
    }
    assert_eq!(Kind::of_file("other.json"), None);
    let identity = VECTORS.iter().find(|v| v.file == "identity.json").unwrap();
    let report = run_json(identity.file, identity.source, &[]).unwrap();
    let report = parse(&report).unwrap();
    let Value::Object(members) = &report else {
        panic!("an object")
    };
    let Some(Value::Array(cases)) = members.get("cases") else {
        panic!("a list of cases")
    };
    assert!(cases.len() >= identity.cases);
    let pass = r#""outcome":"pass"}"#;
    assert!(cases
        .iter()
        .all(|c| canonical_string(c).unwrap().ends_with(pass)));
}

/// A file of `kind` holding `cases`, with a scope declaring the length input `a`.
fn one_file(kind: Kind, cases: &str) -> Result<Vec<String>, String> {
    let scope = match kind {
        Kind::Lowering => r#"{"inputs": {"a": "length"}}, "hosts": {"h": ["$value"]}"#,
        _ => r#"{"inputs": {"a": {"type": "length", "default": {"q": "1", "u": "m"}}}}"#,
    };
    let source = format!(r#"{{"description": "", "scope": {scope}, "cases": [{cases}]}}"#);
    let report = run(kind, &source)?;
    Ok(report
        .cases
        .iter()
        .map(|c| format!("{:?}", c.outcome))
        .collect())
}

#[test]
fn malformed_cases_fail_whatever_they_expect() {
    let lowering = [
        r#"{"id": "typo-host", "host": "hh", "text": "= a + 1 mm", "error": "load"}"#,
        r#"{"id": "no-text", "error": "load"}"#,
        r#"{"id": "scope-typo", "text": "= b", "scope": {"input": {"b": "length"}}, "error": "load"}"#,
        r#"{"id": "bad-type", "text": "= b", "scope": {"inputs": {"b": 1}}, "error": "load"}"#,
        r#"{"id": "extra", "text": "= a", "ast": {"op": "ref", "args": ["a"]}, "extra": 1}"#,
        // Members of the wrong JSON type.
        r#"{"id": "derived-string", "scope": {"derived": "d"}, "text": "= d", "error": "load"}"#,
        r#"{"id": "inputs-list", "scope": {"inputs": ["a"]}, "text": "= a", "error": "load"}"#,
        r#"{"id": "enums-list", "scope": {"enums": ["DN"]}, "text": "= DN.dn15", "error": "load"}"#,
        r#"{"id": "host-number", "host": 1, "text": "= a", "ast": {"op": "ref", "args": ["a"]}}"#,
        r#"{"id": "scope-string", "scope": "oops", "text": "= a +", "error": "load"}"#,
        r#"{"id": "scope-list", "scope": [1], "text": "= a +", "error": "load"}"#,
        r#"{"id": "code-number", "text": "= a +", "error": "load", "code": 123}"#,
        r#"{"id": "two-values", "text": "= a", "value": 1, "ast": {"op": "ref", "args": ["a"]}}"#,
        r#"{"id": "error-null", "text": "= a", "error": null, "ast": {"op": "ref", "args": ["a"]}}"#,
        r#"{"id": "no-expectation", "text": "= a +"}"#,
        // A bad declaration the expression does not read (a duplicate of the file's `a`).
        r#"{"id": "unread", "text": "= 1", "scope": {"derived": ["a"]}, "error": "load"}"#,
        r#"{"id": "member-not-enum", "text": "= DN.dn15", "error": "load",
            "scope": {"enums": {"DN": ["dn15"]}, "derived": ["dn15", "dn15"]}}"#,
        r#"{"id": "callee", "text": "= max(a, a)", "scope": {"derived": ["max", "max"]}, "error": "load"}"#,
        r#"{"id": "shadowed", "text": "= map([1 m], z => z)", "scope": {"derived": ["z", "z"]},
            "error": "load"}"#,
        r#"{"id": "string-arg", "value": {"op": "==", "args": ["= z", "q"]},
            "scope": {"derived": ["z", "z"]}, "error": "load"}"#,
        // Two load errors: the case cannot tell which one an implementation reports.
        r#"{"id": "broken-too", "text": "= a +", "scope": {"derived": ["a"]}, "error": "load"}"#,
        // A missing host fails whatever else fails.
        r#"{"id": "no-host-bad-scope", "text": "= a", "host": "nope", "scope": {"derived": ["a"]},
            "error": "load"}"#,
        r#"{"id": "no-host-bad-json", "valueJson": "[", "host": "nope", "error": "load"}"#,
        r#"{"id": "bad-json-bad-scope", "valueJson": "[", "scope": {"derived": ["a"]}, "error": "load"}"#,
        r#"{"id": "wrong-code", "text": "= a", "scope": {"derived": ["a"]}, "error": "load",
            "code": "tooDeep"}"#,
    ];
    let expressions = [
        r#"{"id": "typing-in-scope", "text": "= a", "typing": true, "error": "load",
            "scope": {"inputs": {"a": {"type": "length", "default": {"q": "1", "u": "bogus"}}}}}"#,
        r#"{"id": "no-value", "text": "= a", "result": {"type": {"m": 1}}}"#,
        r#"{"id": "typing-string", "text": "= a +", "error": "load", "typing": "true"}"#,
        r#"{"id": "code-number", "text": "= a +", "error": "load", "code": 123}"#,
        r#"{"id": "result-extra", "text": "= a", "result": {"type": {"m": 1}, "value": "1", "unit": "m"}}"#,
        r#"{"id": "input-typo", "text": "= b", "error": "load",
            "scope": {"inputs": {"b": {"type": "length", "defualt": {"q": "1", "u": "m"}}}}}"#,
        r#"{"id": "table-keys", "text": "= a", "error": "load",
            "scope": {"tables": {"t": {"keys": [1, 2], "columns": {}, "rows": []}}}}"#,
        // A bad declaration the expression does not read is not the case's load error.
        r#"{"id": "unread-declaration", "text": "= a", "error": "load",
            "scope": {"inputs": {"a": {"type": "length"},
                                 "z": {"type": "length", "default": {"q": "1", "u": "bogus"}}}}}"#,
        r#"{"id": "table-no-keys", "text": "= a", "error": "load",
            "scope": {"tables": {"t": {"rows": []}}}}"#,
        r#"{"id": "unit-not-input", "text": "= 1 mm", "error": "load",
            "scope": {"inputs": {"mm": {"type": "length", "default": {"q": "1", "u": "bogus"}}}}}"#,
        r#"{"id": "broken-too", "text": "= a +", "error": "load",
            "scope": {"inputs": {"a": {"type": "length", "default": {"q": "1", "u": "bogus"}}}}}"#,
    ];
    for (kind, cases) in [
        (Kind::Lowering, &lowering[..]),
        (Kind::Expressions, &expressions[..]),
    ] {
        for case in cases {
            let outcomes = one_file(kind, case).unwrap();
            assert!(outcomes[0].starts_with("Fail"), "{case}: {outcomes:?}");
        }
    }
}

/// A load case whose `expect` holds another kind fails, even when its document would wait for
/// an unsupported member.
#[test]
fn a_load_case_expects_load_diagnostics_only() {
    let file = include_str!("../../../spec/vectors/load.json");
    let file = parse(file).expect("parses");
    let Value::Object(file) = file else {
        panic!("an object")
    };
    let Some(Value::Array(cases)) = file.get("cases") else {
        panic!("cases")
    };
    let case = canonical_string(&cases[0])
        .expect("serialises")
        .replace("ifcx-param/1.0", "ifcx-param/1.2")
        .replace(
            r#""part":"frame""#,
            r#""clips":{"op":"lit","args":[true]},"part":"frame""#,
        );
    let outcome = |case: &str| {
        let source = format!(
            r#"{{"format": "ifcx-param-load-vectors/1", "description": "", "cases": [{case}]}}"#
        );
        format!(
            "{:?}",
            run(Kind::Load, &source).expect("runs").cases[0].outcome
        )
    };
    assert!(outcome(&case).starts_with("NotYet"), "{}", outcome(&case));
    let wrong = case.replace(r#""kind":"load""#, r#""kind":"evaluation""#);
    assert!(outcome(&wrong).starts_with("Fail"), "{}", outcome(&wrong));
    for total in ["1001.5", "1000", "9007199254740992", r#""1001""#] {
        let wrong = case.replacen('{', &format!(r#"{{"total": {total}, "#), 1);
        assert!(outcome(&wrong).contains("total"), "{}", outcome(&wrong));
    }
    let sound = case.replacen('{', r#"{"total": 1001, "#, 1);
    assert!(outcome(&sound).starts_with("NotYet"), "{}", outcome(&sound));
}

#[test]
fn well_formed_cases_pass() {
    // Well-formed counterparts of the malformed cases pass.
    let good = r#"{"id": "host", "host": "h", "text": "= a + 1 mm", "ast": {"op": "+", "args":
        [{"op": "ref", "args": ["a"]}, {"op": "lit", "args": [0.001, {"m": 1}]}]}}"#;
    assert_eq!(one_file(Kind::Lowering, good).unwrap(), ["Pass"]);
    let declared = r#"{"id": "in-scope", "text": "= a", "error": "load",
        "scope": {"inputs": {"a": {"type": "length", "default": {"q": "1", "u": "bogus"}}}}}"#;
    assert_eq!(one_file(Kind::Expressions, declared).unwrap(), ["Pass"]);
    // Every failed declaration counts, not only the first: here the enum fails first.
    let second = r#"{"id": "second", "text": "= a", "error": "load",
        "scope": {"enums": {"DN": ["Bad id"]},
                  "inputs": {"a": {"type": "length", "default": {"q": "1", "u": "bogus"}}}}}"#;
    assert_eq!(one_file(Kind::Expressions, second).unwrap(), ["Pass"]);
    // A table cell of the wrong type is a load error of the table, and so is reading it.
    let cell = r#"{"id": "cell", "text": "= lookup(t, [1], \"k\", \"exact\")", "error": "load",
        "scope": {"tables": {"t": {"keys": ["k"], "columns": {"k": {"role": "lookup",
                  "type": "integer"}}, "rows": {"r": {"k": "abc"}}}}}}"#;
    assert_eq!(one_file(Kind::Expressions, cell).unwrap(), ["Pass"]);
    // isSet of a material input with a default; a stored enum value that is no member fails.
    let material = r#"{"id": "material", "text": "= isSet(m)", "result": {"type": "boolean",
        "value": true}, "scope": {"inputs": {"m": {"type": "material", "default": {"uri": "https://x.org/m"}}}}}"#;
    assert_eq!(one_file(Kind::Expressions, material).unwrap(), ["Pass"]);
    let member = r#"{"id": "member", "text": "= e", "result": {"type": {"enum": "E"}, "value": "zz"},
        "scope": {"enums": {"E": ["a"]}, "inputs": {"e": {"type": {"enum": "E"},
                  "default": {"enum": "E", "member": "a"}}}, "values": {"e": "zz"}}}"#;
    assert!(one_file(Kind::Expressions, member).unwrap()[0].starts_with("Fail"));
    // A null material default leaves the input unset; a stored material that is no {ref} fails.
    let unset = r#"{"id": "unset", "text": "= isSet(m)", "result": {"type": "boolean",
        "value": false}, "scope": {"inputs": {"m": {"type": "material", "default": null}}}}"#;
    assert_eq!(one_file(Kind::Expressions, unset).unwrap(), ["Pass"]);
    let stored = r#"{"id": "stored", "text": "= isSet(m)", "result": {"type": "boolean",
        "value": true}, "scope": {"inputs": {"m": {"type": "material"}}, "values": {"m": 42}}}"#;
    assert!(one_file(Kind::Expressions, stored).unwrap()[0].starts_with("Fail"));
    // Stored forms (spec/value-resolution.md): a material is {ref}, a slot {definition, digest}.
    let digest = format!("sha256-{}", "0".repeat(64));
    let is_set = |ty: &str, stored: &str| {
        let case = format!(
            r#"{{"id": "s", "text": "= isSet(m)", "result": {{"type": "boolean", "value": true}},
            "scope": {{"inputs": {{"m": {{"type": {ty}}}}}, "values": {{"m": {stored}}}}}}}"#
        );
        one_file(Kind::Expressions, &case).unwrap().remove(0)
    };
    let slot = r#"{"slot": {"family": "f"}}"#;
    assert_eq!(
        is_set(r#""material""#, r#"{"ref": "materials/steel"}"#),
        "Pass"
    );
    assert!(is_set(r#""material""#, r#"{"uri": "https://x.org/m"}"#).starts_with("Fail"));
    let pinned =
        format!(r#"{{"definition": "a.b/c@1.0.0", "digest": "{digest}", "values": {{}}}}"#);
    assert_eq!(is_set(slot, &pinned), "Pass");
    assert!(is_set(slot, "{}").starts_with("Fail"));
    // The pin, the digest and the ids of the values follow the patterns of common-1.schema.json.
    for (from, to) in [
        ("a.b/c@1.0.0", "a.b/c@1"),
        ("a.b/c@1.0.0", "A.b/c@1.0.0"),
        ("sha256-0", "sha256-g"),
        (r#""values": {}"#, r#""values": {"1a": 1}"#),
    ] {
        let edited = pinned.replacen(from, to, 1);
        assert_ne!(edited, pinned);
        assert!(is_set(slot, &edited).starts_with("Fail"), "{edited}");
    }
    // A material or slot default of another shape is a load error, not a set input.
    let default = |ty: &str, d: &str| {
        let case = format!(
            r#"{{"id": "d", "text": "= isSet(m)", "error": "load",
            "scope": {{"inputs": {{"m": {{"type": {ty}, "default": {d}}}}}}}}}"#
        );
        one_file(Kind::Expressions, &case).unwrap().remove(0)
    };
    assert_eq!(default(r#""material""#, "42"), "Pass");
    assert_eq!(default(r#""material""#, r#"{"uri": "x"}"#), "Pass");
    assert_eq!(default(r#""material""#, r#"{"uri": "https:///m"}"#), "Pass");
    assert_eq!(default(slot, "{}"), "Pass");
    assert!(default(r#""material""#, r#"{"uri": "https://x.org/m"}"#).starts_with("Fail"));
    // A quantity cell may take a compound unit; two rows with one key tuple fail the table.
    let table = |rows: &str, text: &str, outcome: &str| {
        let case = format!(
            r#"{{"id": "t", "text": "{text}", {outcome}, "scope": {{"tables": {{"t": {{"keys": ["k"],
            "columns": {{"k": {{"role": "lookup", "type": "integer"}},
                        "v": {{"role": "lookup", "type": "area"}}}}, "rows": {rows}}}}}}}}}"#
        );
        one_file(Kind::Expressions, &case).unwrap().remove(0)
    };
    let look = r#"= lookup(t, [1], \"v\", \"exact\")"#;
    let area = r#""result": {"type": {"m": 2}, "value": "1"}"#;
    assert_eq!(
        table(
            r#"{"r": {"k": 1, "v": {"q": "1", "u": "m.m"}}}"#,
            look,
            area
        ),
        "Pass"
    );
    let twice =
        r#"{"r": {"k": 1, "v": {"q": "1", "u": "m2"}}, "s": {"k": 1, "v": {"q": "2", "u": "m2"}}}"#;
    assert_eq!(table(twice, look, r#""error": "load""#), "Pass");
    let one_unkeyed = r#"{"r": {"k": 1, "v": {"q": "1", "u": "m2"}}, "s": {"v": {"q": "2", "u": "m2"}}, "u": {"k": null}}"#;
    assert_eq!(table(one_unkeyed, look, area), "Pass");
    // A failed declaration decides a load case before a stored value of the dropped member.
    let dropped = r#"{"id": "dropped", "text": "= e == E.a", "error": "load", "scope": {"enums":
        {"E": ["a", "Bad id"]}, "inputs": {"e": {"type": {"enum": "E"}}}, "values": {"e": "Bad id"}}}"#;
    assert_eq!(one_file(Kind::Expressions, dropped).unwrap(), ["Pass"]);
    // A read failure in a structured value, and an enum with a bad member id, still count.
    let structured = r#"{"id": "ref", "value": {"op": "ref", "args": ["a"]}, "error": "load",
        "scope": {"derived": ["a"]}}"#;
    assert_eq!(one_file(Kind::Lowering, structured).unwrap(), ["Pass"]);
    let bad_enum = r#"{"id": "enum", "text": "= Flag.no", "error": "load", "code": "load",
        "scope": {"enums": {"Flag": ["true", "no"]}}}"#;
    for kind in [Kind::Lowering, Kind::Expressions] {
        assert_eq!(one_file(kind, bad_enum).unwrap(), ["Pass"]);
    }
    // A name its failed declaration leaves undeclared still counts as read.
    let lowering_id = r#"{"id": "id", "text": "= _len", "scope": {"inputs": {"_len": "length"}},
        "error": "load"}"#;
    let expressions_id = r#"{"id": "id", "text": "= _len", "scope": {"inputs": {"_len": {"type": "length"}}},
        "error": "load"}"#;
    assert_eq!(one_file(Kind::Lowering, lowering_id).unwrap(), ["Pass"]);
    assert_eq!(
        one_file(Kind::Expressions, expressions_id).unwrap(),
        ["Pass"]
    );
    // A stand-in keeps a field path, and a pending type does not break the case.
    let set = r#"{"id": "set", "text": "= _ls.layers", "scope": {"inputs": {"_ls": "layerSet"}},
        "error": "load"}"#;
    assert_eq!(one_file(Kind::Lowering, set).unwrap(), ["Pass"]);
    let pending = r#"{"id": "path", "text": "= _p", "scope": {"inputs": {"_p": {"type": "path"}}},
        "error": "load"}"#;
    assert_eq!(one_file(Kind::Expressions, pending).unwrap(), ["Pass"]);
    // An input and a table of one name: the table fails, and the input still types.
    let clash = r#"{"id": "clash", "text": "= a", "error": "load",
        "scope": {"inputs": {"a": {"type": "length"}}, "tables": {"a": {"keys": [], "columns": {}}}}}"#;
    assert_eq!(one_file(Kind::Expressions, clash).unwrap(), ["Pass"]);
    // An enum and an input of one name resolve the same way in both kinds: the enum declares.
    for (text, want) in [("= dn.x", "Pass"), ("= dn", "Fail")] {
        let lowering = format!(
            r#"{{"id": "e", "text": "{text}", "error": "load",
                "scope": {{"inputs": {{"dn": "length"}}, "enums": {{"dn": ["x"]}}}}}}"#
        );
        let expressions = format!(
            r#"{{"id": "e", "text": "{text}", "error": "load",
                "scope": {{"inputs": {{"dn": {{"type": "length"}}}}, "enums": {{"dn": ["x"]}}}}}}"#
        );
        for (kind, case) in [(Kind::Lowering, lowering), (Kind::Expressions, expressions)] {
            let outcome = &one_file(kind, &case).unwrap()[0];
            assert!(outcome.starts_with(want), "{kind:?} {text}: {outcome}");
        }
    }
    // `rule` and `section` are labels in both kinds.
    let labelled = r#"{"id": "l", "rule": "r", "section": "s", "text": "= a +", "error": "load"}"#;
    for kind in [Kind::Lowering, Kind::Expressions] {
        assert_eq!(one_file(kind, labelled).unwrap(), ["Pass"]);
    }
}

#[test]
fn a_file_scope_that_fails_to_load_fails_every_case() {
    let lowering = r#"{"description": "", "scope": {"inputs": {"a": "length"}, "derived": ["a"]},
        "hosts": {}, "cases": [{"id": "x", "text": "= 1", "error": "load"}]}"#;
    let expressions = r#"{"description": "", "scope": {"enums": {"DN": ["Bad"]}},
        "cases": [{"id": "x", "text": "= 1", "error": "load"}]}"#;
    for (kind, source) in [(Kind::Lowering, lowering), (Kind::Expressions, expressions)] {
        let report = run(kind, source).unwrap();
        assert_eq!(report.tally().fail, 1, "{:?}", report.failures());
    }
}

#[test]
fn malformed_files_are_errors() {
    let dup = r#"{"id": "x", "text": "= a", "error": "load"}, {"id": "x", "text": "= a", "error": "load"}"#;
    assert!(one_file(Kind::Lowering, dup)
        .unwrap_err()
        .contains("duplicate"));
    let numeric_id = r#"{"id": 1, "text": "= a", "error": "load"}"#;
    assert!(one_file(Kind::Lowering, numeric_id).is_err());
    assert!(run(Kind::Meshes, r#"{"spec": "", "round6": []}"#).is_err());
    let x = r#"{"name": "x"}"#;
    let ids: Vec<String> = run(Kind::Hashes, &hashes_file(x, x))
        .unwrap()
        .cases
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, ["encoding/x", "documents/x"]);
    assert!(run(Kind::Hashes, &hashes_file(&format!("{x}, {x}"), ""))
        .unwrap_err()
        .contains("duplicate"));
    assert!(run(
        Kind::Transforms,
        r#"{"spec": "", "cases": [], "placements": [], "errors": [], "more": []}"#
    )
    .is_err());
}

/// The registry code of every evaluation error case of the expression files, which the vectors
/// do not pin: each case gets its `code` and must still pass.
#[test]
fn evaluation_errors_carry_their_codes() {
    const CODES: &[(&str, &str)] = &[
        ("and-strict", "divisionByZero"),
        ("int-overflow-add", "integerOverflow"),
        ("int-overflow-sub", "integerOverflow"),
        ("int-overflow-mul", "integerOverflow"),
        ("int-mul-over", "integerOverflow"),
        ("div-zero", "divisionByZero"),
        ("mod-zero", "divisionByZero"),
        ("overflow-mul", "nonFinite"),
        ("overflow-add", "nonFinite"),
        ("div-zero-real", "divisionByZero"),
        ("div-zero-length", "divisionByZero"),
        ("sqrt-negative", "sqrtNegative"),
        ("zero-underflow-divide", "divisionByZero"),
        ("floor-overflow", "integerOverflow"),
        ("pow-overflow", "nonFinite"),
        ("roundto-int-overflow", "integerOverflow"),
        ("roundto-overflow", "nonFinite"),
        ("roundto-zero", "roundToStep"),
        ("roundto-negative", "roundToStep"),
        ("approx-overflow", "nonFinite"),
        ("approx-int-overflow", "integerOverflow"),
        ("approx-int-overflow-negative-tol", "integerOverflow"),
        ("isset-read", "unsetInput"),
        ("lookup-exact-miss", "lookupMiss"),
        ("lookup-exact-two-miss", "lookupMiss"),
        ("lookup-exact-near", "lookupMiss"),
        ("lookup-range-below", "lookupMiss"),
        ("lookup-empty-nearest", "lookupMiss"),
        ("lookup-unset-exact", "unsetCell"),
        ("lookup-unset-nearest", "unsetCell"),
        ("lookup-unset-range", "unsetCell"),
        ("lookup-unset-roundto", "unsetCell"),
        ("lookup-unset-roundto-step", "unsetCell"),
        ("lookup-unset-equal", "unsetCell"),
        ("concat-over-cap", "limitString"),
        ("format-over-cap", "limitString"),
        ("switch-miss", "switchMiss"),
        ("switch-on-error", "divisionByZero"),
        ("switch-selected-error", "divisionByZero"),
        ("len-evaluates", "divisionByZero"),
        ("at-past", "listIndex"),
        ("at-negative", "listIndex"),
        ("at-other-element-error", "divisionByZero"),
        ("at-list-error-first", "divisionByZero"),
        ("sum-overflow", "integerOverflow"),
        ("sum-not-finite", "nonFinite"),
    ];
    let mut coded = 0;
    for v in VECTORS.iter().filter(|v| v.kind == Kind::Expressions) {
        let Value::Object(mut file) = parse(v.source).unwrap() else {
            panic!("{} is not an object", v.file)
        };
        let Some(Value::Array(cases)) = file.get_mut("cases") else {
            panic!("{} has no cases", v.file)
        };
        for case in cases.iter_mut() {
            let Value::Object(case) = case else { continue };
            if case.get("error") != Some(&Value::String("evaluation".into())) {
                continue;
            }
            let Some(Value::String(id)) = case.get("id") else {
                panic!("a case with no id")
            };
            let code = CODES
                .iter()
                .find(|(c, _)| c == id)
                .unwrap_or_else(|| panic!("{} {id}: no code listed", v.file))
                .1;
            case.insert("code".into(), Value::String(code.into()));
            coded += 1;
        }
        let source = canonical_string(&Value::Object(file)).unwrap();
        let report = run(v.kind, &source).unwrap();
        assert!(report.failures().is_empty(), "{:?}", report.failures());
    }
    assert_eq!(
        coded,
        CODES.len(),
        "a listed case is not an evaluation error case"
    );
}

/// A hash vector file with these `encoding` and `documents` cases and every other list empty. The
/// lists are those of the runner's `Kind::Hashes` layout, which rejects a file missing one.
fn hashes_file(encoding: &str, documents: &str) -> String {
    hashes_file_with(encoding, documents, "")
}

/// As [`hashes_file`], with these `scenarios` cases.
fn hashes_file_with(encoding: &str, documents: &str, scenarios: &str) -> String {
    let rest = [
        "evaluation",
        "packages",
        "meshes",
        "inputsHash",
        "sourceHash",
        "outputDigest",
        "bakeProfileDigest",
        "portsDigest",
        "bodyKey",
        "dependencies",
        "derivedRecord",
    ]
    .map(|l| format!(r#", "{l}": []"#))
    .concat();
    format!(
        r#"{{"spec": "", "encoding": [{encoding}], "documents": [{documents}]{rest}, "scenarios": [{scenarios}]}}"#
    )
}

/// Whether `o` is a failure whose reason contains `want`.
fn fails(want: &str, o: &Outcome) -> bool {
    matches!(o, Fail(why) if why.contains(want))
}

fn outcomes(kind: Kind, file: &str) -> Vec<Outcome> {
    run(kind, file)
        .unwrap()
        .cases
        .into_iter()
        .map(|c| c.outcome)
        .collect()
}

#[test]
fn hash_cases_check_their_bytes_digests_and_scenarios() {
    let encoding = [
        r#"{"name": "a", "json": "{\"b\":1,\"a\":2}", "bytes": "{\"a\":2,\"b\":1}"}"#,
        r#"{"name": "b", "json": "[1]", "bytes": "[1]", "digest": "sha256-080a9ed428559ef602668b4c00f114f1a11c3f6b02a435f0bdc154578e4d7f22"}"#,
        r#"{"name": "c", "json": "[1.0]", "bytes": "[1.0]", "digest": "sha256-0"}"#,
        r#"{"name": "d", "json": "[1]"}"#,
        r#"{"name": "e", "bytes": "[1]"}"#,
        r#"{"name": "i", "preimage": {"b": [], "a": 1}, "bytes": "{\"a\":1,\"b\":[]}"}"#,
        r#"{"name": "j", "preimage": 1, "json": "1", "bytes": "1"}"#,
        r#"{"name": "k", "json": 1, "bytes": "1"}"#,
        r#"{"name": "l", "dependencies": {}}"#,
        r#"{"name": "m", "compare": []}"#,
        r#"{"name": "p", "json": "1", "byte": "1"}"#,
        r#"{"name": "q", "definition": "d"}"#,
    ]
    .join(", ");
    let documents = [
        r#"{"name": "f", "text": "{\"a\":1}", "canonical": true, "digest": "sha256-015abd7f5cc57a2dd94b7590f04ad8084273905ee33ec5cebeae62276a97f862"}"#,
        r#"{"name": "u", "text": "{\"a\":1}", "canonical": true, "digest": "sha256-0"}"#,
        r#"{"name": "g", "text": "{ \"a\": 1 }", "canonical": true}"#,
        r#"{"name": "h", "text": "{ \"a\": 1 }"}"#,
        r#"{"name": "n", "text": "{ \"a\": 1 }", "canonical": false}"#,
        r#"{"name": "o", "canonical": false}"#,
        r#"{"id": "r", "text": "[1]", "canonical": true, "bytes": "[1]"}"#,
        r#"{"name": "s", "text": "[1.0]", "canonical": false, "bytes": "[1]"}"#,
        r#"{"name": "t", "text": "[1.0]", "canonical": false, "digest": "sha256-0"}"#,
    ]
    .join(", ");
    let scenarios = [
        r#"{"name": "m2", "compare": []}"#,
        r#"{"name": "v", "compare": [["documents", "f", "u", "same"]]}"#,
        r#"{"name": "w", "compare": [["encoding", "a", "b", "same"]]}"#,
        r#"{"name": "x", "compare": [["encoding", "b", "b", "same"], ["encoding", "b", "b", "differ"]]}"#,
        r#"{"name": "y", "compare": [["encoding", "b"]]}"#,
        r#"{"name": "z", "compare": [["scenarios", "z", "z", "same"]]}"#,
        r#"{"name": "l2", "compare": [["bodyKey", "k2", "k2", "same"]]}"#,
        r#"{"name": "l3", "compare": [["bodyKey", "k2", "k2", "same"], ["encoding", "b", "b", "differ"]]}"#,
        r#"{"name": "n2"}"#,
        r#"{"name": "l4", "compare": [["encoding", "l", "l", "bogus"]]}"#,
        r#"{"name": "y2", "compare": [["encoding", "b", 7, "same"]]}"#,
    ]
    .join(", ");
    // A case that waits, for scenarios l2 and l3; dependencies cases that name no sourceHash
    // case, or none there is, and one with a member besides its own.
    let file = hashes_file_with(&encoding, &documents, &scenarios)
        .replace(
            r#""bodyKey": []"#,
            r#""bodyKey": [{"name": "k2", "definition": "example.org/missing@1.0.0", "representation": "Body", "given": {}, "preimage": {}, "bytes": "{}"}]"#,
        )
        .replace(
            r#""dependencies": []"#,
            r#""dependencies": [{"name": "d1", "dependencies": {}}, {"name": "d2", "source": "none", "dependencies": {}}, {"name": "d3", "source": "none", "dependencies": {}, "bytes": "{}"}, {"name": "d4", "source": "none", "dependencies": "x"}]"#,
        );
    let got = outcomes(Kind::Hashes, &file);
    assert!(
        matches!(
            &got[..],
            [
                Pass,
                Pass,
                c,
                d,
                e,
                Pass,
                j,
                k,
                l,
                m,
                p,
                q,
                Pass,
                u,
                g,
                h,
                Pass,
                o,
                Pass,
                s,
                t,
                Wait(NotYet::Definition),
                d1,
                d2,
                d3,
                d4,
                m2,
                v,
                w,
                x,
                y,
                z,
                Wait(NotYet::Definition),
                l3,
                n2,
                l4,
                y2,
            ] if fails("gives [1], not [1.0]", c)
                && fails("without bytes", d)
                && fails("without a preimage", e)
                && fails("both", j)
                && fails("case.json: not a string", k)
                && fails("dependencies or source outside dependencies", l)
                && fails("no source", d1)
                && fails("no sourceHash case \"none\"", d2)
                && fails("a dependencies case with bytes", d3)
                && fails("dependencies are not an object", d4)
                && fails("compare outside scenarios", m)
                && fails("nothing to compare", m2)
                && fails("documents \"u\": digest is", v)
                && fails("no digest", w)
                && fails("not differ", x)
                && fails("is not [list, a, b, how]", y)
                && fails("names a scenario", z)
                && fails("without compare", n2)
                && fails("not differ", l3)
                && fails("\"bogus\" is not same or differ", l4)
                && fails("compare[0][2]: not a string", y2)
                && fails("unknown member \"byte\"", p)
                && fails("nothing to check", q)
                && fails("digest is sha256-015abd", u)
                && fails("flag says true", g)
                && fails("canonical flag", h)
                && fails("canonical flag", o)
                && fails("gives [1.0], not [1]", s)
                && fails("has no digest", t)
        ),
        "{got:?}"
    );
}

/// A projection or composition the runner computes is compared with the stated preimage: a
/// member the projection keeps, added to a document, and an attribute added to a layer each fail
/// their case.
#[test]
fn hash_preimages_are_computed_not_read() {
    let source = VECTORS
        .iter()
        .find(|v| v.file == "hashes.json")
        .unwrap()
        .source;
    for (list, member) in [
        ("evaluation", "document"),
        ("packages", "document"),
        ("outputDigest", "layers"),
    ] {
        let mut file = parse(source).unwrap();
        let Some(Value::Array(cases)) = (match &mut file {
            Value::Object(m) => m.get_mut(list),
            _ => None,
        }) else {
            panic!("no {list}");
        };
        let n = cases.len();
        for case in cases.iter_mut() {
            let target = match case {
                Value::Object(c) => match c.get_mut(member) {
                    Some(Value::Array(layers)) => layers.last_mut(),
                    other => other,
                },
                _ => None,
            };
            let Some(Value::Object(target)) = target else {
                panic!("{list}: no {member}");
            };
            target.insert("zz".into(), Value::Number(1.0));
        }
        let report = run(Kind::Hashes, &canonical_string(&file).unwrap()).unwrap();
        let failed = report
            .cases
            .iter()
            .filter(|c| c.id.starts_with(&format!("{list}/")) && matches!(c.outcome, Fail(_)))
            .count();
        assert_eq!(failed, n, "{list}");
    }
}

/// Every identity member is computed from the address: changing any stated member, or the
/// address or namespace it follows from, fails the case.
#[test]
fn identity_is_computed_not_read() {
    type Edit<'a> = &'a dyn Fn(&mut BTreeMap<String, Value>);
    let source = VECTORS
        .iter()
        .find(|v| v.file == "identity.json")
        .unwrap()
        .source;
    // How many cases of `list` fail once `edit` has changed each, or the namespace for
    // "namespace"; no other case may fail.
    let failing = |list: &str, edit: Edit| {
        let mut file = parse(source).unwrap();
        let Value::Object(top) = &mut file else {
            panic!("not an object")
        };
        match top.get_mut(list) {
            Some(Value::Array(cases)) => {
                for case in cases {
                    let Value::Object(case) = case else {
                        panic!("{list}: not an object")
                    };
                    edit(case);
                }
            }
            Some(Value::Object(namespace)) => edit(namespace),
            _ => panic!("no {list}"),
        }
        let report = run(Kind::Identity, &canonical_string(&file).unwrap()).unwrap();
        let tally = report.tally();
        assert_eq!(tally.pass + tally.fail, 23);
        tally.fail
    };
    assert_eq!(failing("cases", &|_| {}), 0);
    for member in [
        "parentPath",
        "useSite",
        "childName",
        "preimage",
        "path",
        "globalId",
    ] {
        assert_eq!(failing("cases", &set(member, r#""x""#)), 11, "{member}");
    }
    let steps = set("steps", r#"[{"op": "zz", "keys": []}]"#);
    assert_eq!(failing("cases", &steps), 11);
    let uuid = r#""00000000-0000-0000-0000-000000000000""#;
    for (member, v) in [("url", uuid), ("uuid", uuid), ("name", r#""x""#)] {
        assert_eq!(failing("namespace", &set(member, v)), 11, "{member}");
    }
    // A well-formed key gives a child whatever `error` states; another message is not the key's.
    assert_eq!(failing("errors", &steps), 7);
    assert_eq!(failing("errors", &set("error", r#""key \"x\"""#)), 7);
    assert_eq!(failing("globalIds", &set("globalId", r#""x""#)), 5);
    let other = r#""00000000-0000-0000-0000-000000000001""#;
    assert_eq!(failing("globalIds", &set("path", other)), 5);
    assert_eq!(failing("globalIds", &set("path", r#""x""#)), 5);
}

/// Every value of the mesh and frame vectors is computed: each case fails once a value it expects
/// changes, and once an input it computes from does.
#[test]
fn meshes_and_frames_are_computed_not_read() {
    /// Changes the first number of `v`, at any depth.
    fn nudge(v: &mut Value) {
        match v {
            Value::Array(a) => nudge(&mut a[0]),
            Value::Object(m) => nudge(m.values_mut().next().expect("a member")),
            Value::Number(n) => *n += 1.0,
            Value::String(s) => {
                let x: f64 = s.parse().expect("a number");
                *s = canonical_string(&Value::Number(x + 1.0)).expect("finite");
            }
            other => panic!("no number: {other:?}"),
        }
    }
    let reason = |v: &mut Value| *v = Value::String("no such reason".into());
    // The reason of another error of the same list, whose code or path differs.
    let other = |v: &mut Value| {
        let is = |s: &str| *v == Value::String(s.into());
        let swapped = match () {
            _ if is("length not normal") => "not orthogonal",
            _ if is("not orthogonal") => "length not normal",
            _ if is("two points equal") => "zero area",
            _ => "two points equal",
        };
        *v = Value::String(swapped.into());
    };
    // Inputs: an op's first number, the first frame's origin, and replacements for the inputs of
    // error cases that give no error, or of segment counts that give another.
    let op = |v: &mut Value| {
        let Value::Object(op) = v else {
            panic!("an op")
        };
        let k = ["depth", "angle", "x"]
            .into_iter()
            .find(|k| op.contains_key(*k));
        nudge(op.get_mut(k.expect("a number")).expect("the member"));
    };
    let frames = |v: &mut Value| {
        let Value::Array(frames) = v else {
            panic!("frames")
        };
        if frames.is_empty() {
            frames.push(parse(r#"{"origin": ["0", "0", "0"]}"#).unwrap());
        }
        let Value::Object(frame) = &mut frames[0] else {
            panic!("a frame")
        };
        match frame.get_mut("mirror") {
            Some(Value::Object(plane)) => nudge(plane.values_mut().next().expect("a plane")),
            _ => nudge(frame.get_mut("origin").expect("an origin")),
        }
    };
    let valid = |text: &'static str| move |v: &mut Value| *v = parse(text).unwrap();
    let (turn, tenth) = (valid(r#""7""#), valid(r#""0.1""#));
    let block = valid(r#"{"op": "block", "x": ["0", "1"], "y": ["0", "1"], "z": ["0", "1"]}"#);
    let frame = valid(r#"{"axis": ["0", "0", "1"], "refDirection": ["1", "0", "0"]}"#);
    type Edit<'a> = &'a dyn Fn(&mut Value);
    let edits: &[(&str, &str, &str, Edit)] = &[
        ("meshes.json", "round6", "rounded", &nudge),
        ("meshes.json", "round6", "v", &nudge),
        ("meshes.json", "segments", "segments", &nudge),
        ("meshes.json", "segments", "angle", &turn),
        ("meshes.json", "segmentErrors", "angle", &tenth),
        ("meshes.json", "segmentErrors", "error", &reason),
        ("meshes.json", "segmentErrors", "error", &other),
        ("meshes.json", "cases", "op", &op),
        ("meshes.json", "cases", "frames", &frames),
        ("meshes.json", "errors", "op", &block),
        ("transforms.json", "cases", "frames", &frames),
        ("transforms.json", "placements", "frames", &frames),
        ("transforms.json", "errors", "frame", &frame),
        ("meshes.json", "cases", "points", &nudge),
        ("meshes.json", "cases", "faceVertexIndices", &nudge),
        ("meshes.json", "errors", "error", &reason),
        ("meshes.json", "errors", "error", &other),
        ("transforms.json", "cases", "axes", &nudge),
        ("transforms.json", "cases", "point", &nudge),
        ("transforms.json", "cases", "result", &nudge),
        ("transforms.json", "placements", "transform", &nudge),
        ("transforms.json", "errors", "error", &reason),
        ("transforms.json", "errors", "error", &other),
    ];
    for &(name, list, member, edit) in edits {
        let vectors = VECTORS.iter().find(|v| v.file == name).unwrap();
        let Value::Object(mut file) = parse(vectors.source).unwrap() else {
            panic!("an object")
        };
        // Only the edited list runs.
        for (k, v) in file.iter_mut() {
            if let (Value::Array(cases), true) = (v, k != list) {
                cases.clear();
            }
        }
        let Some(Value::Array(cases)) = file.get_mut(list) else {
            panic!("no {list}")
        };
        assert!(!cases.is_empty());
        for case in cases.iter_mut() {
            let Value::Object(case) = case else {
                panic!("a case")
            };
            edit(case.get_mut(member).expect("the member"));
        }
        let report = run(
            vectors.kind,
            &canonical_string(&Value::Object(file)).unwrap(),
        )
        .unwrap();
        for case in report.cases {
            assert!(matches!(case.outcome, Fail(_)), "{member}: {case:?}");
        }
    }
}

/// A `dependencies` case's documents are read from its sourceHash case's evaluation: a member
/// added to them, `meshes` included, fails every case that passes, and so does naming another
/// sourceHash case that passes with another definition.
#[test]
fn dependencies_are_computed_not_read() {
    let source = VECTORS
        .iter()
        .find(|v| v.file == "hashes.json")
        .unwrap()
        .source;
    let documents = carrier_documents();
    let documents: Vec<&str> = documents.iter().map(String::as_str).collect();
    let outcomes = |file: &str| -> BTreeMap<String, Outcome> {
        let report = run_with(Kind::Hashes, file, &documents).unwrap();
        (report.cases.into_iter())
            .filter(|c| c.id.starts_with("dependencies/"))
            .map(|c| (c.id, c.outcome))
            .collect()
    };
    let passed: Vec<String> = (outcomes(source).into_iter())
        .filter(|(_, o)| *o == Pass)
        .map(|(id, _)| id)
        .collect();
    assert_eq!(passed.len(), 11, "{passed:?}");
    for name in [
        "elbow (catalog-products.ifcx)",
        "elbow nested at a use site",
        "basin B600 (catalog-products.ifcx)",
        "handle pair, 1.0.0 and 1.1.0 at two sites",
        "handle pair, 1.0.0 and 1.0.1 at two sites",
        "two supplied meshes, one placed twice",
        "supplied meshes hidden, not reached and in a hidden use",
        "supplied meshes of a drawn shared child",
        "supplied meshes of a non-shared use, of its entry only",
        "supplied meshes of a hidden use, of its entry only",
        "supplied meshes beside a shared child with a shared child",
    ] {
        assert!(
            passed.contains(&format!("dependencies/{name}")),
            "{passed:?}"
        );
    }
    // Applies `edit` to every dependencies case.
    let mutate = |edit: fn(&mut BTreeMap<String, Value>)| {
        let mut file = parse(source).unwrap();
        let Value::Object(lists) = &mut file else {
            panic!("not an object");
        };
        let Some(Value::Array(cases)) = lists.get_mut("dependencies") else {
            panic!("no dependencies");
        };
        for case in cases {
            let Value::Object(case) = case else {
                panic!("not an object");
            };
            edit(case);
        }
        canonical_string(&file).unwrap()
    };
    let added = mutate(|case| {
        if let Some(Value::Object(d)) = case.get_mut("dependencies") {
            d.insert("zz".into(), Value::Number(1.0));
        }
    });
    let meshes = mutate(|case| {
        if let Some(Value::Object(d)) = case.get_mut("dependencies") {
            let mesh = Value::String(format!("sha256-{}", "0".repeat(64)));
            d.insert("meshes".into(), Value::Array(vec![mesh]));
        }
    });
    let elsewhere = mutate(|case| {
        case.insert(
            "source".into(),
            Value::String("lever handle 1.0.0 type node".into()),
        );
    });
    for file in [added, meshes, elsewhere] {
        let got = outcomes(&file);
        assert!(passed.iter().all(|id| fails("", &got[id])), "{got:?}");
    }
}

/// Every `hashes.json` case passes, none of them pending, and `bodyKey` / cut-host `sourceHash`
/// cases fail when their inputs (`given`, `cuts`, `base`) are mutated without editing `preimage`.
#[test]
fn body_keys_and_cuts_are_computed_not_read() {
    let documents = carrier_documents();
    let documents: Vec<&str> = documents.iter().map(String::as_str).collect();
    let base_report = run_with(Kind::Hashes, HASHES, &documents).unwrap();
    let hashes = VECTORS.iter().find(|v| v.file == "hashes.json").unwrap();
    assert_eq!(base_report.cases.len(), hashes.cases);
    assert!(
        base_report.cases.iter().all(|c| c.outcome == Pass),
        "{:?}",
        base_report
            .cases
            .iter()
            .filter(|c| c.outcome != Pass)
            .map(|c| (&c.id, &c.outcome))
            .collect::<Vec<_>>()
    );

    let edit_list = |list: &str, name: &str, edit: fn(&mut BTreeMap<String, Value>)| {
        let mut file = parse(HASHES).unwrap();
        let Value::Object(lists) = &mut file else {
            panic!("file not an object");
        };
        let Some(Value::Array(cases)) = lists.get_mut(list) else {
            panic!("missing {list}");
        };
        let target = cases
            .iter_mut()
            .find_map(|c| match c {
                Value::Object(m) if m.get("name") == Some(&Value::String(name.to_string())) => {
                    Some(m)
                }
                _ => None,
            })
            .expect("target case exists");
        edit(target);
        let report = run_with(Kind::Hashes, &canonical_string(&file).unwrap(), &documents).unwrap();
        report
            .cases
            .into_iter()
            .find(|c| c.id == format!("{list}/{name}"))
            .map(|c| c.outcome)
            .expect("target case ran")
    };

    let bad_body_given = edit_list("bodyKey", "basin B600 Body", |m| {
        let Some(Value::Object(g)) = m.get_mut("given") else {
            panic!("given");
        };
        g.insert("width".into(), Value::Number(0.7));
    });
    assert!(
        matches!(&bad_body_given, Fail(w) if w.contains("the preimage")),
        "{bad_body_given:?}"
    );

    let bad_cut_base = edit_list(
        "sourceHash",
        "basin B600 as a cut host with one opening",
        |m| {
            let digest = Value::String(format!("sha256-{}", "0".repeat(64)));
            m.insert(
                "base".into(),
                Value::Object(BTreeMap::from([("BodyBase".to_string(), digest)])),
            );
        },
    );
    assert!(
        matches!(&bad_cut_base, Fail(w) if w.contains("the preimage")),
        "{bad_cut_base:?}"
    );

    // `base` maps names to digests (`spec/cuts.md`, "The stamp"); one digest is not that form.
    let single_digest = edit_list(
        "sourceHash",
        "basin B600 as a cut host with one opening",
        |m| {
            m.insert(
                "base".into(),
                Value::String(format!("sha256-{}", "0".repeat(64))),
            );
        },
    );
    assert!(
        matches!(&single_digest, Fail(w) if w.contains("base is not an object")),
        "{single_digest:?}"
    );

    let bad_cuts = edit_list(
        "sourceHash",
        "basin B600 as a cut host with one opening",
        |m| {
            m.insert("cuts".into(), Value::Array(Vec::new()));
        },
    );
    assert!(
        matches!(&bad_cuts, Fail(w) if w.contains("the preimage")),
        "{bad_cuts:?}"
    );
}

#[test]
fn trig_entries_are_the_reference_library() {
    let file = r#"{"spec": "", "trig": [
        {"fn": "tan", "x": "0", "result": "0"},
        {"fn": "atan2", "y": "-0", "x": "1", "result": "-0"},
        {"fn": "atan2", "y": "-0", "x": "1", "result": "0"},
        {"fn": "cot", "x": "0", "result": "0"},
        {"fn": "sin", "x": "zero", "result": "0"},
        {"x": "0", "result": "0"},
        {"fn": 1, "x": "0", "result": "0"},
        {"x": "0", "y": "1"},
        {"fn": "sin", "y": "1", "x": "0", "result": "0"}],
        "examples": [{"name": "e"}, {"name": "f", "digest": "sha256-00"}]}"#;
    let got = outcomes(Kind::Records, file);
    assert!(
        matches!(
            &got[..],
            [Pass, Pass, a, b, c, d, e, f, g, h, Wait(NotYet::Definition)]
                if fails("gives -0.0, not 0.0", a)
                    && fails("no function", b)
                    && fails("not a number", c)
                    && fails("without fn", d)
                    && fails("case.fn: not a string", e)
                    && fails("without fn", f)
                    && fails("sin takes no y", g)
                    && fails("no digest", h)
        ),
        "{got:?}"
    );
}

/// A `bakeProfileDigest` case waits for a definition the vectors do not hold, and fails without a digest.
#[test]
fn a_bake_profile_case_without_a_digest_fails() {
    let digest =
        r#", "digest": "sha256-44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a""#;
    let case = |digest: &str| {
        let case = format!(
            r#""bakeProfileDigest": [{{"name": "a", "definition": "example.org/none@1.0.0",
                "bakeProfile": {{"representations": ["Body"]}}, "preimage": {{}}, "bytes": "{{}}"{digest}}}]"#
        );
        let file = hashes_file("", "").replace(r#""bakeProfileDigest": []"#, &case);
        outcomes(Kind::Hashes, &file)
    };
    let (stated, left_out) = (case(digest), case(""));
    assert!(
        matches!(&stated[..], [Wait(NotYet::Definition)]),
        "{stated:?}"
    );
    assert!(
        matches!(&left_out[..], [f] if fails("digest", f)),
        "{left_out:?}"
    );
}

/// Every `bytes` member, `canonical` flag and `digest` of `hashes.json` is checked, though some
/// of their cases then wait for stamps: with each corrupted, each of those cases fails. Scenarios
/// name these cases, so they fail too and are not counted.
#[test]
fn every_hash_vector_bytes_member_is_checked() {
    let source = VECTORS
        .iter()
        .find(|v| v.file == "hashes.json")
        .unwrap()
        .source;
    // Other cases can fail transitively. Require each edited case itself to fail.
    let mutate = |edit: fn(&mut BTreeMap<String, Value>) -> bool| {
        let mut file = parse(source).unwrap();
        let mut changed = Vec::new();
        if let Value::Object(lists) = &mut file {
            for (list, entries) in lists {
                if let Value::Array(cases) = entries {
                    for case in cases {
                        if let Value::Object(case) = case {
                            if edit(case) {
                                let Value::String(name) = &case["name"] else {
                                    panic!("missing case name")
                                };
                                changed.push(format!("{list}/{name}"));
                            }
                        }
                    }
                }
            }
        }
        let report = run(Kind::Hashes, &canonical_string(&file).unwrap()).unwrap();
        for id in &changed {
            assert!(
                report
                    .cases
                    .iter()
                    .any(|c| c.id == *id && matches!(c.outcome, Fail(_))),
                "{id}"
            );
        }
        changed.len()
    };
    let n = mutate(|case| match case.get_mut("bytes") {
        Some(Value::String(b)) => {
            b.push('x');
            true
        }
        _ => false,
    });
    assert!(n > 50, "hashes.json looks truncated: {n} bytes members");
    let flags = mutate(|case| match case.get_mut("canonical") {
        Some(Value::Bool(flag)) => {
            *flag = !*flag;
            true
        }
        _ => false,
    });
    assert!(flags > 0);
    let digests = mutate(|case| match case.get_mut("digest") {
        Some(Value::String(d)) => {
            d.replace_range(7..8, if d.as_bytes()[7] == b'0' { "1" } else { "0" });
            true
        }
        _ => false,
    });
    assert!(
        digests > 50,
        "hashes.json looks truncated: {digests} digests"
    );
}

// #170. The runner looks for a matching code anywhere in the report.
// These vectors must isolate one failure, including the last walk that
// would otherwise find a misplaced operand.
#[test]
fn drawn_vectors_have_no_other_load_errors() {
    let vectors = VECTORS.iter().find(|v| v.file == "limits.json").unwrap();
    let Value::Object(file) = parse(vectors.source).unwrap() else {
        panic!()
    };
    let Value::Array(cases) = &file["cases"] else {
        panic!()
    };
    let mut checked = 0;
    for case in cases {
        let Value::Object(case) = case else { panic!() };
        if case["code"] != Value::String("limitDrawn".into()) {
            continue;
        }
        let text = canonical_string(&case["document"]).unwrap();
        let result = Document::load(&text);
        if case["outcome"] == Value::String("ok".into()) {
            result.unwrap();
        } else {
            let errors = result.unwrap_err();
            assert_eq!(errors.total(), 1, "{:?}: {errors:?}", case["id"]);
            assert_eq!(errors.len(), 1, "{errors:?}");
            let (code, path) = if case["id"] == Value::String("drawn-elsewhere-at".into()) {
                ("load", "#/representations/1/ops/62/of")
            } else {
                ("limitDrawn", "#")
            };
            assert_eq!(errors[0].code, Some(code), "{errors:?}");
            assert_eq!(errors[0].path.as_deref(), Some(path));
        }
        checked += 1;
    }
    assert!(checked >= 6);
}

#[test]
fn limit_cases_check_what_they_pin() {
    use ifcx_param::conformance::{NotYet, Outcome};
    let outcome = |case: &str| {
        let file =
            format!(r#"{{"format": "", "description": "", "limits": {{}}, "cases": [{case}]}}"#);
        run(Kind::Limits, &file).unwrap().cases.remove(0).outcome
    };
    let case =
        |code: &str, rest: &str| format!(r#"{{"id": "c", "code": "{code}", "count": 0, {rest}}}"#);
    let failed = |c: &str| matches!(outcome(c), Outcome::Fail(_));
    // #167: accepting an expression which the vector says exceeds the flatten
    // limit is a failed check, even though the expression itself is valid.
    assert!(failed(&case(
        "limitListLength",
        r#""text": "= flatten([[1]])", "outcome": {"kind": "load", "code": "limitListLength"}"#
    )));
    // A type left pending is not accepted.
    assert!(failed(&case(
        "limitAstDepth",
        r#""text": "= map([1 m], z => z + true)", "outcome": "ok""#
    )));
    // A misspelled or mistyped outcome member fails.
    assert!(failed(&case(
        "limitPow",
        r#""text": "= pow(2, 17)", "outcome": {"kind": "load", "cod": "limitPow"}"#
    )));
    assert!(failed(&case(
        "limitPow",
        r#""text": "= pow(2, 17)", "outcome": {"kind": "load", "code": 1}"#
    )));
    assert!(failed(&case(
        "limitPow",
        r#""text": "= pow(2, 17)", "outcome": {"kind": "laod"}"#
    )));
    // A kind-only load outcome rules out the case's own code.
    assert!(failed(&case(
        "limitPow",
        r#""text": "= pow(2, 17)", "outcome": {"kind": "load"}"#
    )));
    // A typing case must lower.
    assert!(failed(&case(
        "limitPow",
        r#""text": "= pow(2, 17)", "typing": true, "outcome": {"kind": "load", "code": "limitPow"}"#
    )));
    // An expression case expected to pass evaluates, in its scope when it has one, and so does
    // one expecting a `limitString` or `limitLookup` evaluation error.
    assert!(failed(&case(
        "limitString",
        r#""text": "= concat(", "outcome": {"kind": "evaluation", "code": "limitString"}"#
    )));
    assert_eq!(
        outcome(&case(
            "limitString",
            r#""text": "= concat(\"a\", \"b\")", "outcome": "ok""#
        )),
        Outcome::Pass
    );
    assert!(failed(&case(
        "limitPow",
        r#""text": "= pow(a, 16)", "scope": {}, "outcome": "ok""#
    )));
    // An error this crate does not raise waits once the expression lowers and types.
    assert_eq!(
        outcome(&case(
            "limitPow",
            r#""text": "= pow(2, 16)", "outcome": {"kind": "evaluation"}"#
        )),
        Outcome::NotYet(NotYet::Limit)
    );
    assert_eq!(
        outcome(&case(
            "limitString",
            r#""text": "= concat(\"a\", \"b\")", "outcome": {"kind": "validation", "code": "limitString"}"#
        )),
        Outcome::NotYet(NotYet::Limit)
    );
    assert!(failed(&case(
        "limitPow",
        r#""text": "= pow(", "outcome": {"kind": "evaluation"}"#
    )));
    // So does a load case whose own scope fails to declare.
    assert_eq!(
        outcome(&case(
            "limitTable",
            r#""text": "= 1", "outcome": {"kind": "load", "code": "limitTable"},
            "scope": {"enums": {"e": ["1x"]}}"#
        )),
        Outcome::NotYet(NotYet::Limit)
    );
    // An error case whose own scope fails to declare fails: it can never evaluate.
    let scope_fails = r#""text": "= 1", "scope": {"enums": {"e": ["1x"]}}"#;
    for (code, kind) in [
        ("limitPow", "evaluation"),
        ("limitDigits", "evaluation"),
        ("limitString", "validation"),
    ] {
        let c = case(
            code,
            &format!(r#"{scope_fails}, "outcome": {{"kind": "{kind}"}}"#),
        );
        assert!(failed(&c));
    }
    for code in ["limitPow", "limitDigits"] {
        let c = case(
            code,
            &format!(r#"{scope_fails}, "outcome": {{"kind": "load"}}"#),
        );
        assert_eq!(outcome(&c), Outcome::NotYet(NotYet::Limit));
    }
    // A malformed scope, or both text and value, fails.
    assert!(failed(&case(
        "limitString",
        r#""text": "= 1", "outcome": "ok", "scope": {"tabels": {}}"#
    )));
    assert!(failed(&case(
        "limitString",
        r#""text": "= 1", "value": 1, "outcome": "ok""#
    )));
    let long = format!(r#""text": "= concat(\"{}\", \"a\")""#, "a".repeat(4096));
    let over =
        |code: &str| format!(r#"{long}, "outcome": {{"kind": "evaluation", "code": "{code}"}}"#);
    assert_eq!(
        outcome(&case("limitString", &over("limitString"))),
        Outcome::Pass
    );
    assert!(failed(&case("limitString", &over("lookupMiss"))));
    // A load error of a limit this crate does not check waits once the expression lowers and types.
    assert_eq!(
        outcome(&case(
            "limitString",
            r#""text": "= concat(\"a\", \"b\")", "outcome": {"kind": "load", "code": "limitString"}"#
        )),
        Outcome::NotYet(NotYet::Limit)
    );
    // In its scope too.
    assert_eq!(
        outcome(&case(
            "limitString",
            r#""text": "= concat(s, \"b\")", "outcome": {"kind": "load", "code": "limitString"},
            "scope": {"inputs": {"s": {"type": "string", "default": "a"}}}"#
        )),
        Outcome::NotYet(NotYet::Limit)
    );
    // A kind-only load outcome in a scope: any code but the case's own passes.
    assert_eq!(
        outcome(&case(
            "limitString",
            r#""text": "= concat(s, 1)", "outcome": {"kind": "load"},
            "scope": {"inputs": {"s": {"type": "string", "default": "a"}}}"#
        )),
        Outcome::Pass
    );
    // The file's `limitLookup` meters each lookup by R × (K + L): here 2 × (1 + 2) = 6 units.
    let metered = |limit: u32, outcome: &str| {
        let case = format!(
            r#"{{"id": "c", "code": "limitLookup", "count": 0, "outcome": {outcome},
            "text": "= lookup(t, [\"ab\"], \"v\", \"exact\")",
            "scope": {{"tables": {{"t": {{"keys": ["k"],
              "columns": {{"k": {{"role": "lookup", "type": "string"}},
                          "v": {{"role": "lookup", "type": "integer"}}}},
              "rows": {{"r0": {{"k": "ab", "v": 1}}, "r1": {{"k": "c", "v": 2}}}}}}}}}}}}"#
        );
        let file = format!(
            r#"{{"format": "", "description": "", "limits": {{"limitLookup": {limit}}}, "cases": [{case}]}}"#
        );
        run(Kind::Limits, &file).unwrap().cases.remove(0).outcome
    };
    let past = r#"{"kind": "evaluation", "code": "limitLookup"}"#;
    assert_eq!(metered(6, r#""ok""#), Outcome::Pass);
    assert_eq!(metered(5, past), Outcome::Pass);
    assert!(matches!(metered(6, past), Outcome::Fail(_)));
    assert!(matches!(metered(5, r#""ok""#), Outcome::Fail(_)));
    // An exponent, unit-name or digit case expecting an error this crate does not raise waits,
    // unless the case is broken.
    assert_eq!(
        outcome(&case(
            "limitExponent",
            r#""text": "= 1 m", "outcome": {"kind": "evaluation"}"#
        )),
        Outcome::NotYet(NotYet::Limit)
    );
    assert!(failed(&case(
        "limitExponent",
        r#""text": "= pow(", "typing": true, "outcome": {"kind": "load", "code": "limitExponent"}"#
    )));
    // An evaluation case that does not lower fails; a load case past the limit raises its own
    // code, and one that lowers, or raises another code, fails.
    assert!(failed(&case(
        "limitDigits",
        r#""text": "= pow(", "outcome": {"kind": "evaluation"}"#
    )));
    let digits = |n: usize, outcome: &str| {
        case(
            "limitDigits",
            &format!(
                r#""text": "= 1.{}", "outcome": {outcome}"#,
                "0".repeat(n - 1)
            ),
        )
    };
    let past = r#"{"kind": "load", "code": "limitDigits"}"#;
    assert_eq!(outcome(&digits(401, past)), Outcome::Pass);
    assert!(failed(&digits(400, past)));
    assert!(failed(&case(
        "limitDigits",
        &format!(r#""text": "= pow(", "outcome": {past}"#)
    )));
    let names = |n: usize, outcome: &str| {
        case(
            "limitUnitNames",
            &format!(
                r#""value": {{"q": "1", "u": "m/({})"}}, "outcome": {outcome}"#,
                vec!["m"; n - 1].join(".")
            ),
        )
    };
    let past = r#"{"kind": "load", "code": "limitUnitNames"}"#;
    assert_eq!(outcome(&names(65, past)), Outcome::Pass);
    assert_eq!(outcome(&names(64, r#""ok""#)), Outcome::Pass);
    assert!(failed(&names(64, past)));
    // This crate leaves a `map` lambda's type pending.
    assert!(failed(&case(
        "limitDigits",
        r#""text": "= map([1 m], z => z)", "outcome": {"kind": "evaluation"}"#
    )));
    // A document case loads the document in either form: one that fails to load is not "ok",
    // and a load error with the case's own code passes. Its bundle resolves the pins.
    assert!(failed(&case(
        "limitDigits",
        r#""document": {}, "outcome": "ok""#
    )));
    assert_eq!(
        outcome(&case(
            "limitLookup",
            r#""document": {}, "outcome": {"kind": "evaluation"}"#
        )),
        Outcome::NotYet(NotYet::Limit)
    );
    let deep_as = |own: &str, n: usize, outcome: &str| {
        let expr = format!("= {}0{}", "abs(".repeat(n), ")".repeat(n));
        case(
            own,
            &format!(
                r#""document": {{"form": "source", "kind": "definition", "id": "example.org/d", "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy", "derived": {{"v": {{"type": "integer", "expr": "{expr}"}}, "w": {{"type": "integer", "expr": "= 1 m"}}}}}}, "outcome": {outcome}"#
            ),
        )
    };
    let deep = |n: usize, outcome: &str| deep_as("limitAstDepth", n, outcome);
    let past = r#"{"kind": "load", "code": "limitAstDepth"}"#;
    assert_eq!(outcome(&deep(300, past)), Outcome::Pass);
    assert!(failed(&deep(1, past)));
    // The code the outcome names wins over the first error's, unless the case's own limit
    // tripped too.
    let typed = r#"{"kind": "load", "code": "load"}"#;
    assert_eq!(
        outcome(&deep_as("limitAstNodes", 300, typed)),
        Outcome::Pass
    );
    assert_eq!(outcome(&deep(1, typed)), Outcome::Pass);
    assert!(failed(&deep(300, typed)));
    // A `canonical` case loads like any other document.
    assert!(failed(&case(
        "limitJsonDepth",
        r#""document": {}, "canonical": true, "outcome": "ok""#
    )));
    let using = |pin: &str| {
        format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/u", "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy", "representations": [{{"identifier": "Body", "ops": [{{"op": "use", "id": "u", "ref": {{"definition": "{pin}", "digest": "sha256-{}"}}}}]}}]}}"#,
            "0".repeat(64)
        )
    };
    let leaf = r#"{"form": "source", "kind": "definition", "id": "example.org/leaf", "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy"}"#;
    let ok = format!(
        r#""document": {}, "bundle": {{"example.org/leaf@1.0.0": {leaf}}}, "outcome": "ok""#,
        using("example.org/leaf@1.0.0")
    );
    assert_eq!(outcome(&case("limitUseDepth", &ok)), Outcome::Pass);
    let unresolved = format!(
        r#""document": {}, "bundle": {{}}, "outcome": "ok""#,
        using("example.org/leaf@1.0.0")
    );
    assert!(failed(&case("limitUseDepth", &unresolved)));
}

/// A worked example that places a supplied mesh waits: the records format has no pin list or
/// mesh bytes, so a literal digest is off the list at load and one chosen by value is
/// `meshUnresolved` at step 6.
#[test]
fn an_example_with_a_mesh_waits() {
    let outcome = |digest: &str| {
        let root = format!(
            r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/basin",
            "version": "1.0.0", "language": "ifcx-param/1.0",
            "inputs": {{"mat": {{"type": "material", "default": {{"uri": "https://example.org/m"}}}},
                "model": {{"type": "string", "default": "sha256-{}"}}}},
            "representations": [{{"identifier": "Body", "ops": [{{"op": "mesh", "id": "m",
                "digest": {digest}, "material": {{"op": "ref", "args": ["mat"]}}}}]}}]}}"#,
            "1".repeat(64)
        );
        let root = canonical_string(&parse(&root).unwrap()).unwrap();
        let digest = ifcx_param::hash::digest(root.as_bytes());
        let file = format!(
            r#"{{"spec": "", "trig": [], "examples": [{{"name": "e", "digest": "{digest}",
            "values": {{"mat": {{"ref": "m1"}}}}}}]}}"#
        );
        let report = run_with(Kind::Records, &file, &[&root]).unwrap();
        report.cases[0].outcome.clone()
    };
    let literal = format!(r#"{{"op": "lit", "args": ["sha256-{}"]}}"#, "1".repeat(64));
    assert_eq!(outcome(&literal), Wait(NotYet::Definition));
    let chosen = r#"{"op": "ref", "args": ["model"]}"#;
    assert_eq!(outcome(chosen), Wait(NotYet::Definition));
}

/// A worked example of a definition with a `use` loads it with the vectors' document of its
/// digest. One the vectors do not hold waits rather than fails; with it, the use expands and
/// the example's records are checked.
#[test]
fn an_example_resolves_its_uses_by_digest() {
    // The canonical form of a source definition, its uses resolved to `leaf`.
    let canonical = |name: &str, inputs: &str, ops: &str, leaf: &str| {
        let source = format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/test/{name}",
            "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcBuildingElementProxy",
            "inputs": {inputs},
            "representations": [{{"identifier": "Body", "ops": {ops}}}]}}"#
        );
        let resolve = |_: &str, _: &str| Some(leaf.to_string());
        let doc = ifcx_param::document::Document::load_with(&source, &resolve).unwrap();
        doc.canonical().to_string()
    };
    let block = r#"[{"op": "block", "material": "= mat", "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}]"#;
    let mat = r#"{"mat": {"type": "material", "default": {"uri": "https://example.org/steel"}}}"#;
    let leaf = canonical("leaf", mat, block, "");
    let pin = ifcx_param::hash::digest(leaf.as_bytes());
    let ops = format!(
        r#"[{{"op": "use", "id": "u", "ref": {{"definition": "example.org/test/leaf@1.0.0", "digest": "{pin}"}}}}]"#
    );
    let root = canonical("root", "{}", &ops, &leaf);
    let digest = ifcx_param::hash::digest(root.as_bytes());
    let outcome = |example: &str, documents: &[&str]| {
        let file = format!(
            r#"{{"spec": "", "trig": [], "examples": [{{"name": "e", "digest": "{digest}"{example}}}]}}"#
        );
        let report = run_with(Kind::Records, &file, documents).unwrap();
        report
            .cases
            .into_iter()
            .map(|c| c.outcome)
            .collect::<Vec<_>>()
    };
    assert!(matches!(
        &outcome("", &[&root])[..],
        [Wait(NotYet::Definition)]
    ));
    let resolve = |_: &str, _: &str| Some(leaf.clone());
    let definition = ifcx_param::definition::Definition::load_with(&root, &resolve).unwrap();
    let eval = definition.evaluate(&BTreeMap::new(), &[]).unwrap();
    let json = |v: &Value| canonical_string(v).unwrap();
    let example = format!(
        r#", "records": {}, "partition": {}"#,
        json(&eval.records()),
        json(eval.partition())
    );
    assert!(matches!(&outcome(&example, &[&root, &leaf])[..], [Pass]));
    // An error of its own fails the example, an unresolved use beside it or not.
    let Ok(Value::Object(mut doc)) = parse(&root) else {
        panic!("not an object")
    };
    let Some(Value::Array(entries)) = doc.get_mut("representations") else {
        panic!("no representations")
    };
    let Some(Value::Object(entry)) = entries.first_mut() else {
        panic!("no entry")
    };
    let Some(Value::Array(ops)) = entry.get_mut("ops") else {
        panic!("no ops")
    };
    // Two uses of the same id.
    ops.push(ops[0].clone());
    let bad = canonical_string(&Value::Object(doc)).unwrap();
    let digest = ifcx_param::hash::digest(bad.as_bytes());
    let file = format!(
        r#"{{"spec": "", "trig": [], "examples": [{{"name": "e", "digest": "{digest}"}}]}}"#
    );
    let report = run_with(Kind::Records, &file, &[&bad]).unwrap();
    assert!(
        matches!(&report.cases[..], [c] if fails("a second op with the id", &c.outcome)),
        "{:?}",
        report.cases[0].outcome
    );
}

/// The resolution vectors with only the case `id`, edited by `edit`, as the runner sees it.
fn resolution_case(id: &str, edit: impl FnOnce(&mut BTreeMap<String, Value>)) -> Outcome {
    resolution_case_in(resolution_file(), id, edit)
}

/// [`resolution_case`] in `file`, a resolution vector file.
fn resolution_case_in(
    mut file: BTreeMap<String, Value>,
    id: &str,
    edit: impl FnOnce(&mut BTreeMap<String, Value>),
) -> Outcome {
    let Some(Value::Array(cases)) = file.remove("cases") else {
        panic!("cases")
    };
    let mut case = cases
        .into_iter()
        .find_map(|c| match c {
            Value::Object(m) if m.get("id") == Some(&Value::String(id.into())) => Some(m),
            _ => None,
        })
        .expect("the case");
    edit(&mut case);
    resolution_outcome(file, Value::Object(case))
}

/// resolution.json as an object.
fn resolution_file() -> BTreeMap<String, Value> {
    let source = VECTORS
        .iter()
        .find(|v| v.file == "resolution.json")
        .expect("registered")
        .source;
    let Value::Object(file) = parse(source).expect("parses") else {
        panic!("an object")
    };
    file
}

/// The outcome of `case` run alone in `file`.
fn resolution_outcome(mut file: BTreeMap<String, Value>, case: Value) -> Outcome {
    file.insert("cases".into(), Value::Array(vec![case]));
    let text = canonical_string(&Value::Object(file)).unwrap();
    run(Kind::Resolution, &text)
        .unwrap()
        .cases
        .remove(0)
        .outcome
}

/// `case.expect` with `member` set to `v`.
fn expecting<'a>(member: &'a str, v: &'a str) -> impl FnOnce(&mut BTreeMap<String, Value>) + 'a {
    move |case| {
        let Some(Value::Object(expect)) = case.get_mut("expect") else {
            panic!("expect")
        };
        expect.insert(member.into(), parse(v).unwrap());
    }
}

/// `notEvaluable` diagnostics compare as a set (`spec/evaluation.md`, Vectors): a node case's
/// listed in reverse still passes.
#[test]
fn not_evaluable_diagnostics_compare_as_a_set() {
    assert_eq!(resolution_case("several-validation", |_| {}), Pass);
    let reversed = resolution_case("several-validation", |case| {
        let Some(Value::Object(expect)) = case.get_mut("expect") else {
            panic!("expect")
        };
        let Some(Value::Array(d)) = expect.get_mut("diagnostics") else {
            panic!("diagnostics")
        };
        d.reverse();
    });
    assert_eq!(reversed, Pass);
}

/// A flex case whose values are refused is `notEvaluable` with exactly their validation errors.
#[test]
fn a_flex_case_compares_its_refused_values() {
    assert_eq!(resolution_case("flex-stored-quantity", |_| {}), Pass);
    let other = expecting(
        "diagnostics",
        r#"[{"attribute": "height", "code": "valueType", "kind": "validation"}]"#,
    );
    let outcome = resolution_case("flex-stored-quantity", other);
    assert!(fails("diagnostics ", &outcome), "{outcome:?}");
}

/// A resolution file's `pins` and `meshes` are read before a case runs: a pin that is not a
/// mesh digest, a `meshes` that is not an object, or bytes over an intake limit, pinned or not,
/// fail every case, as check-resolution.mjs fails the file.
#[test]
fn a_resolution_file_checks_its_pins_and_meshes() {
    let with = |member: &str, v: &str| {
        let mut file = resolution_file();
        file.insert(member.into(), parse(v).unwrap());
        resolution_case_in(file, "mesh-literal-pinned", |_| {})
    };
    assert!(fails(
        "not a mesh digest",
        &with("pins", r#"["sha256-00"]"#)
    ));
    assert!(fails("pins is not an array", &with("pins", "5")));
    assert!(fails("meshes is not an object", &with("meshes", "[]")));
    let deep = format!("{}{}", "[".repeat(601), "]".repeat(601));
    let unpinned = format!("sha256-{}", "1".repeat(64));
    let mut file = resolution_file();
    let Some(Value::Object(meshes)) = file.get_mut("meshes") else {
        panic!("meshes")
    };
    meshes.insert(unpinned.clone(), Value::String(deep));
    let outcome = resolution_case_in(file, "mesh-literal-pinned", |_| {});
    assert!(fails("limitJsonDepth", &outcome), "{outcome:?}");
    // The depth counts brackets outside strings in bytes that are not JSON too, as
    // check-resolution.mjs counts it.
    let mut file = resolution_file();
    let Some(Value::Object(meshes)) = file.get_mut("meshes") else {
        panic!("meshes")
    };
    meshes.insert(unpinned, Value::String(format!("x{}", "[".repeat(601))));
    let outcome = resolution_case_in(file, "mesh-literal-pinned", |_| {});
    assert!(fails("limitJsonDepth", &outcome), "{outcome:?}");
}

/// A flex case that trips the kernel-steps watchdog waits, whatever it expects: a trip decides
/// nothing (`spec/limits.md`).
#[test]
fn a_flex_case_that_trips_the_watchdog_waits() {
    // One comb of 10,000 points spends several times the instance's kernel steps.
    let lit = |x: usize| format!(r#"{{"op": "lit", "args": [{x}, {{"m": 1}}]}}"#);
    let n = 10_000;
    let mut comb = vec![(0, 0), (n - 2, 0)];
    comb.extend((0..n - 2).map(|k| (n - 2 - k, if k % 2 == 0 { 2 } else { 1 })));
    let points: Vec<String> = comb
        .iter()
        .map(|&(x, y)| format!(r#"{{"op": "list", "args": [{}, {}]}}"#, lit(x), lit(y)))
        .collect();
    let op = format!(
        r#"{{"op": "extrude", "id": "e", "material": {{"op": "ref", "args": ["mat"]}},
        "depth": {}, "profile": {{"op": "polygon", "points": {{"op": "list", "args": [{}]}}}}}}"#,
        lit(1),
        points.join(", ")
    );
    let definition = format!(
        r#"{{"form": "canonical", "kind": "definition", "id": "example.org/test/combs",
        "version": "1.0.0", "language": "ifcx-param/1.0",
        "inputs": {{"mat": {{"type": "material", "default": {{"uri": "https://example.org/m"}}}}}},
        "representations": [{{"identifier": "Body", "ops": [{op}]}}]}}"#
    );
    let mut file = resolution_file();
    let Some(Value::Object(bundle)) = file.get_mut("definitions") else {
        panic!("definitions")
    };
    let pin = "example.org/test/combs@1.0.0";
    bundle.insert(pin.into(), parse(&definition).expect("test JSON"));
    for expect in [
        r#"{"status": "current", "values": {}}"#,
        r##"{"status": "failed", "diagnostic": {"kind": "evaluation", "code": "range", "path": "#/inputs/mat"}}"##,
        r#"{"status": "notEvaluable", "diagnostics": []}"#,
    ] {
        let case = format!(
            r#"{{"id": "combs", "section": "value-resolution.md#flex-cases", "definition": "{pin}",
            "flex": {{"values": {{}}}}, "expect": {expect}}}"#
        );
        let outcome = resolution_outcome(file.clone(), parse(&case).unwrap());
        assert_eq!(outcome, Wait(NotYet::Limit), "{expect}");
    }
}

/// An intake case compares the length and the SHA-256 of the file its recipe builds, and finds a
/// member name that occurs twice.
#[test]
fn an_intake_case_builds_its_file() {
    const ONCE: &str = "c82eac97ef55b2f05b20616da2e88f9459043ceb8aee7715dba4c730c3abd278";
    const TWICE: &str = "4bbf41d64b5430ca598c8398385fc2df789da17738bd33303ce1059002c4deab";
    let outcome_of = |kind, classes: &str, file: &str, bytes: u32, sha256: &str, expect: &str| {
        let case = format!(
            r#"{{"id": "c", "section": "", "file": {file}, "bytes": {bytes}, "sha256": "{sha256}", "expect": {expect}}}"#
        );
        let source = format!(
            r#"{{"format": "", "description": "", "limits": {{"limitJsonDepth": {{"mesh": 600}}}}, "classes": {classes}, "cases": [{case}]}}"#
        );
        let report = run(kind, &source).expect("runs");
        report.cases[0].outcome.clone()
    };
    let outcome = |classes: &str, file: &str, bytes: u32, sha256: &str, expect: &str| {
        outcome_of(Kind::Intake, classes, file, bytes, sha256, expect)
    };
    let classes = r#"{"small": 20, "medium": 40}"#;
    let (accept, twice) = (r#"{"accept": true}"#, r#"{"code": "duplicateMember"}"#);
    let once = r#"["{\"a\":0,\"b\":0}"]"#;
    let nested = r#"["{", [["\"a\"", [":", 1], "0,"], 2], "}"]"#;
    let double = r#"["{", ["\"a\":0,", 1], "\"a\":0}"]"#;
    assert_eq!(outcome(classes, once, 13, ONCE, accept), Pass);
    assert_eq!(outcome(classes, double, 13, TWICE, twice), Pass);
    assert!(fails(
        "a member name",
        &outcome(classes, once, 13, ONCE, twice)
    ));
    assert!(fails(
        "a member name",
        &outcome(classes, double, 13, TWICE, accept)
    ));
    assert!(fails(
        "the SHA-256",
        &outcome(classes, once, 13, TWICE, accept)
    ));
    assert!(fails(
        "the file has 13",
        &outcome(classes, once, 14, ONCE, accept)
    ));
    assert!(fails(
        "the file has 14",
        &outcome(classes, nested, 13, ONCE, accept)
    ));
    assert!(fails(
        "expect",
        &outcome(classes, once, 13, ONCE, r#"{"code": "load"}"#)
    ));
    assert!(fails(
        "0 is not",
        &outcome(classes, r#"[["a", 0]]"#, 1, ONCE, accept)
    ));
    // Bytes in hex, and the encoding of the file.
    let marked = r#"[{"hex": "efbbbf"}, "0"]"#;
    const MARKED: &str = "e45825471ed10290785b62676dc5f453d228a1e1d933c45a733e9bb239c9e083";
    let encoding = r#"{"code": "fileEncoding"}"#;
    assert_eq!(outcome(classes, marked, 4, MARKED, encoding), Pass);
    assert!(fails(
        "the file is not UTF-8",
        &outcome(classes, marked, 4, MARKED, accept)
    ));
    assert!(fails(
        "the file is UTF-8",
        &outcome(classes, once, 13, ONCE, encoding)
    ));
    for part in [
        r#"{"hex": "efb"}"#,
        r#"{"hex": "EF"}"#,
        r#"{"hex": ""}"#,
        "{}",
    ] {
        let file = format!("[{part}]");
        assert!(
            matches!(outcome(classes, &file, 1, ONCE, accept), Fail(_)),
            "{part}"
        );
    }
    // A medium file is built by its own kind only, and not parsed; a large one is not built.
    let medium = r#"{"small": 5, "medium": 40}"#;
    let unbuilt = Wait(NotYet::Unbuilt);
    assert_eq!(outcome(medium, once, 13, TWICE, accept), unbuilt);
    let both = |classes, sha256| outcome_of(Kind::IntakeMedium, classes, once, 13, sha256, twice);
    assert_eq!(both(medium, ONCE), Pass);
    assert!(fails("the SHA-256", &both(medium, TWICE)));
    let large = r#"{"small": 5, "medium": 12}"#;
    assert_eq!(both(large, TWICE), unbuilt);
}

/// The files of the medium class too, about 300 MB, which CI builds once.
#[test]
#[ignore = "builds and hashes about 300 MB"]
fn the_medium_intake_files_build() {
    let file = include_str!("../../../spec/vectors/intake.json");
    let report = run(Kind::IntakeMedium, file).expect("runs");
    let tally = report.tally();
    println!("intake.json, medium files too: {tally}");
    assert_eq!(report.failures(), Vec::<String>::new());
    assert!(tally.pass >= 124, "{tally}");
}

/// A flex resolution case compares its values, uses, diagnostic and checks: each one wrong fails.
#[test]
fn a_resolution_case_compares_every_member() {
    assert_eq!(resolution_case("use-merges-its-key", |_| {}), Pass);
    let wrong_uses = expecting("uses", r#"{"latch": {"reach": {"real": "0.05"}}}"#);
    assert!(fails(
        "uses ",
        &resolution_case("use-merges-its-key", wrong_uses)
    ));
    let wrong_values = expecting("values", r#"{"reach": {"real": "0.05"}}"#);
    assert!(fails(
        "values ",
        &resolution_case("use-merges-its-key", wrong_values)
    ));
    assert_eq!(resolution_case("flex-range", |_| {}), Pass);
    let wrong_path = expecting(
        "diagnostic",
        r##"{"kind": "evaluation", "code": "range", "path": "#/inputs/height"}"##,
    );
    assert!(fails(
        "diagnostic ",
        &resolution_case("flex-range", wrong_path)
    ));
    let wrong_code = expecting(
        "diagnostic",
        r##"{"kind": "evaluation", "code": "step", "path": "#/inputs/width"}"##,
    );
    assert!(fails(
        "diagnostic ",
        &resolution_case("flex-range", wrong_code)
    ));
    // No flex vector pins checks yet: a map naming a check the definition lacks fails.
    let wrong_checks = expecting("checks", r#"{"nope": "pass"}"#);
    assert!(fails(
        "checks ",
        &resolution_case("order-flex-derived", wrong_checks)
    ));
    // `expect` holds only its status's members: anything else fails the case.
    let current_diagnostic = expecting("diagnostic", r#"{"kind": "evaluation"}"#);
    assert!(fails(
        "not a member",
        &resolution_case("use-merges-its-key", current_diagnostic)
    ));
    // Values compare bit for bit: `-0`, from a negative decimal that rounds to zero, is not the
    // `0` the default holds. A written `-0` is an exact zero, `+0`.
    let big = format!("1{}", "0".repeat(308));
    let values = |fine: &str| {
        format!(
            r#"{{"far": {{"real": "{big}"}}, "fine": {{"real": "{fine}"}}, "tenth": {{"real": "0"}}}}"#
        )
    };
    let zero = values("0");
    assert_eq!(
        resolution_case("flex-step-difference-overflows", expecting("values", &zero)),
        Pass
    );
    let negative_zero = values(&format!("-0.{}1", "0".repeat(400)));
    assert!(fails(
        r#"at "/fine", 0.0 against -0.0"#,
        &resolution_case(
            "flex-step-difference-overflows",
            expecting("values", &negative_zero)
        )
    ));
    // A node case is checked before it waits.
    let node_diagnostic = expecting("diagnostic", r#"{"kind": "evaluation"}"#);
    assert!(fails(
        "not a member",
        &resolution_case("defaults", node_diagnostic)
    ));
    let listed = expecting("diagnostics", "[]");
    assert!(fails(
        "not a member",
        &resolution_case("flex-range", listed)
    ));
    let failed_uses = expecting("uses", "{}");
    assert!(fails(
        "not a member",
        &resolution_case("flex-range", failed_uses)
    ));
}

/// A malformed node case fails: an edge to a node it does not hold, no `ref`
/// anywhere, a bare real, or `checks` on a case that fails at step 4.
#[test]
fn a_malformed_node_case_fails() {
    // The case with its node `occ` replaced by `text`.
    let occ = |text: &str| {
        let occ = parse(text).unwrap();
        move |case: &mut BTreeMap<String, Value>| {
            let Some(Value::Object(nodes)) = case.get_mut("nodes") else {
                panic!("nodes")
            };
            nodes.insert("occ".into(), occ);
        }
    };
    let typo = occ(r#"{"attributes": {}, "inherits": {"furnitureType": "tpye"}}"#);
    assert!(fails(
        "outside value resolution",
        &resolution_case("defaults", typo)
    ));
    let numbered = occ(r#"{"attributes": {}, "inherits": {"furnitureType": 5}}"#);
    assert!(fails(
        "names no node",
        &resolution_case("defaults", numbered)
    ));
    // An attribute named `real` is an attribute like any other.
    let named_real =
        occ(r#"{"attributes": {"real": "1.5"}, "inherits": {"furnitureType": "type"}}"#);
    assert_eq!(resolution_case("defaults", named_real), Pass);
    for (text, message) in [
        (
            r#"{"attributes": {}, "inherits": ["type"]}"#,
            "inherits that are not an object",
        ),
        (r#"[]"#, "node occ: not an object"),
        (
            r#"{"attributes": {"x": {"real": 5}}, "inherits": {"furnitureType": "type"}}"#,
            "a real that is not a string",
        ),
    ] {
        assert!(
            fails(message, &resolution_case("defaults", occ(text))),
            "{text}"
        );
    }
    let alone = occ(r#"{"attributes": {}}"#);
    assert!(fails(
        "outside value resolution",
        &resolution_case("defaults", alone)
    ));
    let bare = occ(
        r#"{"attributes": {"ifcxparam::value::org.example::test.panel::width": 0.8}, "inherits": {"furnitureType": "type"}}"#,
    );
    assert!(fails(
        "bare number 0.8",
        &resolution_case("instance-own", bare)
    ));
    // A node the instance does not reach is not read.
    let unreached = |case: &mut BTreeMap<String, Value>| {
        let Some(Value::Object(nodes)) = case.get_mut("nodes") else {
            panic!("nodes")
        };
        let stray = r#"{"attributes": {"x": 0.5, "y": {"real": 5}}, "inherits": {"a": "nowhere"}}"#;
        nodes.insert("stray".into(), parse(stray).unwrap());
    };
    assert_eq!(resolution_case("instance-own", unreached), Pass);
    let with_checks = expecting("checks", "{}");
    assert!(fails(
        "before its checks",
        &resolution_case("range-own", with_checks)
    ));
    // So does a flex case.
    let with_checks = expecting("checks", "{}");
    assert!(fails(
        "before its checks",
        &resolution_case("flex-range", with_checks)
    ));
}

/// An expected real of an exact zero, `-0` included, reads as `+0`, as check-resolution.mjs
/// reads it (`decimalToDouble`); node attributes go through the same reader.
#[test]
fn an_expected_negative_zero_real_reads_as_zero() {
    let reach_zero = |reach: &'static str| {
        move |case: &mut BTreeMap<String, Value>| {
            set("flex", r#"{"values": {"reach": {"q": "0", "u": "m"}}}"#)(case);
            let expect = format!(
                r#"{{"status": "failed", "diagnostic": {{"kind": "evaluation", "code": "interval",
                "path": "latch#/representations/0/ops/0/y"}}, "values": {{"reach": {{"real": "{reach}"}}}}}}"#
            );
            case.insert("expect".into(), parse(&expect).unwrap());
        }
    };
    for reach in ["0", "-0", "-0.00"] {
        assert_eq!(
            resolution_case("use-merges-its-key", reach_zero(reach)),
            Pass,
            "{reach}"
        );
    }
}

/// An edit that sets the case member `member` to `text`.
fn set(member: &'static str, text: &'static str) -> impl Fn(&mut BTreeMap<String, Value>) {
    move |case| {
        case.insert(member.into(), parse(text).unwrap());
    }
}

/// A case states the member its status needs, checked before anything else (CodeRabbit on #58).
#[test]
fn a_case_needs_its_expected_members() {
    // Two type edges: a validation error, which `expect` does not state.
    let two_types = set(
        "nodes",
        r#"{"type": {"attributes": {"ifcxparam::ref": {"definition": "example.org/test/panel@1.0.0",
            "digest": "sha256-0000000000000000000000000000000000000000000000000000000000000000"}}},
            "occ": {"inherits": {"aType": "type", "bType": "type"}}}"#,
    );
    assert!(fails(
        "typeAmbiguous",
        &resolution_case("defaults", &two_types)
    ));
    let bare = |case: &mut BTreeMap<String, Value>| {
        two_types(case);
        set("expect", r#"{"status": "current"}"#)(case);
    };
    assert!(fails(
        "a current case without expect.values",
        &resolution_case("defaults", bare)
    ));
}

/// The errors of a generated child are always compared: one the case does not list, one that is not
/// there and one on another key fail, and a child is read only where a use site generates it.
#[test]
fn a_node_case_compares_its_child_values() {
    assert_eq!(resolution_case("child-value-differs", |_| {}), Pass);
    let without = |case: &mut BTreeMap<String, Value>| {
        let Some(Value::Object(expect)) = case.get_mut("expect") else {
            panic!("expect")
        };
        expect.remove("childValues").expect("the errors");
    };
    assert!(fails(
        "childValues",
        &resolution_case("child-value-differs", without)
    ));
    let invented = expecting(
        "childValues",
        r#"[{"kind": "validation", "code": "childValue", "node": "occ", "attribute": "x"}]"#,
    );
    assert!(fails("childValues", &resolution_case("defaults", invented)));
    // A flex case has no nodes.
    let flex = expecting("childValues", "[]");
    assert!(fails("not a member", &resolution_case("flex-range", flex)));
}

/// A node case names its instance, even one at the empty path (CodeRabbit on #58).
#[test]
fn a_node_case_names_its_instance() {
    let unnamed = |case: &mut BTreeMap<String, Value>| {
        case.remove("instance");
        let Some(Value::Object(nodes)) = case.get_mut("nodes") else {
            panic!("nodes")
        };
        let occ = nodes.remove("occ").unwrap();
        nodes.insert(String::new(), occ);
    };
    assert!(fails(
        "without a string instance",
        &resolution_case("defaults", unnamed)
    ));
}

/// A node attribute writes a real as a finite decimal, as check-resolution.mjs reads it, even
/// one value resolution does not read (CodeRabbit on #58).
#[test]
fn a_node_real_is_a_finite_decimal() {
    let real = |x: String| {
        move |case: &mut BTreeMap<String, Value>| {
            let Some(Value::Object(nodes)) = case.get_mut("nodes") else {
                panic!("nodes")
            };
            let Some(Value::Object(occ)) = nodes.get_mut("occ") else {
                panic!("occ")
            };
            let attributes = BTreeMap::from([("x".to_string(), parse(&x).unwrap())]);
            occ.insert("attributes".into(), Value::Object(attributes));
        }
    };
    let text = |x: &str| format!(r#"{{"real": "{x}"}}"#);
    assert_eq!(resolution_case("defaults", real(text("0.8"))), Pass);
    for x in ["NaN", "inf", "1e5", "+1", "1.", "1e400"] {
        assert!(
            fails(
                "not a finite decimal",
                &resolution_case("defaults", real(text(x)))
            ),
            "{x}"
        );
    }
}

/// A node case compares its diagnostics as a set, and its values and diagnostic: each one wrong
/// fails.
#[test]
fn a_node_case_compares_every_member() {
    let p = "ifcxparam::value::org.example::test.panel::";
    let diagnostic = |code: &str, node: &str, input: &str| {
        format!(
            r#"{{"kind": "validation", "code": "{code}", "node": "{node}", "attribute": "{p}{input}"}}"#
        )
    };
    let override_core = diagnostic("typeOverride", "occ", "core");
    let missing_core = diagnostic("missingMaterial", "type", "core");
    let case = "missing-material-own-key";
    assert_eq!(resolution_case(case, |_| {}), Pass);
    // In any order.
    let swapped = format!("[{missing_core}, {override_core}]");
    assert_eq!(
        resolution_case(case, expecting("diagnostics", &swapped)),
        Pass
    );
    let fewer = format!("[{override_core}]");
    assert!(fails(
        "diagnostics ",
        &resolution_case(case, expecting("diagnostics", &fewer))
    ));
    let more = format!(
        "[{override_core}, {missing_core}, {}]",
        diagnostic("range", "type", "width")
    );
    assert!(fails(
        "diagnostics ",
        &resolution_case(case, expecting("diagnostics", &more))
    ));
    let elsewhere = format!(
        "[{override_core}, {}]",
        diagnostic("missingMaterial", "occ", "core")
    );
    assert!(fails(
        "diagnostics ",
        &resolution_case(case, expecting("diagnostics", &elsewhere))
    ));
    // A failed case's diagnostic names the own key, and its values are compared.
    assert_eq!(resolution_case("range-own", |_| {}), Pass);
    let wrong_node = format!(
        r##"{{"kind": "evaluation", "code": "range", "path": "#/inputs/width", "node": "type", "attribute": "{p}width"}}"##
    );
    assert!(fails(
        "diagnostic ",
        &resolution_case("range-own", expecting("diagnostic", &wrong_node))
    ));
    let wrong_values = expecting("values", r#"{"width": {"real": "1.3"}}"#);
    assert!(fails(
        "values ",
        &resolution_case("range-own", wrong_values)
    ));
    // A current case's values.
    assert_eq!(resolution_case("instance-own", |_| {}), Pass);
    let wrong_width = |case: &mut BTreeMap<String, Value>| {
        let Some(Value::Object(expect)) = case.get_mut("expect") else {
            panic!("expect")
        };
        let Some(Value::Object(values)) = expect.get_mut("values") else {
            panic!("values")
        };
        values.insert("width".into(), parse(r#"{"real": "0.6"}"#).unwrap());
    };
    assert!(fails(
        "values ",
        &resolution_case("instance-own", wrong_width)
    ));
    // A case expecting another status fails.
    let current = |case: &mut BTreeMap<String, Value>| {
        case.insert(
            "expect".into(),
            parse(r#"{"status": "current", "values": {}}"#).unwrap(),
        );
    };
    assert!(fails("expected current", &resolution_case(case, current)));
}

/// A `protocol` case needs both `steps` and `expect` (written empty lists stay allowed), and
/// `recut` and `protocol` cases need `baseKnown`.
#[test]
fn cut_cases_require_their_members() {
    let source = VECTORS
        .iter()
        .find(|v| v.file == "cuts.json")
        .unwrap()
        .source;
    let run_one = |list: &str, case: &str| {
        let mut file = parse(source).unwrap();
        let Value::Object(members) = &mut file else {
            panic!("an object")
        };
        for (k, v) in members.iter_mut() {
            if let Value::Array(items) = v {
                items.clear();
                if k == list {
                    items.push(parse(case).unwrap());
                }
            }
        }
        let got = outcomes(Kind::Cuts, &canonical_string(&file).unwrap());
        assert_eq!(got.len(), 1);
        got.into_iter().next().unwrap()
    };
    let proto = |extra: &str| {
        format!(
            r#"{{"name": "p", "base": {{}}, "openings": [], "record": {{"base": {{}}, "cuts": []}}{extra}}}"#
        )
    };
    assert_eq!(
        run_one(
            "protocol",
            &proto(r#", "baseKnown": true, "steps": [], "expect": []"#),
        ),
        Pass
    );
    assert!(fails(
        "no steps",
        &run_one("protocol", &proto(r#", "baseKnown": true"#)),
    ));
    assert!(fails(
        "no steps",
        &run_one("protocol", &proto(r#", "baseKnown": true, "expect": []"#)),
    ));
    assert!(fails(
        "no expect",
        &run_one("protocol", &proto(r#", "baseKnown": true, "steps": []"#)),
    ));
    assert!(fails(
        "no baseKnown",
        &run_one("protocol", &proto(r#", "steps": [], "expect": []"#)),
    ));
    assert!(fails(
        "no baseKnown",
        &run_one(
            "recut",
            r#"{"name": "r", "stored": [], "composed": [], "result": {"from": "Body", "voids": [], "cuts": []}}"#,
        ),
    ));
}
