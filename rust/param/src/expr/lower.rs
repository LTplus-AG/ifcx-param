// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Lowering one expression value: expression text, or a JSON value (spec, JSON values).

use super::ast::{self, members, Lit, Node, NodeKind};
use super::units::{check_digits, Decimal, Unit, UnitError, MAX_UNIT_NAMES};
use super::{excerpt, nfc, parser, Error, ErrorCode, Scope, MAX_AST_DEPTH};
use crate::jcs::Value;

/// Lowers one expression value of a source document to its canonical AST node, with the names
/// of `scope` in scope.
///
/// The value is expression text (a string beginning with `=`), a JSON scalar, a list, a typed
/// literal (`{q, u}` or `{enum, member}`), or an AST node, whose names are resolved and checked
/// like those of text. The object shapes Member kinds allows in some positions (a frame, its
/// `rotate`, a mirror plane) belong to the document walk: here they are an error.
pub fn lower(value: &Value, scope: &Scope) -> Result<Node, Error> {
    lower_at(value, scope, 1, &mut Vec::new())
}

/// As [`lower`], and on failure the JSON Pointer suffix (`/1`) of the array item whose value
/// failed, empty when the value is not an array: an error's span counts in that item's text.
pub(crate) fn lower_item(value: &Value, scope: &Scope) -> Result<Node, (Error, String)> {
    let mut item = Vec::new();
    lower_at(value, scope, 1, &mut item)
        .map_err(|e| (e, item.iter().map(|i| format!("/{i}")).collect()))
}

/// Lowers a value whose node sits at `depth` in its tree, the root being at depth 1. `item`
/// holds the array indices down to the value; on failure it is left at the failing item.
fn lower_at(
    value: &Value,
    scope: &Scope,
    depth: usize,
    item: &mut Vec<usize>,
) -> Result<Node, Error> {
    if depth > MAX_AST_DEPTH {
        return Err(Error::too_deep());
    }
    Ok(match value {
        Value::String(s) if s.starts_with('=') => parser::parse(s, scope, depth - 1)?,
        Value::String(s) => NodeKind::Lit(Lit::String(nfc(s))).into(),
        Value::Number(v) => NodeKind::Lit(Lit::number(*v)?).into(),
        Value::Bool(b) => NodeKind::Lit(Lit::Bool(*b)).into(),
        Value::Null => {
            return Err(Error::new(
                ErrorCode::Null,
                "null in an expression position",
            ))
        }
        Value::Array(items) => {
            let mut args = Vec::with_capacity(items.len());
            for (i, v) in items.iter().enumerate() {
                item.push(i);
                args.push(lower_at(v, scope, depth + 1, item)?);
                item.pop();
            }
            NodeKind::List(args).into()
        }
        Value::Object(_) => {
            if let Some([q, u]) = members(value, ["q", "u"]) {
                NodeKind::Lit(quantity(q, u)?).into()
            } else if let Some(lit @ Lit::Enum { name, member }) = Lit::enum_member(value).as_ref()
            {
                // `Scope::declare_enum` admits only names and members in their grammars, so
                // this also rejects malformed ones as unknown members.
                check_enum(scope, name, member)?;
                NodeKind::Lit(lit.clone()).into()
            } else if members(value, ["op", "args"]).is_some() {
                let node = ast::from_json_at(value, depth, false)?;
                check_names(&node, scope, &mut Vec::new())?;
                node
            } else {
                return Err(Error::new(
                    ErrorCode::InvalidValue,
                    "an object of no shape allowed in an expression position",
                ));
            }
        }
    })
}

/// A `{q, u}` literal: `q` an exact decimal, `u` a unit (rules 1 and 2).
fn quantity(q: &Value, u: &Value) -> Result<Lit, Error> {
    let (Value::String(q), Value::String(u)) = (q, u) else {
        return Err(Error::new(
            ErrorCode::InvalidValue,
            "a quantity's q and u are strings",
        ));
    };
    let decimal = Decimal::parse(q).ok_or_else(|| {
        Error::new(
            ErrorCode::InvalidValue,
            format!("q {} is not an exact decimal", excerpt(q)),
        )
    })?;
    check_digits(decimal.int, decimal.frac)?;
    let unit = Unit::parse(u).map_err(|err| unit_error(err, u, ErrorCode::InvalidValue))?;
    let value = unit.to_si(&decimal).ok_or_else(|| {
        Error::new(
            ErrorCode::NumberRange,
            format!(
                "q {} in {} rounds past the largest finite binary64",
                excerpt(q),
                excerpt(u)
            ),
        )
    })?;
    Ok(Lit::Quantity {
        value,
        dim: unit.dim,
    })
}

/// The error for a string [`Unit::parse`] refused: `not_a_unit`, or
/// [`ErrorCode::UnitNamesLimit`].
pub(crate) fn unit_error(err: UnitError, u: &str, not_a_unit: ErrorCode) -> Error {
    match err {
        UnitError::NotAUnit => Error::new(not_a_unit, format!("{} is not a unit", excerpt(u))),
        UnitError::TooManyNames => Error::new(
            ErrorCode::UnitNamesLimit,
            format!(
                "unit {} holds more than {MAX_UNIT_NAMES} unit names",
                excerpt(u)
            ),
        ),
    }
}

/// An enum member the scope declares.
pub(crate) fn check_enum(scope: &Scope, name: &str, member: &str) -> Result<(), Error> {
    if scope
        .enum_members(name)
        .is_some_and(|ms| ms.iter().any(|m| m == member))
    {
        return Ok(());
    }
    Err(Error::new(
        ErrorCode::UnknownMember,
        format!(
            "{} is not a member of an enum {}",
            excerpt(member),
            excerpt(name)
        ),
    ))
}

/// A ref path against the scope (rule 5): a lambda variable, or a declared name that takes a
/// field path if it has fields.
pub(crate) fn check_ref(path: &[String], scope: &Scope, bound: &[String]) -> Result<(), Error> {
    let name = &path[0];
    if bound.contains(name) {
        return Ok(());
    }
    match scope.get(name) {
        Some(kind) if path.len() > 1 && !kind.takes_fields() => Err(Error::new(
            ErrorCode::FieldPath,
            format!(
                "{name} has no field {}; a field path is allowed only on a context",
                path[1]
            ),
        )),
        Some(_) => Ok(()),
        None if scope.enum_members(name).is_some() => Err(Error::bare_enum(name)),
        None => Err(Error::new(
            ErrorCode::UndeclaredName,
            format!("{name} is not declared or bound here"),
        )),
    }
}

/// Resolves the names of a whole AST node read from JSON, outside any lambda.
pub(crate) fn resolve_names(node: &Node, scope: &Scope) -> Result<(), Error> {
    check_names(node, scope, &mut Vec::new())
}

/// Resolves the names of an AST node read from JSON, as text resolves them while it parses:
/// refs against the scope and the lambda variables around them, enum members against their
/// enums. An enum member under a lambda whose variable is the enum's name is an error, since
/// text would read `E.m` there as a field of the variable (rule 5.1).
fn check_names(node: &Node, scope: &Scope, bound: &mut Vec<String>) -> Result<(), Error> {
    match &node.kind {
        NodeKind::Lit(Lit::Enum { name, .. })
            if bound.contains(name) && scope.enum_members(name).is_some() =>
        {
            Err(Error::new(
                ErrorCode::ShadowedEnum,
                format!(
                    "a member of the enum {} inside a lambda whose variable is {0}, which text \
                     cannot write",
                    excerpt(name)
                ),
            ))
        }
        NodeKind::Lit(Lit::Enum { name, member }) => check_enum(scope, name, member),
        NodeKind::Lit(_) => Ok(()),
        NodeKind::Ref(path) => check_ref(path, scope, bound),
        NodeKind::Lambda(var, body) => {
            bound.push(var.clone());
            let r = check_names(body, scope, bound);
            bound.pop();
            r
        }
        NodeKind::Get(value, _) => check_names(value, scope, bound),
        NodeKind::List(args) | NodeKind::Call { args, .. } => {
            args.iter().try_for_each(|a| check_names(a, scope, bound))
        }
    }
}
