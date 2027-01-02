// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The AST op names of the spec sketch's Builtins table: release, whether text can call them,
//! arity, and the literal-only arguments lowering checks (rules 7, 8 and 10). Signatures and
//! result types belong to typing.

use super::ast::{Lit, Node, NodeKind};
use super::{Error, ErrorCode};

/// One AST op name. Only this crate builds or looks one up; a caller gets a call node from
/// [`super::lower`] or [`super::Node::from_json`] and reads its op from there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Builtin {
    /// The `op` of the node.
    pub name: &'static str,
    /// The release that first allows it, such as `"1.0"`.
    pub since: &'static str,
    /// Whether expression text can call it by name. Operators and the AST-only names
    /// (`lit`, `ref`, `list`, `neg`, `get`, `lambda`) cannot (rule 10).
    pub callable: bool,
    /// The fewest and most arguments; `None` while the signature is pending (Annex C item 37), when
    /// arity is not checked.
    pub arity: Option<(usize, usize)>,
    /// Whether its arguments may be lambdas (rule 11: only `map`'s).
    pub lambda_args: bool,
}

const ANY: usize = usize::MAX;

const fn op(name: &'static str, since: &'static str, arity: Option<(usize, usize)>) -> Builtin {
    Builtin {
        name,
        since,
        callable: false,
        arity,
        lambda_args: false,
    }
}

const fn call(name: &'static str, since: &'static str, arity: Option<(usize, usize)>) -> Builtin {
    Builtin {
        callable: true,
        ..op(name, since, arity)
    }
}

const ONE: Option<(usize, usize)> = Some((1, 1));
const TWO: Option<(usize, usize)> = Some((2, 2));
const PENDING: Option<(usize, usize)> = None;

/// Every op name the spec defines. `lit`, `ref`, `list` and `get` have their own node shapes;
/// their arity here is not used.
pub(crate) const BUILTINS: &[Builtin] = &[
    op("lit", "1.0", PENDING),
    op("ref", "1.0", PENDING),
    op("list", "1.0", PENDING),
    op("neg", "1.0", ONE),
    op("!", "1.0", ONE),
    op("||", "1.0", TWO),
    op("&&", "1.0", TWO),
    op("==", "1.0", TWO),
    op("!=", "1.0", TWO),
    op("<", "1.0", TWO),
    op(">", "1.0", TWO),
    op("<=", "1.0", TWO),
    op(">=", "1.0", TWO),
    op("+", "1.0", TWO),
    op("-", "1.0", TWO),
    op("*", "1.0", TWO),
    op("/", "1.0", TWO),
    call("if", "1.0", Some((3, 3))),
    call("min", "1.0", Some((2, ANY))),
    call("max", "1.0", Some((2, ANY))),
    call("abs", "1.0", ONE),
    call("floor", "1.0", ONE),
    call("ceil", "1.0", ONE),
    call("round", "1.0", ONE),
    call("roundTo", "1.0", TWO),
    call("approx", "1.0", Some((3, 3))),
    call("sqrt", "1.0", ONE),
    call("pow", "1.0", TWO),
    call("div", "1.0", TWO),
    call("mod", "1.0", TWO),
    call("sin", "1.0", ONE),
    call("cos", "1.0", ONE),
    call("tan", "1.0", ONE),
    call("atan2", "1.0", TWO),
    call("isSet", "1.0", ONE),
    call("lookup", "1.0", Some((4, 4))),
    call("concat", "1.0", Some((2, ANY))),
    call("format", "1.0", TWO),
    call("isBound", "1.1", ONE),
    call("switch", "1.1", Some((3, ANY))),
    call("len", "1.1", ONE),
    call("at", "1.1", TWO),
    call("sum", "1.1", ONE),
    call("flatten", "1.1", ONE),
    op("get", "1.2", TWO),
    op("lambda", "1.2", TWO),
    call("range", "1.2", PENDING),
    Builtin {
        lambda_args: true,
        ..call("map", "1.2", PENDING)
    },
    call("length", "1.2", PENDING),
    call("pointAt", "1.2", PENDING),
    call("tangentAt", "1.2", PENDING),
    call("frameAt", "1.2", PENDING),
    call("offsetPath", "1.2", PENDING),
];

/// The op of that name.
pub(crate) fn builtin(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.name == name)
}

/// The `pow` exponent limit, `limitPow` (lowering rule 7), in spec/limits.md.
pub(crate) const POW_MAX: i64 = 16;

/// The load-time rules of a call or operator node over its arguments: arity, and the arguments
/// that must be literals or names. They hold in untaken branches too (rule 10).
pub(crate) fn check_args(b: &Builtin, args: &[Node]) -> Result<(), Error> {
    if let Some((lo, hi)) = b.arity {
        if args.len() < lo || args.len() > hi {
            let want = match (lo, hi) {
                (lo, hi) if lo == hi => lo.to_string(),
                (lo, ANY) => format!("{lo} or more"),
                (lo, hi) => format!("{lo} to {hi}"),
            };
            return Err(Error::new(
                ErrorCode::Arity,
                format!("{} takes {want} arguments, got {}", b.name, args.len()),
            ));
        }
    }
    let name = |n: &Node| matches!(&n.kind, NodeKind::Ref(path) if path.len() == 1);
    let literal = |why: String| Error::new(ErrorCode::LiteralArgument, why);
    // At the wrong argument for pow, format and switch; isSet, isBound and lookup leave the call's
    // span.
    let wrong = match b.name {
        "pow" => match args[1].kind {
            NodeKind::Lit(Lit::Integer(n)) if n > POW_MAX => Some(Error::new(
                ErrorCode::PowLimit,
                format!("a pow exponent of {n} is above the limit {POW_MAX}"),
            )),
            NodeKind::Lit(Lit::Integer(n)) if n >= 0 => None,
            _ => Some(literal(format!(
                "pow takes an integer literal exponent from 0 to {POW_MAX}"
            ))),
        }
        .map(|e| e.within(args[1].span)),
        "format" => (!string(&args[1]).is_some_and(is_format_pattern)).then(|| {
            literal("format takes a pattern literal matching 0+(\\.0+)?".to_string())
                .within(args[1].span)
        }),
        "switch" => switch_keys(args)
            .find(|key| !matches!(key.kind, NodeKind::Lit(_)))
            .map(|key| literal("switch takes literal keys".to_string()).within(key.span)),
        "isSet" | "isBound" => {
            (!name(&args[0])).then(|| literal(format!("{} takes a name", b.name)))
        }
        "lookup" => (!(name(&args[0])
            && matches!(args[1].kind, NodeKind::List(_))
            && string(&args[2]).is_some()
            && string(&args[3]).is_some_and(|m| matches!(m, "exact" | "nearest" | "range"))))
        .then(|| {
            literal(
                "lookup takes a table name, a list, a column literal and a mode literal"
                    .to_string(),
            )
        }),
        _ => None,
    };
    wrong.map_or(Ok(()), Err)
}

/// The keys of `switch(on, key, value, ..., default)`: every argument a value follows.
pub(crate) fn switch_keys(args: &[Node]) -> impl Iterator<Item = &Node> {
    args.get(1..).unwrap_or(&[]).chunks_exact(2).map(|c| &c[0])
}

fn string(n: &Node) -> Option<&str> {
    match &n.kind {
        NodeKind::Lit(Lit::String(s)) => Some(s),
        _ => None,
    }
}

/// `0+(\.0+)?` (rule 8).
fn is_format_pattern(p: &str) -> bool {
    let zeros = |s: &str| !s.is_empty() && s.bytes().all(|b| b == b'0');
    match p.split_once('.') {
        Some((int, frac)) => zeros(int) && zeros(frac),
        None => zeros(p),
    }
}
