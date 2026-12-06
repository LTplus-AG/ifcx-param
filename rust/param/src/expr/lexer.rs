// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lexical grammar of `spec/grammar-and-lowering.md`.

use unicode_normalization::UnicodeNormalization;

use super::{Error, ErrorCode};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tok<'a> {
    /// `Digits ("." Digits)?`: the integer and fraction digits.
    Numeral {
        int: &'a str,
        frac: &'a str,
    },
    Name(&'a str),
    /// A string token, decoded and in NFC.
    Str(String),
    /// An operator or punctuation symbol.
    Sym(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Token<'a> {
    pub tok: Tok<'a>,
    /// Byte offset of the token's first character in the expression string.
    pub at: usize,
}

/// Longest match first: every two-character symbol before the one-character ones.
const SYMBOLS: [&str; 20] = [
    "=>", "||", "&&", "==", "!=", "<=", ">=", "<", ">", "+", "-", "*", "/", "!", "(", ")", "[",
    "]", ",", ".",
];

/// Splits `text` into tokens. `base` is the byte offset of `text` in the expression string, so
/// token and error offsets count from its leading `=`.
pub(crate) fn tokenize(text: &str, base: usize) -> Result<Vec<Token<'_>>, Error> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
            i += 1;
            continue;
        }
        let at = base + i;
        let start = i;
        let tok = if b.is_ascii_digit() {
            i = digits_end(bytes, i);
            let int = &text[start..i];
            let frac = if bytes.get(i) == Some(&b'.')
                && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
            {
                let from = i + 1;
                i = digits_end(bytes, from);
                &text[from..i]
            } else {
                ""
            };
            if int.len() > 1 && int.starts_with('0') {
                return Err(Error::at(
                    ErrorCode::LeadingZero,
                    at,
                    format!("leading zero in numeral {}", &text[start..i]),
                ));
            }
            Tok::Numeral { int, frac }
        } else if b.is_ascii_alphabetic() || b == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            Tok::Name(&text[start..i])
        } else if b == b'"' {
            let (s, end) = string(text, i, base)?;
            i = end;
            Tok::Str(s)
        } else if let Some(sym) = SYMBOLS.iter().find(|s| text[i..].starts_with(**s)) {
            i += sym.len();
            Tok::Sym(sym)
        } else {
            let c = text[i..]
                .chars()
                .next()
                .expect("i is a char boundary below the length");
            return Err(Error::at(
                ErrorCode::UnexpectedCharacter,
                at,
                format!("unexpected character {c:?}"),
            ));
        };
        out.push(Token { tok, at });
    }
    Ok(out)
}

fn digits_end(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    i
}

/// The string token starting at the `"` at byte `start`: its decoded value in NFC and the byte
/// offset after its closing quote. The syntax is RFC 8259's.
fn string(text: &str, start: usize, base: usize) -> Result<(String, usize), Error> {
    let bad = |i: usize, why: &str| Error::at(ErrorCode::InvalidString, base + i, why);
    let mut out = String::new();
    let mut chars = text[start + 1..]
        .char_indices()
        .map(|(j, c)| (start + 1 + j, c));
    loop {
        let Some((i, c)) = chars.next() else {
            return Err(bad(start, "unterminated string"));
        };
        match c {
            '"' => return Ok((out.nfc().collect(), i + 1)),
            '\\' => {
                let escape = chars.next().map(|(_, e)| e);
                let decoded = match escape {
                    Some('"') => '"',
                    Some('\\') => '\\',
                    Some('/') => '/',
                    Some('b') => '\u{8}',
                    Some('f') => '\u{c}',
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some('u') => {
                        let high =
                            hex4(&mut chars).ok_or_else(|| bad(i, "\\u needs four hex digits"))?;
                        let code = match high {
                            0xD800..=0xDBFF => {
                                let low = match (chars.next(), chars.next()) {
                                    (Some((_, '\\')), Some((_, 'u'))) => hex4(&mut chars),
                                    _ => None,
                                };
                                match low {
                                    Some(low @ 0xDC00..=0xDFFF) => {
                                        0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)
                                    }
                                    _ => return Err(bad(i, "lone surrogate")),
                                }
                            }
                            0xDC00..=0xDFFF => return Err(bad(i, "lone surrogate")),
                            _ => high,
                        };
                        char::from_u32(code).expect("a scalar value outside the surrogate range")
                    }
                    _ => return Err(bad(i, "not a JSON escape")),
                };
                out.push(decoded);
            }
            c if c < '\u{20}' => return Err(bad(i, "raw control character in a string")),
            c => out.push(c),
        }
    }
}

fn hex4(chars: &mut impl Iterator<Item = (usize, char)>) -> Option<u32> {
    (0..4).try_fold(0, |acc, _| Some(acc * 16 + chars.next()?.1.to_digit(16)?))
}
