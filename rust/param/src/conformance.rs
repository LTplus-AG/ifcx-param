// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The conformance runner: runs the vector files of `spec/vectors` against this crate.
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

use std::collections::BTreeMap;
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
pub struct CaseResult {
    /// The case's `id`, or its `name`, or its member and index (`round6[3]`) when it has neither.
    pub id: String,
    /// What the case came to.
    pub outcome: Outcome,
}

/// The outcomes of every case of one file, in file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Every case.
    pub cases: Vec<CaseResult>,
}

/// Counts of a [`Report`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tally {
    /// Cases that ran: `pass + fail`.
    pub run: usize,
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
        t.run = t.pass + t.fail;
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

impl fmt::Display for Tally {
    /// `run 220, pass 220, fail 0, not yet 0`, then the not-yet cases by reason.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let not_yet: usize = self.not_yet.values().sum();
        write!(
            f,
            "run {}, pass {}, fail {}, not yet {not_yet}",
            self.run, self.pass, self.fail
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
    for member in top.keys() {
        let known = layout.other.contains(&member.as_str())
            || layout.lists.iter().any(|(list, _)| list == member);
        if !known {
            return Err(format!("unknown top-level member {member:?}"));
        }
    }
    let mut report = Report::default();
    for &(list, not_yet) in layout.lists {
        let Some(Value::Array(cases)) = top.get(list) else {
            return Err(format!("{list:?} is missing or not an array"));
        };
        for (i, case) in cases.iter().enumerate() {
            if !matches!(case, Value::Object(_)) {
                return Err(format!("{list}[{i}] is not an object"));
            }
            let id = ["id", "name"]
                .iter()
                .find_map(|k| match get(case, k) {
                    Some(Value::String(s)) => Some(s.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| format!("{list}[{i}]"));
            let outcome = match (kind, not_yet) {
                (_, Some(why)) => Outcome::NotYet(why),
                (Kind::Lowering, None) => lowering::run(&file, case),
                (_, None) => expressions::run(&file, case),
            };
            report.cases.push(CaseResult { id, outcome });
        }
    }
    Ok(report)
}

/// A kind's top-level members: its case lists, each with what its cases wait for (`None` for a
/// list the crate runs), and its other members.
struct Layout {
    lists: &'static [(&'static str, Option<NotYet>)],
    other: &'static [&'static str],
}

fn layout(kind: Kind) -> Layout {
    use NotYet::*;
    let (lists, other): (&[_], &[_]) = match kind {
        Kind::Lowering => (&[("cases", None)], &["description", "scope", "hosts"]),
        Kind::Expressions => (&[("cases", None)], &["description", "scope"]),
        Kind::Resolution => (
            &[("cases", Some(Resolution))],
            &["format", "description", "definitions"],
        ),
        Kind::Identity => (
            &[
                ("cases", Some(Identity)),
                ("errors", Some(Identity)),
                ("globalIds", Some(Identity)),
            ],
            &["spec", "namespace"],
        ),
        Kind::Transforms => (
            &[
                ("cases", Some(Frames)),
                ("placements", Some(Frames)),
                ("errors", Some(Frames)),
            ],
            &["spec"],
        ),
        Kind::Meshes => (
            &[
                ("round6", Some(Geometry)),
                ("segments", Some(Geometry)),
                ("segmentErrors", Some(Geometry)),
                ("cases", Some(Geometry)),
                ("errors", Some(Geometry)),
            ],
            &["spec"],
        ),
    };
    Layout { lists, other }
}

// JSON helpers.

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

/// A member of the case's own `scope`, or else of the file's.
fn scope_member<'a>(file: &'a Value, case: &'a Value, key: &str) -> Option<&'a Value> {
    get(case, "scope")
        .and_then(|s| get(s, key))
        .or_else(|| get(file, "scope").and_then(|s| get(s, key)))
}

/// Declares the enums of an `enums` member: each member a string or `{id, ...}`.
fn declare_enums(scope: &mut Scope, enums: Option<&Value>) -> Result<(), String> {
    for (name, members) in entries(enums) {
        let ids = items(Some(members))
            .iter()
            .map(|m| string(get(m, "id").or(Some(m))).map(str::to_string))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| format!("enum {name}: a member that is not a string"))?;
        scope.declare_enum(name, ids).map_err(|e| e.to_string())?;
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

    const MEMBERS: &[&str] = &[
        "id",
        "rule",
        "text",
        "value",
        "valueJson",
        "scope",
        "host",
        "ast",
        "error",
        "code",
        "why",
        "note",
    ];

    pub(super) fn run(file: &Value, case: &Value) -> Outcome {
        if let Some(bad) = unknown_member(case, MEMBERS) {
            return Outcome::Fail(bad);
        }
        let lowered = input(file, case).and_then(|(value, scope)| {
            lower(&value, &scope)
                .map(|n| (n, scope))
                .map_err(|e| (e.to_string(), e.code.registry_code()))
        });
        let problem = match (get(case, "ast"), string(get(case, "error")), lowered) {
            (Some(_), Some(_), _) => Some("a case with both ast and error".into()),
            (Some(want), None, Ok((node, scope))) => {
                let got = canon(&node.to_json());
                if got != canon(want) {
                    Some(format!("lowers to {got}, expected {}", canon(want)))
                } else {
                    round_trip(&node, &scope).err()
                }
            }
            (Some(_), None, Err((e, _))) => Some(e),
            (None, Some("load"), Ok((node, _))) => Some(format!(
                "lowers to {}, expected a load error",
                canon(&node.to_json())
            )),
            (None, Some("load"), Err((_, code))) => check_code(case, code),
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

    type Failed = (String, Option<&'static str>);

    /// A case's value and the scope it lowers in; an error where building them is the load
    /// error.
    fn input(file: &Value, case: &Value) -> Result<(Value, Scope), Failed> {
        let value = if let Some(t) = get(case, "text") {
            t.clone()
        } else if let Some(json) = string(get(case, "valueJson")) {
            parse(json).map_err(|e| (format!("valueJson: {e}"), Some(e.registry_code())))?
        } else {
            get(case, "value")
                .cloned()
                .ok_or(("a case has text, value or valueJson".to_string(), None))?
        };
        let declared = |e: crate::expr::Error| (format!("scope: {e}"), e.code.registry_code());
        let mut scope = Scope::new();
        for (name, ty) in entries(scope_member(file, case, "inputs")) {
            let kind = NameKind::input(string(Some(ty)).unwrap_or(""));
            scope.declare(name, kind).map_err(declared)?;
        }
        for (key, kind) in [
            ("derived", NameKind::Derived),
            ("tables", NameKind::Table),
            ("datums", NameKind::Datum),
            ("contexts", NameKind::Context),
        ] {
            for name in items(scope_member(file, case, key)) {
                let name = string(Some(name)).unwrap_or("");
                scope.declare(name, kind).map_err(declared)?;
            }
        }
        declare_enums(&mut scope, scope_member(file, case, "enums"))
            .map_err(|e| (format!("scope: {e}"), Some("load")))?;
        if let Some(host) = string(get(case, "host")) {
            let ops = get(file, "hosts")
                .and_then(|h| get(h, host))
                .ok_or((format!("no host {host:?}"), None))?;
            scope = host_scope(ops, &scope)
                .ok_or((format!("host {host:?} holds no \"$value\""), None))?
                .map_err(|e| (format!("host: {e}"), e.code.registry_code()))?;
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
    //! or to type (a `typing: true` case must lower and then fail to type), or fail in a
    //! declaration of its own `scope` while its expression alone loads. An evaluation error case
    //! must lower and type, and then waits for the evaluator.

    use super::*;

    const MEMBERS: &[&str] = &[
        "id", "section", "text", "value", "scope", "result", "error", "code", "typing", "why",
        "note",
    ];

    /// What lowering and typing a case came to.
    enum Loaded {
        Typed(Type, Node),
        /// Lowering, or a declaration of the file's scope, failed.
        LoadError(String, Option<&'static str>),
        /// A declaration in the case's own `scope` failed.
        DeclarationError(String, Option<&'static str>),
        /// Typing failed with [`ErrorCode::Type`] or [`ErrorCode::Lookup`].
        TypeError(String, Option<&'static str>),
        /// Not a load outcome: typing left the node pending, failed with another code, or the
        /// case is malformed.
        Broken(String),
    }

    pub(super) fn run(file: &Value, case: &Value) -> Outcome {
        if let Some(bad) = unknown_member(case, MEMBERS) {
            return Outcome::Fail(bad);
        }
        let typing = get(case, "typing") == Some(&Value::Bool(true));
        let evaluator = Outcome::NotYet(NotYet::Evaluator);
        let fail = |s: String| Outcome::Fail(s);
        match (
            get(case, "result"),
            string(get(case, "error")),
            load(file, case, true),
        ) {
            (_, _, Loaded::Broken(e)) => fail(e),
            (Some(_), Some(_), _) => fail("a case with both result and error".into()),
            (Some(result), None, Loaded::Typed(ty, node)) => {
                let want = get(result, "type");
                if Some(&ty.to_json()) != want {
                    return fail(format!(
                        "types as {}, expected {}",
                        canon(&ty.to_json()),
                        want.map_or("nothing".into(), canon)
                    ));
                }
                let value = get(result, "value").unwrap_or(&Value::Null);
                match literal_mismatch(&node, value) {
                    Some(Some(m)) => fail(m),
                    Some(None) => Outcome::Pass,
                    None => evaluator,
                }
            }
            (
                Some(_),
                None,
                Loaded::LoadError(e, _) | Loaded::TypeError(e, _) | Loaded::DeclarationError(e, _),
            ) => fail(e),
            (None, Some("evaluation"), Loaded::Typed(..)) => evaluator,
            (
                None,
                Some("evaluation"),
                Loaded::LoadError(e, _) | Loaded::TypeError(e, _) | Loaded::DeclarationError(e, _),
            ) => fail(format!("an evaluation error case fails at load: {e}")),
            (None, Some("load"), Loaded::TypeError(_, code)) => {
                check_code(case, code).map_or(Outcome::Pass, fail)
            }
            (None, Some("load"), Loaded::LoadError(e, _)) if typing => fail(format!(
                "a typing case must lower and fail to type, but fails earlier: {e}"
            )),
            (None, Some("load"), Loaded::LoadError(_, code)) => {
                check_code(case, code).map_or(Outcome::Pass, fail)
            }
            (None, Some("load"), Loaded::DeclarationError(e, code)) => {
                match load(file, case, false) {
                    Loaded::Typed(..) => check_code(case, code).map_or(Outcome::Pass, fail),
                    _ => fail(format!(
                        "fails in its scope and also in its expression: {e}"
                    )),
                }
            }
            (None, Some("load"), Loaded::Typed(ty, _)) => fail(format!(
                "types as {}, expected a load error",
                canon(&ty.to_json())
            )),
            (None, other, _) => fail(format!(
                "expected result or error \"load\" or \"evaluation\", got {other:?}"
            )),
        }
    }

    /// Lowers and types a case, in its own scope when `own_scope`, else in the file's alone.
    fn load(file: &Value, case: &Value, own_scope: bool) -> Loaded {
        let no_scope = Value::Null;
        let scoped = if own_scope { case } else { &no_scope };
        let (scope, env) = match environment(file, scoped) {
            Ok(x) => x,
            Err((e, code)) if own_scope && get(case, "scope").is_some() => {
                return Loaded::DeclarationError(e, code)
            }
            Err((e, _)) => return Loaded::Broken(format!("the file's scope fails to load: {e}")),
        };
        let Some(value) = get(case, "text").or_else(|| get(case, "value")) else {
            return Loaded::Broken("a case has text or value".into());
        };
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

    type Failed = (String, Option<&'static str>);

    /// The scope and type environment of a case. A material or slot default has no literal
    /// form; the loader checks it, so it goes unchecked here.
    fn environment(file: &Value, case: &Value) -> Result<(Scope, TypeEnv), Failed> {
        let member = |k: &str| scope_member(file, case, k);
        let failed = |e: crate::expr::Error| (e.to_string(), e.code.registry_code());
        let mut scope = Scope::new();
        let mut env = TypeEnv::new();
        declare_enums(&mut scope, member("enums")).map_err(|e| (e, Some("load")))?;
        let inputs = entries(member("inputs"));
        for &(name, decl) in &inputs {
            let ty_json = get(decl, "type").unwrap_or(&Value::Null);
            let kind = string(Some(ty_json)).map_or(NameKind::Input, NameKind::input);
            scope.declare(name, kind).map_err(failed)?;
            env.input(name, Type::declared(ty_json));
        }
        // Defaults once every name is declared, since an enum default names an enum.
        for (name, decl) in inputs {
            let ty = get(decl, "type").and_then(Type::declared);
            if let (Some(default), Some(ty)) = (
                get(decl, "default"),
                ty.filter(|t| !matches!(t, Type::Material | Type::Slot)),
            ) {
                input_literal(default, &ty, &scope)
                    .map_err(|e| (format!("{name}: {e}"), e.code.registry_code()))?;
            }
        }
        for (name, t) in entries(member("tables")) {
            scope.declare(name, NameKind::Table).map_err(failed)?;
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

    /// For a literal node, `Some(None)` when it is the expected value and `Some(Some(why))`
    /// when it is not; `None` when the node needs evaluating.
    fn literal_mismatch(node: &Node, want: &Value) -> Option<Option<String>> {
        let Node::Lit(lit) = node else { return None };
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
        Some((!ok).then(|| {
            format!(
                "lowers to {}, expected {}",
                canon(&node.to_json()),
                canon(want)
            )
        }))
    }
}

/// A member of a case its kind does not know, so that a new member is not silently ignored.
fn unknown_member(case: &Value, known: &[&str]) -> Option<String> {
    entries(Some(case))
        .into_iter()
        .find(|(k, _)| !known.contains(&k.as_str()))
        .map(|(k, _)| format!("unknown case member {k:?}"))
}
