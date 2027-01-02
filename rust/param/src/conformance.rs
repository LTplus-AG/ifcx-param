// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The conformance runner: runs the vector files of `spec/vectors` against this crate.
//!
//! Unstable: behind the `conformance` feature, off by default, outside the API snapshot, and
//! free to change in any release as the evaluator grows.
//!
//! A vector file has a [`Kind`], its format. [`run`] reads one file of a kind and classifies
//! every case: a case this crate decides today runs and passes or fails; any other case is
//! [`Outcome::NotYet`], with the part of the evaluator it waits for. A case that is only partly
//! decidable (a `Limits` load error of a limit this crate does not check, whose expression must
//! still lower and type) has its decidable part checked first, and fails if that part is wrong.
//!
//! Where a case pins them, the runner compares the outcome (a result or an error of a kind), the
//! registry code (`code`) and the result itself. The formats are described in this crate's
//! README.
//!
//! ```
//! use ifcx_param::conformance::{run, Kind};
//!
//! let file = r#"{"description": "", "scope": {"inputs": {"a": "length"}}, "cases": [
//!     {"id": "sum", "rule": "grammar", "text": "= a + 1 mm",
//!      "ast": {"op": "+", "args": [{"op": "ref", "args": ["a"]},
//!                                   {"op": "lit", "args": [0.001, {"m": 1}]}]}},
//!     {"id": "bad", "rule": "grammar", "text": "= a +", "error": "load"}]}"#;
//! let report = run(Kind::Lowering, file).unwrap();
//! assert_eq!(report.tally().pass, 2);
//! ```

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::definition::cell_literal;
use crate::expr::{
    evaluate_metered, input_literal, is_id, lower, nfc, to_text, typecheck, Column, ErrorCode,
    EvalError, EvalErrorCode, Lit, LookupMeter, NameKind, Node, Row, Scope, Table, Type, TypeEnv,
    Val, Values,
};
use crate::jcs::{canonical_string, parse, parse_document, Value, MAX_DOCUMENT_DEPTH};
use crate::kernel::{Kernel, KernelFailure, Mesh};
use crate::schema::pattern;

/// The kernel of a runner, which rejects every call. A boolean in its vectors draws nothing, so bake
/// makes none, and no vector fixes a mesh that a kernel makes.
struct NoBooleans;

impl Kernel for NoBooleans {
    fn difference(&mut self, _: &Mesh, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Rejected("no boolean kernel".into()))
    }

    fn union(&mut self, _: &[Mesh]) -> Result<Mesh, KernelFailure> {
        Err(KernelFailure::Rejected("no boolean kernel".into()))
    }
}

/// The format of a vector file. Each file of `spec/vectors` is registered with one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    /// Lowering vectors (`spec/grammar-and-lowering.md`, Test vectors): each case lowers to an
    /// AST or is a load error.
    Lowering,
    /// Expression evaluation vectors (`spec/types-numerics.md` and `spec/builtins.md`, Vectors):
    /// each case types to a result or is a load or evaluation error.
    Expressions,
    /// Value resolution and evaluation order vectors (`spec/evaluation.md`, Vectors).
    Resolution,
    /// Generated identity vectors (`spec/transforms-identity.md`, Generated identity).
    Identity,
    /// Frame and placement vectors (`spec/transforms-identity.md`, Frames).
    Transforms,
    /// Mesh vectors (`spec/ops.md`, Meshes).
    Meshes,
    /// Hash vectors (`spec/hashes-records.md`, Vectors): preimages, digests and scenarios. A case
    /// name is unique within its list, so a case's id is `<list>/<name>`.
    Hashes,
    /// Procedural record vectors (`spec/hashes-records.md`, Vectors): record sets, material
    /// partitions and the trig values they used.
    Records,
    /// Limit boundary vectors (`spec/limits.md`, Vectors): each case is accepted or raises its
    /// limit's code.
    Limits,
    /// Per-file limit vectors (`spec/limits.md`, File vectors): each case evaluates a list of
    /// instances under limits it may lower.
    FileLimits,
    /// Intake vectors (`spec/limits.md`, Intake vectors): the recipe of each case of the small
    /// class builds a file of the stated length and SHA-256. This crate reads no IFCX file, so it
    /// judges only whether a member name occurs twice in it.
    Intake,
    /// The same file, with the files of the medium class built too, about 300 MB: length and
    /// SHA-256 only.
    IntakeMedium,
    /// Cut contract vectors (`spec/cuts.md`): the differences between a stamp and the openings, recuts, the
    /// `sourceHash` of plain hosts, and hosts whose writers work at the same time.
    Cuts,
    /// Load error vectors (`spec/evaluation.md`, Load vectors): each case's document fails to
    /// load with exactly its list of diagnostics, sorted by field path.
    Load,
}

impl Kind {
    /// The kind of the file `name` of `spec/vectors`; `None` for a file that is not one of them.
    pub fn of_file(name: &str) -> Option<Self> {
        Some(match name {
            "builtins.json" | "numerics.json" => Self::Expressions,
            "cuts.json" => Self::Cuts,
            "file-limits.json" => Self::FileLimits,
            "hashes.json" => Self::Hashes,
            "identity.json" => Self::Identity,
            "intake.json" => Self::Intake,
            "limits.json" => Self::Limits,
            "load.json" => Self::Load,
            "lowering.json" => Self::Lowering,
            "meshes.json" => Self::Meshes,
            "records.json" => Self::Records,
            "resolution.json" => Self::Resolution,
            "transforms.json" => Self::Transforms,
            _ => return None,
        })
    }
}

/// What a case that this crate cannot decide yet waits for; a scenario waits for the reason of
/// its first waiting case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum NotYet {
    /// A definition document the vectors name and do not hold, a pin two different documents
    /// claim, or a mesh whose pin or bytes the vectors do not supply.
    Definition,
    /// Evaluation beyond the slice evaluator's subset: a definition that loads as `Unsupported`
    /// (an op or a member it does not evaluate yet) or evaluates as `Unsupported`
    /// (a slot candidate that loads as `Unsupported`).
    Subset,
    /// A limit this crate does not bound yet, or reports under another code.
    Limit,
    /// A file of a class of the intake vectors that the kind does not build.
    Unbuilt,
}

impl fmt::Display for NotYet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Definition => "needs a definition the vectors do not hold",
            Self::Subset => "needs evaluation beyond the slice subset",
            Self::Limit => "needs the limit or its code",
            Self::Unbuilt => "is a file of a class this run does not build",
        })
    }
}

/// The outcome of one case.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// The case ran and this crate gave what it pins.
    Pass,
    /// The case ran and this crate gave something else, as described.
    Fail(String),
    /// The case is not decidable by this crate yet.
    NotYet(NotYet),
}

/// One case and its outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CaseResult {
    /// The case's `id`, or its `name`, or its member and index (`round6[3]`) when it has neither;
    /// prefixed with its member (`inputsHash/<name>`) where the kind says ids are per list.
    pub id: String,
    /// What the case came to.
    pub outcome: Outcome,
}

/// The outcomes of every case of one file, in file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Report {
    /// Every case.
    pub cases: Vec<CaseResult>,
}

/// Counts of a [`Report`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Tally {
    /// Cases that passed.
    pub pass: usize,
    /// Cases that failed.
    pub fail: usize,
    /// Cases not decidable yet, by what they wait for.
    pub not_yet: BTreeMap<NotYet, usize>,
}

impl Report {
    /// The counts of each outcome.
    pub fn tally(&self) -> Tally {
        let mut t = Tally::default();
        for case in &self.cases {
            match case.outcome {
                Outcome::Pass => t.pass += 1,
                Outcome::Fail(_) => t.fail += 1,
                Outcome::NotYet(why) => *t.not_yet.entry(why).or_default() += 1,
            }
        }
        t
    }

    /// The failed cases, one `id: why` line each.
    pub fn failures(&self) -> Vec<String> {
        self.cases
            .iter()
            .filter_map(|c| match &c.outcome {
                Outcome::Fail(why) => Some(format!("{}: {why}", c.id)),
                _ => None,
            })
            .collect()
    }
}

impl Tally {
    /// Cases that ran: `pass + fail`.
    pub fn run(&self) -> usize {
        self.pass + self.fail
    }
}

impl fmt::Display for Tally {
    /// `run 220, pass 220, fail 0, not yet 0`, then the not-yet cases by reason.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let not_yet: usize = self.not_yet.values().sum();
        write!(
            f,
            "run {}, pass {}, fail {}, not yet {not_yet}",
            self.run(),
            self.pass,
            self.fail
        )?;
        let reasons: Vec<String> = self
            .not_yet
            .iter()
            .map(|(why, n)| format!("{n} {why}"))
            .collect();
        if !reasons.is_empty() {
            write!(f, " ({})", reasons.join(", "))?;
        }
        Ok(())
    }
}

/// Runs every case of a vector file of `kind`. An error when the file is not JSON or does not
/// have its kind's top-level shape: a member the kind does not know, or a case list that is
/// missing or not an array of objects.
pub fn run(kind: Kind, source: &str) -> Result<Report, String> {
    run_with(kind, source, &[])
}

/// As [`run`], with canonical definition documents, as stored bytes, that a `Hashes` or
/// `Records` case may name by pin or digest besides those the file holds (`documents` cases
/// marked canonical, and `evaluation` documents). A document that does not load as a canonical
/// document is skipped.
pub fn run_with(kind: Kind, source: &str, documents: &[&str]) -> Result<Report, String> {
    let file = parse(source).map_err(|e| e.to_string())?;
    let docs = Docs::new(&file, documents);
    let ctx = Ctx {
        file: &file,
        docs: &docs,
    };
    let layout = layout(kind);
    let Value::Object(top) = &file else {
        return Err("not a JSON object".into());
    };
    if let Some(member) = top
        .keys()
        .find(|m| !layout.lists.contains(&m.as_str()) && !layout.other.contains(&m.as_str()))
    {
        return Err(format!("unknown top-level member {member:?}"));
    }
    let mut report = Report::default();
    let mut ids = BTreeSet::new();
    for &list in layout.lists {
        // A records file written before 1.1 has no planar cases.
        if list == "curves" && !top.contains_key(list) {
            continue;
        }
        let Some(Value::Array(cases)) = top.get(list) else {
            return Err(format!("{list:?} is missing or not an array"));
        };
        for (i, case) in cases.iter().enumerate() {
            if !matches!(case, Value::Object(_)) {
                return Err(format!("{list}[{i}] is not an object"));
            }
            let id = match get(case, "id").or_else(|| get(case, "name")) {
                None => format!("{list}[{i}]"),
                Some(Value::String(s)) if layout.per_list => format!("{list}/{s}"),
                Some(Value::String(s)) => s.clone(),
                Some(_) => return Err(format!("{list}[{i}]: an id or name that is not a string")),
            };
            if !ids.insert(id.clone()) {
                return Err(format!("{list}[{i}]: duplicate case id {id:?}"));
            }
            let outcome = (layout.check)(&ctx, list, case);
            report.cases.push(CaseResult { id, outcome });
        }
    }
    Ok(report)
}

/// Every definition and package that an IFCX file embeds, the text of each `ifcxparam::definition`: the
/// documents that the hash and record vectors name are in the example files. An error when `carrier` is no
/// JSON.
pub fn embedded_documents(carrier: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut stack = vec![parse(carrier).map_err(|e| e.to_string())?];
    while let Some(v) = stack.pop() {
        match v {
            Value::Object(m) => {
                for (k, x) in m {
                    match (k.as_str(), x) {
                        ("ifcxparam::definition", Value::String(t)) => out.push(t),
                        (_, x) => stack.push(x),
                    }
                }
            }
            Value::Array(a) => stack.extend(a),
            _ => {}
        }
    }
    Ok(out)
}

/// Runs the file `name` of `spec/vectors`, whose text is `source`, with the documents that the example
/// files `carriers` embed, and gives what the runners of the packages read, as JSON text: `{"cases": [{"id",
/// "outcome", "why"?}]}` in file order, `outcome` one of `pass`, `fail` and `notYet`. An error as [`run`]
/// gives it, and for a file of another name.
pub fn run_json(name: &str, source: &str, carriers: &[&str]) -> Result<String, String> {
    let kind = Kind::of_file(name).ok_or_else(|| format!("{name} is no vector file"))?;
    let mut documents = Vec::new();
    for carrier in carriers {
        documents.extend(embedded_documents(carrier)?);
    }
    let documents: Vec<&str> = documents.iter().map(String::as_str).collect();
    let report = run_with(kind, source, &documents)?;
    let cases = report.cases.into_iter().map(|case| {
        let (outcome, why) = match case.outcome {
            Outcome::Pass => ("pass", None),
            Outcome::Fail(why) => ("fail", Some(why)),
            Outcome::NotYet(why) => ("notYet", Some(why.to_string())),
        };
        let mut members = BTreeMap::from([
            ("id".to_string(), Value::String(case.id)),
            ("outcome".to_string(), Value::String(outcome.to_string())),
        ]);
        members.extend(why.map(|why| ("why".to_string(), Value::String(why))));
        Value::Object(members)
    });
    let cases = Value::Array(cases.collect());
    let report = Value::Object(BTreeMap::from([("cases".to_string(), cases)]));
    canonical_string(&report).map_err(|e| e.to_string())
}

/// A vector file and the documents its cases may name.
struct Ctx<'a> {
    file: &'a Value,
    docs: &'a Docs,
}

/// Canonical documents by pin (`<id>@<version>`) and by document digest.
struct Docs(BTreeMap<String, String>, crate::definition::Meshes);

impl crate::definition::Resolve for Docs {
    fn resolve(&self, _: &str, digest: &str) -> Option<String> {
        self.get(digest).map(str::to_string)
    }

    fn meshes(&self) -> Option<&crate::definition::Meshes> {
        Some(&self.1)
    }
}

impl Docs {
    fn new(file: &Value, extra: &[&str]) -> Self {
        let mut texts: Vec<String> = extra.iter().map(|t| t.to_string()).collect();
        for c in items(get(file, "documents")) {
            if let (Some(t), Some(Value::Bool(true))) =
                (string(get(c, "text")), get(c, "canonical"))
            {
                texts.push(t.to_string());
            }
        }
        for c in items(get(file, "evaluation")) {
            if let Some(Ok(t)) = get(c, "document").map(canonical_string) {
                texts.push(t);
            }
        }
        let mut map = BTreeMap::new();
        // A pin two different documents claim names neither; their digests still do.
        let mut ambiguous = BTreeSet::new();
        for t in texts {
            let Ok(v) = parse_document(&t) else { continue };
            if canonical_string(&v).ok().as_deref() != Some(t.as_str()) {
                continue;
            }
            if let (Some(id), Some(version)) = (string(get(&v, "id")), string(get(&v, "version"))) {
                let pin = format!("{id}@{version}");
                if map.get(&pin).is_some_and(|o| *o != t) {
                    ambiguous.insert(pin.clone());
                }
                map.insert(pin, t.clone());
            }
            map.insert(crate::hash::digest(t.as_bytes()), t);
        }
        for pin in ambiguous {
            map.remove(&pin);
        }
        let mut meshes = crate::definition::Meshes::default();
        for case in items(get(file, "meshes")) {
            if let (Some(digest), Some(bytes)) =
                (string(get(case, "digest")), string(get(case, "bytes")))
            {
                if meshes.insert(digest, bytes).is_ok() {
                    meshes.pin(digest);
                }
            }
        }
        Self(map, meshes)
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
}

/// A kind's top-level members, its case lists and its other members, and what becomes of its
/// cases.
struct Layout {
    lists: &'static [&'static str],
    other: &'static [&'static str],
    check: Check,
    /// Case ids are unique within a list only, and are prefixed with it.
    per_list: bool,
}

/// A kind's checker: it takes the file, the case's list and the case.
type Check = fn(&Ctx, &str, &Value) -> Outcome;

fn layout(kind: Kind) -> Layout {
    const HASHES: &[&str] = &[
        "encoding",
        "documents",
        "evaluation",
        "packages",
        "meshes",
        "inputsHash",
        "sourceHash",
        "outputDigest",
        "bakeProfileDigest",
        "portsDigest",
        "derivedRecord",
        "bodyKey",
        "dependencies",
        "scenarios",
    ];
    const INTAKE: &[&str] = &["format", "description", "limits", "classes"];
    let (lists, other, check): (&[_], &[_], Check) = match kind {
        Kind::Lowering => (&["cases"], &["description", "scope", "hosts"], |x, _, c| {
            lowering::run(x.file, c)
        }),
        Kind::Expressions => (&["cases"], &["description", "scope"], |x, _, c| {
            expressions::run(x.file, c)
        }),
        Kind::Resolution => (
            &["cases"],
            &[
                "format",
                "description",
                "definitions",
                "packages",
                "pins",
                "meshes",
            ],
            |x, _, c| resolution::run(x.file, c),
        ),
        Kind::Identity => (
            &["cases", "errors", "globalIds"],
            &["spec", "namespace"],
            identity::run,
        ),
        Kind::Transforms => (
            &["cases", "placements", "errors"],
            &["spec"],
            geometry::transforms,
        ),
        Kind::Meshes => (
            &["round6", "segments", "segmentErrors", "cases", "errors"],
            &["spec"],
            geometry::meshes,
        ),
        Kind::Cuts => (
            &[
                "compare",
                "recut",
                "plainSource",
                "protocol",
                "cut",
                "pairs",
                "work",
                "near",
                "host",
                "settle",
            ],
            &["spec"],
            |_, list, c| cuts::run(list, c),
        ),
        Kind::Hashes => (HASHES, &["spec"], hashes::run),
        Kind::Records => (
            &["trig", "examples", "curves"],
            &["spec", "documents", "meshes"],
            records::run,
        ),
        Kind::Limits => (
            &["cases"],
            &["format", "description", "limits"],
            |x, _, c| limits::run(x.file, c),
        ),
        Kind::FileLimits => (
            &["cases"],
            &["format", "description", "limits", "definitions", "packages"],
            |x, _, c| file_limits::run(x.file, c).unwrap_or_else(Outcome::Fail),
        ),
        Kind::Intake => (&["cases"], INTAKE, |x, _, c| {
            intake::run(x.file, c, "small").unwrap_or_else(Outcome::Fail)
        }),
        Kind::IntakeMedium => (&["cases"], INTAKE, |x, _, c| {
            intake::run(x.file, c, "medium").unwrap_or_else(Outcome::Fail)
        }),
        Kind::Load => (
            &["cases"],
            &["format", "description", "pins", "meshes"],
            |x, _, c| load::run(x.file, c),
        ),
    };
    Layout {
        lists,
        other,
        check,
        per_list: matches!(kind, Kind::Hashes | Kind::Cuts),
    }
}

// JSON helpers. A case's members are checked against its kind's [`Shape`] before it runs, so the
// lenient accessors below only read members of the right type.

/// A case's `document` as JSON text, or the failure of a case whose document does not
/// serialise.
fn document_text(case: &Value) -> Result<String, Outcome> {
    canonical_string(get(case, "document").unwrap_or(&Value::Null))
        .map_err(|e| Outcome::Fail(format!("document does not serialise: {e}")))
}

/// A resolver over a bundle of definitions by pin, each given as its canonical bytes; the
/// digest is not read.
fn bundle_resolver(bundle: Option<&Value>) -> impl Fn(&str, &str) -> Option<String> + '_ {
    move |pin, _| {
        bundle
            .and_then(|b| get(b, pin))
            .and_then(|d| canonical_string(d).ok())
    }
}

/// The definitions of a vector file's `definitions` and the data packages of its `packages` by
/// pin, as [`bundle_resolver`] finds them, and its supplied meshes.
struct Bundle<'a> {
    definitions: Option<&'a Value>,
    packages: Option<&'a Value>,
    meshes: crate::definition::Meshes,
}

impl<'a> Bundle<'a> {
    /// The bundle of `file`: its `pins` and `meshes` (`spec/evaluation.md`, Vectors), each mesh
    /// object as its RFC 8785 bytes and each string as the bytes it holds, and its
    /// `definitions` and `packages`.
    fn of(file: &'a Value) -> Result<Self, String> {
        let mut meshes = crate::definition::Meshes::new();
        let pins = match get(file, "pins") {
            None => &[][..],
            Some(Value::Array(pins)) => pins,
            Some(_) => return Err("pins is not an array".into()),
        };
        for pin in pins {
            let pin = string(Some(pin))
                .filter(|p| pattern::digest(p))
                .ok_or("a pin that is not a mesh digest")?;
            meshes.pin(pin);
        }
        // Every entry passes the intake limits, pinned or not: one over a limit fails the file.
        if let Some(supplied) = get(file, "meshes") {
            let Value::Object(supplied) = supplied else {
                return Err("meshes is not an object".into());
            };
            for (digest, mesh) in supplied {
                let bytes = match mesh {
                    Value::String(bytes) => Cow::Borrowed(bytes.as_str()),
                    object => Cow::Owned(
                        canonical_string(object).map_err(|e| format!("mesh {digest}: {e}"))?,
                    ),
                };
                meshes
                    .insert(digest.as_str(), &bytes)
                    .map_err(|code| format!("mesh {digest}: {code}"))?;
                // Vector files count brackets even in malformed mesh strings.
                if deeper_than(&bytes, MAX_DOCUMENT_DEPTH) {
                    return Err(format!("mesh {digest}: limitJsonDepth"));
                }
            }
        }
        Ok(Self {
            definitions: get(file, "definitions"),
            packages: get(file, "packages"),
            meshes,
        })
    }
}

/// Whether `s` nests deeper than `limit`, counting `[` and `{` up and `]` and `}` down outside
/// strings, a backslash in a string skipping the next character, in any text, JSON or not: the
/// depth rule of a vector file's `meshes` (`spec/evaluation.md`, Vectors), as
/// `spec/tools/supplied-meshes.mjs` counts it.
fn deeper_than(s: &str, limit: usize) -> bool {
    let (mut depth, mut quoted, mut escaped) = (0isize, false, false);
    for b in s.bytes() {
        if escaped {
            escaped = false;
        } else if quoted {
            match b {
                b'\\' => escaped = true,
                b'"' => quoted = false,
                _ => {}
            }
        } else {
            match b {
                b'"' => quoted = true,
                b'[' | b'{' => depth += 1,
                b']' | b'}' => depth -= 1,
                _ => {}
            }
            if depth > limit as isize {
                return true;
            }
        }
    }
    false
}

impl crate::definition::Resolve for Bundle<'_> {
    fn resolve(&self, definition: &str, digest: &str) -> Option<String> {
        bundle_resolver(self.definitions)(definition, digest)
            .or_else(|| bundle_resolver(self.packages)(definition, digest))
    }

    fn meshes(&self) -> Option<&crate::definition::Meshes> {
        Some(&self.meshes)
    }
}

fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key),
        _ => None,
    }
}

fn member<'a>(v: &'a Value, key: &str) -> Result<&'a Value, String> {
    get(v, key).ok_or_else(|| format!("no {key}"))
}

/// Where `a` and `b` first differ, each number compared bit for bit (`-0` is not `0`): the JSON
/// Pointer and both sides, a number as its `f64` debug form; `None` when equal.
fn differ(a: &Value, b: &Value, at: &str) -> Option<String> {
    let here = || Some(format!("at {at:?}, {} against {}", show(a), show(b)));
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.to_bits() != y.to_bits() => here(),
        (Value::Number(_), Value::Number(_)) => None,
        (Value::Object(x), Value::Object(y)) if x.keys().eq(y.keys()) => x
            .iter()
            .zip(y.values())
            .find_map(|((k, v), w)| differ(v, w, &format!("{at}/{k}"))),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (v, w))| differ(v, w, &format!("{at}/{i}"))),
        _ if a == b => None,
        _ => here(),
    }
}

/// A value for a message: a number as its `f64` debug form, which keeps `-0.0`.
fn show(v: &Value) -> String {
    match v {
        Value::Number(x) => format!("{x:?}"),
        other => canon(other),
    }
}

fn entries(v: Option<&Value>) -> Vec<(&String, &Value)> {
    match v {
        Some(Value::Object(m)) => m.iter().collect(),
        _ => Vec::new(),
    }
}

/// A copy of an object's members; none for anything else.
fn owned(v: Option<&Value>) -> BTreeMap<String, Value> {
    match v {
        Some(Value::Object(m)) => m.clone(),
        _ => BTreeMap::new(),
    }
}

/// The identifiers a bake profile lists.
fn representations(bake: Option<&Value>) -> Vec<String> {
    (items(bake.and_then(|b| get(b, "representations"))).iter())
        .filter_map(|r| string(Some(r)).map(str::to_string))
        .collect()
}

/// What a definition that does not load waits for: one that uses a document the vectors do not hold, or a
/// literal mesh digest missing from the supplied mesh cases, or one outside the slice subset. Any other
/// load error is one, and fails.
fn waits(errors: &crate::definition::LoadErrors) -> Result<NotYet, String> {
    use crate::definition::LoadError;
    let unresolved = |e: &&LoadError| matches!(e.registry_code(), "unresolved" | "notPinned");
    let invalid: Vec<String> = errors
        .iter()
        .filter(|e| matches!(e, LoadError::Invalid { .. }) && !unresolved(e))
        .map(LoadError::to_string)
        .collect();
    if !invalid.is_empty() {
        return Err(invalid.join("; "));
    }
    Ok(match errors.iter().any(|e| unresolved(&e)) {
        true => NotYet::Definition,
        false => NotYet::Subset,
    })
}

/// The definition stored under `key`, evaluated with `values` under the bake profile `bake`
/// (`{"representations": [...]}`). A definition the documents do not hold, one that uses one
/// they do not hold, or one outside the slice subset, waits. Invalid values fail regardless.
/// Without a `context`, `values` are a flex case's. With one of a generated child they are those
/// its use site gives, where a material left out is the input's default URI
/// (`spec/value-resolution.md`, V5).
fn evaluate_case(
    ctx: &Ctx,
    key: &str,
    values: Option<&Value>,
    bake: Option<&Value>,
    context: Option<&crate::definition::Context>,
) -> Result<Result<crate::definition::Evaluation, NotYet>, String> {
    use crate::definition::{Definition, Failure};
    // Absent values are none given; anything else but an object, `null` included, is a bad vector.
    if values.is_some_and(|v| !matches!(v, Value::Object(_))) {
        return Err("the values are not an object".into());
    }
    let Some(doc) = ctx.docs.get(key) else {
        return Ok(Err(NotYet::Definition));
    };
    // A `use` resolves to the vectors' document of its digest; one they do not hold waits.
    let resolve = ctx.docs;
    let def = match Definition::load_with(doc, resolve) {
        Ok(d) => d,
        Err(errors) => return waits(&errors).map(Err).map_err(|e| format!("{key}: {e}")),
    };
    let profile = representations(bake);
    let result = match context {
        Some(context) if context.generated => {
            def.flex(&owned(values), &profile, context, resolve).result
        }
        Some(context) => def.evaluate_in(&owned(values), &profile, context, resolve),
        None => {
            def.flex_case(
                &owned(values),
                &profile,
                &crate::definition::Context::default(),
                resolve,
            )
            .result
        }
    };
    match result {
        Ok(eval) => Ok(Ok(eval)),
        Err(Failure::Unsupported { .. }) => Ok(Err(NotYet::Subset)),
        // A watchdog is not conformance-tested (`spec/limits.md`): a trip decides nothing.
        Err(Failure::Pending { .. }) => Ok(Err(NotYet::Limit)),
        // A slot candidate the vectors do not hold waits, as a `use` of one does, and so does a
        // mesh whose pin or bytes the vectors do not supply.
        Err(Failure::Slot {
            code: "unresolved" | "notPinned",
            ..
        })
        | Err(Failure::Load {
            code: "meshUnresolved",
            ..
        }) => Ok(Err(NotYet::Definition)),
        Err(e) => Err(e.to_string()),
    }
}

fn items(v: Option<&Value>) -> &[Value] {
    match v {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}

fn string(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

fn canon(v: &Value) -> String {
    canonical_string(v).unwrap_or_else(|e| format!("<{e}>"))
}

/// A string member of a case, or why there is none.
fn text<'a>(case: &'a Value, key: &str) -> Result<&'a str, String> {
    string(get(case, key)).ok_or(format!("no {key}"))
}

/// Whether a computed string is the one a case states.
fn same(what: &str, got: &str, want: &str) -> Result<(), String> {
    match got == want {
        true => Ok(()),
        false => Err(format!("{what} is {got}, not {want}")),
    }
}

/// The JSON a member of a case or a scope must be.
#[derive(Clone, Copy)]
enum Shape {
    Any,
    Str,
    Bool,
    /// An object with only these members, each of its shape, and at least the required ones.
    Object(&'static [(&'static str, Shape)], &'static [&'static str]),
    /// An object whose every member is of this shape.
    Map(&'static Shape),
    /// An array whose every item is of this shape.
    List(&'static Shape),
    /// An enum member: a string, or an object with a string `id`.
    Member,
}

/// Checks `v` against `shape`; the error names the path of the first member that breaks it.
fn check(v: &Value, shape: Shape, path: &str) -> Result<(), String> {
    let bad = |what: &str| Err(format!("{path}: {what}, got {}", canon(v)));
    match (shape, v) {
        (Shape::Any, _) | (Shape::Str, Value::String(_)) | (Shape::Bool, Value::Bool(_)) => Ok(()),
        (Shape::Object(members, required), Value::Object(m)) => {
            if let Some(r) = required.iter().find(|r| !m.contains_key(**r)) {
                return Err(format!("{path}: no member {r:?}"));
            }
            m.iter().try_for_each(
                |(k, item)| match members.iter().find(|(name, _)| name == k) {
                    Some(&(_, inner)) => check(item, inner, &format!("{path}.{k}")),
                    None => Err(format!("{path}: unknown member {k:?}")),
                },
            )
        }
        (Shape::Map(inner), Value::Object(m)) => m
            .iter()
            .try_for_each(|(k, item)| check(item, *inner, &format!("{path}.{k}"))),
        (Shape::List(inner), Value::Array(a)) => a
            .iter()
            .enumerate()
            .try_for_each(|(i, item)| check(item, *inner, &format!("{path}[{i}]"))),
        (Shape::Member, Value::String(_)) => Ok(()),
        (Shape::Member, Value::Object(_)) if string(get(v, "id")).is_some() => Ok(()),
        (Shape::Str, _) => bad("not a string"),
        (Shape::Bool, _) => bad("not a boolean"),
        (Shape::Object(..) | Shape::Map(_), _) => bad("not an object"),
        (Shape::List(_), _) => bad("not an array"),
        (Shape::Member, _) => bad("not a string or an object with a string id"),
    }
}

/// Checks a case, and the file's `scope`, against a kind's shapes, and that the case has exactly
/// one of the members that hold its expression.
fn check_case(
    file: &Value,
    case: &Value,
    case_shape: Shape,
    scope_shape: Shape,
    expression: &[&str],
) -> Result<(), String> {
    if let Some(scope) = get(file, "scope") {
        check(scope, scope_shape, "file scope")?;
    }
    check(case, case_shape, "case")?;
    match expression.iter().filter(|k| get(case, k).is_some()).count() {
        1 => Ok(()),
        _ => Err(format!("a case needs exactly one of {expression:?}")),
    }
}

const NAMES: Shape = Shape::List(&Shape::Str);
const ENUMS: Shape = Shape::Map(&Shape::List(&Shape::Member));

/// A member of a case's own `scope`, or else of the file's.
fn scope_member<'a>(file: &'a Value, own: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    own.and_then(|s| get(s, key))
        .or_else(|| get(file, "scope").and_then(|s| get(s, key)))
}

/// A load error: its message and its registry code.
struct LoadError {
    message: String,
    code: Option<&'static str>,
}

impl LoadError {
    fn new(context: &str, e: &crate::expr::Error) -> Self {
        Self {
            message: format!("{context}{e}"),
            code: e.code.registry_code(),
        }
    }
}

/// The declarations of a scope that failed, each with the name it declared. Declaring goes on
/// past a failure, so a case can name any failed declaration, not only the first.
#[derive(Default)]
struct Failed(Vec<(String, LoadError)>);

impl Failed {
    /// Records the failure of `result`, the declaration of `name`.
    fn note(&mut self, name: &str, result: Result<(), crate::expr::Error>) {
        if let Err(e) = result {
            self.0
                .push((name.to_string(), LoadError::new(&format!("{name}: "), &e)));
        }
    }

    /// Records a load error of the declaration of `name` that only the loader checks, with the
    /// registry's generic code.
    fn reject(&mut self, name: &str, why: String) {
        let message = format!("{name}: {why}");
        self.0.push((
            name.to_string(),
            LoadError {
                message,
                code: Some("load"),
            },
        ));
    }

    /// Declares `name` in `scope`, recording a failure. A name the failure leaves undeclared is
    /// declared in its place as a context when it takes fields, else as a derived name, so an
    /// expression naming it still lowers for the read check. A later declaration of that name
    /// then fails as a duplicate too, which only adds to the failures. True when this
    /// declaration or its stand-in holds the name; false when it stays undeclared or an earlier
    /// declaration holds it.
    fn declare(&mut self, scope: &mut Scope, name: &str, kind: NameKind) -> bool {
        let Err(e) = scope.declare(name, kind) else {
            return true;
        };
        self.note(name, Err(e));
        let stand_in = if kind.takes_fields() {
            NameKind::Context
        } else {
            NameKind::Derived
        };
        scope.stand_in(name, stand_in)
    }

    /// The first failure's message, when any declaration failed.
    fn first(&self) -> Option<&str> {
        self.0.first().map(|(_, e)| e.message.as_str())
    }

    /// The outcome of a load error case whose own scope failed to declare: it passes when
    /// `node`, its expression lowered in the names that did declare, reads a name whose
    /// declaration failed, with that failure's code when the case pins one.
    fn as_load_error(&self, case: &Value, node: &Node) -> Option<String> {
        // One code check per failure the node reads; `None` is a match.
        let mut checks = (self.0.iter())
            .filter(|(name, _)| node.reads(name))
            .map(|(_, e)| check_code(case, e.code));
        let Some(first) = checks.next() else {
            let names: BTreeSet<&str> = self.0.iter().map(|(name, _)| name.as_str()).collect();
            return Some(format!(
                "reads none of the names whose declaration fails ({}): {}",
                names.into_iter().collect::<Vec<_>>().join(", "),
                self.first().unwrap_or_default()
            ));
        };
        if first.is_none() || checks.any(|c| c.is_none()) {
            return None;
        }
        first
    }
}

/// Whether `v` is the stored form of a material or slot input (spec/value-resolution.md, Stored
/// forms): `{ref}` for a material; `{definition, digest}` with a pin and a document digest, and
/// optionally a `values` object, for a slot.
fn stored_shape(v: &Value, ty: &Type) -> bool {
    match ty {
        Type::Material => {
            matches!(v, Value::Object(m) if m.len() == 1 && string(m.get("ref")).is_some())
        }
        _ => slot_shape(v),
    }
}

/// Whether `v` is a material or slot input's `default`: a `materialLiteral` `{uri}` with an https
/// URI, or a `slotLiteral` (spec/schemas/common-1.schema.json).
fn default_shape(v: &Value, ty: &Type) -> bool {
    match ty {
        Type::Material => matches!(v, Value::Object(m) if m.len() == 1
            && string(m.get("uri")).is_some_and(pattern::https_uri)),
        _ => slot_shape(v),
    }
}

/// `{definition, digest}` with a pin and a document digest, and optionally a `values` object, each key
/// of it an id.
fn slot_shape(v: &Value) -> bool {
    let Value::Object(m) = v else { return false };
    let pin = string(m.get("definition")).is_some_and(pattern::pin);
    let digest = string(m.get("digest")).is_some_and(pattern::digest);
    let rest = m.iter().all(|(k, v)| match k.as_str() {
        "definition" | "digest" => true,
        "values" => matches!(v, Value::Object(m) if m.keys().all(|k| is_id(k))),
        _ => false,
    });
    pin && digest && rest
}

/// Declares the enums of an `enums` member. An enum with a member id outside the grammar fails
/// and is declared with its other members, so an expression naming it still lowers.
fn declare_enums(scope: &mut Scope, enums: Option<&Value>, failed: &mut Failed) {
    for (name, members) in entries(enums) {
        let ids: Vec<String> = items(Some(members))
            .iter()
            .filter_map(|m| string(get(m, "id").or(Some(m))).map(str::to_string))
            .collect();
        if let Err(e) = scope.declare_enum(name, ids.iter().cloned()) {
            failed.note(name, Err(e));
            // The failure is recorded; the retry only gives later references a declaration.
            let _ = scope.declare_enum(name, ids.into_iter().filter(|m| is_id(m)));
        }
    }
}

/// A mismatch with the case's `code`, when it pins one, for an error of registry code `got`.
fn check_code(case: &Value, got: Option<&'static str>) -> Option<String> {
    let want = string(get(case, "code"))?;
    (got != Some(want)).then(|| format!("registry code {got:?}, expected {want:?}"))
}

/// The message for a file whose own scope fails to load, which fails every case.
fn file_scope_fails(failed: &Failed) -> Option<String> {
    failed
        .first()
        .map(|e| format!("the file's scope fails to load: {e}"))
}

mod cuts;
mod geometry;
mod intake;
mod resolution;

mod lowering {
    //! `Kind::Lowering`: a case lowers in a definition that declares the file's scope, with the
    //! case's own scope members replacing the file's, either in a check or at `"$value"` in a
    //! named host. An `ast` case must lower to that AST and print as text that lowers to it
    //! again; an `error` case must fail in its expression, in its host, or in the declaration,
    //! in its own scope, of a name its expression reads.

    use super::*;

    const SCOPE: Shape = Shape::Object(
        &[
            ("inputs", Shape::Map(&Shape::Str)),
            ("derived", NAMES),
            ("tables", NAMES),
            ("datums", NAMES),
            ("contexts", NAMES),
            ("enums", ENUMS),
        ],
        &[],
    );

    const CASE: Shape = Shape::Object(
        &[
            ("id", Shape::Str),
            ("rule", Shape::Str),
            ("section", Shape::Str),
            ("text", Shape::Str),
            ("value", Shape::Any),
            ("valueJson", Shape::Str),
            ("scope", SCOPE),
            ("host", Shape::Str),
            ("ast", Shape::Any),
            ("error", Shape::Str),
            ("code", Shape::Str),
            ("why", Shape::Str),
            ("note", Shape::Str),
        ],
        &[],
    );

    pub(super) fn run(file: &Value, case: &Value) -> Outcome {
        if let Err(e) = check_case(file, case, CASE, SCOPE, &["text", "value", "valueJson"]) {
            return Outcome::Fail(e);
        }
        let problem = match (get(case, "ast"), string(get(case, "error"))) {
            (Some(_), Some(_)) => Some("a case with both ast and error".into()),
            (Some(ast), None) => check(file, case, Some(ast)),
            (None, Some("load")) => check(file, case, None),
            (None, other) => Some(format!("expected ast or error \"load\", got {other:?}")),
        };
        problem.map_or(Outcome::Pass, Outcome::Fail)
    }

    /// Lowers a case and compares it with `ast`, or with a load error when it is `None`.
    fn check(file: &Value, case: &Value, ast: Option<&Value>) -> Option<String> {
        if let Some(e) = file_scope_fails(&declare(file, None).1) {
            return Some(e);
        }
        let load_error = ast.is_none();
        let (scope, failed) = declare(file, get(case, "scope"));
        let scope = match host(file, case, scope) {
            Ok(scope) => scope,
            Err(Bad::NoHost(e)) => return Some(e),
            Err(Bad::Load(e)) if load_error => return check_code(case, e.code),
            Err(Bad::Load(e)) => return Some(e.message),
        };
        let value = match (get(case, "text"), string(get(case, "valueJson"))) {
            (Some(text), _) => text.clone(),
            (None, Some(json)) => match parse(json) {
                Ok(v) => v,
                Err(e) if load_error && failed.first().is_none() => {
                    return check_code(case, Some(e.registry_code()))
                }
                Err(e) if failed.first().is_some() => {
                    return Some(format!("fails in its own scope and in its valueJson: {e}"))
                }
                Err(e) => return Some(format!("valueJson: {e}")),
            },
            (None, None) => get(case, "value").cloned().unwrap_or(Value::Null),
        };
        match (lower(&value, &scope), ast, failed.first()) {
            (_, Some(_), Some(e)) => Some(e.to_string()),
            (Ok(node), Some(want), None) => {
                let got = canon(&node.to_json());
                if got != canon(want) {
                    Some(format!("lowers to {got}, expected {}", canon(want)))
                } else {
                    round_trip(&node, &scope).err()
                }
            }
            (Ok(node), None, Some(_)) => failed.as_load_error(case, &node),
            (Ok(node), None, None) => Some(format!(
                "lowers to {}, expected a load error",
                canon(&node.to_json())
            )),
            (Err(e), Some(_), None) => Some(e.to_string()),
            (Err(e), None, Some(_)) => {
                Some(format!("fails in its own scope and in its expression: {e}"))
            }
            (Err(e), None, None) => check_code(case, e.code.registry_code()),
        }
    }

    /// Prints `node`, lowers the text again, and checks the two nodes are equal.
    fn round_trip(node: &Node, scope: &Scope) -> Result<(), String> {
        let printed = to_text(node).map_err(|e| format!("does not print: {e}"))?;
        let back = lower(&Value::String(printed.clone()), scope)
            .map_err(|e| format!("prints as {printed}, which fails: {e}"))?;
        if back != *node {
            return Err(format!(
                "prints as {printed}, which lowers to {}",
                canon(&back.to_json())
            ));
        }
        Ok(())
    }

    /// The scope the file declares, with `own`, a case's own scope members, replacing the
    /// file's, and the declarations that failed.
    fn declare(file: &Value, own: Option<&Value>) -> (Scope, Failed) {
        let mut scope = Scope::new();
        let mut failed = Failed::default();
        // Enums first, as `Expressions` declares them, so a clash resolves the same way.
        declare_enums(&mut scope, scope_member(file, own, "enums"), &mut failed);
        for (name, ty) in entries(scope_member(file, own, "inputs")) {
            let kind = NameKind::input(string(Some(ty)).unwrap_or_default());
            failed.declare(&mut scope, name, kind);
        }
        for (key, kind) in [
            ("derived", NameKind::Derived),
            ("tables", NameKind::Table),
            ("datums", NameKind::Datum),
            ("contexts", NameKind::Context),
        ] {
            for name in items(scope_member(file, own, key))
                .iter()
                .filter_map(|n| string(Some(n)))
            {
                failed.declare(&mut scope, name, kind);
            }
        }
        (scope, failed)
    }

    /// Why a case's host gives no scope: it is missing, which fails the case whatever it
    /// expects, or its repeat index fails to declare, a load error.
    enum Bad {
        NoHost(String),
        Load(LoadError),
    }

    /// The scope at `"$value"` in the case's named host, or `scope` when it names none.
    fn host(file: &Value, case: &Value, scope: Scope) -> Result<Scope, Bad> {
        let Some(host) = string(get(case, "host")) else {
            return Ok(scope);
        };
        let ops = get(file, "hosts")
            .and_then(|h| get(h, host))
            .ok_or_else(|| Bad::NoHost(format!("no host {host:?}")))?;
        host_scope(ops, &scope)
            .ok_or_else(|| Bad::NoHost(format!("host {host:?} holds no \"$value\"")))?
            .map_err(|e| Bad::Load(LoadError::new("host: ", &e)))
    }

    /// The scope at `"$value"` in a host's ops: a repeat's index is in scope in its `key` and
    /// `body`. `None` when `x` holds no `"$value"`.
    fn host_scope(x: &Value, scope: &Scope) -> Option<Result<Scope, crate::expr::Error>> {
        match x {
            Value::String(s) if s == "$value" => Some(Ok(scope.clone())),
            Value::Array(a) => a.iter().find_map(|v| host_scope(v, scope)),
            Value::Object(m) => m.iter().find_map(|(k, v)| match repeat_index(x) {
                Some(i) if k == "key" || k == "body" => match scope.with_repeat_index(i) {
                    Ok(inner) => host_scope(v, &inner),
                    Err(e) => host_scope(v, scope).map(|_| Err(e)),
                },
                _ => host_scope(v, scope),
            }),
            _ => None,
        }
    }

    /// The index name of a repeat op.
    fn repeat_index(x: &Value) -> Option<&str> {
        match string(get(x, "op")) {
            Some("repeat") => string(get(x, "index")),
            _ => None,
        }
    }
}

mod expressions {
    //! `Kind::Expressions`: a case lowers, typechecks and evaluates in a scope built from the
    //! file's `scope`, with the case's own members replacing the file's. A `result` case must type
    //! to its `type` and evaluate to its value, a quantity bit for bit. A load error case must
    //! fail to lower or to type (a `typing: true` case must lower and then fail to type), or fail
    //! in the declaration, in its own `scope`, of a name its expression reads. An evaluation error
    //! case must lower and type, and then fail to evaluate with a registry code.

    use super::*;

    const INPUT: Shape = Shape::Object(
        &[
            ("type", Shape::Any),
            ("default", Shape::Any),
            ("optional", Shape::Bool),
        ],
        &["type"],
    );
    const COLUMN: Shape = Shape::Object(&[("role", Shape::Str), ("type", Shape::Any)], &[]);
    const TABLE: Shape = Shape::Object(
        &[
            ("keys", NAMES),
            ("columns", Shape::Map(&COLUMN)),
            ("rows", Shape::Any),
        ],
        &["keys", "columns"],
    );
    pub(super) const SCOPE: Shape = Shape::Object(
        &[
            ("inputs", Shape::Map(&INPUT)),
            ("tables", Shape::Map(&TABLE)),
            ("enums", ENUMS),
            ("values", Shape::Map(&Shape::Any)),
        ],
        &[],
    );
    const RESULT: Shape = Shape::Object(
        &[("type", Shape::Any), ("value", Shape::Any)],
        &["type", "value"],
    );
    const CASE: Shape = Shape::Object(
        &[
            ("id", Shape::Str),
            ("rule", Shape::Str),
            ("section", Shape::Str),
            ("text", Shape::Str),
            ("value", Shape::Any),
            ("scope", SCOPE),
            ("result", RESULT),
            ("error", Shape::Str),
            ("code", Shape::Str),
            ("typing", Shape::Bool),
            ("why", Shape::Str),
            ("note", Shape::Str),
        ],
        &[],
    );

    /// What lowering and typing a case came to.
    pub(super) enum Loaded {
        /// Lowering and typing passed: the type, and when evaluated, the value or evaluation
        /// error.
        Typed(Type, Option<Result<Val, EvalError>>),
        /// Lowering failed.
        LoadError(String, Option<&'static str>),
        /// Declarations in the case's own `scope` failed: the first failure's message, every
        /// failure, and the expression, which lowers and types, possibly pending, with stand-ins
        /// for the names whose declaration failed. The declaration decides the case, so a
        /// pending type is no matter.
        DeclarationError(String, Failed, Node),
        /// Typing failed with [`ErrorCode::Type`], [`ErrorCode::Lookup`] or
        /// [`ErrorCode::ExponentLimit`].
        TypeError(String, Option<&'static str>),
        /// Not a load outcome: the file's scope failed to load, the expression failed next to a
        /// failed declaration, or, with no declaration failing, typing left the node pending or
        /// failed with another code.
        Broken(String),
    }

    pub(super) fn run(file: &Value, case: &Value) -> Outcome {
        if let Err(e) = check_case(file, case, CASE, SCOPE, &["text", "value"]) {
            return Outcome::Fail(e);
        }
        // The shape check makes `type` and `value` present.
        let result = get(case, "result").map(|r| {
            let member = |k| get(r, k).unwrap_or(&Value::Null);
            (member("type"), member("value"))
        });
        let typing = get(case, "typing") == Some(&Value::Bool(true));
        let problem = match (
            result,
            string(get(case, "error")),
            load(file, case, Some(u64::MAX)),
        ) {
            (_, _, Loaded::Broken(e)) => Some(e),
            (_, _, Loaded::Typed(_, None)) => unreachable!("evaluated above"),
            (Some(_), Some(_), _) => Some("a case with both result and error".into()),
            (Some((want, value)), None, Loaded::Typed(ty, Some(result))) => match result {
                _ if ty.to_json() != *want => Some(format!(
                    "types as {}, expected {}",
                    canon(&ty.to_json()),
                    canon(want)
                )),
                Ok(v) if matches(&ty, &v, value) => None,
                Ok(v) => Some(format!("evaluates to {v:?}, expected {}", canon(value))),
                Err(e) => Some(format!("evaluation fails: {e}")),
            },
            (
                Some(_),
                None,
                Loaded::LoadError(e, _) | Loaded::TypeError(e, _) | Loaded::DeclarationError(e, ..),
            ) => Some(e),
            (None, Some("evaluation"), Loaded::Typed(_, Some(result))) => match result {
                Ok(v) => Some(format!("evaluates to {v:?}, expected an evaluation error")),
                Err(e) => match e.code {
                    EvalErrorCode::Unsupported => Some(format!("evaluation stops short: {e}")),
                    _ => check_code(case, Some(e.code.registry_code())),
                },
            },
            (
                None,
                Some("evaluation"),
                Loaded::LoadError(e, _) | Loaded::TypeError(e, _) | Loaded::DeclarationError(e, ..),
            ) => Some(format!("an evaluation error case fails at load: {e}")),
            (None, Some("load"), Loaded::LoadError(e, _) | Loaded::DeclarationError(e, ..))
                if typing =>
            {
                Some(format!(
                    "a typing case must lower and fail to type, but fails earlier: {e}"
                ))
            }
            (None, Some("load"), Loaded::LoadError(_, code) | Loaded::TypeError(_, code)) => {
                check_code(case, code)
            }
            (None, Some("load"), Loaded::DeclarationError(_, f, node)) => {
                f.as_load_error(case, &node)
            }
            (None, Some("load"), Loaded::Typed(ty, _)) => Some(format!(
                "types as {}, expected a load error",
                canon(&ty.to_json())
            )),
            (None, other, _) => Some(format!(
                "expected result or error \"load\" or \"evaluation\", got {other:?}"
            )),
        };
        problem.map_or(Outcome::Pass, Outcome::Fail)
    }

    /// The case's expression; the shape check makes exactly one of `text` and `value` present.
    fn expression(case: &Value) -> &Value {
        get(case, "text")
            .or_else(|| get(case, "value"))
            .unwrap_or(&Value::Null)
    }

    /// Lowers, types and evaluates a case in the file's scope, with the case's own scope members
    /// replacing the file's, its lookups charged to one meter of `lookup_units`. With no units
    /// it stops after typing, and the values are not read.
    pub(super) fn load(file: &Value, case: &Value, lookup_units: Option<u64>) -> Loaded {
        if let Some(e) = file_scope_fails(&environment(file, None).3) {
            return Loaded::Broken(e);
        }
        let (scope, env, values, failed) = environment(file, get(case, "scope"));
        let node = match (lower(expression(case), &scope), failed.first()) {
            (Ok(n), None) => n,
            (Err(e), None) => {
                return Loaded::LoadError(format!("lowering: {e}"), e.code.registry_code())
            }
            (Ok(n), Some(first)) => {
                return match typecheck(&n, &env) {
                    // Pending is no type error: the declaration decides the case.
                    Ok(_) => Loaded::DeclarationError(first.to_string(), failed, n),
                    Err(e) => Loaded::Broken(format!(
                        "fails in its own scope and in typing its expression: {e}"
                    )),
                };
            }
            (Err(e), Some(_)) => {
                return Loaded::Broken(format!("fails in its own scope and in its expression: {e}"))
            }
        };
        match typecheck(&node, &env) {
            // A failed declaration decided the case above; only now do broken values matter.
            Ok(Some(t)) => match (lookup_units, &values) {
                (None, _) => Loaded::Typed(t.ty.clone(), None),
                (Some(units), Ok(values)) => {
                    let mut meter = LookupMeter::new(units);
                    let result = evaluate_metered(&t, values, &mut meter);
                    Loaded::Typed(t.ty.clone(), Some(result))
                }
                (Some(_), Err(e)) => Loaded::Broken(e.clone()),
            },
            Ok(None) => Loaded::Broken("typing leaves the expression pending".into()),
            Err(e)
                if matches!(
                    e.code,
                    ErrorCode::Type
                        | ErrorCode::Lookup
                        | ErrorCode::ExponentLimit
                        | ErrorCode::ListLengthLimit
                ) =>
            {
                Loaded::TypeError(e.to_string(), e.code.registry_code())
            }
            Err(e) => Loaded::Broken(format!("typing failed with {e}")),
        }
    }

    /// The scope, type environment and values of a case, with `own`, its own scope members,
    /// replacing the file's, and the declarations that failed. An input's value is its stored
    /// value in `values`, else its default, else unset; a table's rows leave out `null` cells.
    /// A material or slot input has no literal form: a default of another shape than a
    /// `materialLiteral` or `slotLiteral` fails its declaration, a stored value must be of the
    /// input's stored form, and when set it gets `true`, the mark `isSet` reads. An input of a
    /// type typing does not know gets no value, so reading it is
    /// [`crate::expr::EvalErrorCode::Unsupported`]. A table cell that is not of its column's
    /// type, or a key tuple two rows share, fails the table's declaration; a stored value that is
    /// not of its input's type makes the values an error.
    fn environment(
        file: &Value,
        own: Option<&Value>,
    ) -> (Scope, TypeEnv, Result<Values, String>, Failed) {
        let member = |k: &str| scope_member(file, own, k);
        let mut scope = Scope::new();
        let mut env = TypeEnv::new();
        let mut failed = Failed::default();
        declare_enums(&mut scope, member("enums"), &mut failed);
        let inputs = entries(member("inputs"));
        for &(name, decl) in &inputs {
            let ty_json = get(decl, "type").unwrap_or(&Value::Null);
            let kind = string(Some(ty_json)).map_or(NameKind::Input, NameKind::input);
            if failed.declare(&mut scope, name, kind) {
                env.input(name, Type::declared(ty_json));
            }
        }
        let mut values = Values::new();
        let mut bad = None;
        let stored = member("values");
        // Defaults once every name is declared, since an enum default names an enum.
        for (name, decl) in inputs {
            let Some(ty) = get(decl, "type").and_then(Type::declared) else {
                continue;
            };
            if matches!(ty, Type::Material | Type::Slot) {
                // No literal form, so no value but the mark that `isSet` reads.
                fn given(v: Option<&Value>) -> Option<&Value> {
                    v.filter(|v| **v != Value::Null)
                }
                let held = given(stored.and_then(|s| get(s, name)));
                if let Some(v) = held.filter(|v| !stored_shape(v, &ty)) {
                    bad.get_or_insert(format!("stored value of {name}: {}", canon(v)));
                }
                let default = given(get(decl, "default"));
                if let Some(d) = default.filter(|d| !default_shape(d, &ty)) {
                    failed.reject(
                        name,
                        format!("a default of no literal of its type: {}", canon(d)),
                    );
                    continue;
                }
                values.input(name, held.or(default).map(|_| Val::Boolean(true)));
                continue;
            }
            let default = match get(decl, "default").map(|d| input_literal(d, &ty, &scope)) {
                Some(Ok(lit)) => Some(Val::from_lit(&lit)),
                Some(Err(e)) => {
                    failed.note(name, Err(e));
                    continue;
                }
                None => None,
            };
            let value = match stored.and_then(|s| get(s, name)) {
                Some(v) if *v != Value::Null => stored_value(v, &ty, &scope).or_else(|| {
                    bad.get_or_insert(format!("stored value of {name}: {}", canon(v)));
                    None
                }),
                _ => default,
            };
            values.input(name, value);
        }
        for (name, t) in entries(member("tables")) {
            if !failed.declare(&mut scope, name, NameKind::Table) {
                continue;
            }
            let keys: Vec<String> = items(get(t, "keys"))
                .iter()
                .filter_map(|k| string(Some(k)).map(str::to_string))
                .collect();
            let columns: BTreeMap<String, Column> = entries(get(t, "columns"))
                .into_iter()
                .map(|(id, c)| {
                    let lookup = string(get(c, "role")) == Some("lookup");
                    (
                        id.clone(),
                        Column::new(lookup, get(c, "type").and_then(Type::declared)),
                    )
                })
                .collect();
            let mut rows = Vec::new();
            for (_, row) in entries(get(t, "rows")) {
                let mut cells = Row::new();
                for (col, ty) in columns
                    .iter()
                    .filter_map(|(id, c)| Some((id, c.ty.as_ref()?)))
                {
                    match get(row, col).filter(|c| **c != Value::Null) {
                        None => {}
                        Some(cell) => match cell_literal(cell, ty, &scope) {
                            Ok(lit) => {
                                cells.insert(col.clone(), Val::from_lit(&lit));
                            }
                            // A cell of the wrong type is a load error of the table.
                            Err(e) => failed.note(name, Err(e)),
                        },
                    }
                }
                rows.push(cells);
            }
            // Key tuples are unique among the rows whose key cells are all set (spec/builtins.md,
            // Rows); the loader checks it (spec/wire-schemas.md).
            if let Some(index) = crate::definition::duplicate_key(&keys, &rows) {
                failed.reject(name, format!("duplicate key tuple at row {index}"));
            }
            let table = Table::new(keys, columns);
            values.table(name, &table, rows);
            env.table(name, table);
        }
        let values = bad.map_or(Ok(values), Err);
        (scope, env, values, failed)
    }

    /// Whether `v`, of type `ty`, is the expected value as the vectors write it: an integer's
    /// decimal digits, a quantity's decimal that rounds to exactly its double, a boolean, a
    /// string, a member id, or an array for a list.
    fn matches(ty: &Type, v: &Val, want: &Value) -> bool {
        match (ty, v, want) {
            (Type::Integer, Val::Integer(n), Value::String(s)) => n.to_string() == *s,
            (Type::Quantity(_), Val::Number(x), Value::String(s)) => s
                .parse::<f64>()
                .is_ok_and(|expected| x.to_bits() == expected.to_bits()),
            (Type::Boolean, Val::Boolean(b), Value::Bool(w)) => b == w,
            (Type::String, Val::String(s), Value::String(w))
            | (Type::Enum(_), Val::Enum(s), Value::String(w)) => s == w,
            (Type::List(tys), Val::List(items), Value::Array(ws)) => {
                tys.len() == items.len()
                    && items.len() == ws.len()
                    && (tys.iter().zip(items).zip(ws)).all(|((t, v), w)| matches(t, v, w))
            }
            _ => false,
        }
    }

    /// A stored value as a node holds it, in SI: a JSON number for a number (an integer when the
    /// input is one), a boolean, a string, a member id for an enum.
    fn stored_value(v: &Value, ty: &Type, scope: &Scope) -> Option<Val> {
        Some(match (ty, v) {
            (Type::Integer, Value::Number(n)) => match Lit::number(*n).ok()? {
                Lit::Integer(i) => Val::Integer(i),
                _ => return None,
            },
            (Type::Quantity(_), Value::Number(n)) if n.is_finite() => Val::Number(*n),
            (Type::Boolean, Value::Bool(b)) => Val::Boolean(*b),
            (Type::String, Value::String(s)) => Val::String(nfc(s)),
            (Type::Enum(e), Value::String(s))
                if scope.enum_members(e).is_some_and(|m| m.contains(s)) =>
            {
                Val::Enum(s.clone())
            }
            _ => return None,
        })
    }
}

mod hashes {
    //! `Kind::Hashes`: a case's `json` or `preimage` must canonicalise to its `bytes`, a `text`
    //! with neither must equal its `bytes`, and a `text` must be canonical exactly when its
    //! `canonical` flag says so; a text that is not canonical has no digest. A `digest` must be
    //! the SHA-256 of the case's `bytes`, or of its `text`. An `evaluation` or `packages` case's
    //! `document` must project to its `preimage`; a `meshes` case's names and path must follow
    //! from its digest; an `outputDigest` case's `layers` must compose to its `preimage`, with
    //! its names, path and markers following. A `bakeProfileDigest` case's `bakeProfile` must give its
    //! preimage and digest for its definition. A `derivedRecord` case's
    //! `record` must give the `expect` issue or none. A `portsDigest` case's `record` must give the
    //! `expect` issue, or without one pass and hash to the case's digest. An `inputsHash` case's type and occurrence
    //! attributes must compose to its digest for its definition; a `sourceHash` case's definition
    //! evaluated with its `given` values must give its preimage, unless the definition or the
    //! preimage needs more than the slice subset. With a `useSite` it is a generated child: its
    //! `given` values are those the use site gives, and with a `root` the child that instance
    //! generates there, at `a/b` the child at `b` of its child at `a`, must have the same preimage and digest. Either waits when the definition is
    //! not among the documents. A `bodyKey` case is evaluated the same way; a
    //! `dependencies` case's documents must be those its `source`, a sourceHash case, read, once
    //! that case passes, and otherwise it waits for what that case waits for. A scenario passes
    //! when each case it names passes and their digests compare as it says, and otherwise waits
    //! for what they wait for.

    use super::*;
    use crate::definition::{check_ports, check_record, RecordIssue};
    use crate::hash::{
        baked_node_path, digest, evaluation_projection, identity_uuid, output_preimage,
        package_evaluation_projection, ports_preimage, value_digest,
    };

    /// Every member a hash case may have; the ones the checks read are typed.
    const CASE: Shape = Shape::Object(
        &[
            ("id", Shape::Str),
            ("name", Shape::Str),
            ("json", Shape::Str),
            ("bytes", Shape::Str),
            ("digest", Shape::Str),
            ("text", Shape::Str),
            ("canonical", Shape::Bool),
            ("preimage", Shape::Any),
            ("document", Shape::Any),
            ("childName", Shape::Str),
            ("pathName", Shape::Str),
            ("path", Shape::Str),
            ("definition", Shape::Any),
            ("type", Shape::Any),
            ("occurrence", Shape::Any),
            ("given", Shape::Any),
            (
                "bakeProfile",
                Shape::Object(
                    &[("representations", NAMES), ("cutHeight", Shape::Any)],
                    &["representations"],
                ),
            ),
            ("useSite", Shape::Str),
            (
                "root",
                Shape::Object(
                    &[("definition", Shape::Str), ("given", Shape::Any)],
                    &["definition", "given"],
                ),
            ),
            ("documentDigest", Shape::Str),
            ("context", Shape::Any),
            ("cuts", Shape::Any),
            ("base", Shape::Any),
            ("layers", Shape::List(&Shape::Map(&Shape::Any))),
            ("inherits", Shape::Any),
            ("marker", Shape::Str),
            ("record", Shape::Any),
            (
                "expect",
                Shape::Object(
                    &[("code", Shape::Str), ("pointer", Shape::Str)],
                    &["code", "pointer"],
                ),
            ),
            ("filePath", Shape::Str),
            ("representation", Shape::Any),
            ("dependencies", Shape::Any),
            ("source", Shape::Str),
            ("compare", Shape::List(&Shape::List(&Shape::Str))),
        ],
        &[],
    );

    pub(super) fn run(ctx: &Ctx, list: &str, case: &Value) -> Outcome {
        if let Err(why) = super::check(case, CASE, "case") {
            return Outcome::Fail(why);
        }
        decide(ctx, list, case).unwrap_or_else(Outcome::Fail)
    }

    fn decide(ctx: &Ctx, list: &str, case: &Value) -> Result<Outcome, String> {
        match (list, get(case, "compare")) {
            ("scenarios", Some(compare)) => return scenario(ctx, compare),
            ("scenarios", None) => return Err("a scenario without compare".into()),
            (_, Some(_)) => return Err("compare outside scenarios".into()),
            _ => {}
        }
        let read = get(case, "dependencies").or(get(case, "source"));
        match (list, read) {
            ("dependencies", _) => return dependencies(ctx, case),
            (_, Some(_)) => return Err("dependencies or source outside dependencies".into()),
            _ => {}
        }
        let stated = check(case)?;
        let hashed = check_digest(case)?;
        if list == "portsDigest" {
            return ports(case).map(|()| Outcome::Pass);
        }
        if list == "derivedRecord" {
            let got = check_record(member(case, "record")?);
            return issue(got, get(case, "expect")).map(|_| Outcome::Pass);
        }
        match list {
            "evaluation" => projects(case, evaluation_projection)?,
            "packages" => projects(case, package_evaluation_projection)?,
            "meshes" => node_names(case)?,
            "outputDigest" => output(case)?,
            "bakeProfileDigest" if stated || hashed => return bake_profile(ctx, case),
            "inputsHash" if stated || hashed => return inputs(ctx, case),
            "sourceHash" if stated || hashed => return source(ctx, case),
            "bodyKey" if stated || hashed => return body_key(ctx, case),
            _ => {}
        }
        if stated || hashed {
            Ok(Outcome::Pass)
        } else {
            Err("a case with nothing to check".into())
        }
    }

    /// Checks what the case states; whether it states anything to check.
    fn check(case: &Value) -> Result<bool, String> {
        let parsed = |what: &str, src: &str| {
            parse(src)
                .map(|v| canon(&v))
                .map_err(|e| format!("{what}: {e}"))
        };
        let text = match string(get(case, "text")) {
            Some(text) => Some((text, parsed("text", text)?)),
            None => None,
        };
        let bytes = string(get(case, "bytes"));
        let got = match (get(case, "preimage"), string(get(case, "json"))) {
            (Some(pre), None) => Some(canon(pre)),
            (None, Some(json)) => Some(parsed("json", json)?),
            (Some(_), Some(_)) => return Err("both a preimage and json".into()),
            // A stored document's bytes are its text as it stands.
            (None, None) => text
                .as_ref()
                .filter(|_| bytes.is_some())
                .map(|(t, _)| t.to_string()),
        };
        match (&got, bytes) {
            (Some(got), Some(bytes)) if got != bytes => {
                return Err(format!("gives {got}, not {bytes}"))
            }
            (Some(_), None) => return Err("a preimage or json without bytes".into()),
            (None, Some(_)) => return Err("bytes without a preimage, json or text".into()),
            _ => {}
        }
        match (&text, get(case, "canonical")) {
            (Some((text, canonical)), Some(Value::Bool(flag))) => {
                let is = canonical == text;
                if is != *flag {
                    return Err(format!("the text is canonical: {is}, the flag says {flag}"));
                }
                if !is && get(case, "digest").is_some() {
                    return Err("a text that is not canonical has no digest".into());
                }
            }
            (None, None) => {}
            _ => return Err("a text needs a boolean canonical flag, and the flag a text".into()),
        }
        Ok(got.is_some() || text.is_some())
    }

    /// Checks a `digest` against the SHA-256 of the case's `bytes`, or else of its `text`;
    /// whether there was one.
    fn check_digest(case: &Value) -> Result<bool, String> {
        let Some(want) = string(get(case, "digest")) else {
            return Ok(false);
        };
        let over = string(get(case, "bytes"))
            .or_else(|| string(get(case, "text")))
            .ok_or("a digest without bytes or text")?;
        same("digest", &digest(over.as_bytes()), want)?;
        Ok(true)
    }

    /// The digest an `ifcxparam::baked` marker holds, when there is one.
    fn marker(baked: Option<&Value>) -> Result<Option<&str>, String> {
        baked
            .map(|m| {
                string(get(m, "outputDigest")).ok_or("a marker without an outputDigest string")
            })
            .transpose()
            .map_err(String::from)
    }

    fn projects(case: &Value, project: fn(&Value) -> Value) -> Result<(), String> {
        let got = canon(&project(member(case, "document")?));
        same("the projection", &got, &canon(member(case, "preimage")?))
    }

    /// An embedded supplied mesh (a `preimage`) or definition (a `text`): its child name, path
    /// name and path from its digest.
    fn node_names(case: &Value) -> Result<(), String> {
        let kind = match (get(case, "preimage"), get(case, "text")) {
            (Some(_), None) => "mesh",
            (None, Some(_)) => "definition",
            _ => return Err("a meshes case needs a preimage or a text".into()),
        };
        let d = text(case, "digest")?;
        let hex = d
            .strip_prefix("sha256-")
            .ok_or("a digest without sha256-")?;
        let path_name = format!("{kind}/{d}");
        same(
            "childName",
            &format!("{kind}:{hex}"),
            text(case, "childName")?,
        )?;
        same("pathName", &path_name, text(case, "pathName")?)?;
        same("path", &identity_uuid(&path_name), text(case, "path")?)
    }

    /// The check of a record's ports gives what the case expects. One that passes has the preimage
    /// and the digest the case states.
    fn ports(case: &Value) -> Result<(), String> {
        let record = member(case, "record")?;
        if issue(check_ports(record), get(case, "expect"))? {
            return Ok(());
        }
        let preimage = canon(&ports_preimage(member(record, "ports")?));
        same("the preimage", &preimage, &canon(member(case, "preimage")?))?;
        let stored = text(record, "portsDigest")?;
        same("the record's portsDigest", stored, text(case, "digest")?)
    }

    /// Compares what a check of a record gives with the issue the case expects; whether there is one.
    fn issue(got: Result<(), RecordIssue>, want: Option<&Value>) -> Result<bool, String> {
        match (got, want) {
            (Ok(()), None) => Ok(false),
            (Err(issue), Some(want)) => {
                same("the code", issue.code, text(want, "code")?)?;
                same("the pointer", &issue.pointer, text(want, "pointer")?)?;
                Ok(true)
            }
            (Ok(()), Some(_)) => Err("the record passes".into()),
            (Err(issue), None) => Err(issue.to_string()),
        }
    }

    fn output(case: &Value) -> Result<(), String> {
        let layers = items(get(case, "layers"));
        let inherits: BTreeMap<String, String> = match member(case, "inherits")? {
            Value::Null => BTreeMap::new(),
            m @ Value::Object(_) => entries(Some(m))
                .into_iter()
                .map(|(k, v)| Ok((k.clone(), string(Some(v)).ok_or("an inherits edge")?.into())))
                .collect::<Result<_, String>>()?,
            _ => return Err("inherits is neither null nor an object".into()),
        };
        let digest_of = |own: &BTreeMap<String, Value>| {
            value_digest(&output_preimage(own, &inherits)).map_err(|e| e.to_string())
        };
        // Each attribute is the topmost opinion, whole; a layer's marker is the digest of the
        // node as composed up to that layer.
        let mut own = BTreeMap::new();
        for (i, layer) in layers.iter().enumerate() {
            own.extend(
                entries(Some(layer))
                    .into_iter()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
            if let Some(m) = marker(get(layer, "ifcxparam::baked"))? {
                same(&format!("layer {i}'s marker"), m, &digest_of(&own)?)?;
            }
        }
        let pre = output_preimage(&own, &inherits);
        same(
            "the preimage",
            &canon(&pre),
            &canon(member(case, "preimage")?),
        )?;
        let d = digest_of(&own)?;
        same("the digest", &d, text(case, "digest")?)?;
        let path = baked_node_path(&d);
        if let Some(name) = string(get(case, "pathName")) {
            same("pathName", &format!("baked/{d}"), name)?;
        }
        if let Some(p) = string(get(case, "path")) {
            same("path", &path, p)?;
        }
        let stated = string(get(case, "marker"));
        if let Some(p) = string(get(case, "filePath")) {
            // A node taken from a carrier holds its own digest as its marker.
            same("filePath", &path, p)?;
            same("a carrier node's marker", stated.ok_or("no marker")?, &d)?;
        }
        match (stated, marker(own.get("ifcxparam::baked"))?) {
            (Some(m), Some(composed)) => same("marker", composed, m),
            (Some(_), None) => Err("a marker the composed node does not hold".into()),
            (None, _) => Ok(()),
        }
    }

    /// The effective profile of the case's `bakeProfile` for its definition has the case's digest, whose
    /// preimage is checked against its bytes before.
    fn bake_profile(ctx: &Ctx, case: &Value) -> Result<Outcome, String> {
        // Read before the case can wait, so that one without a digest fails.
        let want = text(case, "digest")?;
        let Some(doc) = ctx.docs.get(text(case, "definition")?) else {
            return Ok(Outcome::NotYet(NotYet::Definition));
        };
        let definition = match crate::definition::Definition::load_with(doc, ctx.docs) {
            Ok(definition) => definition,
            Err(errors) => return super::waits(&errors).map(Outcome::NotYet),
        };
        let requested = representations(Some(member(case, "bakeProfile")?));
        let got =
            definition.bake_profile_digest_at(&requested, cut_height(get(case, "bakeProfile")));
        same("bakeProfileDigest", &got, want)?;
        Ok(Outcome::Pass)
    }

    /// The type node's attributes, then the occurrence's over them, give the composed node;
    /// its `inputsHash` for the pinned definition must be the case's.
    fn inputs(ctx: &Ctx, case: &Value) -> Result<Outcome, String> {
        let pin = text(case, "definition")?;
        let Some(doc) = ctx.docs.get(pin) else {
            return Ok(Outcome::NotYet(NotYet::Definition));
        };
        let doc = parse(doc).map_err(|e| e.to_string())?;
        let mut composed = owned(get(case, "type"));
        composed.extend(owned(get(case, "occurrence")));
        let got = crate::hash::inputs_hash(&doc, &composed).map_err(|e| e.to_string())?;
        same("inputsHash", &got, text(case, "digest")?)?;
        Ok(Outcome::Pass)
    }

    /// A sourceHash case, as [`source_evaluation`].
    fn source(ctx: &Ctx, case: &Value) -> Result<Outcome, String> {
        Ok(match source_evaluation(ctx, case)? {
            Ok(_) => Outcome::Pass,
            Err(outcome) => outcome,
        })
    }

    /// The documents evaluation read, `dependencies`, must be those of the evaluation of the
    /// sourceHash case it names in `source`, which must pass first.
    fn dependencies(ctx: &Ctx, case: &Value) -> Result<Outcome, String> {
        if let Some((k, _)) = (entries(Some(case)).into_iter())
            .find(|(k, _)| !["name", "source", "dependencies"].contains(&k.as_str()))
        {
            return Err(format!("a dependencies case with {k}"));
        }
        let Some(want @ Value::Object(_)) = get(case, "dependencies") else {
            return Err("a dependencies case whose dependencies are not an object".into());
        };
        let name = text(case, "source")?;
        let source = items(get(ctx.file, "sourceHash"))
            .iter()
            .find(|c| string(get(c, "name")) == Some(name))
            .ok_or_else(|| format!("no sourceHash case {name:?}"))?;
        let eval =
            match source_evaluation(ctx, source).map_err(|e| format!("source {name:?}: {e}"))? {
                Ok(eval) => eval,
                Err(outcome) => return Ok(outcome),
            };
        same("dependencies", &canon(&eval.dependencies()), &canon(want))?;
        Ok(Outcome::Pass)
    }

    fn document_key<'a>(ctx: &Ctx, case: &'a Value, pin: &'a str) -> Result<&'a str, String> {
        if get(case, "documentDigest").is_some() {
            let digest = text(case, "documentDigest")?;
            let doc = ctx.docs.get(digest).ok_or("unknown documentDigest")?;
            let root = parse_document(doc).map_err(|_| "invalid document")?;
            if crate::hash::digest(doc.as_bytes()) != digest
                || format!("{}@{}", text(&root, "id")?, text(&root, "version")?) != pin
            {
                return Err("documentDigest does not match definition".into());
            }
            Ok(digest)
        } else {
            Ok(pin)
        }
    }

    fn parse_handedness(v: &Value) -> Result<crate::definition::Handedness, String> {
        match v {
            Value::String(h) if h == "normal" => Ok(crate::definition::Handedness::Normal),
            Value::String(h) if h == "mirrored" => Ok(crate::definition::Handedness::Mirrored),
            other => Err(format!("handedness {other:?} is not normal or mirrored")),
        }
    }

    /// The digest of each `BodyBase` child.
    pub(super) fn parse_base(v: &Value) -> Result<BTreeMap<String, String>, String> {
        let Value::Object(base) = v else {
            return Err("base is not an object".into());
        };
        let digest = |(name, d): (&String, &Value)| match d {
            Value::String(d) => Ok((name.clone(), d.clone())),
            _ => Err("a base that is no digest".to_string()),
        };
        base.iter().map(digest).collect()
    }

    pub(super) fn parse_cuts(v: Option<&Value>) -> Result<Vec<crate::definition::Cut>, String> {
        let Some(v) = v else {
            return Ok(Vec::new());
        };
        let Value::Array(arr) = v else {
            return Err("cuts is not an array".into());
        };
        let mut cuts = Vec::with_capacity(arr.len());
        for entry in arr {
            let child = text(entry, "child")?.to_string();
            let void = text(entry, "void")?.to_string();
            let digest = text(entry, "digest")?.to_string();
            let Some(Value::Array(rows)) = get(entry, "transform") else {
                return Err("cut transform is not a 4x4 array".into());
            };
            if rows.len() != 4 {
                return Err("cut transform is not a 4x4 array".into());
            }
            let mut transform = [[0.0; 4]; 4];
            for (r, row_val) in rows.iter().enumerate() {
                let Value::Array(cols) = row_val else {
                    return Err("cut transform row is not a 4-element array".into());
                };
                if cols.len() != 4 {
                    return Err("cut transform row is not a 4-element array".into());
                }
                for (c, cell) in cols.iter().enumerate() {
                    let Value::Number(n) = cell else {
                        return Err("cut transform element is not a number".into());
                    };
                    if !n.is_finite() {
                        return Err("cut transform element is not finite".into());
                    }
                    transform[r][c] = *n;
                }
            }
            cuts.push(crate::definition::Cut {
                child,
                void,
                digest,
                transform,
            });
        }
        Ok(cuts)
    }

    /// The `cutHeight` of a bake profile.
    fn cut_height(profile: Option<&Value>) -> Option<f64> {
        match get(profile?, "cutHeight") {
            Some(Value::Number(height)) => Some(*height),
            _ => None,
        }
    }

    pub(super) fn case_context(case: &Value) -> Result<crate::definition::Context, String> {
        let generated = get(case, "useSite").is_some();
        let handedness = match get(case, "context") {
            None => crate::definition::Handedness::Normal,
            Some(Value::Object(m)) => match m.get("handedness") {
                None => crate::definition::Handedness::Normal,
                Some(h) => parse_handedness(h)?,
            },
            Some(_) => return Err("case context is not an object".into()),
        };
        let base = match get(case, "base") {
            None => None,
            Some(base) => Some(parse_base(base)?),
        };
        let cuts = parse_cuts(get(case, "cuts"))?;
        // Each other member is a context that is bound, its fields in stored form.
        let mut bound = BTreeMap::new();
        if let Some(Value::Object(m)) = get(case, "context") {
            for (name, fields) in m
                .iter()
                .filter(|(name, _)| *name != "handedness" && *name != "$mirrorX")
            {
                let Value::Object(fields) = fields else {
                    return Err(format!("the context {name} is not an object"));
                };
                bound.insert(name.clone(), fields.clone());
            }
        }
        let preimage = get(case, "preimage");
        let bake = get(case, "bakeProfile").or_else(|| get(preimage?, "bakeProfile"));
        Ok(crate::definition::Context {
            handedness,
            bound,
            cut_height: cut_height(bake),
            generated,
            mirror_x: get(case, "context").and_then(|c| get(c, "$mirrorX"))
                == Some(&Value::Bool(true)),
            base,
            cuts,
        })
    }

    /// A `bodyKey` case evaluated with its `given` values, context and cuts against `preimage`
    /// and `digest`.
    fn body_key(ctx: &Ctx, case: &Value) -> Result<Outcome, String> {
        let pin = text(case, "definition")?;
        let rep = text(case, "representation")?;
        let pre = member(case, "preimage")?;
        let given = member(case, "given")?;
        let eval_ctx = case_context(case)?;
        let key = document_key(ctx, case, pin)?;
        let mut profile = BTreeMap::new();
        profile.insert(
            "representations".to_string(),
            Value::Array(vec![Value::String(rep.to_string())]),
        );
        let bake = Value::Object(profile);
        let eval = match evaluate_case(ctx, key, Some(given), Some(&bake), Some(&eval_ctx))? {
            Ok(eval) => eval,
            Err(why) => return Ok(Outcome::NotYet(why)),
        };
        let got_pre = eval
            .body_key_preimage(rep)
            .ok_or_else(|| format!("no bodyKey for representation {rep:?}"))?;
        let got_digest = eval
            .body_key(rep)
            .ok_or_else(|| format!("no bodyKey for representation {rep:?}"))?;
        same("the preimage", &canon(got_pre), &canon(pre))?;
        same("bodyKey", got_digest, text(case, "digest")?)?;
        Ok(Outcome::Pass)
    }

    /// The definition evaluated with the case's `given` values under the case's bake profile, or
    /// the one its preimage states, must give its preimage, each `use` resolved by its digest; the
    /// evaluation, once preimage and digest match, or the outcome of a case that waits.
    fn source_evaluation(
        ctx: &Ctx,
        case: &Value,
    ) -> Result<Result<crate::definition::Evaluation, Outcome>, String> {
        let pin = text(case, "definition")?;
        let pre = member(case, "preimage")?;
        // Checked first, so a bad vector fails even when the case waits
        // (`spec/hashes-records.md`, sourceHash `context`): an element a `use` produces, which
        // the case marks with `useSite`, has an object context that states handedness, read or
        // not; and any stated handedness is `normal` or `mirrored`.
        let generated = get(case, "useSite").is_some();
        let pre_context = get(pre, "context");
        if generated && !matches!(pre_context, Some(Value::Object(_))) {
            return Err("a useSite case whose preimage context is not an object".into());
        }
        match pre_context.and_then(|c| get(c, "handedness")) {
            None if generated => {
                return Err("a useSite case whose preimage states no handedness".into())
            }
            None => {}
            Some(h) => {
                let _ = parse_handedness(h)?;
            }
        }
        let eval_ctx = case_context(case)?;
        // The preimage states the effective profile of the root definition. A definition below it
        // may declare more of the project's, which the case then states.
        let bake = get(case, "bakeProfile").or(get(pre, "bakeProfile"));
        let key = document_key(ctx, case, pin)?;
        let eval = match evaluate_case(ctx, key, get(case, "given"), bake, Some(&eval_ctx))? {
            Ok(eval) => eval,
            Err(why) => return Ok(Err(Outcome::NotYet(why))),
        };
        let got = eval.source_preimage();
        same("the preimage", &canon(got), &canon(pre))?;
        same("sourceHash", eval.source_hash(), text(case, "digest")?)?;
        if let Some(root) = get(case, "root") {
            let site = text(case, "useSite").map_err(|_| "a root without a useSite")?;
            let context = crate::definition::Context::default();
            let given = get(root, "given");
            let pin = text(root, "definition")?;
            let root = match evaluate_case(ctx, pin, given, bake, Some(&context))? {
                Ok(root) => root,
                Err(why) => return Ok(Err(Outcome::NotYet(why))),
            };
            let mut child = &root;
            for name in site.split('/') {
                let (_, below) = (child.shared_children().get(name))
                    .ok_or(format!("the root generates no child at {site:?}"))?;
                child = below;
            }
            let through = canon(child.source_preimage());
            same("the preimage through the root", &through, &canon(pre))?;
            same(
                "sourceHash through the root",
                child.source_hash(),
                text(case, "digest")?,
            )?;
        }
        Ok(Ok(eval))
    }

    /// Each comparison names a list, two of its cases and `same` or `differ`.
    fn scenario(ctx: &Ctx, compare: &Value) -> Result<Outcome, String> {
        let file = ctx.file;
        if items(Some(compare)).is_empty() {
            return Err("a scenario with nothing to compare".into());
        }
        let mut waits = None;
        for row in items(Some(compare)) {
            let mut row_waits = None;
            let row: Vec<&str> = items(Some(row))
                .iter()
                .filter_map(|v| string(Some(v)))
                .collect();
            let [list, a, b, how] = row[..] else {
                return Err(format!("a comparison {row:?} is not [list, a, b, how]"));
            };
            if list == "scenarios" {
                return Err("a scenario names a scenario".into());
            }
            // Checked before any case runs, so a malformed row fails even while a case waits.
            let same = match how {
                "same" => true,
                "differ" => false,
                _ => return Err(format!("{how:?} is not same or differ")),
            };
            let mut digests = Vec::new();
            for name in [a, b] {
                let case = items(get(file, list))
                    .iter()
                    .find(|c| string(get(c, "id").or_else(|| get(c, "name"))) == Some(name))
                    .ok_or(format!("no {list} case {name:?}"))?;
                match run(ctx, list, case) {
                    Outcome::Pass => {}
                    Outcome::Fail(why) => return Err(format!("{list} {name:?}: {why}")),
                    Outcome::NotYet(why) => row_waits = row_waits.or(Some(why)),
                }
                digests.push(string(get(case, "digest")));
            }
            // A case still waiting has no checked digest to compare; other rows still are.
            if row_waits.is_some() {
                waits = waits.or(row_waits);
                continue;
            }
            let [Some(da), Some(db)] = digests[..] else {
                return Err(format!("{list} {a:?} or {b:?}: no digest"));
            };
            if (da == db) != same {
                return Err(format!("{list} {a:?} and {b:?}: not {how}"));
            }
        }
        Ok(waits.map_or(Outcome::Pass, Outcome::NotYet))
    }
}

mod records {
    //! `Kind::Records`: a `trig` entry must be the reference math library's value, bit for bit.
    //! A worked example's definition, found by its digest, evaluated with its `values` under its
    //! `bakeProfile`, must give its `records` and `partition`; a definition outside the slice
    //! subset waits. With `flex` the values are a flex case's, so an unset material reads its
    //! default URI.

    use super::*;
    use crate::math;

    /// A trig entry's members, typed, and a worked example's.
    const CASE: Shape = Shape::Object(
        &[
            ("id", Shape::Str),
            ("fn", Shape::Str),
            ("x", Shape::Str),
            ("y", Shape::Str),
            ("result", Shape::Str),
            ("name", Shape::Str),
            ("definition", Shape::Any),
            ("digest", Shape::Str),
            ("values", Shape::Any),
            ("bakeProfile", Shape::Any),
            ("records", Shape::Any),
            ("partition", Shape::Any),
            ("elements", Shape::Any),
            ("context", Shape::Any),
            ("outputs", Shape::Any),
            ("carrier", Shape::Any),
            ("flex", Shape::Bool),
        ],
        &[],
    );

    fn curve(case: &Value) -> Result<Outcome, String> {
        use crate::definition::Failure;
        let text = canonical_string(get(case, "document").ok_or("missing document")?)
            .map_err(|e| e.to_string())?;
        let loaded = crate::document::Document::load(&text);
        if let Some(path) = string(get(case, "load")) {
            let errors = loaded.err().ok_or("expected a load error")?;
            return if errors
                .iter()
                .any(|e| e.code == Some("load") && e.path.as_deref() == Some(path))
            {
                Ok(Outcome::Pass)
            } else {
                Err(format!("expected load at {path}, got {errors:?}"))
            };
        }
        let doc = loaded.map_err(|e| format!("{e:?}"))?;
        let eval = doc
            .definition()
            .evaluate(&BTreeMap::new(), &["FootPrint".into(), "Annotation".into()]);
        if let Some(want) = string(get(case, "code")) {
            return match eval {
                Err(Failure::Evaluation { code, path, .. })
                    if code == want && Some(path.as_str()) == string(get(case, "path")) =>
                {
                    Ok(Outcome::Pass)
                }
                _ => Err(format!("expected {want} at the stated path")),
            };
        }
        let eval = eval.map_err(|e| e.to_string())?;
        let bake = eval.bake(&mut NoBooleans).map_err(|e| e.to_string())?;
        let mut children = BTreeMap::new();
        for (name, child) in bake.children() {
            let mut written = String::new();
            child
                .write_attributes(&mut written)
                .map_err(|e| e.to_string())?;
            let attrs = child.to_attributes();
            if written != canon(&Value::Object(attrs.clone())) {
                return Err(format!("attribute bytes of {name}"));
            }
            children.insert(
                name.clone(),
                attrs
                    .get("usd::usdgeom::basiscurves")
                    .ok_or("missing curves")?
                    .clone(),
            );
        }
        if let Some(samples) = get(case, "samples") {
            let run = children
                .get("FootPrint@PLAN_VIEW.door-swing.projection")
                .ok_or("missing swing")?;
            let points = items(get(run, "points"));
            let count = Value::Number(points.len() as f64);
            if get(run, "curveVertexCounts") != Some(&Value::Array(vec![count.clone()]))
                || points.is_empty()
                || *samples
                    != Value::Array(vec![
                        count,
                        points[0].clone(),
                        points[points.len() - 1].clone(),
                    ])
            {
                return Err("unexpected arc length or endpoints".into());
            }
            return Ok(Outcome::Pass);
        }
        for (key, got) in [
            ("records", eval.records()),
            ("partition", eval.partition().clone()),
            ("baked", Value::Object(children)),
        ] {
            if get(case, key) != Some(&got) {
                return Err(format!("unexpected {key}: {}", canon(&got)));
            }
        }
        Ok(Outcome::Pass)
    }

    pub(super) fn run(ctx: &Ctx, list: &str, case: &Value) -> Outcome {
        if list == "curves" {
            return curve(case).unwrap_or_else(Outcome::Fail);
        }
        if let Err(why) = super::check(case, CASE, "case") {
            return Outcome::Fail(why);
        }
        let trig = ["fn", "x", "y", "result"];
        if list == "examples" {
            return match trig.iter().find(|k| get(case, k).is_some()) {
                Some(k) => Outcome::Fail(format!("a worked example with the trig member {k}")),
                None => example(ctx, case).unwrap_or_else(Outcome::Fail),
            };
        }
        let Some(f) = string(get(case, "fn")) else {
            return Outcome::Fail("a trig entry without fn".into());
        };
        let num = |k: &str| -> Result<f64, String> {
            let s = string(get(case, k)).ok_or(format!("no {k}"))?;
            s.parse().map_err(|_| format!("{k} {s:?} is not a number"))
        };
        let unary = |g: fn(f64) -> f64| match get(case, "y") {
            Some(_) => Err(format!("{f} takes no y")),
            None => num("x").map(g),
        };
        let got = match f {
            "sin" => unary(math::sin),
            "cos" => unary(math::cos),
            "tan" => unary(math::tan),
            "atan2" => num("y").and_then(|y| Ok(math::atan2(y, num("x")?))),
            _ => Err(format!("no function {f:?}")),
        };
        match (got, num("result")) {
            (Ok(got), Ok(want)) if got.to_bits() == want.to_bits() => Outcome::Pass,
            (Ok(got), Ok(want)) => Outcome::Fail(format!("{f} gives {got:?}, not {want:?}")),
            (Err(why), _) | (_, Err(why)) => Outcome::Fail(why),
        }
    }

    fn example(ctx: &Ctx, case: &Value) -> Result<Outcome, String> {
        let digest = string(get(case, "digest")).ok_or("no digest")?;
        let root = super::hashes::case_context(case)?;
        let flex = get(case, "flex") == Some(&Value::Bool(true));
        let eval = match evaluate_case(
            ctx,
            digest,
            get(case, "values"),
            get(case, "bakeProfile"),
            (!flex).then_some(&root),
        )? {
            Ok(eval) => eval,
            Err(why) => return Ok(Outcome::NotYet(why)),
        };
        for (what, got) in [
            ("records", &eval.records()),
            ("partition", eval.partition()),
        ] {
            let want = canon(get(case, what).ok_or(format!("no {what}"))?);
            if canon(got) != want {
                return Err(format!("{what} are {}, not {want}", canon(got)));
            }
        }
        let want = get(case, "elements").map(canon);
        let got = elements(&eval).as_ref().map(canon);
        if got != want {
            return Err(format!("elements are {got:?}, not {want:?}"));
        }
        let want = get(case, "outputs").map(canon);
        let got = eval.outputs().map(canon);
        if got != want {
            return Err(format!("outputs are {got:?}, not {want:?}"));
        }
        Ok(Outcome::Pass)
    }

    /// The child of each `element` op by its name, as an example states it: its class, its material, the
    /// frames that place it, its records and their partition, its properties and its attributes, and
    /// the elements in it.
    fn elements(eval: &crate::definition::Evaluation) -> Option<Value> {
        let of = |(site, (frames, child)): (&String, &(_, crate::definition::Evaluation))| {
            let element = child.element()?;
            let frames: &crate::definition::Frames = frames;
            let mut fields = BTreeMap::from([
                ("class".to_string(), Value::String(element.class.clone())),
                ("frames".to_string(), frames.placing()),
                ("records".to_string(), child.records()),
                ("partition".to_string(), child.partition().clone()),
                (
                    "properties".to_string(),
                    Value::Object(child.properties().clone()),
                ),
            ]);
            for (name, v) in [
                ("material", element.material.clone()),
                ("ifc", child.ifc()),
                ("elements", elements(child)),
            ] {
                fields.extend(v.map(|v| (name.to_string(), v)));
            }
            Some((site.clone(), Value::Object(fields)))
        };
        let found: BTreeMap<String, Value> = eval.shared_children().iter().filter_map(of).collect();
        (!found.is_empty()).then_some(Value::Object(found))
    }
}

mod identity {
    //! `Kind::Identity`: a `cases` case's `parentPath` and `steps` must give its use site, child
    //! name, path preimage, path and GlobalId, its path taken in the file's `namespace`; an
    //! `errors` case's address must be refused for the key its `error` names; a `globalIds`
    //! case's `path` must give its GlobalId.

    use super::*;
    use crate::identity::{global_id, path_name, GeneratedChild, IdentityError, Step};

    const STEPS: Shape = Shape::List(&Shape::Object(
        &[("op", Shape::Str), ("keys", NAMES)],
        &["op", "keys"],
    ));
    const CASE: Shape = Shape::Object(
        &[
            ("name", Shape::Str),
            ("parentPath", Shape::Str),
            ("steps", STEPS),
            ("useSite", Shape::Str),
            ("childName", Shape::Str),
            ("preimage", Shape::Str),
            ("path", Shape::Str),
            ("globalId", Shape::Str),
        ],
        &[
            "name",
            "parentPath",
            "steps",
            "useSite",
            "childName",
            "preimage",
            "path",
            "globalId",
        ],
    );
    const ERROR: Shape = Shape::Object(
        &[
            ("name", Shape::Str),
            ("parentPath", Shape::Str),
            ("steps", STEPS),
            ("error", Shape::Str),
        ],
        &["name", "parentPath", "steps", "error"],
    );
    const GLOBAL_ID: Shape = Shape::Object(
        &[("path", Shape::Str), ("globalId", Shape::Str)],
        &["path", "globalId"],
    );
    /// The identity namespace, as `cases` state it; the unit tests of `hash` derive it.
    const NAMESPACE: [(&str, &str); 3] = [
        ("url", "6ba7b811-9dad-11d1-80b4-00c04fd430c8"),
        ("name", "urn:ifcx-param:identity:1"),
        ("uuid", "6694cf7f-4e93-5e1a-b699-8a6a365d411b"),
    ];

    pub(super) fn run(x: &Ctx, list: &str, case: &Value) -> Outcome {
        let checked = match list {
            "cases" => address(x.file, case),
            "errors" => refused(case),
            _ => path(case),
        };
        checked.map_or_else(Outcome::Fail, |()| Outcome::Pass)
    }

    fn child(case: &Value) -> Result<Result<GeneratedChild, IdentityError>, String> {
        let steps = items(get(case, "steps"))
            .iter()
            .map(|s| {
                let keys = items(get(s, "keys")).iter();
                Ok(Step {
                    op: text(s, "op")?.to_string(),
                    keys: keys
                        .filter_map(|k| string(Some(k)).map(str::to_string))
                        .collect(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(GeneratedChild::new(text(case, "parentPath")?, &steps))
    }

    fn address(file: &Value, case: &Value) -> Result<(), String> {
        let namespace = get(file, "namespace").ok_or("no namespace")?;
        for (member, v) in NAMESPACE {
            same(member, v, text(namespace, member)?)?;
        }
        check(case, CASE, "case")?;
        let got = child(case)?.map_err(|e| e.to_string())?;
        let name = path_name(text(case, "parentPath")?, &got.use_site);
        same("useSite", &got.use_site, text(case, "useSite")?)?;
        same("childName", &got.child_name, text(case, "childName")?)?;
        same("preimage", &name, text(case, "preimage")?)?;
        same("path", &got.path, text(case, "path")?)?;
        same("globalId", &got.global_id, text(case, "globalId")?)
    }

    fn refused(case: &Value) -> Result<(), String> {
        check(case, ERROR, "case")?;
        match child(case)? {
            Ok(got) => Err(format!("gives {}, expected an error", got.use_site)),
            Err(IdentityError::MalformedKey(key)) => {
                let got = format!("key {}", canon(&Value::String(key)));
                same("error", &got, text(case, "error")?)
            }
            Err(e) => Err(format!("{e}, expected a malformed key")),
        }
    }

    fn path(case: &Value) -> Result<(), String> {
        check(case, GLOBAL_ID, "case")?;
        let got = global_id(text(case, "path")?).ok_or("path is not a UUID")?;
        same("globalId", &got, text(case, "globalId")?)
    }
}

mod limits {
    //! `Kind::Limits`: a case runs where this crate decides it, every expression in the case's
    //! `scope`. An expression case expected to pass lowers, types and evaluates, with every
    //! `lookup` charged to one meter of the file's `limitLookup`, and so does one expecting a
    //! `limitString` or `limitLookup` evaluation error. A load case of `limitAstDepth`,
    //! `limitPow`, `limitDigits`, `limitUnitNames` or `limitExponent` lowers and types; the raw
    //! `limitJsonDepth` case past the limit is parsed as a document. Any other error case waits,
    //! since this crate gives other codes or none; an evaluation or validation case must still
    //! lower and type, and a `typing` case that does not lower or a type left pending fails.
    //! A load case whose own `scope` fails to declare waits too, and any other case then fails,
    //! since it can never evaluate. The curve budget cases evaluate the plan. Other document
    //! cases load only, with source documents counted again in canonical form. A case that
    //! expects an evaluation error there waits. A case's `part` says which number of the limit its `count` is, and changes no
    //! outcome.

    use super::*;

    const CASE: Shape = Shape::Object(
        &[
            ("id", Shape::Str),
            ("code", Shape::Str),
            ("part", Shape::Str),
            ("count", Shape::Any),
            ("text", Shape::Str),
            ("value", Shape::Any),
            ("scope", expressions::SCOPE),
            ("document", Shape::Any),
            ("bundle", Shape::Any),
            ("canonical", Shape::Bool),
            ("typing", Shape::Bool),
            ("outcome", Shape::Any),
        ],
        &["id", "code", "count", "outcome"],
    );

    const OUTCOME: Shape = Shape::Object(&[("kind", Shape::Str), ("code", Shape::Str)], &["kind"]);

    /// What a case expects.
    enum Want<'a> {
        Ok,
        /// A load error with this code, or with any code but the case's own.
        Load(Option<&'a str>),
        /// An error of this kind, evaluation or validation, with this code.
        Error(&'a str, Option<&'a str>),
    }

    impl<'a> Want<'a> {
        /// The code a load outcome names.
        fn load_code(&self) -> Option<&'a str> {
            match self {
                Want::Load(code) => *code,
                _ => None,
            }
        }
    }

    pub(super) fn run(file: &Value, case: &Value) -> Outcome {
        let scope =
            get(file, "scope").map_or(Ok(()), |s| check(s, expressions::SCOPE, "file scope"));
        if let Err(e) = scope.and_then(|()| check(case, CASE, "case")) {
            return Outcome::Fail(e);
        }
        if get(case, "text").is_some() && get(case, "value").is_some() {
            return Outcome::Fail("a case with both text and value".into());
        }
        let own = string(get(case, "code")).unwrap_or_default();
        let want = match get(case, "outcome") {
            Some(Value::String(s)) if s == "ok" => Want::Ok,
            Some(o @ Value::Object(_)) => {
                if let Err(e) = check(o, OUTCOME, "case.outcome") {
                    return Outcome::Fail(e);
                }
                match string(get(o, "kind")) {
                    Some("load") => Want::Load(string(get(o, "code"))),
                    Some(kind @ ("evaluation" | "validation")) => {
                        Want::Error(kind, string(get(o, "code")))
                    }
                    other => return Outcome::Fail(format!("an outcome of kind {other:?}")),
                }
            }
            _ => return Outcome::Fail("an outcome that is neither \"ok\" nor an object".into()),
        };
        let typing = get(case, "typing") == Some(&Value::Bool(true));
        let expression = get(case, "text").or_else(|| get(case, "value"));
        if matches!(own, "limitOutput" | "limitRecordText" | "limitListBytes")
            && get(case, "document").is_some()
        {
            return curve_budget(case, want);
        }
        let verdict = match (own, expression, &want) {
            // Every expression case expected to pass is evaluated.
            (_, Some(_), Want::Ok) => verdict(file, case, typing, true),
            (
                "limitAstDepth" | "limitPow" | "limitDigits" | "limitUnitNames" | "limitExponent"
                | "limitListLength",
                Some(_),
                Want::Load(_),
            ) => match verdict(file, case, typing, false) {
                Verdict::ScopeFails(_) => return Outcome::NotYet(NotYet::Limit),
                v => v,
            },
            ("limitJsonDepth", None, Want::Load(Some(_))) if get(case, "canonical").is_none() => {
                match document_text(case).map(|text| parse_document(&text)) {
                    Ok(Ok(_)) => Verdict::Accepted,
                    Ok(Err(e)) => Verdict::Load(e.registry_code()),
                    Err(fail) => return fail,
                }
            }
            // A document case is checked at load only; one that expects an evaluation or
            // validation error needs an instance to evaluate.
            (_, None, Want::Error(..)) => return Outcome::NotYet(NotYet::Limit),
            (_, None, want) => match document(case, own, want.load_code().unwrap_or(own)) {
                Ok(v) => v,
                Err(waits) => return waits,
            },
            ("limitString" | "limitLookup", Some(_), Want::Error("evaluation", _)) => {
                verdict(file, case, typing, true)
            }
            // An error this crate does not raise: the decidable part first, the expression must
            // lower and type.
            (_, Some(_), Want::Load(_) | Want::Error(..)) => {
                match (verdict(file, case, typing, false), &want) {
                    (Verdict::Accepted, _) | (Verdict::ScopeFails(_), Want::Load(_)) => {
                        return Outcome::NotYet(NotYet::Limit)
                    }
                    (v, _) => v,
                }
            }
        };
        let problem = match (want, verdict) {
            (_, Verdict::Broken(e)) => Some(e),
            (_, Verdict::ScopeFails(e)) => Some(format!("its scope fails: {e}")),
            (Want::Ok, Verdict::Accepted) => None,
            (Want::Ok, Verdict::Load(code)) => {
                Some(format!("a load error ({code}), expected none"))
            }
            (Want::Load(_), Verdict::Accepted) => Some("accepted, expected a load error".into()),
            (Want::Load(Some(want)), Verdict::Load(got)) => {
                (want != got).then(|| format!("registry code {got:?}, expected {want:?}"))
            }
            (Want::Load(None), Verdict::Load(got)) => {
                (got == own).then(|| format!("registry code {got:?}, expected any other"))
            }
            (Want::Ok, Verdict::Raised(e)) => Some(format!("{e}, expected no error")),
            (Want::Load(_), Verdict::Raised(e)) => Some(format!("{e}, expected a load error")),
            (Want::Error(kind, _), Verdict::Accepted) => {
                Some(format!("evaluates, expected a {kind} error"))
            }
            (Want::Error(kind, _), Verdict::Load(code)) => {
                Some(format!("a load error ({code}), expected a {kind} error"))
            }
            (Want::Error(kind, want), Verdict::Raised(e)) => {
                let code = e.code.registry_code();
                let matched = kind == "evaluation"
                    && e.code != EvalErrorCode::Unsupported
                    && want.is_none_or(|w| w == code);
                (!matched).then(|| format!("{e}, expected a {kind} error {want:?}"))
            }
        };
        problem.map_or(Outcome::Pass, Outcome::Fail)
    }

    /// The verdict on an expression: lowered and typed, and evaluated where the case asks.
    enum Verdict {
        /// Lowered and typed, and when evaluated, a value.
        Accepted,
        /// Evaluated to this error.
        Raised(EvalError),
        /// A load error, with its registry code.
        Load(&'static str),
        /// A declaration in the case's own `scope` failed, with the first failure.
        ScopeFails(String),
        /// A case that breaks the format: a type left pending, or a `typing` case whose error
        /// lowering finds.
        Broken(String),
    }

    // List expressions charge before a curve record charges its text and points in step 6.
    // Also check the actual baked count for the successful output boundary.
    fn curve_budget(case: &Value, want: Want<'_>) -> Outcome {
        let text = match document_text(case) {
            Ok(text) => text,
            Err(failure) => return failure,
        };
        let doc = match crate::document::Document::load(&text) {
            Ok(doc) => doc,
            Err(e) => return Outcome::Fail(format!("curve budget failed at load: {e:?}")),
        };
        let got = doc
            .definition()
            .evaluate(&BTreeMap::new(), &["FootPrint".into()]);
        match (got, want) {
            (Ok(evaluation), Want::Ok) if string(get(case, "code")) == Some("limitOutput") => {
                let baked = match evaluation.bake(&mut NoBooleans) {
                    Ok(baked) => baked,
                    Err(e) => return Outcome::Fail(format!("curve bake: {e}")),
                };
                let count: usize = baked.children().values().map(|c| c.mesh.points.len()).sum();
                if get(case, "count") == Some(&Value::Number(count as f64)) {
                    Outcome::Pass
                } else {
                    Outcome::Fail(format!("unexpected baked point count: {count}"))
                }
            }
            (Ok(_), Want::Ok) => Outcome::Pass,
            (
                Err(crate::definition::Failure::Limit { code }),
                Want::Error("evaluation", Some(expected)),
            ) if code == expected => Outcome::Pass,
            (Err(e), _) => Outcome::Fail(format!("unexpected curve error: {e}")),
            _ => Outcome::Fail("expected a curve budget error".into()),
        }
    }

    /// Whether a case's document is a data package.
    fn is_package(case: &Value) -> bool {
        get(case, "document").and_then(|d| string(get(d, "kind"))) == Some("package")
    }

    /// Loads a document case as a tool loads a definition document in either form, or a data
    /// package by itself, at load only
    /// (an "ok" case is not evaluated): accepted, or a load error. Its code is the case's `own`
    /// when that limit tripped and the outcome names another `code`, else `code` (the
    /// outcome's, else `own`) when one of the errors has it, else the first error's. A document
    /// that also holds a construct this crate does not load waits unless that settles the
    /// code, and so does one whose uses name other definitions.
    fn document(case: &Value, own: &str, code: &str) -> Result<Verdict, Outcome> {
        let text = document_text(case)?;
        // The bundle resolves each pin; its digests are all zeros, step 2 being outside these.
        let resolve = bundle_resolver(get(case, "bundle"));
        let loaded = if is_package(case) {
            let package = crate::definition::Package::load(&text).map(drop);
            package.map_err(|e| e.map(crate::document::Diagnostic::load))
        } else {
            crate::document::Document::load_with(&text, &resolve).map(drop)
        };
        let Err(diagnostics) = loaded else {
            return Ok(Verdict::Accepted);
        };
        let codes: Vec<&'static str> = diagnostics
            .iter()
            .filter(|d| d.kind.is_some())
            .map(|d| d.code.unwrap_or("load"))
            .collect();
        // The case's own limit tripping where the outcome names another code is the verdict,
        // so it fails rather than hiding behind the code the outcome names.
        let pick = |want: &str| codes.iter().find(|c| **c == want).copied();
        if let Some(found) = (code != own)
            .then(|| pick(own))
            .flatten()
            .or_else(|| pick(code))
        {
            return Ok(Verdict::Load(found));
        }
        if diagnostics.iter().any(|d| d.kind.is_none()) {
            return Err(Outcome::NotYet(NotYet::Subset));
        }
        Ok(Verdict::Load(codes.first().copied().unwrap_or("load")))
    }

    /// The file's `limitLookup`; a file that does not test it meters nothing.
    fn lookup_units(file: &Value) -> Result<u64, String> {
        match get(file, "limits").and_then(|l| get(l, "limitLookup")) {
            None => Ok(u64::MAX),
            Some(Value::Number(n)) if *n >= 0.0 && n.fract() == 0.0 => Ok(*n as u64),
            Some(v) => Err(format!("limitLookup of {}", canon(v))),
        }
    }

    /// Lowers and types a case's expression as the `Expressions` runner does, in the case's
    /// `scope`, and with `evaluate` evaluates it too, its lookups charged to one meter of the
    /// file's `limitLookup`. A `typing` case that fails to lower is broken.
    fn verdict(file: &Value, case: &Value, typing: bool, evaluate: bool) -> Verdict {
        let units = match evaluate.then(|| lookup_units(file)).transpose() {
            Ok(units) => units,
            Err(e) => return Verdict::Broken(e),
        };
        match expressions::load(file, case, units) {
            expressions::Loaded::Typed(_, Some(Err(e))) => Verdict::Raised(e),
            expressions::Loaded::Typed(..) => Verdict::Accepted,
            expressions::Loaded::LoadError(e, _) if typing => {
                Verdict::Broken(format!("a typing case that fails to lower: {e}"))
            }
            expressions::Loaded::LoadError(_, code) | expressions::Loaded::TypeError(_, code) => {
                Verdict::Load(code.unwrap_or("load"))
            }
            expressions::Loaded::DeclarationError(first, ..) => Verdict::ScopeFails(first),
            expressions::Loaded::Broken(e) => Verdict::Broken(e),
        }
    }
}

mod file_limits {
    //! `Kind::FileLimits`: a case's `instances` evaluate and bake through one
    //! [`FileRun`], under the spec's per-file limits, which the file's `limits` states, with
    //! those the case lowers. Each result, in evaluation order, and what stopped the run must be
    //! what `expect` states.

    use super::*;
    use crate::carrier::NodeFailure;
    use crate::definition::{
        Bake, BakeError, Context, Failure, FileLimit, FileLimits, FileRun, Given, Instance,
        InstanceFailure,
    };

    const INSTANCE: Shape = Shape::Object(
        &[
            ("path", Shape::Str),
            ("definition", Shape::Str),
            ("values", Shape::Map(&Shape::Any)),
        ],
        &["path", "definition"],
    );
    const RESULT: Shape = Shape::Object(
        &[
            ("path", Shape::Str),
            ("status", Shape::Str),
            ("code", Shape::Str),
            ("slot", Shape::Str),
            ("vertices", Shape::Any),
        ],
        &["path", "status"],
    );
    const STOPPED: Shape = Shape::Object(
        &[("limit", Shape::Str), ("path", Shape::Str)],
        &["limit", "path"],
    );
    const CASE: Shape = Shape::Object(
        &[
            ("id", Shape::Str),
            ("limits", Shape::Map(&Shape::Any)),
            ("instances", Shape::List(&INSTANCE)),
            (
                "expect",
                Shape::Object(
                    &[("instances", Shape::List(&RESULT)), ("stopped", STOPPED)],
                    &["instances"],
                ),
            ),
        ],
        &["id", "instances", "expect"],
    );

    pub(super) fn run(file: &Value, case: &Value) -> Result<Outcome, String> {
        check(case, CASE, "case")?;
        let mut limits = FileLimits::default();
        let stated = limits;
        lower(&mut limits, get(file, "limits"))?;
        if limits != stated {
            return Err(format!("the file's limits are not {stated:?}"));
        }
        lower(&mut limits, get(case, "limits"))?;
        let sources = ["definitions", "packages"].map(|list| bundle_resolver(get(file, list)));
        let resolve = |pin: &str, digest: &str| sources.iter().find_map(|r| r(pin, digest));
        let mut definitions = BTreeMap::new();
        let mut given = Vec::new();
        for instance in items(get(case, "instances")) {
            let pin = text(instance, "definition")?;
            let source = resolve(pin, "").ok_or(format!("no definition {pin}"))?;
            let document = crate::document::Document::load_with(&source, &resolve)
                .map_err(|e| format!("{pin} does not load: {e:?}"))?;
            definitions.insert(pin, document);
            given.push((text(instance, "path")?, pin, owned(get(instance, "values"))));
        }
        let context = Context::default();
        let instances = given
            .iter()
            .map(|(path, pin, values)| Instance {
                path,
                definition: definitions[pin].definition(),
                given: Given::Values(values, &context),
            })
            .collect();
        let mut run = FileRun::new(limits);
        let results = run
            .evaluate(instances, &[], &resolve, &mut NoBooleans)
            .map(|(path, result)| {
                let mut out = BTreeMap::from([("path".to_string(), Value::String(path.into()))]);
                out.extend(status(result.map(|(_, bake)| bake))?);
                Ok(Value::Object(out))
            })
            .collect::<Result<_, String>>()?;
        let mut got = BTreeMap::from([("instances".to_string(), Value::Array(results))]);
        if let Some(stop) = run.stopped() {
            let limit = match stop.limit {
                FileLimit::Instances => "instances",
                FileLimit::Vertices => "vertices",
                FileLimit::Cost => "cost",
                FileLimit::Lookup => "lookup",
                FileLimit::ValueBytes => "values",
                FileLimit::CutWork => "cutWork",
            };
            let path = stop.path.clone().unwrap_or_default();
            let stop = [("limit", limit.to_string()), ("path", path)];
            let stop = stop.map(|(k, v)| (k.to_string(), Value::String(v)));
            got.insert("stopped".into(), Value::Object(stop.into()));
        }
        let want = get(case, "expect").map(canon).unwrap_or_default();
        same("the result", &canon(&Value::Object(got)), &want).map(|()| Outcome::Pass)
    }

    /// Sets each limit `given` states.
    fn lower(limits: &mut FileLimits, given: Option<&Value>) -> Result<(), String> {
        for (name, n) in entries(given) {
            let limit = match name.as_str() {
                "instances" => &mut limits.instances,
                "vertices" => &mut limits.vertices,
                "cost" => &mut limits.cost,
                "lookup" => &mut limits.lookup,
                "values" => &mut limits.value_bytes,
                "cutWork" => &mut limits.cut_work,
                _ => return Err(format!("no per-file limit {name:?}")),
            };
            *limit = match n {
                Value::Number(n) if *n >= 0.0 && n.fract() == 0.0 => *n as u64,
                _ => return Err(format!("a limit of {}", canon(n))),
            };
        }
        Ok(())
    }

    /// An instance's `status`, with its `vertices`, or its `code` and the `slot` a charge names.
    fn status(result: Result<Bake, InstanceFailure>) -> Result<Vec<(String, Value)>, String> {
        let text = |s: &str| Value::String(s.into());
        let slot = match &result {
            Err(InstanceFailure::Evaluation(NodeFailure::Evaluation(Failure::Charge {
                key: Some(key),
                ..
            }))) => Some(("slot", text(key))),
            _ => None,
        };
        let (status, member) = match result {
            Ok(bake) => {
                let n = Value::Number(vertices(&bake) as f64);
                ("evaluated", Some(("vertices", n)))
            }
            Err(InstanceFailure::Stopped) => ("pending", None),
            Err(InstanceFailure::Evaluation(NodeFailure::Evaluation(
                Failure::Check(_) | Failure::CheckError { .. },
            ))) => ("failed", None),
            Err(InstanceFailure::Evaluation(NodeFailure::Evaluation(
                Failure::Limit { code }
                | Failure::Charge { code, .. }
                | Failure::Evaluation { code, .. },
            ))) => ("failed", Some(("code", text(code)))),
            Err(InstanceFailure::Bake(BakeError::LimitOutput)) => {
                ("failed", Some(("code", text("limitOutput"))))
            }
            Err(e) => return Err(format!("an instance gives {e}")),
        };
        let members = [Some(("status", text(status))), member, slot];
        let members = members.into_iter().flatten();
        Ok(members.map(|(k, v)| (k.to_string(), v)).collect())
    }

    /// The points of an instance's meshes, those of its generated children included.
    fn vertices(bake: &Bake) -> usize {
        let own = bake.children().values().map(|c| c.mesh.points.len());
        own.sum::<usize>() + bake.shared_children().values().map(vertices).sum::<usize>()
    }
}

mod load {
    //! `Kind::Load`: a case's canonical `document` must fail to load against the file pins with exactly the `expect`
    //! diagnostics, in order: each `{kind: "load", code, path}`, the path a field path of the
    //! document (`#` and a pointer), `total` of them in all where the report is cut. The
    //! case's `bundle` resolves the definitions its uses name and the lookup packages its tables
    //! pin. A `document` that is a data package loads by itself and, when the case names a
    //! `definition` of the bundle, is checked as a catalog package of it. A document that also holds a member
    //! this crate does not evaluate waits, since load errors inside that member go unreported.

    use super::*;
    use crate::definition::{Definition, LoadError, LoadErrors, Package, Resolve};

    const DIAGNOSTIC: Shape = Shape::Object(
        &[
            ("kind", Shape::Str),
            ("code", Shape::Str),
            ("path", Shape::Str),
        ],
        &["kind", "code", "path"],
    );
    const CASE: Shape = Shape::Object(
        &[
            ("id", Shape::Str),
            ("section", Shape::Str),
            ("note", Shape::Str),
            ("document", Shape::Any),
            ("bundle", Shape::Any),
            ("definition", Shape::Str),
            ("expect", Shape::List(&DIAGNOSTIC)),
            ("total", Shape::Any),
        ],
        &["id", "section", "document", "expect"],
    );

    /// Loads a case's data package by itself and, when `definition` names one of the bundle,
    /// against it. A bundle that does not hold a definition that loads breaks the case.
    fn package(
        text: &str,
        definition: Option<&str>,
        bundle: &Bundle<'_>,
    ) -> Result<Result<(), LoadErrors>, String> {
        let definition = match definition {
            None => None,
            Some(pin) => {
                let text = bundle
                    .resolve(pin, "")
                    .ok_or(format!("no {pin} in bundle"))?;
                let loaded = Definition::load_with(&text, bundle);
                Some(loaded.map_err(|e| format!("{pin} does not load: {e:?}"))?)
            }
        };
        Ok(Package::load(text).and_then(|p| match &definition {
            None => Ok(()),
            Some(d) => p.check(d).map(drop),
        }))
    }

    pub(super) fn run(file: &Value, case: &Value) -> Outcome {
        if let Err(e) = check(case, CASE, "case") {
            return Outcome::Fail(e);
        }
        let bundle = match Bundle::of(file) {
            Ok(b) => b,
            Err(e) => return Outcome::Fail(e),
        };
        let expect = items(get(case, "expect"));
        let want: Vec<String> = expect
            .iter()
            .map(|d| {
                let s = |k| string(get(d, k)).unwrap_or_default();
                format!("{} {} {}", s("kind"), s("code"), s("path"))
            })
            .collect();
        if want.is_empty() {
            return Outcome::Fail("an empty expect: a load case fails to load".into());
        }
        // Checked before loading, so a malformed vector fails rather than waits.
        if let Some(d) = expect
            .iter()
            .find(|d| string(get(d, "kind")) != Some("load"))
        {
            return Outcome::Fail(format!("{d:?}: a load case expects load diagnostics only"));
        }
        let total = match get(case, "total") {
            None => want.len(),
            Some(Value::Number(n))
                if n.fract() == 0.0 && (1_001.0..=9_007_199_254_740_991.0).contains(n) =>
            {
                *n as usize
            }
            Some(v) => return Outcome::Fail(format!("{v:?}: total is an integer above 1,000")),
        };
        let text = match document_text(case) {
            Ok(t) => t,
            Err(fail) => return fail,
        };
        let bundle = Bundle {
            definitions: get(case, "bundle"),
            ..bundle
        };
        let kind = get(case, "document").and_then(|d| string(get(d, "kind")));
        let loaded = match (kind, string(get(case, "definition"))) {
            (Some("package"), definition) => match package(&text, definition, &bundle) {
                Ok(loaded) => loaded,
                Err(e) => return Outcome::Fail(e),
            },
            (_, None) => Definition::load_with(&text, &bundle).map(drop),
            (_, Some(_)) => {
                return Outcome::Fail("definition is for a case whose document is a package".into())
            }
        };
        let errors = match loaded {
            Ok(()) => return Outcome::Fail(format!("loads, expected {want:?}")),
            Err(errors) => errors,
        };
        let mut got = Vec::new();
        for e in &errors {
            match e {
                LoadError::Invalid { code, path, .. } => got.push(format!("load {code} #{path}")),
                LoadError::Unsupported { .. } | LoadError::Pending { .. } => {
                    return Outcome::NotYet(NotYet::Subset)
                }
            }
        }
        if got != want {
            Outcome::Fail(format!("got {got:?}, expected {want:?}"))
        } else if errors.total() != total {
            let got = errors.total();
            Outcome::Fail(format!("{got} errors in all, expected {total}"))
        } else {
            Outcome::Pass
        }
    }
}

#[cfg(test)]
mod tests {
    use super::deeper_than;

    /// The cases where a bracket count and a JSON parser could part ways, each as
    /// `spec/tools/supplied-meshes.mjs` counts it.
    #[test]
    fn the_depth_scan() {
        let open = "[".repeat(601);
        let deeper = |prefix: &str| deeper_than(&format!("{prefix}{open}"), 600);
        assert!(!deeper_than(&"[".repeat(600), 600));
        // Not JSON.
        assert!(deeper("x"));
        // Below zero first: the count reaches 600.
        assert!(!deeper("]"));
        // An escaped backslash before the closing quote: the string ends.
        assert!(deeper(r#""a\\""#));
        // A backslash outside a string escapes nothing: the quote opens a string.
        assert!(!deeper(r#"\""#));
        // A character of several bytes after a backslash in a string: the string still ends.
        assert!(deeper("\"\\é\""));
        assert!(deeper("\"\\😀\""));
        // An escaped quote leaves the string open.
        assert!(!deeper(r#""\""#));
        // Brackets inside a string do not count.
        assert!(!deeper_than(&format!("\"{open}\""), 600));
    }
}
