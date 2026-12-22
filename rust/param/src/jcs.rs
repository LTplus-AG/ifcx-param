// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! RFC 8785 (JSON Canonicalization Scheme) serialisation.
//!
//! Every ifcx-param hash is SHA-256 over these bytes (spec sketch, Hashes), so the output must
//! match the TypeScript canonicaliser in ifc-lite (`packages/ifcx/src/param/jcs.ts`) byte for
//! byte. `tests/vectors/jcs/rfc8785.json` is the shared vector file that gates both.
//!
//! The output follows RFC 8785 section 3.2: no whitespace, object members sorted by the UTF-16
//! code units of the name, numbers as ECMAScript `Number::toString`, strings with the minimal
//! escape set of section 3.2.2.2.
//!
//! Number formatting uses the standard library's shortest round-trip digits (`{:e}`), which is
//! integer arithmetic only, and lays them out by the ECMAScript rules. It calls no platform
//! `libm` function and no FMA, so it is identical on x86_64, aarch64 and wasm32 (ADR 0004).
//! CI runs `tests/jcs.rs` on x86_64 and aarch64 and compiles wasm32; a wasm32 test run comes
//! with the maths-library PR (implementation plan, m0d).
//! Parsing uses `str::parse::<f64>`, which rounds to nearest, ties to even.

use std::collections::BTreeMap;
use std::fmt;

/// Nesting limit of [`parse`] and the writers, equal to the TypeScript `JCS_MAX_DEPTH`. It bounds
/// their work stacks and is not a normative limit: [`parse_document`] applies the spec's
/// limit, [`MAX_DOCUMENT_DEPTH`]. A scalar at the root has depth 0; each container adds one.
pub const MAX_DEPTH: usize = 1024;

/// The JSON nesting depth limit of a document, 600, a load error past it (`limitJsonDepth`,
/// provisional in spec/limits.md, which counts a document in canonical form: a source document
/// is counted as parsed, and again once it is lowered). Depth counts as for [`MAX_DEPTH`], and a
/// limit of N allows N.
pub const MAX_DOCUMENT_DEPTH: usize = 600;

/// A JSON value. Object members are keyed by name, so a name cannot repeat.
#[derive(Debug, PartialEq)]
pub enum Value {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A binary64 number. NaN and infinities are accepted here and rejected when serialised.
    /// NaN is not equal to itself, so a `Value` holding one is not equal to its own clone.
    Number(f64),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<Value>),
    /// An object, its members sorted by name.
    Object(BTreeMap<String, Value>),
}

/// Clones without recursing: a document nests up to [`MAX_DEPTH`] levels, and a derived clone
/// took a few stack frames per level, past a 1 MB stack at [`MAX_DOCUMENT_DEPTH`].
impl Clone for Value {
    fn clone(&self) -> Value {
        self.rebuild(|_| None)
    }
}

impl Value {
    /// A copy of `self` with each value for which `replace` returns a replacement replaced,
    /// and not entered; `replace` sees each value from the root down, each container before
    /// its items. Walks with a stack of its own; [`Clone`] is built on it.
    pub(crate) fn rebuild(&self, mut replace: impl FnMut(&Value) -> Option<Value>) -> Value {
        // An array or object being copied: what is copied so far, what is left, and for an
        // object the name of the member being copied.
        enum Open<'a> {
            Array(Vec<Value>, std::slice::Iter<'a, Value>),
            Object(
                BTreeMap<String, Value>,
                std::collections::btree_map::Iter<'a, String, Value>,
                Option<&'a String>,
            ),
        }
        // An array or object to open, or the copy of any other value or the replacement.
        fn open<'a>(
            v: &'a Value,
            replace: &mut impl FnMut(&Value) -> Option<Value>,
        ) -> Result<Open<'a>, Value> {
            if let Some(r) = replace(v) {
                return Err(r);
            }
            match v {
                Value::Array(a) => Ok(Open::Array(Vec::with_capacity(a.len()), a.iter())),
                Value::Object(m) => Ok(Open::Object(BTreeMap::new(), m.iter(), None)),
                Value::Null => Err(Value::Null),
                Value::Bool(b) => Err(Value::Bool(*b)),
                Value::Number(n) => Err(Value::Number(*n)),
                Value::String(s) => Err(Value::String(s.clone())),
            }
        }
        let mut stack = match open(self, &mut replace) {
            Ok(o) => vec![o],
            Err(copy) => return copy,
        };
        loop {
            let next = match stack.last_mut().expect("an open value") {
                Open::Array(_, items) => items.next(),
                Open::Object(_, members, name) => members.next().map(|(k, v)| {
                    *name = Some(k);
                    v
                }),
            };
            // A copy finished: a member that needs no opening, or the open value on top.
            let copy = match next.map(|v| open(v, &mut replace)) {
                Some(Ok(o)) => {
                    stack.push(o);
                    continue;
                }
                Some(Err(copy)) => copy,
                None => match stack.pop().expect("an open value") {
                    Open::Array(items, _) => Value::Array(items),
                    Open::Object(members, ..) => Value::Object(members),
                },
            };
            match stack.last_mut() {
                None => return copy,
                Some(Open::Array(items, _)) => items.push(copy),
                Some(Open::Object(members, _, name)) => {
                    members.insert(name.expect("a member being copied").clone(), copy);
                }
            }
        }
    }
}

/// A value or input that has no RFC 8785 serialisation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum JcsError {
    /// NaN, an infinity, or a number literal beyond binary64 range.
    NonFiniteNumber,
    /// A `\u` escape that is half of a surrogate pair. RFC 8785 requires well-formed UTF-16, and
    /// a Rust `String` cannot hold one, so only the parser can meet it. `offset` is a byte
    /// offset into the input text.
    LoneSurrogate {
        /// Byte offset of the escape.
        offset: usize,
    },
    /// Nesting beyond the limit: [`MAX_DEPTH`], or [`MAX_DOCUMENT_DEPTH`] for
    /// [`parse_document`].
    TooDeep {
        /// The limit that was exceeded.
        limit: usize,
    },
    /// An object member name that occurs twice. RFC 8785 section 3.1 forbids it, and a duplicate
    /// member name is a load error in the spec, so it is rejected, not resolved.
    DuplicateKey {
        /// The repeated name.
        key: String,
    },
    /// The text is not JSON (RFC 8259). `offset` is a byte offset into the input.
    Syntax {
        /// Byte offset where parsing failed.
        offset: usize,
        /// What was expected or found.
        message: &'static str,
    },
}

impl JcsError {
    /// The code the TypeScript implementation reports for the same input, where it has one.
    /// `duplicate-key` and `invalid-json` have no TypeScript counterpart: it takes parsed
    /// JavaScript values, so `JSON.parse` has already merged or refused such input.
    /// When a document has several errors, this reports the first in document order. TypeScript
    /// reports the first in sorted key order, so the codes can differ; both reject the input.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NonFiniteNumber => "non-finite-number",
            Self::LoneSurrogate { .. } => "lone-surrogate",
            Self::TooDeep { .. } => "too-deep",
            Self::DuplicateKey { .. } => "duplicate-key",
            Self::Syntax { .. } => "invalid-json",
        }
    }

    /// The code of the spec's error-code registry (`spec/error-codes.md`) when the error is met
    /// while loading a document: nesting is `limitJsonDepth`, since both limits exceed
    /// [`MAX_DOCUMENT_DEPTH`], and every other error `load`, which the registry keeps provisional
    /// (open item E2).
    pub fn registry_code(&self) -> &'static str {
        match self {
            Self::TooDeep { .. } => "limitJsonDepth",
            _ => "load",
        }
    }
}

impl fmt::Display for JcsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteNumber => f.write_str("number has no JSON representation"),
            Self::LoneSurrogate { offset } => {
                write!(f, "unpaired surrogate escape at byte {offset}")
            }
            Self::TooDeep { limit } => write!(f, "nesting exceeds the depth limit of {limit}"),
            Self::DuplicateKey { key } => write!(f, "duplicate member name {key:?}"),
            Self::Syntax { offset, message } => {
                write!(f, "invalid JSON at byte {offset}: {message}")
            }
        }
    }
}

impl std::error::Error for JcsError {}

/// The RFC 8785 canonical form of a value, as a string.
pub fn canonical_string(value: &Value) -> Result<String, JcsError> {
    // Room for about all of it at once, so that a large text is not held twice as it grows.
    let mut size = 0;
    let mut rest = vec![value];
    while let Some(v) = rest.pop() {
        size += match v {
            Value::Null | Value::Bool(_) | Value::Number(_) => 8,
            Value::String(s) => s.len() + 3,
            Value::Array(items) => {
                rest.extend(items);
                3
            }
            Value::Object(members) => {
                rest.extend(members.values());
                members.keys().map(|k| k.len() + 3).sum::<usize>() + 3
            }
        };
    }
    let mut out = String::with_capacity(size);
    write_value(&mut out, value)?;
    Ok(out)
}

/// The RFC 8785 canonical form of a value, as UTF-8 bytes.
pub fn canonical_bytes(value: &Value) -> Result<Vec<u8>, JcsError> {
    canonical_string(value).map(String::into_bytes)
}

/// Where the writers put canonical text: a string that holds it, or a hash that does not. Writing
/// to one cannot fail.
pub(crate) trait Sink: fmt::Write {
    fn push_str(&mut self, s: &str) {
        let _ = self.write_str(s);
    }

    fn push(&mut self, c: char) {
        let _ = self.write_char(c);
    }
}

impl<W: fmt::Write> Sink for W {}

/// A [`Sink`] that keeps only how many bytes of canonical text it was given.
#[derive(Debug, Default)]
pub(crate) struct Length(pub(crate) u64);

impl fmt::Write for Length {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 = self.0.saturating_add(s.len() as u64);
        Ok(())
    }
}

/// Writes `value` without recursing, the arrays and objects open around it kept on a stack, so a
/// value as deep as [`MAX_DEPTH`] allows writes on a small stack.
pub(crate) fn write_value(out: &mut impl Sink, value: &Value) -> Result<(), JcsError> {
    // The items or members left of an array or object being written.
    enum Rest<'a> {
        Array(std::slice::Iter<'a, Value>),
        Object(std::vec::IntoIter<(&'a String, &'a Value)>),
    }
    // Each open array or object, and whether one of its items or members was written yet.
    let mut open: Vec<(Rest, bool)> = Vec::new();
    let mut value = value;
    loop {
        match value {
            Value::Null => out.push_str("null"),
            Value::Bool(true) => out.push_str("true"),
            Value::Bool(false) => out.push_str("false"),
            Value::Number(x) => write_number(out, *x)?,
            Value::String(s) => write_string(out, s),
            Value::Array(items) => {
                enter(open.len())?;
                out.push('[');
                open.push((Rest::Array(items.iter()), false));
            }
            Value::Object(members) => {
                enter(open.len())?;
                // RFC 8785 section 3.2.3: sort by UTF-16 code units, not by code point or UTF-8
                // byte. They differ when a name holds a character above U+FFFF next to one in
                // U+E000..=U+FFFF. Names are unique (`BTreeMap`), so there is no tie to break.
                let mut sorted: Vec<(&String, &Value)> = members.iter().collect();
                sorted.sort_by_cached_key(|(name, _)| name.encode_utf16().collect::<Vec<u16>>());
                out.push('{');
                open.push((Rest::Object(sorted.into_iter()), false));
            }
        }
        // The next item or member of the innermost open value, closing each one that is done.
        loop {
            let Some((rest, written)) = open.last_mut() else {
                return Ok(());
            };
            let next = match rest {
                Rest::Array(items) => items.next().map(|item| (None, item)),
                Rest::Object(members) => members.next().map(|(k, v)| (Some(k), v)),
            };
            let Some((name, next)) = next else {
                out.push(if matches!(rest, Rest::Array(_)) {
                    ']'
                } else {
                    '}'
                });
                open.pop();
                continue;
            };
            if std::mem::replace(written, true) {
                out.push(',');
            }
            if let Some(name) = name {
                write_string(out, name);
                out.push(':');
            }
            value = next;
            break;
        }
    }
}

fn enter(depth: usize) -> Result<(), JcsError> {
    enter_within(depth, MAX_DEPTH)
}

fn enter_within(depth: usize, max: usize) -> Result<(), JcsError> {
    if depth >= max {
        Err(JcsError::TooDeep { limit: max })
    } else {
        Ok(())
    }
}

/// RFC 8785 section 3.2.2.2: `"` and `\` and the short forms `\b \t \n \f \r`, any other
/// control character as lowercase `\u00xx`, everything else literal (including U+007F,
/// U+2028 and U+2029). No normalisation is applied.
pub(crate) fn write_string(out: &mut impl Sink, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < '\u{20}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// ECMAScript `Number::toString(x)` with radix 10 (ECMA-262, 6.1.6.1.20), which RFC 8785
/// section 3.2.2.3 adopts.
///
/// With `s` the `k` shortest digits that round-trip and `n` the decimal exponent such that the
/// value is `0.s × 10^n`:
/// - `k <= n <= 21`: the digits, then `n - k` zeros;
/// - `0 < n <= 21`: the digits with a point after the first `n`;
/// - `-6 < n <= 0`: `0.`, `-n` zeros, the digits;
/// - otherwise exponent form, `d[.ddd]e±(n-1)`.
///
/// Rust's `{:e}` supplies the shortest digits `s` and `n - 1`. ECMAScript picks, among the
/// shortest digit strings that round-trip, the one nearest the value, and the even one when
/// two are equally near (1424953923781206.25 is `...206.2`). Rust's shortest output rounds such
/// a tie up (`...206.3`), so the digits are re-rendered by exact formatting at the same
/// length, which rounds ties to even, and used when they still read back as `x`. That fails
/// only where the nearest digits fall outside the narrower rounding interval below a power of
/// two; then the shortest output is the only candidate and is kept. `tests/jcs.rs` checks the
/// result against V8.
pub(crate) fn write_number(out: &mut impl Sink, x: f64) -> Result<(), JcsError> {
    if !x.is_finite() {
        return Err(JcsError::NonFiniteNumber);
    }
    if x == 0.0 {
        // Covers -0, which ECMAScript prints as "0" and RFC 8785 requires the same.
        out.push('0');
        return Ok(());
    }
    if x < 0.0 {
        out.push('-');
    }
    let ax = x.abs();
    if ax < 9_007_199_254_740_992.0 && (ax as u64) as f64 == ax {
        // Below 2^53 the spacing is at most 1, so an integer's digits, with trailing zeros as
        // padding, are the shortest round-tripping digits and there is no tie to break.
        // ECMAScript prints them positionally (n <= 16 <= 21).
        let _ = write!(out, "{}", ax as u64);
        return Ok(());
    }
    let mut sci = format!("{:e}", ax);
    let digit_count = sci
        .bytes()
        .take_while(|b| *b != b'e')
        .filter(u8::is_ascii_digit)
        .count();
    let nearest = format!("{:.*e}", digit_count.saturating_sub(1), ax);
    if nearest != sci && nearest.parse::<f64>().is_ok_and(|y| y == ax) {
        sci = nearest;
    }
    let (mantissa, exponent) = sci
        .split_once('e')
        .expect("LowerExp output for a finite number has an exponent");
    let exp10: i32 = exponent
        .parse()
        .expect("LowerExp exponent is a decimal integer");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = i32::try_from(digits.len()).expect("a binary64 has at most 17 shortest digits");
    let n = exp10 + 1;

    if k <= n && n <= 21 {
        out.push_str(&digits);
        (k..n).for_each(|_| out.push('0'));
    } else if 0 < n && n <= 21 {
        let split = usize::try_from(n).unwrap_or(0);
        out.push_str(&digits[..split]);
        out.push('.');
        out.push_str(&digits[split..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        (n..0).for_each(|_| out.push('0'));
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let _ = write!(out, "e{exp10:+}");
    }
    Ok(())
}

/// Parse JSON text (RFC 8259) into a [`Value`].
///
/// Numbers are read as the nearest binary64 value, ties to even; a literal beyond binary64
/// range is [`JcsError::NonFiniteNumber`]. A repeated member name is
/// [`JcsError::DuplicateKey`]. A `\u` escape that is not half of a valid surrogate pair is
/// [`JcsError::LoneSurrogate`]. Nesting beyond [`MAX_DEPTH`] is [`JcsError::TooDeep`].
pub fn parse(json: &str) -> Result<Value, JcsError> {
    parse_within(json, MAX_DEPTH)
}

/// [`parse`] for a document: nesting beyond [`MAX_DOCUMENT_DEPTH`] is [`JcsError::TooDeep`], a
/// load error with the registry code `limitJsonDepth`.
pub fn parse_document(json: &str) -> Result<Value, JcsError> {
    parse_within(json, MAX_DOCUMENT_DEPTH)
}

fn parse_within(json: &str, max_depth: usize) -> Result<Value, JcsError> {
    let mut p = Parser {
        text: json,
        bytes: json.as_bytes(),
        pos: 0,
        max_depth,
    };
    p.skip_ws();
    let value = p.value()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(p.syntax("unexpected text after the value"));
    }
    Ok(value)
}

/// Decodes the RFC 8259 string starting at the `"` at byte `start` of `text`: its value and the
/// byte offset after its closing quote. Error offsets are into `text`. Expression text uses the
/// JSON string syntax, so its lexer decodes string tokens here.
pub(crate) fn decode_string(text: &str, start: usize) -> Result<(String, usize), JcsError> {
    let mut p = Parser {
        text,
        bytes: text.as_bytes(),
        pos: start,
        max_depth: MAX_DEPTH,
    };
    let s = p.string()?;
    Ok((s, p.pos))
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    max_depth: usize,
}

impl Parser<'_> {
    fn syntax(&self, message: &'static str) -> JcsError {
        JcsError::Syntax {
            offset: self.pos,
            message,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8, message: &'static str) -> Result<(), JcsError> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.syntax(message))
        }
    }

    fn literal(&mut self, word: &'static str, value: Value) -> Result<Value, JcsError> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.syntax("invalid literal"))
        }
    }

    /// The value at the cursor, read without recursing: the arrays and objects open around the
    /// cursor are kept on a stack, since a document nests up to [`MAX_DEPTH`] levels and a frame
    /// per level ran past a 1 MB stack. Problems are found in document order.
    fn value(&mut self) -> Result<Value, JcsError> {
        // An array or object being read, and for an object the name of the member being read.
        enum Open {
            Array(Vec<Value>),
            Object(BTreeMap<String, Value>, String),
        }
        let mut open: Vec<Open> = Vec::new();
        loop {
            // A value starts at the cursor: a scalar, an empty array or object, or the first
            // member of one, which is read next.
            let mut done = match self.peek() {
                None => return Err(self.syntax("unexpected end of input")),
                Some(b'n') => self.literal("null", Value::Null)?,
                Some(b't') => self.literal("true", Value::Bool(true))?,
                Some(b'f') => self.literal("false", Value::Bool(false))?,
                Some(b'"') => Value::String(self.string()?),
                Some(b'-' | b'0'..=b'9') => self.number()?,
                Some(c @ (b'[' | b'{')) => {
                    enter_within(open.len(), self.max_depth)?;
                    self.pos += 1;
                    self.skip_ws();
                    match (c, self.peek()) {
                        (b'[', Some(b']')) => {
                            self.pos += 1;
                            Value::Array(Vec::new())
                        }
                        (b'{', Some(b'}')) => {
                            self.pos += 1;
                            Value::Object(BTreeMap::new())
                        }
                        (b'[', _) => {
                            open.push(Open::Array(Vec::new()));
                            continue;
                        }
                        _ => {
                            let name = self.member_name(&BTreeMap::new())?;
                            open.push(Open::Object(BTreeMap::new(), name));
                            continue;
                        }
                    }
                }
                Some(_) => return Err(self.syntax("unexpected character")),
            };
            // `done` is the next item or member of the innermost open value; each value it
            // closes is in turn the next of the one around it.
            loop {
                match open.last_mut() {
                    None => return Ok(done),
                    Some(Open::Array(items)) => {
                        items.push(done);
                        self.skip_ws();
                        match self.peek() {
                            Some(b',') => {
                                self.pos += 1;
                                self.skip_ws();
                                break;
                            }
                            Some(b']') => self.pos += 1,
                            _ => return Err(self.syntax("expected ',' or ']'")),
                        }
                    }
                    Some(Open::Object(members, name)) => {
                        members.insert(std::mem::take(name), done);
                        self.skip_ws();
                        match self.peek() {
                            Some(b',') => {
                                self.pos += 1;
                                *name = self.member_name(members)?;
                                break;
                            }
                            Some(b'}') => self.pos += 1,
                            _ => return Err(self.syntax("expected ',' or '}'")),
                        }
                    }
                }
                done = match open.pop().expect("an open value") {
                    Open::Array(items) => Value::Array(items),
                    Open::Object(members, _) => Value::Object(members),
                };
            }
        }
    }

    /// A member name and its `:`, the cursor then at its value. A name `members` already holds
    /// is reported before the value is read, so the first problem in document order wins over
    /// a malformed or too deeply nested value after the repeated name.
    fn member_name(&mut self, members: &BTreeMap<String, Value>) -> Result<String, JcsError> {
        self.skip_ws();
        if self.peek() != Some(b'"') {
            return Err(self.syntax("expected a member name"));
        }
        let key = self.string()?;
        self.skip_ws();
        self.expect(b':', "expected ':'")?;
        if members.contains_key(&key) {
            return Err(JcsError::DuplicateKey { key });
        }
        self.skip_ws();
        Ok(key)
    }

    /// RFC 8259 number grammar: `-? (0 | [1-9][0-9]*) (. [0-9]+)? ([eE] [+-]? [0-9]+)?`.
    /// `str::parse::<f64>` accepts more (`inf`, `1.`, `+1`), so the grammar is checked first.
    fn number(&mut self) -> Result<Value, JcsError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err(self.syntax("expected a digit")),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.syntax("expected a digit after '.'"));
            }
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.syntax("expected a digit in the exponent"));
            }
            self.digits();
        }
        let x: f64 = self.text[start..self.pos]
            .parse()
            .map_err(|_| self.syntax("invalid number"))?;
        if x.is_finite() {
            Ok(Value::Number(x))
        } else {
            Err(JcsError::NonFiniteNumber)
        }
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
    }

    fn hex4(&mut self) -> Result<u32, JcsError> {
        let end = self.pos + 4;
        let digits = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| self.syntax("truncated \\u escape"))?;
        let mut v = 0;
        for (i, d) in digits.iter().enumerate() {
            let Some(n) = char::from(*d).to_digit(16) else {
                self.pos += i;
                return Err(self.syntax("invalid \\u escape"));
            };
            v = v * 16 + n;
        }
        self.pos = end;
        Ok(v)
    }

    /// A string literal, from the opening quote to the closing one.
    fn string(&mut self) -> Result<String, JcsError> {
        self.pos += 1; // opening quote
        let mut out = String::new();
        loop {
            // The delimiters are ASCII, so a run between them is a whole `str` slice.
            let run = self.pos;
            while let Some(b) = self.peek() {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            out.push_str(&self.text[run..self.pos]);
            match self.peek() {
                None => return Err(self.syntax("unterminated string")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    let escape_start = self.pos;
                    self.pos += 1;
                    let Some(e) = self.peek() else {
                        return Err(self.syntax("unterminated string"));
                    };
                    self.pos += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => out.push(self.unicode_escape(escape_start)?),
                        _ => {
                            self.pos -= 1;
                            return Err(self.syntax("invalid escape"));
                        }
                    }
                }
                Some(_) => return Err(self.syntax("control character in string")),
            }
        }
    }

    /// The code point of a `\uXXXX` escape (the `\u` is consumed), joining a surrogate pair.
    fn unicode_escape(&mut self, escape_start: usize) -> Result<char, JcsError> {
        let lone = || JcsError::LoneSurrogate {
            offset: escape_start,
        };
        let first = self.hex4()?;
        match first {
            0xDC00..=0xDFFF => Err(lone()),
            0xD800..=0xDBFF => {
                if !self.bytes[self.pos..].starts_with(b"\\u") {
                    return Err(lone());
                }
                self.pos += 2;
                let second = self.hex4()?;
                if !(0xDC00..=0xDFFF).contains(&second) {
                    return Err(lone());
                }
                let code = 0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00);
                char::from_u32(code).ok_or_else(lone)
            }
            _ => char::from_u32(first).ok_or_else(lone),
        }
    }
}
