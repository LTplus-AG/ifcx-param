// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Value tests (`spec/value-resolution.md`, Range, step and allowed): an input's `range` and
//! `step`, `allowed` or `steps`, loaded and checked as the spec sketch's Inputs says, and the
//! test of a stored SI value against them. Load tests each `default`; evaluation tests a flex
//! case's values and each value a `use` binds; value resolution tests a node's stored values.

use std::collections::{BTreeMap, BTreeSet};

use super::{expr_error, invalid, length, Loader, Member};
use crate::expr::{input_literal, norm, ExactQuantity, Lit, Type, Val};
use crate::jcs::Value;

/// A `range` bound or `step`: an integer, or a quantity held exactly for the step test.
#[derive(Debug, Clone)]
enum Bound {
    Integer(i64),
    Quantity(ExactQuantity),
}

impl Bound {
    fn si(&self) -> f64 {
        match self {
            Self::Integer(i) => *i as f64,
            Self::Quantity(q) => q.si,
        }
    }

    fn is_deg(&self) -> bool {
        matches!(self, Self::Quantity(q) if q.is_deg())
    }
}

/// An input's value test.
#[derive(Debug, Clone)]
pub(super) struct ValueTest(Form);

/// The spec's three constraint forms.
#[derive(Debug, Clone)]
enum Form {
    /// `range` and `step`, either or both.
    Range {
        range: Option<[Bound; 2]>,
        step: Option<Bound>,
    },
    /// `allowed`: the bits of the SI values a value must equal one of, `-0` as `0`.
    Allowed(BTreeSet<u64>),
    /// `steps`: segments `{range, step}`, in order.
    Steps(Vec<([Bound; 2], Bound)>),
}

impl ValueTest {
    /// The registry code a stored SI value `v` fails with: `range` outside its inclusive range
    /// or, with `steps`, in no segment (also when off its step); `step` off its step or its
    /// segment's step; `allowed` not in `allowed`. `None` when it passes.
    pub(super) fn test(&self, v: f64) -> Option<&'static str> {
        let inside = |[lo, hi]: &[Bound; 2]| lo.si() <= v && v <= hi.si();
        match &self.0 {
            Form::Allowed(values) => (!values.contains(&bits(v))).then_some("allowed"),
            Form::Steps(segments) => {
                // In order, each starting at or after the end of the one before, so those that hold
                // `v` stand together, and a search finds the first.
                let first = segments.partition_point(|([_, hi], _)| hi.si() < v);
                let mut within = segments[first..]
                    .iter()
                    .take_while(|(r, _)| inside(r))
                    .peekable();
                if within.peek().is_none() {
                    return Some("range");
                }
                (!within.any(|([lo, _], s)| on_step(v, Some(lo), s))).then_some("step")
            }
            Form::Range { range, step } => {
                if range.as_ref().is_some_and(|r| !inside(r)) {
                    return Some("range");
                }
                let base = range.as_ref().map(|[lo, _]| lo);
                step.as_ref()
                    .is_some_and(|s| !on_step(v, base, s))
                    .then_some("step")
            }
        }
    }

    /// As [`ValueTest::test`], for an evaluated value; only numbers are tested.
    pub(super) fn test_val(&self, v: &Val) -> Option<&'static str> {
        v.num().ok().and_then(|x| self.test(x))
    }
}

/// The bits of an SI value, `-0` as `0`, so equal values have equal bits.
fn bits(v: f64) -> u64 {
    norm(v).to_bits()
}

/// The step test of the spec sketch's Inputs: integers compare integers; a quantity takes the
/// exact sum ([`crate::expr::on_step`]).
fn on_step(v: f64, base: Option<&Bound>, step: &Bound) -> bool {
    match step {
        Bound::Integer(s) => {
            let b = match base {
                Some(Bound::Integer(b)) => i128::from(*b),
                _ => 0,
            };
            // A stored integer is within ±(2^53 − 1), so exact here.
            (v as i128 - b) % i128::from(*s) == 0
        }
        Bound::Quantity(step) => {
            let base = match base {
                Some(Bound::Quantity(b)) => Some(b),
                _ => None,
            };
            crate::expr::on_step(v, base, step)
        }
    }
}

impl Loader<'_> {
    /// The value test an input declaration `decl` of type `ty` states, `None` when it states
    /// none or a member failed, which is reported. Only quantity and integer inputs take `range`
    /// and `step`, and only `length` inputs `allowed` and `steps`; each bound and step is a
    /// literal of the input's type, a step is positive, a range is not reversed, an angle writes
    /// all or none of its bounds and step in `deg`, `allowed` holds no value twice, and a segment
    /// starts at or after the previous one's end. The schema allows one form only. A `default`
    /// that fails the test is a load error at `default` (spec sketch, Inputs).
    pub(super) fn value_test(
        &mut self,
        decl: &BTreeMap<String, Value>,
        ty: &Type,
        default: Option<&Lit>,
        path: &str,
    ) -> Option<ValueTest> {
        let test = self.constraint(decl, ty, path)?;
        if let Some(code) = default.and_then(|d| test.test_val(&Val::from_lit(d))) {
            self.report(invalid(
                &format!("{path}/default"),
                format!("a default that fails its value test ({code})"),
            ));
        }
        Some(test)
    }

    /// The constraint form `decl` states, checked.
    fn constraint(
        &mut self,
        decl: &BTreeMap<String, Value>,
        ty: &Type,
        path: &str,
    ) -> Option<ValueTest> {
        let p = |k: &str| format!("{path}/{k}");
        let stepped = matches!(ty, Type::Quantity(_) | Type::Integer);
        let is_length = *ty == length();
        for (k, ok, need) in [
            ("range", stepped, "a quantity or integer"),
            ("step", stepped, "a quantity or integer"),
            ("allowed", is_length, "a length"),
            ("steps", is_length, "a length"),
        ] {
            if decl.contains_key(k) && !ok {
                self.report(invalid(&p(k), format!("{k} needs {need} input")));
                return None;
            }
        }
        if let Some(allowed) = decl.get("allowed") {
            let Value::Array(items) = allowed else {
                self.report(invalid(&p("allowed"), "not a list"));
                return None;
            };
            // Every item is checked, so each reports its own error.
            let (mut values, mut ok) = (BTreeSet::new(), true);
            for (i, item) in items.iter().enumerate() {
                let at = format!("{path}/allowed/{i}");
                let Some(v) = self.bound(item, ty, &at) else {
                    ok = false;
                    continue;
                };
                if !values.insert(bits(v.si())) {
                    self.report(invalid(&at, "a value allowed twice"));
                    ok = false;
                }
            }
            return ok.then_some(ValueTest(Form::Allowed(values)));
        }
        if let Some(steps) = decl.get("steps") {
            let Value::Array(items) = steps else {
                self.report(invalid(&p("steps"), "not a list"));
                return None;
            };
            // Every segment, its range and its step are checked, so each reports its own error;
            // a segment is compared with the one before it when both loaded.
            let mut segments: Vec<Option<([Bound; 2], Bound)>> = Vec::with_capacity(items.len());
            for (i, item) in items.iter().enumerate() {
                let at = format!("{path}/steps/{i}");
                let (Some(range), Some(step)) = (item.get_member("range"), item.get_member("step"))
                else {
                    self.report(invalid(&at, "a segment is {range, step}"));
                    segments.push(None);
                    continue;
                };
                let range = self.range(range, ty, &format!("{at}/range"));
                let step = self.step(step, ty, &format!("{at}/step"));
                let segment = range.zip(step);
                let previous_end = segments
                    .last()
                    .and_then(|s| s.as_ref())
                    .map(|([_, e], _)| e.si());
                match (&segment, previous_end) {
                    (Some(([start, _], _)), Some(end)) if start.si() < end => {
                        self.report(invalid(
                            &format!("{at}/range"),
                            "a segment that starts before the previous one ends",
                        ));
                        segments.push(None);
                    }
                    _ => segments.push(segment),
                }
            }
            let segments: Option<Vec<_>> = segments.into_iter().collect();
            return segments.map(|s| ValueTest(Form::Steps(s)));
        }
        if !decl.contains_key("range") && !decl.contains_key("step") {
            return None;
        }
        // Both are checked, so each reports its own error; the unit check needs both.
        let range = decl.get("range").map(|r| self.range(r, ty, &p("range")));
        let step = decl.get("step").map(|s| self.step(s, ty, &p("step")));
        let (range, step) = match (range, step) {
            (Some(None), _) | (_, Some(None)) => return None,
            (range, step) => (range.flatten(), step.flatten()),
        };
        let mut bounds = range.iter().flatten().chain(&step);
        if let Some(first) = bounds.next() {
            if bounds.any(|b| b.is_deg() != first.is_deg()) {
                self.report(invalid(
                    path,
                    "range and step mix deg with another angle unit",
                ));
                return None;
            }
        }
        Some(ValueTest(Form::Range { range, step }))
    }

    /// A `range`: two bounds, the first not greater than the second.
    fn range(&mut self, v: &Value, ty: &Type, path: &str) -> Option<[Bound; 2]> {
        let items = match v {
            Value::Array(items) => items.as_slice(),
            _ => &[],
        };
        let [lo, hi] = items else {
            self.report(invalid(path, "not a list of two bounds"));
            return None;
        };
        let lo = self.bound(lo, ty, &format!("{path}/0"));
        let hi = self.bound(hi, ty, &format!("{path}/1"));
        let (lo, hi) = (lo?, hi?);
        if lo.si() > hi.si() {
            self.report(invalid(path, "a reversed range"));
            return None;
        }
        Some([lo, hi])
    }

    /// A `step`: a positive literal.
    fn step(&mut self, v: &Value, ty: &Type, path: &str) -> Option<Bound> {
        let step = self.bound(v, ty, path)?;
        if step.si() <= 0.0 {
            self.report(invalid(path, "a step that is not positive"));
            return None;
        }
        Some(step)
    }

    /// A literal of the input's type, an integer or a quantity in a unit the type takes.
    fn bound(&mut self, v: &Value, ty: &Type, path: &str) -> Option<Bound> {
        let lit = input_literal(v, ty, &self.scope).map_err(|e| expr_error(path, e));
        match self.keep(lit)? {
            Lit::Integer(i) => Some(Bound::Integer(i)),
            Lit::Quantity { .. } => {
                let exact = match (v.get_member("q"), v.get_member("u")) {
                    (Some(Value::String(q)), Some(Value::String(u))) => ExactQuantity::parse(q, u),
                    _ => None,
                };
                if exact.is_none() {
                    self.report(invalid(path, "not a {q, u} literal with a decimal string"));
                }
                exact.map(Bound::Quantity)
            }
            _ => unreachable!("an input of quantity or integer type"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `-0` equals `0` in `allowed`, whichever side holds it.
    #[test]
    fn allowed_takes_negative_zero_as_zero() {
        let zero = ValueTest(Form::Allowed(BTreeSet::from([bits(0.0)])));
        assert_eq!(zero.test(-0.0), None);
        let negative = ValueTest(Form::Allowed(BTreeSet::from([bits(-0.0)])));
        assert_eq!(negative.test(0.0), None);
    }
}
