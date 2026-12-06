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

/// A member of a case's own `scope`, or else of the file's.
fn scope_member<'a>(file: &'a Value, own: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    own.and_then(|s| get(s, key))
        .or_else(|| get(file, "scope").and_then(|s| get(s, key)))
}

/// Declares the enums of an `enums` member: each member a string or `{id, ...}`.
fn declare_enums(scope: &mut Scope, enums: Option<&Value>) -> Result<(), Bad> {
    for (name, members) in entries(enums) {
        let ids = items(Some(members))
            .iter()
            .map(|m| string(get(m, "id").or(Some(m))).map(str::to_string))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| Bad::Format(format!("enum {name}: a member that is not a string")))?;
        scope
            .declare_enum(name, ids)
            .map_err(|e| Bad::load("scope: ", &e))?;
    }
    Ok(())
}

/// Why a case's input could not be built.
enum Bad {
    /// A load error, the case's subject: its message and registry code.
    Load(String, Option<&'static str>),
    /// The case does not follow its kind's format, whatever it expects.
    Format(String),
}

impl Bad {
    fn load(context: &str, e: &crate::expr::Error) -> Self {
        Self::Load(format!("{context}{e}"), e.code.registry_code())
    }
}

/// Declares the names of `members` of kind `kind`, each a string.
fn declare_names(scope: &mut Scope, members: &[Value], kind: NameKind) -> Result<(), Bad> {
    for name in members {
        let name = string(Some(name))
            .ok_or_else(|| Bad::Format(format!("a name that is not a string: {}", canon(name))))?;
        scope
            .declare(name, kind)
            .map_err(|e| Bad::load("scope: ", &e))?;
    }
    Ok(())
}

/// A member of the file's or the case's `scope` that the kind does not know.
fn unknown_scope_member(file: &Value, case: &Value, known: &[&str]) -> Option<String> {
    [get(file, "scope"), get(case, "scope")]
        .into_iter()
        .flat_map(|s| entries(s))
        .find(|(k, _)| !known.contains(&k.as_str()))
        .map(|(k, _)| format!("unknown scope member {k:?}"))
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

    const SCOPE: &[&str] = &["inputs", "derived", "tables", "datums", "contexts", "enums"];

    pub(super) fn run(file: &Value, case: &Value) -> Outcome {
        if let Some(bad) =
            unknown_member(case, MEMBERS).or_else(|| unknown_scope_member(file, case, SCOPE))
        {
            return Outcome::Fail(bad);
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
            (Some(_), None, Err(Bad::Load(e, _))) => Some(e),
            (None, Some("load"), Ok((node, _))) => Some(format!(
                "lowers to {}, expected a load error",
                canon(&node.to_json())
            )),
            (None, Some("load"), Err(Bad::Load(_, code))) => check_code(case, code),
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
    /// error, or where the case does not follow the format.
    fn input(file: &Value, case: &Value) -> Result<(Value, Scope), Bad> {
        let value = if let Some(t) = get(case, "text") {
            t.clone()
        } else if let Some(json) = string(get(case, "valueJson")) {
            parse(json)
                .map_err(|e| Bad::Load(format!("valueJson: {e}"), Some(e.registry_code())))?
        } else {
            get(case, "value")
                .cloned()
                .ok_or_else(|| Bad::Format("a case has text, value or valueJson".into()))?
        };
        let own = get(case, "scope");
        let mut scope = Scope::new();
        for (name, ty) in entries(scope_member(file, own, "inputs")) {
            let ty = string(Some(ty))
                .ok_or_else(|| Bad::Format(format!("input {name}: a type that is not a string")))?;
            scope
                .declare(name, NameKind::input(ty))
                .map_err(|e| Bad::load("scope: ", &e))?;
        }
        for (key, kind) in [
            ("derived", NameKind::Derived),
            ("tables", NameKind::Table),
            ("datums", NameKind::Datum),
            ("contexts", NameKind::Context),
        ] {
            declare_names(&mut scope, items(scope_member(file, own, key)), kind)?;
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

    const SCOPE: &[&str] = &["inputs", "tables", "enums", "values"];

    pub(super) fn run(file: &Value, case: &Value) -> Outcome {
        if let Some(bad) =
            unknown_member(case, MEMBERS).or_else(|| unknown_scope_member(file, case, SCOPE))
        {
            return Outcome::Fail(bad);
        }
        // A result's expected type and value.
        let result = match get(case, "result") {
            None => None,
            Some(r) => match (get(r, "type"), get(r, "value")) {
                (Some(want), Some(value)) => Some((want, value)),
                _ => return Outcome::Fail("a result needs a type and a value".into()),
            },
        };
        let typing = get(case, "typing") == Some(&Value::Bool(true));
        let own = get(case, "scope");
        let loaded = load(file, case, own);
        let problem = match (result, string(get(case, "error")), loaded) {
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
                Loaded::LoadError(e, _) | Loaded::TypeError(e, _) | Loaded::DeclarationError(e, _),
            ) => Some(e),
            (None, Some("evaluation"), Loaded::Typed(..)) => {
                return Outcome::NotYet(NotYet::Evaluator)
            }
            (
                None,
                Some("evaluation"),
                Loaded::LoadError(e, _) | Loaded::TypeError(e, _) | Loaded::DeclarationError(e, _),
            ) => Some(format!("an evaluation error case fails at load: {e}")),
            (None, Some("load"), Loaded::LoadError(e, _)) if typing => Some(format!(
                "a typing case must lower and fail to type, but fails earlier: {e}"
            )),
            (None, Some("load"), Loaded::LoadError(_, code) | Loaded::TypeError(_, code)) => {
                check_code(case, code)
            }
            (None, Some("load"), Loaded::DeclarationError(e, _)) if typing => Some(format!(
                "a typing case must lower and fail to type, but fails in its scope: {e}"
            )),
            (None, Some("load"), Loaded::DeclarationError(e, code)) => {
                match load(file, case, None) {
                    Loaded::Typed(..) => check_code(case, code),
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

    /// Lowers and types a case in the file's scope, with `own`, the case's own scope members,
    /// replacing the file's.
    fn load(file: &Value, case: &Value, own: Option<&Value>) -> Loaded {
        let (scope, env) = match environment(file, own) {
            Ok(x) => x,
            Err(Bad::Format(e)) => return Loaded::Broken(e),
            Err(Bad::Load(e, code)) if own.is_some() => return Loaded::DeclarationError(e, code),
            Err(Bad::Load(e, _)) => {
                return Loaded::Broken(format!("the file's scope fails to load: {e}"))
            }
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

    /// The scope and type environment of a case. A material or slot default has no literal
    /// form; the loader checks it, so it goes unchecked here.
    fn environment(file: &Value, own: Option<&Value>) -> Result<(Scope, TypeEnv), Bad> {
        let member = |k: &str| scope_member(file, own, k);
        let failed = |e: crate::expr::Error| Bad::load("", &e);
        let mut scope = Scope::new();
        let mut env = TypeEnv::new();
        declare_enums(&mut scope, member("enums"))?;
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
                    .map_err(|e| Bad::load(&format!("{name}: "), &e))?;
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

/// A member of a case its kind does not know, so that a new member is not silently ignored.
fn unknown_member(case: &Value, known: &[&str]) -> Option<String> {
    entries(Some(case))
        .into_iter()
        .find(|(k, _)| !known.contains(&k.as_str()))
        .map(|(k, _)| format!("unknown case member {k:?}"))
}
