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
use std::fmt::{self, Write as _};

/// Nesting limit of [`parse`] and the writers, equal to the TypeScript `JCS_MAX_DEPTH`. It guards
/// against runaway recursion and is not a normative limit: [`parse_document`] applies the spec's
/// limit, [`MAX_DOCUMENT_DEPTH`]. A scalar at the root has depth 0; each container adds one.
/// The recursive parser and writer need about 0.5 MiB of stack at this depth in a release
/// build and 2 MiB in a debug build.
pub const MAX_DEPTH: usize = 1024;

/// The JSON nesting depth limit of a document, 600, a load error past it (`limitJsonDepth`,
/// provisional in spec/limits.md, which counts a source document in canonical form; this counts
/// the form parsed). Depth counts as for [`MAX_DEPTH`], and a limit of N allows N.
pub const MAX_DOCUMENT_DEPTH: usize = 600;

/// A JSON value. Object members are keyed by name, so a name cannot repeat.
#[derive(Debug, Clone, PartialEq)]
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
    let mut out = String::new();
    write_value(&mut out, value, 0)?;
    Ok(out)
}

/// The RFC 8785 canonical form of a value, as UTF-8 bytes.
pub fn canonical_bytes(value: &Value) -> Result<Vec<u8>, JcsError> {
    canonical_string(value).map(String::into_bytes)
}

fn write_value(out: &mut String, value: &Value, depth: usize) -> Result<(), JcsError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(x) => write_number(out, *x)?,
        Value::String(s) => write_string(out, s),
        Value::Array(items) => {
            enter(depth)?;
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(out, item, depth + 1)?;
            }
            out.push(']');
        }
        Value::Object(members) => {
            enter(depth)?;
            // RFC 8785 section 3.2.3: sort by UTF-16 code units, not by code point or UTF-8
            // byte. They differ when a name holds a character above U+FFFF next to one in
            // U+E000..=U+FFFF. Names are unique (`BTreeMap`), so there is no tie to break.
            let mut sorted: Vec<(&String, &Value)> = members.iter().collect();
            sorted.sort_by_cached_key(|(name, _)| name.encode_utf16().collect::<Vec<u16>>());
            out.push('{');
            for (i, (key, member)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                write_value(out, member, depth + 1)?;
            }
            out.push('}');
        }
    }
    Ok(())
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
fn write_string(out: &mut String, s: &str) {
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
                // Writing to a String cannot fail.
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
pub(crate) fn write_number(out: &mut String, x: f64) -> Result<(), JcsError> {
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
        out.extend(std::iter::repeat_n(
            '0',
            usize::try_from(n - k).unwrap_or(0),
        ));
    } else if 0 < n && n <= 21 {
        let split = usize::try_from(n).unwrap_or(0);
        out.push_str(&digits[..split]);
        out.push('.');
        out.push_str(&digits[split..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', usize::try_from(-n).unwrap_or(0)));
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
    let value = p.value(0)?;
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

    fn value(&mut self, depth: usize) -> Result<Value, JcsError> {
        match self.peek() {
            None => Err(self.syntax("unexpected end of input")),
            Some(b'n') => self.literal("null", Value::Null),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'"') => self.string().map(Value::String),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.object(depth),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => Err(self.syntax("unexpected character")),
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, JcsError> {
        enter_within(depth, self.max_depth)?;
        self.pos += 1; // [
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            self.skip_ws();
            items.push(self.value(depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(self.syntax("expected ',' or ']'")),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, JcsError> {
        enter_within(depth, self.max_depth)?;
        self.pos += 1; // {
        let mut members = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(members));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.syntax("expected a member name"));
            }
            let key = self.string()?;
            self.skip_ws();
            self.expect(b':', "expected ':'")?;
            if members.contains_key(&key) {
                // Reported before the value is read, so the first problem in document order
                // wins over a malformed or too deeply nested value after the repeated name.
                return Err(JcsError::DuplicateKey { key });
            }
            self.skip_ws();
            let member = self.value(depth + 1)?;
            members.insert(key, member);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(members));
                }
                _ => return Err(self.syntax("expected ',' or '}'")),
            }
        }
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
