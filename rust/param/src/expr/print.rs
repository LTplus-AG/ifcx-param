// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Canonical AST to expression text.

use super::ast::{Lit, Node};
use super::builtins::builtin;
use super::parser::binary_precedence;
use super::units::UNITS;
use super::{Error, ErrorCode};
use crate::jcs::{canonical_string, Value};

/// Precedence of a postfix or atomic form: a literal, ref, list, call or field.
const ATOM: u8 = 9;
/// Precedence of unary `-` and `!`.
const UNARY: u8 = 8;
/// Precedence of `=>`.
const LAMBDA: u8 = 1;

/// Prints a node as expression text, leading `= ` included, that lowers back to the same node
/// in the same scope. The grammar does not fix one text form for a node; this is one form with
/// single spaces around binary operators, `, ` between arguments, and each literal written as
/// its shortest round-trip decimal in the unit of factor 1 for its dimension. A quantity whose
/// dimension has no such unit (`{"m": 3, "s": -1}`, for one) has no literal text form and is an
/// error, as is a call to a name text cannot call.
pub fn to_text(node: &Node) -> Result<String, Error> {
    Ok(format!("= {}", print(node)?.0))
}

fn print(n: &Node) -> Result<(String, u8), Error> {
    let wrap = |x: &Node, min: u8| -> Result<String, Error> {
        let (t, p) = print(x)?;
        Ok(if p < min { format!("({t})") } else { t })
    };
    let list = |args: &[Node]| -> Result<String, Error> {
        Ok(args
            .iter()
            .map(|a| print(a).map(|p| p.0))
            .collect::<Result<Vec<_>, _>>()?
            .join(", "))
    };
    Ok(match n {
        Node::Lit(lit) => (literal(lit)?, ATOM),
        Node::Ref(path) => (path.join("."), ATOM),
        Node::List(args) => (format!("[{}]", list(args)?), ATOM),
        Node::Lambda(var, body) => (format!("{var} => {}", print(body)?.0), LAMBDA),
        Node::Get(value, field) => {
            // A field after a name or a number would extend a field path or follow a unit, so
            // those keep parentheses; so does anything that binds looser than a field.
            let (t, p) = print(value)?;
            let bare = p == ATOM
                && !matches!(
                    **value,
                    Node::Ref(_)
                        | Node::Lit(Lit::Integer(_) | Lit::Quantity { .. } | Lit::Enum { .. })
                );
            (
                if bare {
                    format!("{t}.{field}")
                } else {
                    format!("({t}).{field}")
                },
                ATOM,
            )
        }
        Node::Call { op, args } => match (op.as_str(), args.as_slice()) {
            // A minus before a numeral would fold into it (rule 4), so neg of a number keeps
            // parentheses.
            ("neg", [Node::Lit(Lit::Integer(_) | Lit::Quantity { .. })]) => {
                (format!("-({})", print(&args[0])?.0), UNARY)
            }
            ("neg", [x]) => (format!("-{}", wrap(x, UNARY)?), UNARY),
            ("!", [x]) => (format!("!{}", wrap(x, UNARY)?), UNARY),
            (op, [l, r]) if binary_precedence(op).is_some() => {
                let p = binary_precedence(op).expect("checked by the guard");
                (format!("{} {op} {}", wrap(l, p)?, wrap(r, p + 1)?), p)
            }
            (op, _) if builtin(op).is_some_and(|b| b.callable) => {
                (format!("{op}({})", list(args)?), ATOM)
            }
            (op, _) => {
                return Err(Error::new(
                    ErrorCode::NoTextForm,
                    format!("{op} with {} arguments has no text form", args.len()),
                ))
            }
        },
    })
}

fn literal(lit: &Lit) -> Result<String, Error> {
    Ok(match lit {
        Lit::Integer(n) => n.to_string(),
        Lit::Bool(b) => b.to_string(),
        Lit::String(s) => {
            canonical_string(&Value::String(s.clone())).expect("a string always serialises")
        }
        Lit::Enum { name, member } => format!("{name}.{member}"),
        // `Display` for f64 writes the shortest digits that round-trip, without an exponent.
        Lit::Quantity { value, dim } if dim.is_empty() => {
            let d = value.to_string();
            if d.contains('.') {
                d
            } else {
                d + ".0"
            }
        }
        Lit::Quantity { value, dim } => {
            let unit = UNITS
                .iter()
                .find(|u| u.is_si() && u.dimension() == *dim)
                .ok_or_else(|| {
                    let dim = dim
                        .iter()
                        .map(|(b, e)| format!("{b}^{e}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    Error::new(
                        ErrorCode::NoTextForm,
                        format!("no unit of factor 1 for the dimension {dim}"),
                    )
                })?;
            format!("{value} {}", unit.name)
        }
    })
}
