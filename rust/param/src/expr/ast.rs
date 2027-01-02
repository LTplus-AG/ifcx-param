// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The canonical AST and its wire form, `{"op": <name>, "args": [...]}`.

use std::collections::BTreeMap;

use super::builtins::{builtin, check_args, Builtin};
use super::units::{self, norm, Dimension, MAX_INTEGER};
use super::{is_id, is_identifier, nfc, Error, ErrorCode, Span, MAX_AST_DEPTH};
use crate::jcs::Value;

/// A node of the canonical AST (spec, Canonical AST): its op and arguments, and where its text
/// stands. Two nodes are equal when their kinds are equal: the span is not part of the AST.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Node {
    /// The op and its arguments.
    pub kind: NodeKind,
    /// Where the node stands in the expression string it was lowered from, parentheses around it
    /// included (ADR 0020 D5); in a JSON array of expression strings, its own element's string.
    /// `None` for a node read from JSON or built by hand, and for the `list` of such an array.
    /// Typing and evaluation errors take the span of the innermost node that has one.
    pub span: Option<Span>,
}

impl PartialEq for Node {
    fn eq(&self, other: &Node) -> bool {
        self.kind == other.kind
    }
}

impl From<NodeKind> for Node {
    fn from(kind: NodeKind) -> Self {
        Self { kind, span: None }
    }
}

/// What a [`Node`] is: an op and its arguments.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum NodeKind {
    /// `lit`: a literal value.
    Lit(Lit),
    /// `ref`: a name, then each field of a field path.
    Ref(Vec<String>),
    /// `list`: the elements.
    List(Vec<Node>),
    /// `get` (1.2): a field of a value that is not a name.
    Get(Box<Node>, String),
    /// `lambda` (1.2): the variable and the body.
    Lambda(String, Box<Node>),
    /// An operator (`op` is its symbol, `neg` for unary minus) or a builtin call.
    Call {
        /// The operator or builtin.
        op: &'static Builtin,
        /// Its arguments, in order.
        args: Vec<Node>,
    },
}

/// The argument of a `lit` node.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Lit {
    /// An integer within ±(2^53 − 1).
    Integer(i64),
    /// `true` or `false`.
    Bool(bool),
    /// A string in NFC.
    String(String),
    /// An enum member.
    Enum {
        /// The enum's name.
        name: String,
        /// The member id.
        member: String,
    },
    /// A finite SI double and its dimension; dimensionless when the dimension is empty.
    Quantity {
        /// The value in SI units.
        value: f64,
        /// Base unit to exponent.
        dim: Dimension,
    },
}

fn node(op: &str, args: Vec<Value>) -> Value {
    Value::Object(BTreeMap::from([
        ("op".to_string(), Value::String(op.to_string())),
        ("args".to_string(), Value::Array(args)),
    ]))
}

impl Node {
    /// Whether the node reads the declared name `name`: a ref to it outside a lambda whose
    /// variable shadows it, or a literal of the enum it names.
    #[cfg(any(test, feature = "conformance"))]
    pub(crate) fn reads(&self, name: &str) -> bool {
        self.reads_any(&|n| n == name)
    }

    /// Whether the node reads any declared name `named` accepts, in one walk.
    pub(crate) fn reads_any(&self, named: &dyn Fn(&str) -> bool) -> bool {
        self.reads_where(named, &mut Vec::new())
    }

    /// As [`Node::reads_any`] under the lambda variables `shadowed`, which hide a ref but not
    /// an enum literal: the literal names its enum whatever lambda is around it.
    fn reads_where<'a>(
        &'a self,
        named: &dyn Fn(&str) -> bool,
        shadowed: &mut Vec<&'a str>,
    ) -> bool {
        match &self.kind {
            NodeKind::Lit(Lit::Enum { name: e, .. }) => named(e),
            NodeKind::Lit(_) => false,
            NodeKind::Ref(path) => path
                .first()
                .is_some_and(|n| !shadowed.contains(&n.as_str()) && named(n)),
            NodeKind::Lambda(var, body) => {
                shadowed.push(var);
                let reads = body.reads_where(named, shadowed);
                shadowed.pop();
                reads
            }
            NodeKind::Get(value, _) => value.reads_where(named, shadowed),
            NodeKind::List(args) | NodeKind::Call { args, .. } => {
                args.iter().any(|a| a.reads_where(named, shadowed))
            }
        }
    }

    /// Collects every declared name the node reads outside lambda variables that shadow it, a context
    /// field as `host.thickness`.
    pub(crate) fn collect_reads(&self, out: &mut std::collections::BTreeSet<String>) {
        self.collect_reads_where(out, &mut Vec::new());
    }

    fn collect_reads_where<'a>(
        &'a self,
        out: &mut std::collections::BTreeSet<String>,
        shadowed: &mut Vec<&'a str>,
    ) {
        match &self.kind {
            NodeKind::Lit(_) => {}
            NodeKind::Ref(path) => {
                if let Some(n) = path.first().filter(|n| !shadowed.contains(&n.as_str())) {
                    out.insert(match path.get(1) {
                        Some(field) => super::field_name(n, field),
                        None => n.clone(),
                    });
                }
            }
            NodeKind::Lambda(var, body) => {
                shadowed.push(var);
                body.collect_reads_where(out, shadowed);
                shadowed.pop();
            }
            NodeKind::Get(value, _) => value.collect_reads_where(out, shadowed),
            NodeKind::List(args) | NodeKind::Call { args, .. } => {
                for a in args {
                    a.collect_reads_where(out, shadowed);
                }
            }
        }
    }

    /// The wire form. Its RFC 8785 bytes are the node's canonical bytes. It recurses once per
    /// level, so a node built by hand far past [`MAX_AST_DEPTH`] can exhaust the stack; nodes
    /// from [`super::lower`] and [`Node::from_json`] are within the limit.
    pub fn to_json(&self) -> Value {
        match &self.kind {
            NodeKind::Lit(lit) => node("lit", lit.to_json()),
            NodeKind::Ref(path) => node(
                "ref",
                path.iter().map(|s| Value::String(s.clone())).collect(),
            ),
            NodeKind::List(items) => node("list", items.iter().map(Node::to_json).collect()),
            NodeKind::Get(value, field) => {
                node("get", vec![value.to_json(), Value::String(field.clone())])
            }
            NodeKind::Lambda(var, body) => {
                node("lambda", vec![Value::String(var.clone()), body.to_json()])
            }
            NodeKind::Call { op, args } => node(op.name, args.iter().map(Node::to_json).collect()),
        }
    }

    /// Reads a wire node and checks its shape: a known op, the argument shapes of `lit`, `ref`,
    /// `get` and `lambda`, identifiers where text writes names, arity, literal-only arguments, a
    /// lambda only directly under `map` or a lambda, and the AST depth limit. Strings are put in
    /// NFC. Names are not resolved; [`super::lower`] does that.
    pub fn from_json(value: &Value) -> Result<Node, Error> {
        from_json_at(value, 1, false, None)
    }

    /// As `from_json`, with release diagnostics for a definition document.
    pub(crate) fn from_json_in(value: &Value, release: &str) -> Result<Node, Error> {
        from_json_at(value, 1, false, Some(release))
    }
}

impl Lit {
    fn to_json(&self) -> Vec<Value> {
        match self {
            Lit::Integer(n) => vec![Value::Number(*n as f64)],
            Lit::Bool(b) => vec![Value::Bool(*b)],
            Lit::String(s) => vec![Value::String(s.clone())],
            Lit::Enum { name, member } => vec![Value::Object(BTreeMap::from([
                ("enum".to_string(), Value::String(name.clone())),
                ("member".to_string(), Value::String(member.clone())),
            ]))],
            Lit::Quantity { value, dim } => vec![Value::Number(*value), dimension_json(dim)],
        }
    }

    /// A JSON number as a literal (JSON values table): an integer when its binary64 value is an
    /// integer within ±(2^53 − 1), otherwise a dimensionless quantity.
    pub(crate) fn number(v: f64) -> Result<Lit, Error> {
        if !v.is_finite() {
            return Err(Error::new(
                ErrorCode::NumberRange,
                "a number that is not a finite binary64",
            ));
        }
        Ok(if v.fract() == 0.0 && v.abs() <= MAX_INTEGER as f64 {
            Lit::Integer(v as i64)
        } else {
            Lit::Quantity {
                value: v,
                dim: Dimension::new(),
            }
        })
    }

    /// `{"enum": <name>, "member": <id>}`, unchecked: lowering checks it against the scope, a
    /// wire node against the name and id grammars.
    pub(crate) fn enum_member(v: &Value) -> Option<Lit> {
        match members(v, ["enum", "member"])? {
            [Value::String(name), Value::String(member)] => Some(Lit::Enum {
                name: name.clone(),
                member: member.clone(),
            }),
            _ => None,
        }
    }
}

/// The members of a JSON object when they are exactly `keys`, in sorted order.
pub(crate) fn members<'a, const N: usize>(
    value: &'a Value,
    keys: [&str; N],
) -> Option<[&'a Value; N]> {
    let Value::Object(map) = value else {
        return None;
    };
    if map.len() != N {
        return None;
    }
    let mut out = [&Value::Null; N];
    for (slot, key) in out.iter_mut().zip(keys) {
        *slot = map.get(key)?;
    }
    Some(out)
}

fn malformed(what: &str, value: &Value) -> Error {
    let text = crate::jcs::canonical_string(value)
        .unwrap_or_else(|_| "a value with no JSON form".to_string());
    Error::new(
        ErrorCode::MalformedNode,
        format!("malformed {what}: {text}"),
    )
}

fn identifier(s: &Value, what: &str) -> Result<String, Error> {
    match s {
        Value::String(s) if is_identifier(s) => Ok(s.clone()),
        Value::String(s) if s == "true" || s == "false" => Err(Error::reserved(s, what)),
        other => Err(malformed(what, other)),
    }
}

/// [`Node::from_json`] for a node at `depth` in its tree (the root is 1), where a lambda is
/// allowed when `lambda_ok`.
pub(crate) fn from_json_at(
    value: &Value,
    depth: usize,
    lambda_ok: bool,
    release: Option<&str>,
) -> Result<Node, Error> {
    if depth > MAX_AST_DEPTH {
        return Err(Error::too_deep());
    }
    let Some([Value::String(op), Value::Array(args)]) = members(value, ["op", "args"]) else {
        return Err(malformed("node", value));
    };
    let Some(b) = builtin(op) else {
        return Err(Error::new(
            ErrorCode::UnknownFunction,
            format!("unknown op {op}"),
        ));
    };
    let child = |v: &Value, lambda_ok| from_json_at(v, depth + 1, lambda_ok, release);
    let children = |lambda_ok| {
        args.iter()
            .map(|a| child(a, lambda_ok))
            .collect::<Result<Vec<_>, _>>()
    };
    let n = match (b.name, args.as_slice()) {
        ("lit", [v]) => NodeKind::Lit(lit1(v).ok_or_else(|| malformed("lit", value))?),
        ("lit", [Value::Number(v), dim]) if v.is_finite() => NodeKind::Lit(Lit::Quantity {
            value: norm(*v),
            dim: dimension(dim)?.ok_or_else(|| malformed("lit", value))?,
        }),
        ("lit", _) => return Err(malformed("lit", value)),
        ("ref", [_, ..]) => NodeKind::Ref(
            args.iter()
                .map(|a| identifier(a, "a name"))
                .collect::<Result<_, _>>()?,
        ),
        ("ref", []) => return Err(malformed("ref", value)),
        ("get", [v, field]) => NodeKind::Get(
            Box::new(child(v, false)?),
            identifier(field, "a field name")?,
        ),
        ("lambda", [var, body]) if lambda_ok => NodeKind::Lambda(
            identifier(var, "a lambda variable")?,
            Box::new(child(body, true)?),
        ),
        ("lambda", [_, _]) => return Err(Error::lambda_position()),
        ("get" | "lambda", _) => return Err(malformed(b.name, value)),
        ("list", _) => NodeKind::List(children(false)?),
        _ => {
            let args = children(b.lambda_args)?;
            // Attribute a bad argument list to this call. A later builtin
            // elsewhere in the expression cannot change its diagnostic.
            check_args(b, &args).map_err(|e| {
                if matches!(e.code, ErrorCode::Arity | ErrorCode::LiteralArgument) {
                    if let Some(release) = release.filter(|r| super::after(b.since, r)) {
                        return Error::not_in(b.name, release);
                    }
                }
                e
            })?;
            NodeKind::Call { op: b, args }
        }
    };
    Ok(n.into())
}

/// The one argument of a `lit` that is not a quantity.
fn lit1(v: &Value) -> Option<Lit> {
    match v {
        Value::Number(n) => match Lit::number(*n) {
            Ok(lit @ Lit::Integer(_)) => Some(lit),
            _ => None,
        },
        Value::Bool(b) => Some(Lit::Bool(*b)),
        Value::String(s) => Some(Lit::String(nfc(s))),
        _ => Lit::enum_member(v).filter(
            |lit| matches!(lit, Lit::Enum { name, member } if is_identifier(name) && is_id(member)),
        ),
    }
}

/// A dimension's wire form: an object of its exponents.
pub(crate) fn dimension_json(dim: &Dimension) -> Value {
    Value::Object(
        dim.iter()
            .map(|(k, &e)| (k.clone(), Value::Number(f64::from(e))))
            .collect(),
    )
}

/// A dimension: an object of non-zero integer exponents of base units, `None` when it is not
/// one. An exponent outside ±(2^31 − 1) is [`ErrorCode::ExponentLimit`] (`limitExponent`), as
/// for typing's results (`typecheck`); the schema allows any non-zero integer.
fn dimension(v: &Value) -> Result<Option<Dimension>, Error> {
    let Value::Object(map) = v else {
        return Ok(None);
    };
    // The shape first, so a malformed object is malformed whatever its exponents.
    let mut dim = Dimension::new();
    let mut over = false;
    for (k, e) in map {
        let Value::Number(e) = e else { return Ok(None) };
        if !units::BASE_UNITS.contains(&k.as_str()) || e.fract() != 0.0 || *e == 0.0 {
            return Ok(None);
        }
        over |= e.abs() > f64::from(i32::MAX);
        dim.insert(k.clone(), *e as i32);
    }
    if over {
        return Err(Error::exponent_limit());
    }
    Ok(Some(dim))
}

#[cfg(all(test, feature = "conformance"))]
mod tests {
    use super::*;
    use crate::expr::{lower, NameKind, Scope};

    #[test]
    fn reads_names_outside_lambdas_that_shadow_them() {
        let mut scope = Scope::new();
        scope.declare("a", NameKind::Input).unwrap();
        scope.declare("v", NameKind::Input).unwrap();
        scope.declare_enum("DN", ["dn15"]).unwrap();
        let node = |t: &str| lower(&Value::String(t.into()), &scope).unwrap();
        let shadowed = node("= map([a], v => v)");
        assert!(shadowed.reads("a") && !shadowed.reads("v"));
        assert!(node("= map([a], w => v)").reads("v"));
        assert!(node("= DN.dn15 == DN.dn15").reads("DN"));
        assert!(!node("= 1 + 2").reads("a"));
        // Any of a set in one walk; the lambda still shadows its variable.
        let any = |n: &Node, names: &[&str]| n.reads_any(&|x| names.contains(&x));
        assert!(!any(&shadowed, &["v", "w"]) && any(&shadowed, &["v", "a"]));
        // A lambda variable does not hide an enum literal written as a literal node.
        let literal = Node::from(NodeKind::Lambda(
            "DN".into(),
            Box::new(
                NodeKind::Lit(Lit::Enum {
                    name: "DN".into(),
                    member: "dn15".into(),
                })
                .into(),
            ),
        ));
        assert!(literal.reads("DN"));
    }
}
