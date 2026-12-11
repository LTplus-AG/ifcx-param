// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The lexical grammar of `spec/grammar-and-lowering.md`.

use super::units::check_digits;
use super::{nfc, Error, ErrorCode};
use crate::jcs::{decode_string, JcsError};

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
    /// Byte offset just past the token's last character.
    pub end: usize,
}

/// Longest match first: every two-character symbol before the one-character ones.
const SYMBOLS: &[&str] = &[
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
            i = scan(bytes, i, u8::is_ascii_digit);
            let int = &text[start..i];
            let frac = if bytes.get(i) == Some(&b'.')
                && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
            {
                let from = i + 1;
                i = scan(bytes, from, u8::is_ascii_digit);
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
            check_digits(int, frac).map_err(|e| e.located(at))?;
            Tok::Numeral { int, frac }
        } else if b.is_ascii_alphabetic() || b == b'_' {
            i = scan(bytes, i, |b| b.is_ascii_alphanumeric() || *b == b'_');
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
        out.push(Token {
            tok,
            at,
            end: base + i,
        });
    }
    Ok(out)
}

/// The end of the run of bytes from `i` that match `pred`.
fn scan(bytes: &[u8], i: usize, pred: impl Fn(&u8) -> bool) -> usize {
    i + bytes[i..].iter().take_while(|b| pred(b)).count()
}

/// The string token starting at the `"` at byte `start`: its decoded value in NFC and the byte
/// offset after its closing quote.
fn string(text: &str, start: usize, base: usize) -> Result<(String, usize), Error> {
    match decode_string(text, start) {
        Ok((s, end)) => Ok((nfc(&s), end)),
        Err(JcsError::LoneSurrogate { offset }) => Err(Error::at(
            ErrorCode::InvalidString,
            base + offset,
            "lone surrogate",
        )),
        Err(JcsError::Syntax { offset, message }) => {
            Err(Error::at(ErrorCode::InvalidString, base + offset, message))
        }
        Err(e) => Err(Error::at(
            ErrorCode::InvalidString,
            base + start,
            e.to_string(),
        )),
    }
}
