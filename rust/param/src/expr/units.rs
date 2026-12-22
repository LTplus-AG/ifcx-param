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

use super::{Error, ErrorCode};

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
    /// The exact factor to SI as `n × 10^exp`, `n` with no factor 10; `None` for `deg`.
    factor: Option<(u32, i64)>,
    dim: &'static [(&'static str, i32)],
}

pub(crate) const LENGTH: &[(&str, i32)] = &[("m", 1)];
pub(crate) const AREA: &[(&str, i32)] = &[("m", 2)];
pub(crate) const VOLUME: &[(&str, i32)] = &[("m", 3)];
pub(crate) const MASS: &[(&str, i32)] = &[("kg", 1)];
pub(crate) const TIME: &[(&str, i32)] = &[("s", 1)];
const FORCE: &[(&str, i32)] = &[("kg", 1), ("m", 1), ("s", -2)];
pub(crate) const PRESSURE: &[(&str, i32)] = &[("kg", 1), ("m", -1), ("s", -2)];
const ENERGY: &[(&str, i32)] = &[("kg", 1), ("m", 2), ("s", -2)];
pub(crate) const POWER: &[(&str, i32)] = &[("kg", 1), ("m", 2), ("s", -3)];
pub(crate) const VOLTAGE: &[(&str, i32)] = &[("A", -1), ("kg", 1), ("m", 2), ("s", -3)];
pub(crate) const CURRENT: &[(&str, i32)] = &[("A", 1)];
pub(crate) const TEMPERATURE: &[(&str, i32)] = &[("K", 1)];
pub(crate) const VOLUMETRIC_FLOW: &[(&str, i32)] = &[("m", 3), ("s", -1)];
pub(crate) const DIMENSIONLESS: &[(&str, i32)] = &[];
pub(crate) const ANGLE: &[(&str, i32)] = &[("rad", 1)];

const fn unit(name: &'static str, n: u32, exp: i64, dim: &'static [(&'static str, i32)]) -> Named {
    Named {
        name,
        factor: Some((n, exp)),
        dim,
    }
}

/// The named units, in the order of the table in `spec/types-numerics.md`. Dimensions list their
/// base units in sorted order.
pub(crate) const NAMED: &[Named] = &[
    unit("m", 1, 0, LENGTH),
    unit("cm", 1, -2, LENGTH),
    unit("mm", 1, -3, LENGTH),
    unit("in", 254, -4, LENGTH),
    unit("ft", 3048, -4, LENGTH),
    unit("m2", 1, 0, AREA),
    unit("cm2", 1, -4, AREA),
    unit("mm2", 1, -6, AREA),
    unit("m3", 1, 0, VOLUME),
    unit("cm3", 1, -6, VOLUME),
    unit("mm3", 1, -9, VOLUME),
    unit("l", 1, -3, VOLUME),
    unit("kg", 1, 0, MASS),
    unit("g", 1, -3, MASS),
    unit("t", 1, 3, MASS),
    unit("s", 1, 0, TIME),
    unit("min", 6, 1, TIME),
    unit("h", 36, 2, TIME),
    unit("Hz", 1, 0, &[("s", -1)]),
    unit("A", 1, 0, CURRENT),
    unit("K", 1, 0, TEMPERATURE),
    unit("mol", 1, 0, &[("mol", 1)]),
    unit("cd", 1, 0, &[("cd", 1)]),
    unit("N", 1, 0, FORCE),
    unit("kN", 1, 3, FORCE),
    unit("Pa", 1, 0, PRESSURE),
    unit("kPa", 1, 3, PRESSURE),
    unit("mbar", 1, 2, PRESSURE),
    unit("bar", 1, 5, PRESSURE),
    unit("J", 1, 0, ENERGY),
    unit("kJ", 1, 3, ENERGY),
    unit("Wh", 36, 2, ENERGY),
    unit("kWh", 36, 5, ENERGY),
    unit("W", 1, 0, POWER),
    unit("kW", 1, 3, POWER),
    unit("V", 1, 0, VOLTAGE),
    unit("rad", 1, 0, ANGLE),
    Named {
        name: "deg",
        factor: None,
        dim: ANGLE,
    },
];

/// A dimension from a static list of exponents.
pub(crate) fn dimension(dim: &[(&str, i32)]) -> Dimension {
    dim.iter().map(|&(b, e)| (b.to_string(), e)).collect()
}

/// An exponent within ±(2^31 − 1), this crate's bound on dimension exponents.
pub(crate) fn bounded(e: i32) -> Option<i32> {
    (e != i32::MIN).then_some(e)
}

/// Adds `e` to the exponent of `base`, dropping it when it becomes zero; `None` when the sum
/// leaves ±(2^31 − 1).
pub(crate) fn add_exponent(dim: &mut Dimension, base: &str, e: i32) -> Option<()> {
    let sum = bounded(dim.get(base).copied().unwrap_or(0).checked_add(e)?)?;
    if sum == 0 {
        dim.remove(base);
    } else {
        dim.insert(base.to_string(), sum);
    }
    Some(())
}

/// A dimension as text, such as `m^1 s^-1`, for messages.
pub(crate) fn dimension_text(dim: &Dimension) -> String {
    dim.iter()
        .map(|(b, e)| format!("{b}^{e}"))
        .collect::<Vec<_>>()
        .join(" ")
}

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
        self.factor == Some((1, 0))
    }
}

/// The unit of a dimensionless literal: a whole `u` or `displayUnit` only, never after a numeral
/// or in a compound unit, so it is no named unit.
pub(crate) const ONE: &str = "1";

/// The units an input literal of volumetric flow takes. The dimension has no named unit.
const FLOW_UNITS: [&str; 3] = ["m3/s", "m3/h", "l/s"];

/// The units an input's literals of dimension `dim` take (`spec/types-numerics.md`, Units of an
/// input's literals): the named units of that dimension, `1` for the empty one, and a fixed list
/// for volumetric flow.
pub(crate) fn literal_units(dim: &Dimension) -> Vec<&'static str> {
    if dim.is_empty() {
        vec![ONE]
    } else if *dim == dimension(VOLUMETRIC_FLOW) {
        FLOW_UNITS.to_vec()
    } else {
        let of_dim = NAMED.iter().filter(|u| u.has_dimension(dim));
        of_dim.map(|u| u.name).collect()
    }
}

/// The named unit of that name.
pub(crate) fn named(name: &str) -> Option<&'static Named> {
    NAMED.iter().find(|u| u.name == name)
}

/// A unit of factor 1 for `dim`, as the printer writes it: the named unit of that dimension, or
/// else a compound unit of the base units' names, `m3` and `m2` for powers of `m`, positive
/// exponents before the `/` and negative ones after it (`m3/s`, `kg/(m.s.s)`). A dimension with
/// only negative exponents puts `m` on both sides (`m/(K.m)`). `None` when that takes more than
/// [`MAX_UNIT_NAMES`] names, or for the empty dimension.
pub(crate) fn si_unit(dim: &Dimension) -> Option<String> {
    if dim.is_empty() {
        return None;
    }
    if let Some(u) = NAMED.iter().find(|u| u.is_si() && u.has_dimension(dim)) {
        return Some(u.name.to_string());
    }
    // Every base unit is a named unit of factor 1; `m` also has `m2` and `m3`. With no
    // positive exponent, `m` goes on both sides.
    let names = |base: &str, e: i32| match base {
        "m" => e.unsigned_abs().div_ceil(3),
        _ => e.unsigned_abs(),
    };
    let count = dim
        .iter()
        .map(|(b, &e)| u64::from(names(b, e)))
        .sum::<u64>()
        + if dim.values().any(|&e| e > 0) { 0 } else { 2 };
    if count > MAX_UNIT_NAMES as u64 {
        return None;
    }
    let (mut above, mut below) = (Vec::new(), Vec::new());
    for (base, &e) in dim {
        let mut left = e.unsigned_abs();
        while left > 0 {
            let (name, n) = match (base.as_str(), left) {
                ("m", 3..) => ("m3", 3),
                ("m", 2) => ("m2", 2),
                (b, _) => (named(b)?.name, 1),
            };
            if e > 0 { &mut above } else { &mut below }.push(name);
            left -= n;
        }
    }
    if above.is_empty() {
        above.push("m");
        below.push("m");
    }
    let above = above.join(".");
    Some(match below.as_slice() {
        [] => above,
        [one] => format!("{above}/{one}"),
        _ => format!("{above}/({})", below.join(".")),
    })
}

/// A dimension as a static list of exponents.
type StaticDim = &'static [(&'static str, i32)];

/// The factor and dimension of a named unit other than `deg`: a compound unit's `UnitName`.
fn scaled(name: &str) -> Option<((u32, i64), StaticDim)> {
    named(name).and_then(|u| Some((u.factor?, u.dim)))
}

/// The factor of a compound unit, `num / den × 10^exp`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Factor {
    num: Big,
    den: Big,
    exp: i64,
}

impl Factor {
    fn one() -> Self {
        Self {
            num: Big::from(1),
            den: Big::from(1),
            exp: 0,
        }
    }
}

/// The most unit names in one unit string, on both sides of its `/` together, `limitUnitNames`
/// (provisional in spec/limits.md). It also bounds the exact factor, which only the names whose
/// factor is not a power of ten grow, and keeps every exponent of a unit's dimension far inside
/// `limitExponent`.
pub(crate) const MAX_UNIT_NAMES: usize = 64;

/// The most decimal digits in a numeral or a `q`, `limitDigits` (provisional in spec/limits.md):
/// the digits before and after the point, leading and trailing zeros included.
pub(crate) const MAX_DIGITS: usize = 400;

/// [`ErrorCode::DigitsLimit`] when a numeral or `q` with these integer and fraction digits has
/// more than [`MAX_DIGITS`].
pub(crate) fn check_digits(int: &str, frac: &str) -> Result<(), Error> {
    let digits = int.len() + frac.len();
    if digits > MAX_DIGITS {
        return Err(Error::new(
            ErrorCode::DigitsLimit,
            format!("a number of {digits} digits; at most {MAX_DIGITS} are allowed"),
        ));
    }
    Ok(())
}

/// Why [`Unit::parse`] refused a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnitError {
    /// Not a named unit and not a compound unit.
    NotAUnit,
    /// More than [`MAX_UNIT_NAMES`] unit names.
    TooManyNames,
}

/// A named or compound unit, or `1`: its exact factor and its dimension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unit {
    /// `None` for `deg` (lowering rule 2).
    factor: Option<Factor>,
    /// The unit's dimension.
    pub dim: Dimension,
}

impl Unit {
    /// A named unit, `1`, or a compound unit:
    ///
    /// ```text
    /// CompoundUnit ::= Product ("/" (UnitName | "(" Product ")"))?
    /// Product      ::= UnitName ("." UnitName)*
    /// UnitName     ::= a named unit other than deg
    /// ```
    ///
    /// matched exactly, with no whitespace. Any other string is an error.
    pub fn parse(s: &str) -> Result<Unit, UnitError> {
        let (above, below) = match s.split_once('/') {
            Some((above, below)) => {
                let below = match below.strip_prefix('(') {
                    Some(inner) => inner.strip_suffix(')').ok_or(UnitError::NotAUnit)?,
                    None if below.contains('.') => return Err(UnitError::NotAUnit),
                    None => below,
                };
                (above, Some(below))
            }
            None if s == "deg" => {
                return Ok(Unit {
                    factor: None,
                    dim: dimension(ANGLE),
                })
            }
            None if s == ONE => {
                return Ok(Unit {
                    factor: Some(Factor::one()),
                    dim: Dimension::new(),
                })
            }
            None => (s, None),
        };
        // Every name must be a unit name before the limit is checked, so a string of non-names
        // is no unit rather than too many names.
        let count = |text: &str| {
            text.split('.')
                .try_fold(0, |n, name| scaled(name).map(|_| n + 1))
                .ok_or(UnitError::NotAUnit)
        };
        if count(above)? + below.map_or(Ok(0), count)? > MAX_UNIT_NAMES {
            return Err(UnitError::TooManyNames);
        }
        let mut unit = Unit {
            factor: Some(Factor::one()),
            dim: Dimension::new(),
        };
        unit.product(above, 1);
        if let Some(below) = below {
            unit.product(below, -1);
        }
        Ok(unit)
    }

    /// Multiplies (`sign` 1) or divides (`sign` -1) by each unit of `UnitName ("." UnitName)*`,
    /// whose names [`Unit::parse`] has checked and counted.
    fn product(&mut self, text: &str, sign: i32) {
        let f = self.factor.as_mut().expect("a compound unit has a factor");
        for ((n, exp), dim) in text.split('.').filter_map(scaled) {
            if sign > 0 { &mut f.num } else { &mut f.den }.mul_add(n, 0);
            f.exp += i64::from(sign) * exp;
            for &(base, e) in dim {
                add_exponent(&mut self.dim, base, sign * e)
                    .expect("64 unit names keep every exponent inside ±(2^31 − 1)");
            }
        }
    }

    /// The SI value of a decimal in this unit: rules 1 and 2. `None` when it rounds past the
    /// largest finite binary64.
    pub fn to_si(&self, decimal: &Decimal<'_>) -> Option<f64> {
        match &self.factor {
            Some(f) => decimal.scaled(&f.num, Some(&f.den), f.exp),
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
        self.scaled(&Big::from(1), None, 0)
    }

    /// The binary64 nearest to `self × n / d × 10^exp`, ties to even, `-0` written as `0`
    /// (`d` is 1 when `None`); `None` when it rounds past the largest finite binary64.
    fn scaled(&self, n: &Big, d: Option<&Big>, exp: i64) -> Option<f64> {
        let mut text = String::with_capacity(self.int.len() + self.frac.len() + 32);
        text.push_str(self.int);
        text.push_str(self.frac);
        if !n.is_one() {
            text = Big::from_decimal(&text).mul(n).to_decimal();
        }
        let mut scale = self.frac.len() as i64 - exp;
        if let Some(d) = d.filter(|d| !d.is_one()) {
            (text, scale) = divide(&text, scale, d);
        }
        let v: f64 = point(text, scale)
            .parse()
            .expect("digits with a point parse as a float");
        v.is_finite()
            .then(|| norm(if self.negative { -v } else { v }))
    }
}

/// `digits × 10^-scale` written with a decimal point and no exponent. The standard library's
/// float parser stops reading exponent digits past 0x10000, but takes any number of digits.
fn point(digits: String, scale: i64) -> String {
    if scale <= 0 {
        return digits + &"0".repeat(scale.unsigned_abs() as usize);
    }
    let scale = scale as usize;
    let mut text = "0".repeat((scale + 1).saturating_sub(digits.len())) + &digits;
    text.insert(text.len() - scale, '.');
    text
}

/// Fraction digits past which no rounding boundary lies. Every boundary of binary64 rounding is
/// a midpoint between two adjacent doubles (or the overflow threshold, an integer), so a dyadic
/// rational m × 2^-k with k <= 1075, whose decimal expansion ends within 1075 fraction digits.
const BOUNDARY_DIGITS: i64 = 1075;

/// `digits × 10^-scale / d` as decimal digits and their scale, rounding to binary64 as the exact
/// quotient does. `d` is above 1; `digits` is a non-negative integer in decimal.
///
/// The quotient is written out to at least [`BOUNDARY_DIGITS`] fraction digits. When the
/// division leaves a remainder, the exact value lies strictly between that truncated quotient T
/// and T + 10^-F, F its fraction digits. No boundary lies strictly inside that interval, since
/// each boundary is a multiple of 10^-F; so appending a digit `1` gives a decimal inside the same
/// interval, which rounds the same way as the exact value.
fn divide(digits: &str, mut scale: i64, d: &Big) -> (String, i64) {
    let mut text = String::with_capacity(digits.len() + 32);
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
    while scale < BOUNDARY_DIGITS && !r.is_zero() {
        step(&mut r, 0);
        scale += 1;
    }
    if !r.is_zero() {
        text.push('1');
        scale += 1;
    }
    (text, scale)
}

/// A `range` bound or `step` literal `{q, u}` held exactly, with its SI binary64 (lowering rules
/// 1 and 2), for the step test.
#[derive(Debug, Clone)]
pub(crate) struct ExactQuantity {
    /// The SI binary64.
    pub si: f64,
    exact: Exact,
}

impl ExactQuantity {
    /// `q` in the unit `u`; `None` when `q` is not a decimal, `u` is not a unit, or the value
    /// rounds past the largest finite binary64.
    pub fn parse(q: &str, u: &str) -> Option<Self> {
        let exact = Exact::of(Decimal::parse(q)?, Unit::parse(u).ok()?);
        Some(Self {
            si: exact.si()?,
            exact,
        })
    }

    /// Whether it is written in `deg`.
    pub fn is_deg(&self) -> bool {
        self.exact.deg
    }
}

/// The step test (spec sketch, Inputs; Annex C item 38) of a stored SI value `v` against `step`
/// from `base`, a range's lower bound, or 0 when `None`. k is the integer nearest to
/// (v − base) / step, that quotient taken in binary64 from the SI doubles; v is on its step when
/// the exact base + k × step rounds once to v. In `deg` the exact sum is taken in degrees and
/// converted by lowering rule 2, so load requires `deg` on both or neither. A quotient midway
/// between two integers, or a difference or quotient that is not finite, is off the step.
pub(crate) fn on_step(v: f64, base: Option<&ExactQuantity>, step: &ExactQuantity) -> bool {
    let quotient = (v - base.map_or(0.0, |b| b.si)) / step.si;
    if !quotient.is_finite() || (quotient - quotient.trunc()).abs() == 0.5 {
        return false;
    }
    let k = quotient.round();
    // `{:.0}` writes an integral binary64 exactly.
    let k = Exact {
        negative: k < 0.0,
        num: Big::from_decimal(&format!("{:.0}", k.abs())),
        den: Big::from(1),
        exp: 0,
        deg: false,
    };
    let sum = k.mul(&step.exact);
    let sum = match base {
        Some(b) => b.exact.add(&sum),
        None => sum,
    };
    sum.si() == Some(v)
}

/// An exact signed rational `±num / den × 10^exp`, in SI, or in degrees when `deg`.
#[derive(Debug, Clone)]
struct Exact {
    negative: bool,
    num: Big,
    den: Big,
    exp: i64,
    deg: bool,
}

impl Exact {
    /// A decimal in a unit: its digits times the unit's factor.
    fn of(d: Decimal<'_>, unit: Unit) -> Self {
        let deg = unit.factor.is_none();
        let factor = unit.factor.unwrap_or_else(Factor::one);
        let num = Big::from_decimal(&format!("{}{}", d.int, d.frac)).mul(&factor.num);
        Exact {
            negative: d.negative && !num.is_zero(),
            num,
            den: factor.den,
            exp: factor.exp - d.frac.len() as i64,
            deg,
        }
    }

    fn mul(&self, other: &Exact) -> Exact {
        let num = self.num.mul(&other.num);
        Exact {
            negative: self.negative != other.negative && !num.is_zero(),
            num,
            den: self.den.mul(&other.den),
            exp: self.exp + other.exp,
            deg: self.deg || other.deg,
        }
    }

    fn add(&self, other: &Exact) -> Exact {
        let exp = self.exp.min(other.exp);
        let mut a = self.num.shifted(self.exp - exp);
        let mut b = other.num.shifted(other.exp - exp);
        let mut den = self.den.clone();
        if self.den != other.den {
            a = a.mul(&other.den);
            b = b.mul(&self.den);
            den = den.mul(&other.den);
        }
        let (negative, num) = match (self.negative == other.negative, a.cmp(&b)) {
            (true, _) => (self.negative, a.add(&b)),
            (false, Ordering::Less) => {
                b.sub_assign(&a);
                (other.negative, b)
            }
            (false, _) => {
                a.sub_assign(&b);
                (self.negative, a)
            }
        };
        Exact {
            negative: negative && !num.is_zero(),
            num,
            den,
            exp,
            deg: self.deg || other.deg,
        }
    }

    /// The SI binary64, rounded once (in `deg`, rounded once in degrees, then times `DEG`);
    /// `None` past the largest finite binary64.
    fn si(&self) -> Option<f64> {
        let digits = self.num.to_decimal();
        let whole = Decimal {
            negative: self.negative,
            int: &digits,
            frac: "",
        };
        let v = whole.scaled(&Big::from(1), Some(&self.den), self.exp)?;
        Some(if self.deg { norm(v * DEG) } else { v })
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

    /// Decimal digits with no leading zeros; `0` for zero.
    pub(crate) fn to_decimal(&self) -> String {
        let mut s = String::with_capacity(self.0.len() * 9 + 1);
        let mut limbs = self.0.iter().rev();
        write!(s, "{}", limbs.next().unwrap_or(&0)).expect("writing to a String cannot fail");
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
    pub(crate) fn mul_add(&mut self, m: u32, a: u32) {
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
    }

    fn cmp(&self, other: &Big) -> Ordering {
        self.0
            .len()
            .cmp(&other.0.len())
            .then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }

    fn add(&self, other: &Big) -> Big {
        let mut out = Vec::with_capacity(self.0.len().max(other.0.len()) + 1);
        let mut carry = 0u64;
        for i in 0..self.0.len().max(other.0.len()) {
            let t = u64::from(self.0.get(i).copied().unwrap_or(0))
                + u64::from(other.0.get(i).copied().unwrap_or(0))
                + carry;
            out.push((t % LIMB) as u32);
            carry = t / LIMB;
        }
        if carry > 0 {
            out.push(carry as u32);
        }
        Big(out)
    }

    /// `self × 10^n`.
    fn shifted(&self, n: i64) -> Big {
        let mut out = self.clone();
        if out.is_zero() {
            return out;
        }
        // A limb is nine decimal digits.
        out.0.splice(0..0, std::iter::repeat_n(0, (n / 9) as usize));
        out.mul_add(10u32.pow((n % 9) as u32), 0);
        out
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
        Unit::parse(u).ok()?.to_si(&Decimal::parse(q)?)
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
        // Negative zero normalises to +0, on the decimal and the division path.
        for u in ["mm", "l/min"] {
            assert_eq!(
                si("-0.0", u).map(f64::to_bits),
                Some(0.0_f64.to_bits()),
                "{u}"
            );
        }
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
    fn a_step_compares_exact_sums_across_flow_units() {
        let of = |q, u| ExactQuantity::parse(q, u).unwrap();
        let on = |v, base, step| on_step(si(v, "m3/h").unwrap(), Some(base), step);
        // 3 m3/h is 1/1200 m3/s, and 1 l/s is 3.6 m3/h.
        let (base, step) = (of("3", "m3/h"), of("1", "l/s"));
        for (v, want) in [("3", true), ("6.6", true), ("363", true), ("6.7", false)] {
            assert_eq!(on(v, &base, &step), want, "{v}");
        }
        // Thirds of a litre per hour have no finite decimal in SI; the sum is still exact.
        let (base, step) = (of("-1", "m3/h"), of("0.1", "m3/h"));
        for (v, want) in [
            ("-0.7", true),
            ("0", true),
            ("1234567.8", true),
            ("0.05", false),
        ] {
            assert_eq!(on(v, &base, &step), want, "{v}");
        }
    }

    #[test]
    fn the_unit_one_stands_alone() {
        assert_eq!(si("0.35", "1"), Some(0.35));
        assert_eq!(si("-0", "1").map(f64::to_bits), Some(0));
        for u in ["1.m", "m/1", "1/h", "1.1", "11", "1.0", "%", ""] {
            assert_eq!(Unit::parse(u), Err(UnitError::NotAUnit), "{u}");
        }
    }

    #[test]
    fn the_units_of_an_inputs_literals_have_its_dimension() {
        for dim in [
            DIMENSIONLESS,
            VOLUMETRIC_FLOW,
            PRESSURE,
            TIME,
            VOLTAGE,
            CURRENT,
            LENGTH,
        ] {
            let dim = dimension(dim);
            let units = literal_units(&dim);
            assert!(!units.is_empty(), "{dim:?}");
            for u in units {
                assert_eq!(Unit::parse(u).unwrap().dim, dim, "{u}");
            }
        }
    }

    #[test]
    fn parse_says_why() {
        let names = |u: &str, k: usize| vec![u; k].join(".");
        assert!(Unit::parse(&names("ft", MAX_UNIT_NAMES)).is_ok());
        let over = format!("m/({})", names("ft", MAX_UNIT_NAMES));
        assert_eq!(Unit::parse(&over), Err(UnitError::TooManyNames));
        let split = format!("{}/({})", names("mm", 32), names("h", 32));
        assert!(Unit::parse(&split).is_ok());
        let junk = names("x", MAX_UNIT_NAMES + 1);
        assert_eq!(Unit::parse(&junk), Err(UnitError::NotAUnit));
        assert_eq!(Unit::parse("m.deg"), Err(UnitError::NotAUnit));
    }

    #[test]
    fn huge_and_tiny() {
        assert_eq!(si(&format!("1{}", "0".repeat(400)), "l/min"), None);
        let tiny = format!("0.{}1", "0".repeat(400));
        assert_eq!(si(&tiny, "l/min"), Some(0.0));
    }
}
