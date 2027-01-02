// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Expression text and JSON values to the canonical AST, and back to text.
//!
//! [`lower`] implements `spec/grammar-and-lowering.md`: it turns one expression value of a source
//! document (expression text, a typed literal, a JSON scalar or array, or an AST node) into a
//! [`Node`], given the names in scope at that position ([`Scope`]). [`Node::to_json`] writes the
//! wire form, whose RFC 8785 bytes are what [`crate::jcs`] hashes; [`Node::from_json`] reads it
//! back; [`to_text`] prints a node as expression text that lowers to the same node.
//!
//! [`typecheck`] is the separate load step that types a [`Node`]: operand types, promotion,
//! unification and builtin signatures (`spec/types-numerics.md`, `spec/builtins.md`). Every error
//! but the printer's [`ErrorCode::NoTextForm`] is a load error.
//!
//! [`evaluate`] gives a typed node's value against [`Values`], the values of the names in scope,
//! or an [`EvalError`] whose [`EvalErrorCode`] is a registry code of kind evaluation, or
//! `unsupported` for a construct the crate does not evaluate yet.
//!
//! A node lowered from expression text carries its [`Span`] in that text, in UTF-16 code units.
//! Lexing and parsing errors carry the span of the token or node they stop at; typing and
//! evaluation errors the span of the innermost node that has one.
//!
//! ```
//! use ifcx_param::expr::{lower, to_text, NameKind, Scope};
//! use ifcx_param::jcs::{canonical_string, Value};
//!
//! let mut scope = Scope::new();
//! scope.declare("depth", NameKind::Input).unwrap();
//! let node = lower(&Value::String("= depth - 2mm".into()), &scope).unwrap();
//! assert_eq!(
//!     canonical_string(&node.to_json()).unwrap(),
//!     r#"{"args":[{"args":["depth"],"op":"ref"},{"args":[0.002,{"m":1}],"op":"lit"}],"op":"-"}"#
//! );
//! assert_eq!(to_text(&node).unwrap(), "= depth - 0.002 m");
//! ```

mod ast;
mod builtins;
mod eval;
pub(crate) use eval::{evaluate_tracking, past_string_cap, Charge};
mod lexer;
mod lower;
mod parser;
mod print;
mod scope;
mod types;
mod units;

use std::fmt;

use unicode_normalization::{is_nfc_quick, IsNormalized, UnicodeNormalization};

pub use ast::{Lit, Node, NodeKind};
pub(crate) use builtins::builtin;
pub use builtins::Builtin;
pub use eval::{
    evaluate, evaluate_metered, EvalError, EvalErrorCode, LookupMeter, Row, Val, Values,
};
pub(crate) use eval::{Defaults, Inputs, TableRows};
pub use lower::lower;
pub(crate) use lower::{lower_item, resolve_names};
pub use print::to_text;
pub(crate) use scope::after;
pub use scope::{NameKind, Scope};
pub(crate) use types::{field_name, MAX_LIST_LENGTH};
pub use types::{input_literal, typecheck, Column, Table, Type, TypeEnv, Typed};
pub use units::Dimension;
pub(crate) use units::{dimension, norm, on_step, ExactQuantity, Unit, AREA, VOLTAGE};

/// The AST depth limit, `limitAstDepth` in spec/limits.md: the nodes on the longest root-to-leaf
/// path, a `lit`'s arguments adding none. Lowering enforces it, and it also bounds the parser's
/// recursion: calls, lists and lambdas each add a node, while parentheses, which add none, are
/// read without recursion and may nest to any depth. At this depth the parser needs about
/// 1.3 MiB of stack in a debug build, for nested calls, and much less in a release build.
pub const MAX_AST_DEPTH: usize = 256;

/// An error from lowering, typing, reading a wire node, declaring a scope, or printing.
///
/// Every code but [`ErrorCode::NoTextForm`] is a load error ([Error kinds] of the spec sketch).
/// `NoTextForm` comes only from [`to_text`], a test aid, and is not a condition of the spec.
///
/// [Error kinds]: https://github.com/LTplus-AG/ifcx-param/blob/main/docs/spec-sketch.md#error-kinds
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Error {
    /// What went wrong, as a stable code.
    pub code: ErrorCode,
    /// Where the error stands in the expression text, for an error in text or in a node lowered
    /// from text: the token or node it was found at. In a JSON array of expression strings, the
    /// span is relative to one element's string.
    pub span: Option<Span>,
    /// A human-readable description.
    pub message: String,
}

/// A range of an expression string, in UTF-16 code units from its leading `=` (offset 0) to just
/// past the last unit; `start == end` marks a point, such as the end of the text. UTF-16 to match
/// JavaScript strings and CodeMirror positions (ADR 0020 D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Span {
    /// The first code unit.
    pub start: usize,
    /// The code unit just past the end.
    pub end: usize,
}

impl Span {
    pub(crate) fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// The empty span at `p`.
    pub(crate) fn point(p: usize) -> Self {
        Self::new(p, p)
    }

    /// The span from this one's start to `other`'s end.
    pub(crate) fn to(self, other: Span) -> Self {
        Self::new(self.start, other.end)
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}", self.start, self.end)
    }
}

/// The kind of an [`Error`]. These codes are this crate's, finer than the spec's and kept stable
/// so callers and tests can match on them. [`ErrorCode::registry_code`] maps each but
/// [`ErrorCode::NoTextForm`] to the code of the spec's registry, `spec/error-codes.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum ErrorCode {
    /// A character that starts no token: a lone `=`, `&` or `|`, or whitespace other than space,
    /// tab, LF and CR.
    UnexpectedCharacter,
    /// A numeral whose integer digits start with `0` and have more than one digit.
    LeadingZero,
    /// A string token that is unterminated, holds a raw control character or an unknown escape,
    /// or decodes to a lone surrogate.
    InvalidString,
    /// A token, or the end of the text, where the grammar allows none.
    UnexpectedToken,
    /// An integer literal outside ±(2^53 − 1) (lowering rule 3).
    IntegerRange,
    /// A number that rounds past the largest finite binary64 (open item G2).
    NumberRange,
    /// An expression past [`MAX_AST_DEPTH`]. In expression text it is reported at the start of
    /// the expression, and it takes priority over a later error once the parentheses, calls,
    /// lists and lambdas open before that error already prove the depth. Registry code
    /// `limitAstDepth`.
    TooDeep,
    /// A name that is not declared and not bound by a lambda (rule 5.3).
    UndeclaredName,
    /// `true` or `false` where an identifier is needed, or `handedness` declared.
    ReservedName,
    /// An enum name without `.member` (rule 5.2).
    BareEnum,
    /// A member the enum does not declare.
    UnknownMember,
    /// In a wire AST node, an enum member whose enum name a lambda variable around it shadows.
    /// Text cannot write it: there `DN.dn25` reads a field of the variable (rule 5.1).
    ShadowedEnum,
    /// A field path on a name that takes none (rule 5.4).
    FieldPath,
    /// A call to a name that is not a builtin (rule 10).
    UnknownFunction,
    /// A builtin called with the wrong number of arguments.
    Arity,
    /// A builtin argument that must be a literal or a name and is not (rules 7, 8 and 10), or a
    /// negative `pow` exponent.
    LiteralArgument,
    /// A `pow` exponent above the exponent limit, 16 (spec/limits.md). Registry
    /// code `limitPow`.
    PowLimit,
    /// A numeral in expression text or a quantity literal's `q` with more than 400 decimal
    /// digits, `limitDigits` (spec/limits.md). Registry code `limitDigits`.
    DigitsLimit,
    /// A unit after a numeral in expression text that is not a named or compound unit, such as
    /// `m/s/s` or `deg/s` (rule 6).
    UnknownUnit,
    /// A unit string holding more than 64 unit names on both sides of its `/` together,
    /// `limitUnitNames` (spec/limits.md). Registry code `limitUnitNames`.
    UnitNamesLimit,
    /// A dimension exponent outside ±(2^31 − 1), `limitExponent` (spec/limits.md): in a `lit` node's dimension
    /// object or a type typing computes. A unit within `limitUnitNames` cannot reach it.
    /// Registry code `limitExponent`.
    ExponentLimit,
    /// The `flatten` calls of one expression give more than 10,000 elements. Registry code
    /// `limitListLength`.
    ListLengthLimit,
    /// A lambda anywhere but as a direct argument of `map` (rule 11).
    LambdaPosition,
    /// `null` in an expression position (open item G3).
    Null,
    /// A JSON value of no shape allowed in an expression position, or a malformed typed literal:
    /// a `q` that is not an exact decimal, a `u` that is not a unit, or, in an input's literal, a
    /// unit that is not a named unit.
    InvalidValue,
    /// A wire AST node of the wrong shape.
    MalformedNode,
    /// A name declared twice in the shared namespace, or a repeat index equal to one.
    DuplicateName,
    /// A declared name or enum member id outside its grammar.
    InvalidId,
    /// An operand or argument of a type its operator or builtin does not take, types that do not
    /// unify where they must, or an expression or literal whose type is not the declared type.
    Type,
    /// A `lookup` whose table, keys, column or mode its table does not allow.
    Lookup,
    /// A node the printer cannot write as text: a quantity whose dimension needs more than
    /// `limitUnitNames` unit names, a call text cannot make, or an enum member under a lambda
    /// whose variable shadows its enum. A node that loads has none of the last two. Not a load
    /// error.
    NoTextForm,
}

impl ErrorCode {
    /// The crate's code, in the registry's spelling `[a-z][A-Za-z0-9]*`. Where the registry has
    /// a code for exactly this condition, it is that code.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnexpectedCharacter => "unexpectedCharacter",
            Self::LeadingZero => "leadingZero",
            Self::InvalidString => "invalidString",
            Self::UnexpectedToken => "unexpectedToken",
            Self::IntegerRange => "integerRange",
            Self::NumberRange => "numberRange",
            Self::TooDeep => "limitAstDepth",
            Self::UndeclaredName => "undeclaredName",
            Self::ReservedName => "reservedName",
            Self::BareEnum => "bareEnum",
            Self::UnknownMember => "unknownMember",
            Self::ShadowedEnum => "shadowedEnum",
            Self::FieldPath => "fieldPath",
            Self::UnknownFunction => "unknownFunction",
            Self::Arity => "arity",
            Self::LiteralArgument => "literalArgument",
            Self::PowLimit => "limitPow",
            Self::DigitsLimit => "limitDigits",
            Self::UnknownUnit => "unknownUnit",
            Self::UnitNamesLimit => "limitUnitNames",
            Self::ExponentLimit => "limitExponent",
            Self::ListLengthLimit => "limitListLength",
            Self::LambdaPosition => "lambdaPosition",
            Self::Null => "null",
            Self::InvalidValue => "invalidValue",
            Self::MalformedNode => "malformedNode",
            Self::DuplicateName => "duplicateName",
            Self::InvalidId => "invalidId",
            Self::Type => "type",
            Self::Lookup => "lookup",
            Self::NoTextForm => "noTextForm",
        }
    }

    /// The code of the spec's error-code registry (`spec/error-codes.md`) for this error, met in
    /// a definition's expressions or declarations: each limit code ([`ErrorCode::TooDeep`],
    /// [`ErrorCode::PowLimit`], [`ErrorCode::DigitsLimit`], [`ErrorCode::UnitNamesLimit`],
    /// [`ErrorCode::ExponentLimit`], [`ErrorCode::ListLengthLimit`]) is its `limit` code, and
    /// every other code but [`ErrorCode::NoTextForm`] is `load` (Annex C item 92).
    /// `None` for `NoTextForm`, a printer error.
    /// Document JSON errors map through
    /// [`JcsError::registry_code`](crate::jcs::JcsError::registry_code).
    pub fn registry_code(self) -> Option<&'static str> {
        match self {
            Self::TooDeep
            | Self::PowLimit
            | Self::DigitsLimit
            | Self::UnitNamesLimit
            | Self::ExponentLimit
            | Self::ListLengthLimit => Some(self.as_str()),
            Self::NoTextForm => None,
            _ => Some("load"),
        }
    }
}

impl Error {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            span: None,
            message: message.into(),
        }
    }

    pub(crate) fn at(code: ErrorCode, span: Span, message: impl Into<String>) -> Self {
        Self::new(code, message).located(span)
    }

    /// This error at `span` of the expression string.
    pub(crate) fn located(self, span: Span) -> Self {
        Self {
            span: Some(span),
            ..self
        }
    }

    /// This error, at `span` unless it has a span already: a node's error keeps the span of the
    /// innermost node that has one.
    pub(crate) fn within(self, span: Option<Span>) -> Self {
        Self {
            span: self.span.or(span),
            ..self
        }
    }

    pub(crate) fn not_in(op: &str, release: &str) -> Self {
        Self::new(
            ErrorCode::UnknownFunction,
            format!("{op} is not in release {release}"),
        )
    }

    pub(crate) fn too_deep() -> Self {
        Self::new(
            ErrorCode::TooDeep,
            format!("an expression deeper than {MAX_AST_DEPTH} nodes"),
        )
    }

    pub(crate) fn exponent_limit() -> Self {
        Self::new(
            ErrorCode::ExponentLimit,
            "a dimension exponent outside ±(2^31 − 1)",
        )
    }

    pub(crate) fn lambda_position() -> Self {
        Self::new(
            ErrorCode::LambdaPosition,
            "a lambda is allowed only as a direct argument of map",
        )
    }

    /// `true` or `false` where `what` (a name, a field, a lambda variable) is needed.
    pub(crate) fn reserved(literal: &str, what: &str) -> Self {
        Self::new(
            ErrorCode::ReservedName,
            format!("{literal} is a literal, not {what}"),
        )
    }

    pub(crate) fn bare_enum(name: &str) -> Self {
        Self::new(
            ErrorCode::BareEnum,
            format!("the enum name {name} is not a value"),
        )
    }
}

/// The code points of `s` when they are more than `max`.
pub(crate) fn chars_past(s: &str, max: usize) -> Option<usize> {
    // A string has no more code points than bytes.
    let n = if s.len() > max { s.chars().count() } else { 0 };
    (n > max).then_some(n)
}

/// A string for an error message: quoted, and cut to 32 characters, since a document string has
/// no length limit of its own.
pub(crate) fn excerpt(s: &str) -> String {
    let head: String = s.chars().take(32).collect();
    if head.len() < s.len() {
        format!("{head:?}...")
    } else {
        format!("{head:?}")
    }
}

/// What is wrong with a text of the code `notNfc`.
pub(crate) const NOT_NFC: &str =
    "the text is not in Unicode NFC, so it does not equal the text it looks like";

/// Whether `s` is in NFC, as every string of a canonical document and every stored string value
/// has to be (Annex C item 156).
pub(crate) fn is_nfc(s: &str) -> bool {
    s.is_ascii() || nfc(s) == s
}

/// A string in NFC; most strings already are, and those are copied without normalising.
pub(crate) fn nfc(s: &str) -> String {
    match is_nfc_quick(s.chars()) {
        IsNormalized::Yes => s.to_string(),
        _ => s.nfc().collect(),
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.span {
            Some(at) => write!(f, "{} at {at}: {}", self.code.as_str(), self.message),
            None => write!(f, "{}: {}", self.code.as_str(), self.message),
        }
    }
}

impl std::error::Error for Error {}

/// `[A-Za-z_][A-Za-z0-9_]*` other than `true` and `false`: what text can write as a name, a
/// field, a lambda variable or a ref segment (rule 5).
pub(crate) fn is_identifier(s: &str) -> bool {
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && s != "true"
        && s != "false"
}

/// The id grammar: `[A-Za-z][A-Za-z0-9_]*` other than `true` and `false` (Annex C item 46).
pub(crate) fn is_id(s: &str) -> bool {
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b) if b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && s != "true"
        && s != "false"
}
