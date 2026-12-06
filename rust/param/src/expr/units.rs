// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Units (`spec/types-numerics.md`, Units) and exact decimals to binary64 (lowering rules 1 to 3).
//!
//! Every factor but `deg`'s is an exact rational. A decimal times a factor is rounded once to the
//! nearest binary64: the exact product is written out as decimal digits, divided by the factor's
//! denominator far enough that no rounding boundary can lie in what is left (see [`round`]), and
//! read by `str::parse::<f64>`, which is correctly rounded (nearest, ties to even, subnormals
//! included) for any number of digits. No floating point arithmetic is involved except the one
//! multiplication `deg` prescribes.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt::Write;

/// The base units a dimension may name (the `dimension` schema in `spec/schemas`).
pub const BASE_UNITS: [&str; 8] = ["m", "kg", "s", "A", "K", "mol", "cd", "rad"];

/// A dimension: base-unit symbol to its non-zero exponent. `{}` is dimensionless.
pub type Dimension = BTreeMap<String, i32>;

/// The binary64 nearest to pi/180, the fixed factor of `deg` (lowering rule 2).
pub const DEG: f64 = 0.017453292519943295;

/// The largest integer a literal may hold, 2^53 − 1 (lowering rule 3).
pub const MAX_INTEGER: i64 = (1 << 53) - 1;

/// One row of the named-unit table.
#[derive(Debug)]
pub(crate) struct Named {
    /// The unit's name as written after a numeral or in a `{q, u}` literal.
    pub name: &'static str,
    /// The exact factor to SI as numerator and denominator; `None` for `deg`.
    factor: Option<(u64, u64)>,
    dim: &'static [(&'static str, i32)],
}

const LENGTH: &[(&str, i32)] = &[("m", 1)];
const AREA: &[(&str, i32)] = &[("m", 2)];
const VOLUME: &[(&str, i32)] = &[("m", 3)];
const MASS: &[(&str, i32)] = &[("kg", 1)];
const TIME: &[(&str, i32)] = &[("s", 1)];
const FORCE: &[(&str, i32)] = &[("kg", 1), ("m", 1), ("s", -2)];
const PRESSURE: &[(&str, i32)] = &[("kg", 1), ("m", -1), ("s", -2)];
const ENERGY: &[(&str, i32)] = &[("kg", 1), ("m", 2), ("s", -2)];
const POWER: &[(&str, i32)] = &[("kg", 1), ("m", 2), ("s", -3)];
const ANGLE: &[(&str, i32)] = &[("rad", 1)];

const fn unit(name: &'static str, n: u64, d: u64, dim: &'static [(&'static str, i32)]) -> Named {
    Named {
        name,
        factor: Some((n, d)),
        dim,
    }
}

/// The named units, in the order of the table in `spec/types-numerics.md`. Dimensions list their
/// base units in sorted order.
pub(crate) const NAMED: &[Named] = &[
    unit("m", 1, 1, LENGTH),
    unit("cm", 1, 100, LENGTH),
    unit("mm", 1, 1000, LENGTH),
    unit("in", 254, 10000, LENGTH),
    unit("ft", 3048, 10000, LENGTH),
    unit("m2", 1, 1, AREA),
    unit("cm2", 1, 10_000, AREA),
    unit("mm2", 1, 1_000_000, AREA),
    unit("m3", 1, 1, VOLUME),
    unit("cm3", 1, 1_000_000, VOLUME),
    unit("mm3", 1, 1_000_000_000, VOLUME),
    unit("l", 1, 1000, VOLUME),
    unit("kg", 1, 1, MASS),
    unit("g", 1, 1000, MASS),
    unit("t", 1000, 1, MASS),
    unit("s", 1, 1, TIME),
    unit("min", 60, 1, TIME),
    unit("h", 3600, 1, TIME),
    unit("Hz", 1, 1, &[("s", -1)]),
    unit("A", 1, 1, &[("A", 1)]),
    unit("K", 1, 1, &[("K", 1)]),
    unit("mol", 1, 1, &[("mol", 1)]),
    unit("cd", 1, 1, &[("cd", 1)]),
    unit("N", 1, 1, FORCE),
    unit("kN", 1000, 1, FORCE),
    unit("Pa", 1, 1, PRESSURE),
    unit("kPa", 1000, 1, PRESSURE),
    unit("mbar", 100, 1, PRESSURE),
    unit("bar", 100_000, 1, PRESSURE),
    unit("J", 1, 1, ENERGY),
    unit("kJ", 1000, 1, ENERGY),
    unit("Wh", 3600, 1, ENERGY),
    unit("kWh", 3_600_000, 1, ENERGY),
    unit("W", 1, 1, POWER),
    unit("kW", 1000, 1, POWER),
    unit("V", 1, 1, &[("A", -1), ("kg", 1), ("m", 2), ("s", -3)]),
    unit("rad", 1, 1, ANGLE),
    Named {
        name: "deg",
        factor: None,
        dim: ANGLE,
    },
];

impl Named {
    /// Whether the unit has this dimension; compares without allocating.
    pub fn has_dimension(&self, dim: &Dimension) -> bool {
        self.dim.len() == dim.len()
            && self
                .dim
                .iter()
                .zip(dim)
                .all(|(&(b, e), (k, f))| b == k && e == *f)
    }

    /// Whether the factor is exactly 1, so the unit writes an SI value unchanged.
    pub fn is_si(&self) -> bool {
        self.factor == Some((1, 1))
    }

    /// The unit as a [`Unit`].
    pub fn unit(&self) -> Unit {
        Unit {
            factor: self.factor.map(|(n, d)| (Big::from(n), Big::from(d))),
            dim: self.dim.iter().map(|&(b, e)| (b.to_string(), e)).collect(),
        }
    }
}

/// The named unit of that name.
pub(crate) fn named(name: &str) -> Option<&'static Named> {
    NAMED.iter().find(|u| u.name == name)
}

/// A named or compound unit: its exact factor and its dimension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unit {
    /// Numerator and denominator of the factor to SI; `None` for `deg` (lowering rule 2).
    factor: Option<(Big, Big)>,
    /// The unit's dimension.
    pub dim: Dimension,
}

impl Unit {
    /// A named unit, or a compound unit:
    ///
    /// ```text
    /// CompoundUnit ::= Product ("/" (UnitName | "(" Product ")"))?
    /// Product      ::= UnitName ("." UnitName)*
    /// UnitName     ::= a named unit other than deg
    /// ```
    ///
    /// matched exactly, with no whitespace. `None` for any other string.
    pub fn parse(s: &str) -> Option<Unit> {
        if let Some(u) = named(s) {
            return Some(u.unit());
        }
        let (above, below) = match s.split_once('/') {
            Some((above, below)) => {
                let below = match below.strip_prefix('(') {
                    Some(inner) => inner.strip_suffix(')')?,
                    None if below.contains('.') => return None,
                    None => below,
                };
                (above, Some(below))
            }
            None => (s, None),
        };
        let mut unit = Unit {
            factor: Some((Big::from(1), Big::from(1))),
            dim: Dimension::new(),
        };
        unit.product(above, 1)?;
        if let Some(below) = below {
            unit.product(below, -1)?;
        }
        Some(unit)
    }

    /// Multiplies (`sign` 1) or divides (`sign` -1) by each unit of `UnitName ("." UnitName)*`.
    fn product(&mut self, text: &str, sign: i32) -> Option<()> {
        for name in text.split('.') {
            let u = named(name)?;
            let (n, d) = u.factor?;
            let (num, den) = self.factor.as_mut()?;
            let (n, d) = if sign > 0 { (n, d) } else { (d, n) };
            *num = num.mul(&Big::from(n));
            *den = den.mul(&Big::from(d));
            for &(base, e) in u.dim {
                let sum = self
                    .dim
                    .get(base)
                    .copied()
                    .unwrap_or(0)
                    .checked_add(sign * e)?;
                if sum == 0 {
                    self.dim.remove(base);
                } else {
                    self.dim.insert(base.to_string(), sum);
                }
            }
        }
        Some(())
    }

    /// The SI value of a decimal in this unit: rules 1 and 2. `None` when it rounds past the
    /// largest finite binary64.
    pub fn to_si(&self, decimal: &Decimal<'_>) -> Option<f64> {
        match &self.factor {
            Some((n, d)) => decimal.scaled(n, d),
            None => Some(norm(decimal.to_f64()? * DEG)),
        }
    }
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

    /// The binary64 nearest to the decimal, `-0` written as `0`; `None` when it rounds past the
    /// largest finite binary64.
    pub fn to_f64(self) -> Option<f64> {
        self.scaled(&Big::from(1), &Big::from(1))
    }

    /// The binary64 nearest to `self × n / d`, ties to even, `-0` written as `0`; `None` when it
    /// rounds past the largest finite binary64.
    fn scaled(&self, n: &Big, d: &Big) -> Option<f64> {
        let digits = format!("{}{}", self.int, self.frac);
        let product = Big::from_decimal(digits.trim_start_matches('0')).mul(n);
        let v = round(&product.to_decimal(), self.frac.len(), d);
        v.is_finite()
            .then(|| norm(if self.negative { -v } else { v }))
    }
}

/// Fraction digits past which no rounding boundary lies. Every boundary of binary64 rounding is
/// a midpoint between two adjacent doubles (or the overflow threshold, an integer), so a dyadic
/// rational m × 2^-k with k <= 1075, whose decimal expansion ends within 1075 fraction digits.
const BOUNDARY_DIGITS: usize = 1075;

/// The binary64 nearest to `digits × 10^-scale / d`, ties to even, infinite past the largest
/// finite binary64. `digits` is a non-negative integer in decimal, possibly empty for zero.
///
/// The quotient is written out to at least [`BOUNDARY_DIGITS`] fraction digits. When the
/// division leaves a remainder, the exact value lies strictly between that truncated quotient T
/// and T + 10^-F, F its fraction digits. No boundary lies strictly inside that interval, since
/// each boundary is a multiple of 10^-F; so appending a digit `1` gives a decimal inside the same
/// interval, which rounds the same way as the exact value.
fn round(digits: &str, scale: usize, d: &Big) -> f64 {
    let mut text = String::with_capacity(digits.len() + 32);
    let mut scale = scale as u64;
    if d.is_one() {
        text.push_str(digits);
    } else {
        let mut r = Big::from(0);
        let mut step = |r: &mut Big, digit: u32| {
            r.mul_add(10, digit);
            let mut q = b'0';
            while r.cmp(d) != Ordering::Less {
                r.sub_assign(d);
                q += 1;
            }
            text.push(char::from(q));
        };
        for b in digits.bytes() {
            step(&mut r, u32::from(b - b'0'));
        }
        let mut extra = BOUNDARY_DIGITS.saturating_sub(scale as usize);
        while extra > 0 && !r.is_zero() {
            step(&mut r, 0);
            scale += 1;
            extra -= 1;
        }
        if !r.is_zero() {
            text.push('1');
            scale += 1;
        }
    }
    if text.is_empty() {
        return 0.0;
    }
    write!(text, "e-{scale}").expect("writing to a String cannot fail");
    text.parse()
        .expect("digits and an exponent parse as a float")
}

/// `-0` as `0`: RFC 8785 writes both as `0`, and a literal holds the value it writes.
pub(crate) fn norm(v: f64) -> f64 {
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// A non-negative integer in base 10^9, least significant limb first, with no high zero limbs.
/// Base 10^9 makes decimal text in and out linear in its length.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Big(Vec<u32>);

const LIMB: u64 = 1_000_000_000;

impl From<u64> for Big {
    fn from(mut v: u64) -> Self {
        let mut limbs = Vec::new();
        while v > 0 {
            limbs.push((v % LIMB) as u32);
            v /= LIMB;
        }
        Big(limbs)
    }
}

impl Big {
    /// Decimal digits, no leading zeros required; empty is zero.
    fn from_decimal(digits: &str) -> Big {
        let bytes = digits.as_bytes();
        let mut limbs: Vec<u32> = bytes
            .rchunks(9)
            .map(|c| c.iter().fold(0, |acc, &b| acc * 10 + u32::from(b - b'0')))
            .collect();
        while limbs.last() == Some(&0) {
            limbs.pop();
        }
        Big(limbs)
    }

    /// Decimal digits with no leading zeros; empty for zero.
    fn to_decimal(&self) -> String {
        let mut s = String::with_capacity(self.0.len() * 9);
        let mut limbs = self.0.iter().rev();
        if let Some(top) = limbs.next() {
            write!(s, "{top}").expect("writing to a String cannot fail");
        }
        for limb in limbs {
            write!(s, "{limb:09}").expect("writing to a String cannot fail");
        }
        s
    }

    fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    fn is_one(&self) -> bool {
        self.0 == [1]
    }

    fn mul(&self, other: &Big) -> Big {
        if self.is_zero() || other.is_zero() {
            return Big(Vec::new());
        }
        let mut out = vec![0u64; self.0.len() + other.0.len()];
        for (i, &a) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.0.iter().enumerate() {
                let t = out[i + j] + u64::from(a) * u64::from(b) + carry;
                out[i + j] = t % LIMB;
                carry = t / LIMB;
            }
            let mut k = i + other.0.len();
            while carry > 0 {
                let t = out[k] + carry;
                out[k] = t % LIMB;
                carry = t / LIMB;
                k += 1;
            }
        }
        let mut limbs: Vec<u32> = out.into_iter().map(|x| x as u32).collect();
        while limbs.last() == Some(&0) {
            limbs.pop();
        }
        Big(limbs)
    }

    /// `self = self × m + a`, for `m` and `a` below 10^9.
    fn mul_add(&mut self, m: u32, a: u32) {
        let mut carry = u64::from(a);
        for limb in &mut self.0 {
            let t = u64::from(*limb) * u64::from(m) + carry;
            *limb = (t % LIMB) as u32;
            carry = t / LIMB;
        }
        while carry > 0 {
            self.0.push((carry % LIMB) as u32);
            carry /= LIMB;
        }
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }

    fn cmp(&self, other: &Big) -> Ordering {
        self.0
            .len()
            .cmp(&other.0.len())
            .then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }

    /// `self -= other`, for `other <= self`.
    fn sub_assign(&mut self, other: &Big) {
        let mut borrow = 0i64;
        for (i, limb) in self.0.iter_mut().enumerate() {
            let t = i64::from(*limb) - i64::from(other.0.get(i).copied().unwrap_or(0)) - borrow;
            (*limb, borrow) = if t < 0 {
                ((t + LIMB as i64) as u32, 1)
            } else {
                (t as u32, 0)
            };
        }
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn si(q: &str, u: &str) -> Option<f64> {
        Unit::parse(u)?.to_si(&Decimal::parse(q)?)
    }

    #[test]
    fn rational_factors_round_once() {
        // 6 l/min is 0.0001 m3/s exactly; 1 l/min is 1/60000, nearest double 1.6666666666666666e-5.
        assert_eq!(si("6", "l/min"), Some(0.0001));
        assert_eq!(si("1", "l/min"), Some(1.0 / 60000.0));
        assert_eq!(si("3.6", "m3/h"), Some(0.001));
        assert_eq!(si("1", "m/in"), Some(5000.0 / 127.0));
        assert_eq!(si("8.2", "mm"), Some(0.0082));
        assert_eq!(si("0", "l/min"), Some(0.0));
        assert_eq!(si("-0.0", "mm"), Some(0.0));
    }

    #[test]
    fn a_tie_beyond_the_boundary_digits_rounds_up() {
        // 1 + 2^-53 is a midpoint: it ties to even, 1. Any decimal above it rounds up, however far
        // out the excess digit lies, and so does that decimal divided by 1 in a compound unit.
        let tie = "1.00000000000000011102230246251565404236316680908203125";
        assert_eq!(si(tie, "m"), Some(1.0));
        let above = format!("{tie}{}1", "0".repeat(2000));
        assert_eq!(si(&above, "m"), Some(1.0 + f64::EPSILON));
        assert_eq!(si(&above, "m/m"), Some(1.0 + f64::EPSILON));
        // 3 × tie / 3 through the long division.
        let tripled = "3.00000000000000033306690738754696212709950160980224609375";
        assert_eq!(si(tripled, "s/(min)"), Some(0.05));
        assert_eq!(si(tripled, "min/min"), Some(3.0000000000000004));
    }

    #[test]
    fn huge_and_tiny() {
        assert_eq!(si(&format!("1{}", "0".repeat(400)), "l/min"), None);
        let tiny = format!("0.{}1", "0".repeat(400));
        assert_eq!(si(&tiny, "l/min"), Some(0.0));
    }
}
