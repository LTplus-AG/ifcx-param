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
//! decidable (an expression whose type lowering and typing decide but whose value needs the
//! evaluator) has its decidable part checked first, and fails if that part is wrong.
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

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::expr::{
    input_literal, lower, to_text, typecheck, Column, ErrorCode, Lit, NameKind, Node, Scope, Table,
    Type, TypeEnv,
};
use crate::jcs::{canonical_string, parse, Value};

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
}

/// What a case that this crate cannot decide yet waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum NotYet {
    /// Evaluating an expression: a value lowering does not decide, or an evaluation error.
    Evaluator,
    /// Value resolution and the evaluation of an instance.
    Resolution,
    /// Generated identity: UUIDv5 paths and IFC GlobalIds.
    Identity,
    /// Frames and placements.
    Frames,
    /// Mesh generation.
    Geometry,
}

impl fmt::Display for NotYet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Evaluator => "needs evaluator",
            Self::Resolution => "needs value resolution",
            Self::Identity => "needs generated identity",
            Self::Frames => "needs frames",
            Self::Geometry => "needs geometry",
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
    /// The case's `id`, or its `name`, or its member and index (`round6[3]`) when it has neither.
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
    let file = parse(source).map_err(|e| e.to_string())?;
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
        let Some(Value::Array(cases)) = top.get(list) else {
            return Err(format!("{list:?} is missing or not an array"));
        };
        for (i, case) in cases.iter().enumerate() {
            if !matches!(case, Value::Object(_)) {
                return Err(format!("{list}[{i}] is not an object"));
            }
            let id = match get(case, "id").or_else(|| get(case, "name")) {
                None => format!("{list}[{i}]"),
                Some(Value::String(s)) => s.clone(),
                Some(_) => return Err(format!("{list}[{i}]: an id or name that is not a string")),
            };
            if !ids.insert(id.clone()) {
                return Err(format!("{list}[{i}]: duplicate case id {id:?}"));
            }
            let outcome = match layout.cases {
                Cases::Run(check) => check(&file, case),
                Cases::NotYet(why) => Outcome::NotYet(why),
            };
            report.cases.push(CaseResult { id, outcome });
        }
    }
    Ok(report)
}

/// A kind's top-level members, its case lists and its other members, and what becomes of its
/// cases.
struct Layout {
    lists: &'static [&'static str],
    other: &'static [&'static str],
    cases: Cases,
}

/// How a kind's cases run: by a checker taking the file and the case, or not yet.
enum Cases {
    Run(fn(&Value, &Value) -> Outcome),
    NotYet(NotYet),
}

fn layout(kind: Kind) -> Layout {
    let (lists, other, cases): (&[_], &[_], _) = match kind {
        Kind::Lowering => (
            &["cases"],
            &["description", "scope", "hosts"],
            Cases::Run(lowering::run),
        ),
        Kind::Expressions => (
            &["cases"],
            &["description", "scope"],
            Cases::Run(expressions::run),
        ),
        Kind::Resolution => (
            &["cases"],
            &["format", "description", "definitions"],
            Cases::NotYet(NotYet::Resolution),
        ),
        Kind::Identity => (
            &["cases", "errors", "globalIds"],
            &["spec", "namespace"],
            Cases::NotYet(NotYet::Identity),
        ),
        Kind::Transforms => (
            &["cases", "placements", "errors"],
            &["spec"],
            Cases::NotYet(NotYet::Frames),
        ),
        Kind::Meshes => (
            &["round6", "segments", "segmentErrors", "cases", "errors"],
            &["spec"],
            Cases::NotYet(NotYet::Geometry),
        ),
    };
    Layout {
        lists,
        other,
        cases,
    }
}

// JSON helpers. A case's members are checked against its kind's [`Shape`] before it runs, so the
// lenient accessors below only read members of the right type.

fn get<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(key),
        _ => None,
    }
}

fn entries(v: Option<&Value>) -> Vec<(&String, &Value)> {
    match v {
        Some(Value::Object(m)) => m.iter().collect(),
        _ => Vec::new(),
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

/// A load error found while building a case's input, the case's subject, or a format problem.
enum Bad {
    Load {
        message: String,
        code: Option<&'static str>,
        /// The declared name whose declaration failed, for a declaration error.
        name: Option<String>,
    },
    /// The case does not follow its kind's format, whatever it expects.
    Format(String),
}

impl Bad {
    fn load(context: &str, e: &crate::expr::Error) -> Self {
        Self::Load {
            message: format!("{context}{e}"),
            code: e.code.registry_code(),
            name: None,
        }
    }

    /// The declaration of `name` failed.
    fn declaring(name: &str, e: &crate::expr::Error) -> Self {
        Self::Load {
            message: format!("{name}: {e}"),
            code: e.code.registry_code(),
            name: Some(name.to_string()),
        }
    }
}

/// Declares the enums of an `enums` member.
fn declare_enums(scope: &mut Scope, enums: Option<&Value>) -> Result<(), Bad> {
    for (name, members) in entries(enums) {
        let ids = items(Some(members))
            .iter()
            .filter_map(|m| string(get(m, "id").or(Some(m))).map(str::to_string));
        scope
            .declare_enum(name, ids)
            .map_err(|e| Bad::declaring(name, &e))?;
    }
    Ok(())
}

/// A mismatch with the case's `code`, when it pins one, for an error of registry code `got`.
fn check_code(case: &Value, got: Option<&'static str>) -> Option<String> {
    let want = string(get(case, "code"))?;
    (got != Some(want)).then(|| format!("registry code {got:?}, expected {want:?}"))
}

mod lowering {
    //! `Kind::Lowering`: a case lowers in a definition that declares the file's scope, with the
    //! case's own scope members replacing the file's, either in a check or at `"$value"` in a
    //! named host. An `ast` case must lower to that AST and print as text that lowers to it
    //! again; an `error` case must fail, in its expression or its declarations.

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
        let lowered = input(file, case).and_then(|(value, scope)| {
            lower(&value, &scope)
                .map(|n| (n, scope))
                .map_err(|e| Bad::load("", &e))
        });
        let problem = match (get(case, "ast"), string(get(case, "error")), lowered) {
            (_, _, Err(Bad::Format(e))) => Some(e),
            (Some(_), Some(_), _) => Some("a case with both ast and error".into()),
            (Some(want), None, Ok((node, scope))) => {
                let got = canon(&node.to_json());
                if got != canon(want) {
                    Some(format!("lowers to {got}, expected {}", canon(want)))
                } else {
                    round_trip(&node, &scope).err()
                }
            }
            (Some(_), None, Err(Bad::Load { message, .. })) => Some(message),
            (None, Some("load"), Ok((node, _))) => Some(format!(
                "lowers to {}, expected a load error",
                canon(&node.to_json())
            )),
            (None, Some("load"), Err(Bad::Load { code, .. })) => check_code(case, code),
            (None, other, _) => Some(format!("expected ast or error \"load\", got {other:?}")),
        };
        problem.map_or(Outcome::Pass, Outcome::Fail)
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

    /// A case's value and the scope it lowers in; an error where building them is the load
    /// error, or where a named host is missing.
    fn input(file: &Value, case: &Value) -> Result<(Value, Scope), Bad> {
        let value = match (get(case, "text"), string(get(case, "valueJson"))) {
            (Some(text), _) => text.clone(),
            (None, Some(json)) => parse(json).map_err(|e| Bad::Load {
                message: format!("valueJson: {e}"),
                code: Some(e.registry_code()),
                name: None,
            })?,
            (None, None) => get(case, "value").cloned().unwrap_or(Value::Null),
        };
        let own = get(case, "scope");
        let mut scope = Scope::new();
        for (name, ty) in entries(scope_member(file, own, "inputs")) {
            let kind = NameKind::input(string(Some(ty)).unwrap_or_default());
            scope
                .declare(name, kind)
                .map_err(|e| Bad::declaring(name, &e))?;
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
                scope
                    .declare(name, kind)
                    .map_err(|e| Bad::declaring(name, &e))?;
            }
        }
        declare_enums(&mut scope, scope_member(file, own, "enums"))?;
        if let Some(host) = string(get(case, "host")) {
            let ops = get(file, "hosts")
                .and_then(|h| get(h, host))
                .ok_or_else(|| Bad::Format(format!("no host {host:?}")))?;
            scope = host_scope(ops, &scope)
                .ok_or_else(|| Bad::Format(format!("host {host:?} holds no \"$value\"")))?
                .map_err(|e| Bad::load("host: ", &e))?;
        }
        Ok((value, scope))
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
    //! `Kind::Expressions`: a case lowers and typechecks in a scope built from the file's
    //! `scope`, with the case's own members replacing the file's. A `result` case must type to
    //! its `type`, and when it lowers to a literal its value must be the expected binary64, bit
    //! for bit; otherwise the value waits for the evaluator. A load error case must fail to lower
    //! or to type (a `typing: true` case must lower and then fail to type), or fail in the
    //! declaration of a name in its own `scope` that its expression reads, while its expression
    //! alone loads. An evaluation error case must lower and type, and then waits for the
    //! evaluator.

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
        &[],
    );
    const SCOPE: Shape = Shape::Object(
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
    enum Loaded {
        Typed(Type, Node),
        /// Lowering, or a declaration of the file's scope, failed.
        LoadError(String, Option<&'static str>),
        /// A declaration in the case's own `scope` failed: the message, the registry code, and
        /// the name declared.
        DeclarationError(String, Option<&'static str>, Option<String>),
        /// Typing failed with [`ErrorCode::Type`] or [`ErrorCode::Lookup`].
        TypeError(String, Option<&'static str>),
        /// Not a load outcome: typing left the node pending, or failed with another code.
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
        let own = get(case, "scope");
        let problem = match (result, string(get(case, "error")), load(file, case, own)) {
            (_, _, Loaded::Broken(e)) => Some(e),
            (Some(_), Some(_), _) => Some("a case with both result and error".into()),
            (Some((want, value)), None, Loaded::Typed(ty, node)) => {
                if ty.to_json() == *want {
                    return literal(&node, value);
                }
                Some(format!(
                    "types as {}, expected {}",
                    canon(&ty.to_json()),
                    canon(want)
                ))
            }
            (
                Some(_),
                None,
                Loaded::LoadError(e, _) | Loaded::TypeError(e, _) | Loaded::DeclarationError(e, ..),
            ) => Some(e),
            (None, Some("evaluation"), Loaded::Typed(..)) => {
                return Outcome::NotYet(NotYet::Evaluator)
            }
            (
                None,
                Some("evaluation"),
                Loaded::LoadError(e, _) | Loaded::TypeError(e, _) | Loaded::DeclarationError(e, ..),
            ) => Some(format!("an evaluation error case fails at load: {e}")),
            (None, Some("load"), Loaded::LoadError(e, _)) if typing => Some(format!(
                "a typing case must lower and fail to type, but fails earlier: {e}"
            )),
            (None, Some("load"), Loaded::LoadError(_, code) | Loaded::TypeError(_, code)) => {
                check_code(case, code)
            }
            (None, Some("load"), Loaded::DeclarationError(e, ..)) if typing => Some(format!(
                "a typing case must lower and fail to type, but fails in its scope: {e}"
            )),
            (None, Some("load"), Loaded::DeclarationError(e, code, name)) => {
                match load(file, case, None) {
                    Loaded::Typed(_, node) if name.is_some_and(|n| reads(&node.to_json(), &n)) => {
                        check_code(case, code)
                    }
                    Loaded::Typed(..) => Some(format!(
                        "fails in a declaration its expression does not read: {e}"
                    )),
                    _ => Some(format!(
                        "fails in its scope and also in its expression: {e}"
                    )),
                }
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

    /// Whether a wire node reads `name`: a `ref` to it, or a literal of the enum it names.
    fn reads(node: &Value, name: &str) -> bool {
        match node {
            Value::Object(m) => {
                let refs = string(m.get("op")) == Some("ref")
                    && string(items(m.get("args")).first()) == Some(name);
                refs || string(m.get("enum")) == Some(name) || m.values().any(|v| reads(v, name))
            }
            Value::Array(a) => a.iter().any(|v| reads(v, name)),
            _ => false,
        }
    }

    /// Lowers and types a case in the file's scope, with `own`, the case's own scope members,
    /// replacing the file's.
    fn load(file: &Value, case: &Value, own: Option<&Value>) -> Loaded {
        let (scope, env) = match environment(file, own) {
            Ok(x) => x,
            Err(Bad::Format(e)) => return Loaded::Broken(e),
            Err(Bad::Load {
                message,
                code,
                name,
            }) if own.is_some() => return Loaded::DeclarationError(message, code, name),
            Err(Bad::Load { message, .. }) => {
                return Loaded::Broken(format!("the file's scope fails to load: {message}"))
            }
        };
        let value = get(case, "text")
            .or_else(|| get(case, "value"))
            .unwrap_or(&Value::Null);
        let node = match lower(value, &scope) {
            Ok(n) => n,
            Err(e) => return Loaded::LoadError(format!("lowering: {e}"), e.code.registry_code()),
        };
        match typecheck(&node, &env) {
            Ok(Some(t)) => Loaded::Typed(t.ty, node),
            Ok(None) => Loaded::Broken("typing leaves the expression pending".into()),
            Err(e) if matches!(e.code, ErrorCode::Type | ErrorCode::Lookup) => {
                Loaded::TypeError(e.to_string(), e.code.registry_code())
            }
            Err(e) => Loaded::Broken(format!("typing failed with {e}")),
        }
    }

    /// The scope and type environment of a case. A material or slot default has no literal
    /// form; the loader checks it, so it goes unchecked here.
    fn environment(file: &Value, own: Option<&Value>) -> Result<(Scope, TypeEnv), Bad> {
        let member = |k: &str| scope_member(file, own, k);
        let mut scope = Scope::new();
        let mut env = TypeEnv::new();
        declare_enums(&mut scope, member("enums"))?;
        let inputs = entries(member("inputs"));
        for &(name, decl) in &inputs {
            let ty_json = get(decl, "type").unwrap_or(&Value::Null);
            let kind = string(Some(ty_json)).map_or(NameKind::Input, NameKind::input);
            scope
                .declare(name, kind)
                .map_err(|e| Bad::declaring(name, &e))?;
            env.input(name, Type::declared(ty_json));
        }
        // Defaults once every name is declared, since an enum default names an enum.
        for (name, decl) in inputs {
            let ty = get(decl, "type").and_then(Type::declared);
            if let (Some(default), Some(ty)) = (
                get(decl, "default"),
                ty.filter(|t| !matches!(t, Type::Material | Type::Slot)),
            ) {
                input_literal(default, &ty, &scope).map_err(|e| Bad::declaring(name, &e))?;
            }
        }
        for (name, t) in entries(member("tables")) {
            scope
                .declare(name, NameKind::Table)
                .map_err(|e| Bad::declaring(name, &e))?;
            let keys = items(get(t, "keys"))
                .iter()
                .filter_map(|k| string(Some(k)).map(str::to_string))
                .collect();
            let columns = entries(get(t, "columns"))
                .into_iter()
                .map(|(id, c)| {
                    let lookup = string(get(c, "role")) == Some("lookup");
                    (
                        id.clone(),
                        Column::new(lookup, get(c, "type").and_then(Type::declared)),
                    )
                })
                .collect();
            env.table(name, Table::new(keys, columns));
        }
        Ok((scope, env))
    }

    /// A literal node passes or fails against the expected value; any other node needs
    /// evaluating.
    fn literal(node: &Node, want: &Value) -> Outcome {
        let Node::Lit(lit) = node else {
            return Outcome::NotYet(NotYet::Evaluator);
        };
        let ok = match (lit, want) {
            (Lit::Integer(n), Value::String(s)) => n.to_string() == *s,
            (Lit::Quantity { value, .. }, Value::String(s)) => s
                .parse::<f64>()
                .is_ok_and(|expected| value.to_bits() == expected.to_bits()),
            (Lit::Bool(b), Value::Bool(w)) => b == w,
            (Lit::String(s), Value::String(w)) => s == w,
            (Lit::Enum { member, .. }, Value::String(w)) => member == w,
            _ => false,
        };
        if ok {
            return Outcome::Pass;
        }
        Outcome::Fail(format!(
            "lowers to {}, expected {}",
            canon(&node.to_json()),
            canon(want)
        ))
    }
}
