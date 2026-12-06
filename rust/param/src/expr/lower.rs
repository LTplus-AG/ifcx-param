// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Lowering one expression value: expression text, or a JSON value (spec, JSON values).

use unicode_normalization::UnicodeNormalization;

use super::ast::{self, members, Lit, Node};
use super::units::{self, Decimal};
use super::{parser, Error, ErrorCode, Scope, MAX_AST_DEPTH};
use crate::jcs::Value;

/// Lowers one expression value of a source document to its canonical AST node, with the names
/// of `scope` in scope.
///
/// The value is expression text (a string beginning with `=`), a JSON scalar, a list, a typed
/// literal (`{q, u}` or `{enum, member}`), or an AST node, whose names are resolved and checked
/// like those of text. The object shapes Member kinds allows in some positions (a frame, its
/// `rotate`, a mirror plane) belong to the document walk: here they are an error.
pub fn lower(value: &Value, scope: &Scope) -> Result<Node, Error> {
    lower_at(value, scope, 0)
}

fn lower_at(value: &Value, scope: &Scope, depth_above: usize) -> Result<Node, Error> {
    if depth_above >= MAX_AST_DEPTH {
        return Err(Error::new(
            ErrorCode::TooDeep,
            format!("an expression deeper than {MAX_AST_DEPTH} nodes"),
        ));
    }
    Ok(match value {
        Value::String(s) if s.starts_with('=') => parser::parse(s, scope, depth_above)?,
        Value::String(s) => Node::Lit(Lit::String(s.nfc().collect())),
        Value::Number(v) => Node::Lit(Lit::number(*v)?),
        Value::Bool(b) => Node::Lit(Lit::Bool(*b)),
        Value::Null => {
            return Err(Error::new(
                ErrorCode::Null,
                "null in an expression position",
            ))
        }
        Value::Array(items) => Node::List(
            items
                .iter()
                .map(|v| lower_at(v, scope, depth_above + 1))
                .collect::<Result<_, _>>()?,
        ),
        Value::Object(_) => {
            if let Some([q, u]) = members(value, ["q", "u"]) {
                Node::Lit(quantity(q, u)?)
            } else if let Some([Value::String(name), Value::String(member)]) =
                members(value, ["enum", "member"])
            {
                check_enum(scope, name, member)?;
                Node::Lit(Lit::Enum {
                    name: name.clone(),
                    member: member.clone(),
                })
            } else if members(value, ["op", "args"]).is_some() {
                let mut node = ast::from_json_at(value, depth_above + 1)?;
                check_scoped(&mut node, scope, &mut Vec::new(), false)?;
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
            format!("q {q:?} is not an exact decimal"),
        )
    })?;
    let unit = units::unit(u)
        .ok_or_else(|| Error::new(ErrorCode::InvalidValue, format!("{u:?} is not a unit")))?;
    let value = unit.to_si(&decimal).ok_or_else(|| {
        Error::new(
            ErrorCode::NumberRange,
            format!("{q} {u} rounds past the largest finite binary64"),
        )
    })?;
    Ok(Lit::Quantity {
        value,
        dim: unit.dimension(),
    })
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
        format!("{member} is not a member of an enum {name}"),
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
        None if scope.enum_members(name).is_some() => Err(Error::new(
            ErrorCode::BareEnum,
            format!("the enum name {name} is not a value"),
        )),
        None => Err(Error::new(
            ErrorCode::UndeclaredName,
            format!("{name} is not declared or bound here"),
        )),
    }
}

/// The checks text gets while it parses, on an AST node read from JSON: names resolve, enum
/// members exist, a lambda sits only directly under `map` or a lambda. Strings are put in NFC.
fn check_scoped(
    node: &mut Node,
    scope: &Scope,
    bound: &mut Vec<String>,
    lambda_ok: bool,
) -> Result<(), Error> {
    match node {
        Node::Lit(Lit::Enum { name, member }) => check_enum(scope, name, member),
        Node::Lit(Lit::String(s)) => {
            *s = s.nfc().collect();
            Ok(())
        }
        Node::Lit(_) => Ok(()),
        Node::Ref(path) => check_ref(path, scope, bound),
        Node::Lambda(var, body) => {
            if !lambda_ok {
                return Err(Error::new(
                    ErrorCode::LambdaPosition,
                    "a lambda is allowed only as a direct argument of map",
                ));
            }
            bound.push(var.clone());
            let r = check_scoped(body, scope, bound, true);
            bound.pop();
            r
        }
        Node::Get(value, _) => check_scoped(value, scope, bound, false),
        Node::List(args) => args
            .iter_mut()
            .try_for_each(|a| check_scoped(a, scope, bound, false)),
        Node::Call { op, args } => {
            let map = op == "map";
            args.iter_mut()
                .try_for_each(|a| check_scoped(a, scope, bound, map))
        }
    }
}
