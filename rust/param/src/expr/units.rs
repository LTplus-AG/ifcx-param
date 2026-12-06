// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The unit table of the spec sketch (Units) and exact decimals to binary64 (lowering rules 1 to 3).
//!
//! Every factor in the table is `n / 10^k` for a small integer `n`, so a decimal times a factor is
//! again an exact decimal. That decimal is rounded once by `str::parse::<f64>`, which is correctly
//! rounded (nearest, ties to even, subnormals included) for any number of digits. No floating
//! point arithmetic is involved except the one multiplication `deg` prescribes.

use std::collections::BTreeMap;
use std::fmt::Write;

/// The base units a dimension may name (the `dimension` schema in `spec/schemas`).
pub const BASE_UNITS: [&str; 6] = ["m", "kg", "s", "K", "A", "rad"];

/// A dimension: base-unit symbol to its non-zero exponent. `{}` is dimensionless.
pub type Dimension = BTreeMap<String, i32>;

/// The binary64 nearest to pi/180, the fixed factor of `deg` (lowering rule 2).
pub const DEG: f64 = 0.017453292519943295;

/// How a unit converts to SI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Factor {
    /// Exactly `numerator / 10^exponent`.
    Exact {
        /// The integer numerator.
        numerator: u32,
        /// The power of ten it is divided by.
        exponent: u32,
    },
    /// `deg`: round the decimal, then multiply by [`DEG`] (lowering rule 2).
    Degree,
}

/// One row of the unit table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unit {
    /// The unit's name as written after a numeral or in a `{q, u}` literal.
    pub name: &'static str,
    /// Its factor to SI.
    pub factor: Factor,
    dim: &'static [(&'static str, i32)],
}

impl Unit {
    /// Whether the unit has this dimension; compares without allocating.
    pub fn has_dimension(&self, dim: &Dimension) -> bool {
        self.dim.len() == dim.len()
            && self
                .dim
                .iter()
                .zip(dim)
                .all(|(&(b, e), (k, f))| b == k && e == *f)
    }

    /// The unit's dimension.
    pub fn dimension(&self) -> Dimension {
        self.dim
            .iter()
            .map(|&(base, e)| (base.to_string(), e))
            .collect()
    }

    /// Whether the factor is exactly 1, so the unit writes an SI value unchanged.
    pub fn is_si(&self) -> bool {
        self.factor
            == Factor::Exact {
                numerator: 1,
                exponent: 0,
            }
    }

    /// The SI value of a decimal in this unit: rules 1 and 2. `None` when it rounds past the
    /// largest finite binary64.
    pub fn to_si(self, decimal: &Decimal<'_>) -> Option<f64> {
        match self.factor {
            Factor::Exact {
                numerator,
                exponent,
            } => decimal.scaled(numerator, exponent),
            Factor::Degree => Some(norm(decimal.scaled(1, 0)? * DEG)),
        }
    }
}

const LENGTH: &[(&str, i32)] = &[("m", 1)];
const AREA: &[(&str, i32)] = &[("m", 2)];
const VOLUME: &[(&str, i32)] = &[("m", 3)];
const PRESSURE: &[(&str, i32)] = &[("kg", 1), ("m", -1), ("s", -2)];
const POWER: &[(&str, i32)] = &[("kg", 1), ("m", 2), ("s", -3)];
const ANGLE: &[(&str, i32)] = &[("rad", 1)];

const fn exact(
    name: &'static str,
    numerator: u32,
    exponent: u32,
    dim: &'static [(&'static str, i32)],
) -> Unit {
    Unit {
        name,
        factor: Factor::Exact {
            numerator,
            exponent,
        },
        dim,
    }
}

/// The unit table, in the order of the spec sketch.
pub const UNITS: &[Unit] = &[
    exact("m", 1, 0, LENGTH),
    exact("mm", 1, 3, LENGTH),
    exact("cm", 1, 2, LENGTH),
    exact("in", 254, 4, LENGTH),
    exact("ft", 3048, 4, LENGTH),
    exact("m2", 1, 0, AREA),
    exact("mm2", 1, 6, AREA),
    exact("m3", 1, 0, VOLUME),
    exact("l", 1, 3, VOLUME),
    exact("kg", 1, 0, &[("kg", 1)]),
    exact("s", 1, 0, &[("s", 1)]),
    exact("K", 1, 0, &[("K", 1)]),
    exact("Pa", 1, 0, PRESSURE),
    exact("bar", 100_000, 0, PRESSURE),
    exact("W", 1, 0, POWER),
    exact("kW", 1000, 0, POWER),
    exact("V", 1, 0, &[("A", -1), ("kg", 1), ("m", 2), ("s", -3)]),
    exact("l/s", 1, 3, &[("m", 3), ("s", -1)]),
    exact("rad", 1, 0, ANGLE),
    Unit {
        name: "deg",
        factor: Factor::Degree,
        dim: ANGLE,
    },
];

/// The unit of that name.
pub fn unit(name: &str) -> Option<&'static Unit> {
    UNITS.iter().find(|u| u.name == name)
}

/// An exact decimal `-?[0-9]+(\.[0-9]+)?`, borrowed from its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decimal<'a> {
    /// Whether the value is negative.
    pub negative: bool,
    /// The integer digits, at least one.
    pub int: &'a str,
    /// The fraction digits; empty when the decimal has no point.
    pub frac: &'a str,
}

/// The largest integer a literal may hold, 2^53 − 1 (lowering rule 3).
pub const MAX_INTEGER: i64 = (1 << 53) - 1;

impl<'a> Decimal<'a> {
    /// Reads `-?[0-9]+(\.[0-9]+)?`, the pattern of a `{q, u}` literal's `q`. Leading zeros are
    /// allowed here; expression text rejects them in the lexer.
    pub fn parse(q: &'a str) -> Option<Self> {
        let (negative, rest) = match q.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, q),
        };
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let (int, frac) = match rest.split_once('.') {
            Some((int, frac)) if digits(frac) => (int, frac),
            Some(_) => return None,
            None => (rest, ""),
        };
        digits(int).then_some(Self {
            negative,
            int,
            frac,
        })
    }

    /// The signed integer of a decimal without a point, or `None` when it lies outside
    /// ±(2^53 − 1) (lowering rule 3). The fraction digits are ignored.
    pub fn integer(&self) -> Option<i64> {
        let digits = self.int.trim_start_matches('0');
        let magnitude = match digits.len() {
            0 => 0,
            1..=16 => digits.parse::<i64>().ok()?,
            _ => return None,
        };
        (magnitude <= MAX_INTEGER).then_some(if self.negative { -magnitude } else { magnitude })
    }

    /// The binary64 nearest to `self × numerator / 10^exponent`, ties to even, `-0` written as
    /// `0`; `None` when it rounds past the largest finite binary64.
    pub fn scaled(&self, numerator: u32, exponent: u32) -> Option<f64> {
        let power = self.frac.len() as u64 + u64::from(exponent);
        let mut text = String::with_capacity(self.int.len() + self.frac.len() + 32);
        if numerator == 1 {
            text.push_str(self.int);
            text.push_str(self.frac);
        } else {
            let mut digits: Vec<u8> = self
                .int
                .bytes()
                .chain(self.frac.bytes())
                .map(|b| b - b'0')
                .collect();
            let mut carry = 0u64;
            for d in digits.iter_mut().rev() {
                let x = u64::from(*d) * u64::from(numerator) + carry;
                *d = (x % 10) as u8;
                carry = x / 10;
            }
            text.push_str(&carry.to_string());
            text.extend(digits.iter().map(|&d| char::from(b'0' + d)));
        }
        write!(text, "e-{power}").expect("writing to a String cannot fail");
        let v: f64 = text
            .parse()
            .expect("digits and an exponent parse as a float");
        v.is_finite()
            .then(|| norm(if self.negative { -v } else { v }))
    }
}

/// `-0` as `0`: RFC 8785 writes both as `0`, and a literal holds the value it writes.
pub(crate) fn norm(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}
