// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The syntactic grammar and the lowering rules for expression text, in one pass: names resolve
//! against the [`Scope`] as they are read, so `DN.dn25` becomes an enum literal and `host.x` a
//! field path without an intermediate syntax tree.

use super::ast::{Lit, Node, NodeKind};
use super::builtins::{builtin, check_args, Builtin};
use super::lexer::{tokenize, utf16_len, Tok, Token};
use super::lower::{check_enum, check_ref, unit_error};
use super::units::{self, Decimal, Dimension, Unit};
use super::{Error, ErrorCode, Scope, Span, MAX_AST_DEPTH};

/// Binding power of a binary operator, lowest first; `=>` is handled by [`Parser::expr`].
pub(crate) fn binary_precedence(sym: &str) -> Option<u8> {
    Some(match sym {
        "||" => 2,
        "&&" => 3,
        "==" | "!=" => 4,
        "<" | ">" | "<=" | ">=" => 5,
        "+" | "-" => 6,
        "*" | "/" => 7,
        _ => return None,
    })
}

/// Lowers expression text. `source` is the whole string, leading `=` included; `depth_above` is
/// the AST depth of the nodes around it (a JSON array holding the text adds one).
pub(crate) fn parse(source: &str, scope: &Scope, depth_above: usize) -> Result<Node, Error> {
    debug_assert!(source.starts_with('='));
    let mut p = Parser {
        toks: tokenize(&source[1..], 1)?,
        i: 0,
        end: utf16_len(source),
        scope,
        bound: Vec::new(),
        nesting: 0,
        depth_above,
    };
    let start = p.toks.first().map_or(p.end, |t| t.at);
    // A too-deep expression is reported at its start: which node first crosses the limit is
    // not known in one pass, since fields after a group apply only once it closes.
    let (node, _) = p.expr().map_err(|e| match e.code {
        ErrorCode::TooDeep => e.located(Span::point(start)),
        _ => e,
    })?;
    if let Some(t) = p.toks.get(p.i) {
        return Err(Error::at(
            ErrorCode::UnexpectedToken,
            t.span(),
            "tokens left over after the expression",
        ));
    }
    if matches!(node.kind, NodeKind::Lambda(..)) {
        return Err(Error::lambda_position().within(node.span));
    }
    Ok(node)
}

/// A node and its AST depth.
type Parsed = (Node, usize);

/// A primary before its fields: a bare name and its token's span, which resolves with its
/// fields, or a value.
enum Primary<'t> {
    Name(&'t str, Span),
    Value(Parsed),
}

/// A parenthesised group being read, or the whole expression: its operands and pending
/// operators, the prefix operators before its `(` with their offsets, how many `(` it stands
/// for, and the token index of the first. A `(` at the start of a group with no prefix of its
/// own joins that group, so a run of them costs one record, and its `(` tokens are adjacent.
/// Its vectors allocate only once an operator or prefix appears.
#[derive(Default)]
struct Group {
    operands: Vec<Parsed>,
    ops: Vec<(&'static str, u8)>,
    prefix: Vec<(&'static str, usize)>,
    parens: usize,
    open: usize,
}

struct Parser<'s, 't> {
    toks: Vec<Token<'t>>,
    i: usize,
    end: usize,
    scope: &'s Scope,
    /// Lambda variables bound around the current position, innermost last.
    bound: Vec<String>,
    /// Calls, lists and lambdas around the current position.
    nesting: usize,
    depth_above: usize,
}

/// A lambda is a direct argument of `map` or a lambda's body; anywhere else it is an error
/// (rule 11), at the lambda. Parsed lambdas are checked where their parent is built.
fn no_lambda<'n>(children: impl IntoIterator<Item = &'n Node>) -> Result<(), Error> {
    match children
        .into_iter()
        .find(|c| matches!(c.kind, NodeKind::Lambda(..)))
    {
        Some(lambda) => Err(Error::lambda_position().within(lambda.span)),
        None => Ok(()),
    }
}

/// A node of that kind standing at `span`.
fn node(kind: NodeKind, span: Span) -> Node {
    Node {
        kind,
        span: Some(span),
    }
}

/// The span of a node the parser built, which always has one.
fn span_of(n: &Node) -> Span {
    n.span.expect("the parser gives every node a span")
}

/// The operator of that symbol, which the builtin table always has.
fn op_of(name: &str) -> &'static Builtin {
    builtin(name).expect("every operator is in the builtin table")
}

impl<'t> Parser<'_, 't> {
    fn peek(&self) -> Option<&Tok<'t>> {
        self.toks.get(self.i).map(|t| &t.tok)
    }

    fn peek_sym(&self, sym: &str) -> bool {
        matches!(self.peek(), Some(Tok::Sym(s)) if *s == sym)
    }

    /// Offset of the next token, or of the end of the text.
    fn here(&self) -> usize {
        self.toks.get(self.i).map_or(self.end, |t| t.at)
    }

    /// The span from `start` to the end of the last token read.
    fn since(&self, start: usize) -> Span {
        Span::new(start, self.toks[self.i - 1].end)
    }

    fn next(&mut self) -> Result<Token<'t>, Error> {
        let t = self.toks.get(self.i).cloned().ok_or_else(|| {
            Error::at(
                ErrorCode::UnexpectedToken,
                Span::point(self.end),
                "unexpected end of text",
            )
        })?;
        self.i += 1;
        Ok(t)
    }

    fn expect(&mut self, sym: &str) -> Result<(), Error> {
        let t = self.next()?;
        match t.tok {
            Tok::Sym(s) if s == sym => Ok(()),
            _ => Err(Error::at(
                ErrorCode::UnexpectedToken,
                t.span(),
                format!("expected {sym}"),
            )),
        }
    }

    /// Enters a call, list or lambda. Each is a node above everything inside it, so past
    /// [`MAX_AST_DEPTH`] of them the result is too deep; failing here keeps recursion bounded.
    /// [`Self::depth`] catches every other too-deep node on the way up. `parse` reports both at
    /// the start of the expression.
    fn enter(&mut self) -> Result<(), Error> {
        self.nesting += 1;
        if self.nesting > MAX_AST_DEPTH {
            return Err(Error::too_deep());
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.nesting -= 1;
    }

    /// A node whose children have the given depths: its own depth, checked against the limit.
    fn depth(&self, children: usize) -> Result<usize, Error> {
        let d = children + 1;
        if self.depth_above + d > MAX_AST_DEPTH {
            return Err(Error::too_deep());
        }
        Ok(d)
    }

    // The recursive descent. Parentheses add no node, so the spec puts no bound on them; `binary`
    // reads them on an explicit stack. Calls, lists and lambdas recurse (calls and lists through
    // `unary`, `operand`, `group` and `args`, lambdas through `lambda`). Those functions keep few
    // locals, since debug builds give every local its own stack slot.

    /// `Expr ::= Lambda | Or`; `Lambda` applies when a name is followed by `=>` (rule 1).
    fn expr(&mut self) -> Result<Parsed, Error> {
        if self.lambda_head()? {
            self.lambda()
        } else {
            self.binary()
        }
    }

    /// Whether the next two tokens are a name and `=>`.
    fn lambda_head(&self) -> Result<bool, Error> {
        let (
            Some(
                t @ Token {
                    tok: Tok::Name(var),
                    ..
                },
            ),
            Some(Token {
                tok: Tok::Sym("=>"),
                ..
            }),
        ) = (self.toks.get(self.i), self.toks.get(self.i + 1))
        else {
            return Ok(false);
        };
        // A name token is an identifier unless it is a boolean literal.
        if matches!(*var, "true" | "false") {
            return Err(Error::reserved(var, "a lambda variable").located(t.span()));
        }
        Ok(true)
    }

    fn lambda(&mut self) -> Result<Parsed, Error> {
        let Some(Tok::Name(var)) = self.peek() else {
            unreachable!("lambda_head saw a name")
        };
        let var = var.to_string();
        let start = self.here();
        self.i += 2;
        self.enter()?;
        self.bound.push(var);
        let body = self.expr()?;
        let var = self.bound.pop().expect("pushed above");
        self.leave();
        self.build_lambda(var, body, start)
    }

    fn build_lambda(&self, var: String, (body, d): Parsed, start: usize) -> Result<Parsed, Error> {
        let span = Span::new(start, span_of(&body).end);
        Ok((
            node(NodeKind::Lambda(var, Box::new(body)), span),
            self.depth(d)?,
        ))
    }

    /// The operators of `Or` down to `Product`, all left-associative, by precedence climbing
    /// over an explicit stack, so a long chain costs no recursion. A `(` pushes a [`Group`]
    /// instead of recursing, so parentheses cost no stack either; a lambda that starts a group
    /// (`"(" Expr ")"`) recurses, counted as the node it adds.
    fn binary(&mut self) -> Result<Parsed, Error> {
        let mut outer = Group::default();
        let mut groups: Vec<Group> = Vec::new();
        loop {
            let prefix = self.prefix();
            // At the start of a parenthesised group, with no prefix of its own.
            let group_start =
                prefix.is_empty() && groups.last().is_some_and(|g| g.operands.is_empty());
            if self.peek_sym("(") {
                self.i += 1;
                match groups.last_mut() {
                    Some(g) if group_start => g.parens += 1,
                    _ => self.open_group(&outer, &mut groups, prefix)?,
                }
                continue;
            }
            let operand = if group_start && self.lambda_head()? {
                self.lambda()?
            } else {
                self.unary(prefix)?
            };
            if let Some(result) = self.after_operand(&mut outer, &mut groups, operand)? {
                return Ok(result);
            }
        }
    }

    /// Pushes a group record. A record stands for a node above everything inside it, its own
    /// prefix operator or the operator pending in the group around it, except a first record
    /// with neither (`(a)` on its own). So past the limit the expression is too deep, and
    /// failing here bounds the records kept.
    fn open_group(
        &self,
        outer: &Group,
        groups: &mut Vec<Group>,
        prefix: Vec<(&'static str, usize)>,
    ) -> Result<(), Error> {
        let first_prefix = groups.first().map_or(&prefix, |g| &g.prefix);
        let first_adds = !first_prefix.is_empty() || !outer.operands.is_empty();
        // The nodes the records stand for, this one included, all above a leaf.
        let nodes = groups.len() + usize::from(first_adds);
        if self.depth_above + self.nesting + nodes + 1 > MAX_AST_DEPTH {
            return Err(Error::too_deep());
        }
        groups.push(Group {
            prefix,
            parens: 1,
            open: self.i - 1,
            ..Group::default()
        });
        Ok(())
    }

    /// Adds an operand to the innermost group and reads what follows it. `None` after a binary
    /// operator, when an operand is next. Otherwise the group ends: the outermost gives the
    /// whole expression; an inner one, closed by `)`, is an operand of the group around it.
    fn after_operand(
        &mut self,
        outer: &mut Group,
        groups: &mut Vec<Group>,
        mut operand: Parsed,
    ) -> Result<Option<Parsed>, Error> {
        loop {
            let g = match groups.last_mut() {
                Some(g) => g,
                None => &mut *outer,
            };
            if let Some((op, p)) = self.binary_op() {
                self.i += 1;
                g.operands.push(operand);
                self.reduce_while(&mut g.operands, &mut g.ops, p)?;
                g.ops.push((op, p));
                return Ok(None);
            }
            let mut inner = if g.operands.is_empty() {
                operand
            } else {
                g.operands.push(operand);
                self.reduce_while(&mut g.operands, &mut g.ops, 0)?;
                g.operands.pop().expect("one operand is left")
            };
            let Some(g) = groups.last_mut() else {
                return Ok(Some(inner));
            };
            self.expect(")")?;
            // The group's node stands with its parentheses: the innermost open `(` is the last
            // of the group's adjacent run.
            inner.0.span = Some(self.since(self.toks[g.open + g.parens - 1].at));
            operand = self.fields(Primary::Value(inner))?;
            // The innermost `(` of the group closed; the group itself ends with its last one.
            g.parens -= 1;
            if g.parens == 0 {
                let g = groups.pop().expect("the group just closed");
                operand = self.apply_prefix(g.prefix, operand)?;
            }
        }
    }

    /// The next token as a binary operator and its precedence.
    fn binary_op(&self) -> Option<(&'static str, u8)> {
        match self.peek()? {
            Tok::Sym(op) => binary_precedence(op).map(|p| (*op, p)),
            _ => None,
        }
    }

    /// Applies stacked operators of at least precedence `min` to the operands.
    fn reduce_while(
        &self,
        operands: &mut Vec<Parsed>,
        ops: &mut Vec<(&'static str, u8)>,
        min: u8,
    ) -> Result<(), Error> {
        while let Some(&(op, p)) = ops.last() {
            if p < min {
                break;
            }
            ops.pop();
            let (rhs, rd) = operands.pop().expect("a right operand");
            let (lhs, ld) = operands.pop().expect("a left operand");
            no_lambda([&lhs, &rhs])?;
            let d = self.depth(ld.max(rd))?;
            let span = span_of(&lhs).to(span_of(&rhs));
            let kind = NodeKind::Call {
                op: op_of(op),
                args: vec![lhs, rhs],
            };
            operands.push((node(kind, span), d));
        }
        Ok(())
    }

    /// `Unary ::= ("-" | "!") Unary | Postfix`, given the prefix operators already read. They
    /// apply innermost first; a minus before a numeral is not one of them (rule 4).
    fn unary(&mut self, prefix: Vec<(&'static str, usize)>) -> Result<Parsed, Error> {
        let operand = self.operand()?;
        self.apply_prefix(prefix, operand)
    }

    fn prefix(&mut self) -> Vec<(&'static str, usize)> {
        let mut prefix = Vec::new();
        loop {
            let op = match (self.peek(), self.toks.get(self.i + 1).map(|t| &t.tok)) {
                (Some(Tok::Sym("-")), Some(Tok::Numeral { .. })) => break,
                (Some(Tok::Sym("-")), _) => "neg",
                (Some(Tok::Sym("!")), _) => "!",
                _ => break,
            };
            prefix.push((op, self.here()));
            self.i += 1;
        }
        prefix
    }

    fn apply_prefix(
        &self,
        prefix: Vec<(&'static str, usize)>,
        (mut n, mut d): Parsed,
    ) -> Result<Parsed, Error> {
        for (op, at) in prefix.into_iter().rev() {
            no_lambda([&n])?;
            d = self.depth(d)?;
            let span = Span::new(at, span_of(&n).end);
            let kind = NodeKind::Call {
                op: op_of(op),
                args: vec![n],
            };
            n = node(kind, span);
        }
        Ok((n, d))
    }

    /// `Postfix`: a primary and its fields.
    fn operand(&mut self) -> Result<Parsed, Error> {
        let primary = if self.at_group() {
            Primary::Value(self.group()?)
        } else {
            self.leaf()?
        };
        self.fields(primary)
    }

    /// Whether the next primary nests: a list or a call. `binary` reads parentheses.
    fn at_group(&self) -> bool {
        match self.peek() {
            Some(Tok::Sym("[")) => true,
            Some(Tok::Name(n)) => {
                *n != "true"
                    && *n != "false"
                    && matches!(
                        self.toks.get(self.i + 1),
                        Some(Token {
                            tok: Tok::Sym("("),
                            ..
                        })
                    )
            }
            _ => false,
        }
    }

    /// `List` or `Call` (rule 10).
    fn group(&mut self) -> Result<Parsed, Error> {
        let at = self.here();
        self.enter()?;
        self.i += 1;
        let parsed = match self.toks[self.i - 1].tok {
            Tok::Sym(_) => self.list(at)?,
            _ => self.call(at)?,
        };
        self.leave();
        Ok(parsed)
    }

    fn list(&mut self, at: usize) -> Result<Parsed, Error> {
        let items = self.args("]")?;
        self.build_list(items, at)
    }

    /// The name is the previous token and `(` the next.
    fn call(&mut self, at: usize) -> Result<Parsed, Error> {
        let b = self.callable()?;
        self.i += 1;
        let args = self.args(")")?;
        self.build_call(b, args, at)
    }

    /// `Args? close`, after the opening token. No trailing comma (rule 6).
    fn args(&mut self, close: &str) -> Result<(Vec<Node>, usize), Error> {
        if self.peek_sym(close) {
            self.i += 1;
            return Ok((Vec::new(), 0));
        }
        let mut items = Vec::new();
        loop {
            items.push(self.expr()?);
            if !self.peek_sym(",") {
                break;
            }
            self.i += 1;
        }
        self.expect(close)?;
        Ok(unzip(items))
    }

    fn build_list(&self, (items, d): (Vec<Node>, usize), at: usize) -> Result<Parsed, Error> {
        no_lambda(&items)?;
        Ok((node(NodeKind::List(items), self.since(at)), self.depth(d)?))
    }

    fn callable(&self) -> Result<&'static Builtin, Error> {
        let t = &self.toks[self.i - 1];
        let Tok::Name(name) = t.tok else {
            unreachable!("at_group saw a name")
        };
        builtin(name).filter(|b| b.callable).ok_or_else(|| {
            Error::at(
                ErrorCode::UnknownFunction,
                t.span(),
                format!("{name} is not a builtin"),
            )
        })
    }

    fn build_call(
        &self,
        b: &'static Builtin,
        (args, d): (Vec<Node>, usize),
        at: usize,
    ) -> Result<Parsed, Error> {
        if !b.lambda_args {
            no_lambda(&args)?;
        }
        let span = self.since(at);
        if self.scope.has(b.since) {
            check_args(b, &args).map_err(|e| e.within(Some(span)))?;
        }
        Ok((node(NodeKind::Call { op: b, args }, span), self.depth(d)?))
    }

    /// A primary that does not nest: a number (signed by a minus before it, rule 4), a string,
    /// a boolean, or a bare name.
    fn leaf(&mut self) -> Result<Primary<'t>, Error> {
        let first = self.next()?;
        let at = first.at;
        let negative = first.tok == Tok::Sym("-");
        let t = if negative { self.next()? } else { first };
        let span = t.span();
        let lit = match t.tok {
            Tok::Numeral { int, frac } => {
                let decimal = Decimal {
                    negative,
                    int,
                    frac,
                };
                return self.number(decimal, at).map(Primary::Value);
            }
            _ if negative => unreachable!("prefix stops only before a minus and a numeral"),
            Tok::Str(s) => Lit::String(s),
            Tok::Name("true") => Lit::Bool(true),
            Tok::Name("false") => Lit::Bool(false),
            Tok::Name(name) => return Ok(Primary::Name(name, span)),
            _ => {
                return Err(Error::at(
                    ErrorCode::UnexpectedToken,
                    span,
                    "expected an operand",
                ))
            }
        };
        Ok(Primary::Value((node(NodeKind::Lit(lit), span), 1)))
    }

    /// `Postfix ::= Primary ("." Name)*`, lowered by rule 5.
    fn fields(&mut self, primary: Primary<'t>) -> Result<Parsed, Error> {
        let mut fields = Vec::new();
        while self.peek_sym(".") {
            self.i += 1;
            let t = self.next()?;
            match t.tok {
                Tok::Name(f @ ("true" | "false")) => {
                    return Err(Error::reserved(f, "a field name").located(t.span()))
                }
                Tok::Name(f) => fields.push((f, t.span())),
                _ => {
                    return Err(Error::at(
                        ErrorCode::UnexpectedToken,
                        t.span(),
                        "expected a field name",
                    ))
                }
            }
        }
        let (mut n, mut d, consumed) = match primary {
            Primary::Value((n, d)) => (n, d, 0),
            Primary::Name(name, span) => {
                let (n, consumed) = self.name(name, span, &fields)?;
                (n, 1, consumed)
            }
        };
        for &(field, field_span) in &fields[consumed..] {
            no_lambda([&n])?;
            d = self.depth(d)?;
            let span = span_of(&n).to(field_span);
            n = node(NodeKind::Get(Box::new(n), field.to_string()), span);
        }
        Ok((n, d))
    }

    /// A bare name with the fields after it (rule 5): a ref, a field path, or an enum member.
    /// Returns the node and how many fields it took; the rest become `get`.
    fn name(
        &self,
        name: &str,
        span: Span,
        fields: &[(&str, Span)],
    ) -> Result<(Node, usize), Error> {
        let lambda_bound = self.bound.iter().any(|b| b == name);
        if !lambda_bound && self.scope.enum_members(name).is_some() {
            let Some(&(member, member_span)) = fields.first() else {
                return Err(Error::bare_enum(name).located(span));
            };
            check_enum(self.scope, name, member).map_err(|e| e.located(member_span))?;
            let kind = NodeKind::Lit(Lit::Enum {
                name: name.to_string(),
                member: member.to_string(),
            });
            return Ok((node(kind, span.to(member_span)), 1));
        }
        let path: Vec<String> = std::iter::once(name)
            .chain(fields.iter().map(|f| f.0))
            .map(str::to_string)
            .collect();
        let span = fields.last().map_or(span, |f| span.to(f.1));
        check_ref(&path, self.scope, &self.bound).map_err(|e| e.located(span))?;
        Ok((node(NodeKind::Ref(path), span), fields.len()))
    }

    /// `Number ::= "-"? Numeral Unit?`, lowered by rules 1 to 3. The unit after the numeral is
    /// read by [`Self::unit`] (rule 6).
    fn number(&mut self, decimal: Decimal<'_>, at: usize) -> Result<Parsed, Error> {
        let unit = self.unit()?;
        let span = self.since(at);
        let range = || {
            Error::at(
                ErrorCode::NumberRange,
                span,
                "the literal rounds past the largest finite binary64",
            )
        };
        let lit = if let Some(unit) = unit {
            Lit::Quantity {
                value: unit.to_si(&decimal).ok_or_else(range)?,
                dim: unit.dim,
            }
        } else if decimal.frac.is_empty() {
            Lit::Integer(decimal.integer().ok_or_else(|| {
                Error::at(
                    ErrorCode::IntegerRange,
                    span,
                    "an integer literal outside ±(2^53 − 1)",
                )
            })?)
        } else {
            Lit::Quantity {
                value: decimal.to_f64().ok_or_else(range)?,
                dim: Dimension::new(),
            }
        };
        Ok((node(NodeKind::Lit(lit), span), 1))
    }

    /// `Unit` after a numeral (rule 6): a unit name, then every unit part glued to it, read as
    /// one unit. `None` when no unit name follows the numeral.
    fn unit(&mut self) -> Result<Option<Unit>, Error> {
        if !self.unit_name(self.i) {
            return Ok(None);
        }
        let start = self.i;
        self.i += 1;
        while let Some(n) = self.unit_part(self.i) {
            self.i += n;
        }
        let text: String = self.toks[start..self.i]
            .iter()
            .map(|t| match t.tok {
                Tok::Name(s) | Tok::Sym(s) => s,
                _ => unreachable!("a unit holds names and symbols"),
            })
            .collect();
        Unit::parse(&text).map(Some).map_err(|e| {
            unit_error(e, &text, ErrorCode::UnknownUnit).located(self.since(self.toks[start].at))
        })
    }

    /// Whether token `k` is a unit name: a named unit not followed by `(`, which makes it a call
    /// (grammar rule 4).
    fn unit_name(&self, k: usize) -> bool {
        matches!(self.toks.get(k), Some(Token { tok: Tok::Name(u), .. }) if units::named(u).is_some())
            && self.toks.get(k + 1).is_none_or(|t| t.tok != Tok::Sym("("))
    }

    /// Whether token `k` exists and follows token `k - 1` with no whitespace between them.
    fn glued(&self, k: usize) -> bool {
        k > 0
            && matches!((self.toks.get(k - 1), self.toks.get(k)), (Some(a), Some(b)) if a.end == b.at)
    }

    fn glued_sym(&self, k: usize, sym: &str) -> bool {
        self.glued(k) && matches!(self.toks[k].tok, Tok::Sym(s) if s == sym)
    }

    /// The number of tokens of the unit part `UnitPart` at token `k`, every token glued to the one
    /// before it: `.` or `/` and a unit name, or `/(`, unit names joined by `.`, and `)`. `None`
    /// when no whole part starts there.
    fn unit_part(&self, k: usize) -> Option<usize> {
        let unit = |j| self.glued(j) && self.unit_name(j);
        if (self.glued_sym(k, ".") || self.glued_sym(k, "/")) && unit(k + 1) {
            return Some(2);
        }
        if !(self.glued_sym(k, "/") && self.glued_sym(k + 1, "(")) {
            return None;
        }
        let mut j = k + 2;
        while unit(j) {
            if self.glued_sym(j + 1, ")") {
                return Some(j + 2 - k);
            }
            if !self.glued_sym(j + 1, ".") {
                return None;
            }
            j += 2;
        }
        None
    }
}

/// Nodes with their depths, as the nodes and the greatest depth.
fn unzip(items: Vec<Parsed>) -> (Vec<Node>, usize) {
    let d = items.iter().map(|p| p.1).max().unwrap_or(0);
    (items.into_iter().map(|p| p.0).collect(), d)
}
