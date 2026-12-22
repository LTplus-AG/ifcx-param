// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A definition's own flex cases (spec sketch, Flex cases): each evaluated with its values over
//! the defaults and compared bit for bit with what it expects.

use std::collections::{BTreeMap, BTreeSet};

use super::cut::Cut;
use super::{checks_json, Document};
use crate::definition::{Context, Handedness, Member, Resolve};
use crate::expr::Type;
use crate::jcs::Value;

const NO_MEMBERS: &BTreeMap<String, Value> = &BTreeMap::new();

/// The members of the object `parent` holds at `key`; none when it holds no object there.
fn members<'a>(parent: &'a Value, key: &str) -> &'a BTreeMap<String, Value> {
    match parent.get_member(key) {
        Some(Value::Object(m)) => m,
        _ => NO_MEMBERS,
    }
}

impl Document {
    fn cases(&self) -> &[Value] {
        match self.document.get_member("flex") {
            Some(Value::Array(cases)) => cases,
            _ => &[],
        }
    }

    /// The number of flex cases the definition holds.
    pub fn case_count(&self) -> usize {
        self.cases().len()
    }

    /// Runs flex case `index` under the bake profile `Body`, with slot candidates found through
    /// `resolver`; `None` past the last case. No geometry is baked, so `kernelBoolean`, which
    /// only a kernel raises, is not raised here, and a case that expects it fails.
    ///
    /// Returns `{"index", "pass", "expected", "actual", "mismatches", "diagnostics",
    /// "unsupported"}`: `expected` is the case's `expect`; `actual` has the same members, the
    /// derived values, checks and properties the case names; `mismatches` holds the JSON Pointer
    /// in `expect` of each member that differs, or `/context/handedness` for a side that is
    /// none, and is empty exactly when the case passes. A case that
    /// reaches an unsupported construct or a watchdog (`pending`) decides nothing: it has no
    /// `pass`, `actual` or `mismatches`.
    ///
    /// The comparison is whole. What is returned is cut as [`super::Flex::values_json`] cuts it,
    /// the members of `expected` and `actual` each at about `max` bytes of JSON
    /// (`/actual/properties` in `truncated`), those that differ kept first; `usize::MAX` cuts nothing.
    pub fn run_case(&self, index: usize, resolver: &dyn Resolve, max: usize) -> Option<Value> {
        let case = self.cases().get(index)?;
        let mut out = BTreeMap::from([("index".to_string(), Value::Number(index as f64))]);
        let expect = case.get_member("expect").unwrap_or(&Value::Null);
        let mut cut = Cut::new(max);

        // The load refuses any other name, and a declared context is unsupported there.
        let mut context = Context::default();
        if let Some(v) = members(case, "context").get("handedness") {
            let side = match v {
                Value::String(h) => Handedness::parse(h),
                _ => None,
            };
            let Some(side) = side else {
                let at = Value::String("/context/handedness".into());
                out.insert("pass".into(), Value::Bool(false));
                out.insert("actual".into(), Value::Object(BTreeMap::new()));
                out.insert("mismatches".into(), Value::Array(vec![at]));
                out.insert("expected".into(), expected(expect, &[], &mut cut));
                return Some(with_report(out, &[], cut));
            };
            context.handedness = side;
        }

        let flex = self
            .definition
            .flex_case(members(case, "values"), &[], &context, resolver);
        let diagnostics = flex.diagnostics();
        if diagnostics.iter().any(|d| d.pending || d.kind.is_none()) {
            out.insert("expected".into(), expected(expect, &[], &mut cut));
            return Some(with_report(out, &diagnostics, cut));
        }

        let mut actual = BTreeMap::new();
        let mut mismatches = Vec::new();
        let mut differs = |at: String| mismatches.push(Value::String(at));

        // The code the case raised; a failed check raises none, also where an error reached it. A
        // validation error, or a load error but `meshUnresolved`, leaves the instance not
        // evaluable, which no case expects.
        let raised = diagnostics
            .iter()
            .find(|d| d.code.is_some() && d.check.is_none());
        let expected_error = match expect.get_member("error") {
            Some(Value::String(code)) => Some(code.as_str()),
            _ => None,
        };
        let code = raised.and_then(|d| d.code);
        let outcome =
            raised.is_none_or(|d| d.kind == Some("evaluation") || code == Some("meshUnresolved"));
        if let Some(code) = code {
            actual.insert("error".to_string(), Value::String(code.into()));
        }
        if code != expected_error || !outcome {
            differs("/error".into());
        }
        let no_geometry = flex.evaluation().is_none() && outcome;
        if no_geometry {
            actual.insert("geometry".into(), Value::String("none".into()));
        }
        if no_geometry != expect.get_member("geometry").is_some() {
            differs("/geometry".into());
        }

        // `ty` gives the type an expected literal must have; `None` for an undeclared id.
        let mut compare =
            |member: &str, got: &BTreeMap<String, Value>, ty: &dyn Fn(&str) -> Option<Type>| {
                let want = members(expect, member);
                let mut wrong = BTreeSet::new();
                for (id, want) in want {
                    let got = got.get(id);
                    let want = ty(id).and_then(|ty| self.definition.expected_literal(want, &ty));
                    // A quantity compares as its double.
                    if want.is_none() || want.as_ref() != got {
                        wrong.insert(id.as_str());
                        differs(format!("/{member}/{}", crate::definition::token(id)));
                    }
                }
                if expect.get_member(member).is_some() {
                    let shown = want.keys().filter_map(|id| got.get_key_value(id));
                    let shown = cut.entries(&format!("/actual/{member}"), shown.collect(), |id| {
                        wrong.contains(id)
                    });
                    actual.insert(member.into(), shown);
                }
            };
        compare("derived", flex.derived(), &|id| {
            let declared = members(&self.document, "derived").get(id)?;
            Type::declared(declared.get_member("type")?)
        });
        let none = BTreeMap::new();
        let properties = flex.evaluation().map_or(&none, |e| e.properties());
        compare("properties", properties, &|key| {
            self.definition.property_type(key)
        });

        if expect.get_member("checks").is_some() {
            let mut shown = BTreeMap::new();
            let outcomes = checks_json(flex.checks());
            // A limit metered per instance leaves the check that reaches it open (E1).
            let limits = ["limitLookup", "limitListBytes", "limitValueBytes"];
            let open = code.is_some_and(|code| limits.contains(&code));
            for (id, want) in members(expect, "checks") {
                let got = outcomes.get_member(id);
                let declared = members(&self.document, "checks").contains_key(id);
                if got != Some(want) && !(got.is_none() && open && declared) {
                    differs(format!("/checks/{}", crate::definition::token(id)));
                }
                shown.extend(got.map(|got| (id.clone(), got.clone())));
            }
            actual.insert("checks".into(), cut.map("/actual/checks", &shown));
        }
        if let Some(want) = expect.get_member("ports") {
            let empty = Value::Object(BTreeMap::new());
            let got = flex.evaluation().and_then(|e| e.ports()).unwrap_or(&empty);
            if want != got {
                differs("/ports".into());
            }
            actual.insert("ports".into(), cut.value("/actual/ports", got));
        }

        out.insert("pass".into(), Value::Bool(mismatches.is_empty()));
        out.insert("expected".into(), expected(expect, &mismatches, &mut cut));
        out.insert("actual".into(), Value::Object(actual));
        out.insert("mismatches".into(), cut.list("/mismatches", &mismatches));
        Some(with_report(out, &diagnostics, cut))
    }
}

/// The case's `expect` with each member cut, those `mismatches` names kept first.
fn expected(expect: &Value, mismatches: &[Value], cut: &mut Cut) -> Value {
    let Value::Object(m) = expect else {
        return expect.clone();
    };
    let wrong: BTreeSet<&str> = mismatches
        .iter()
        .filter_map(|at| match at {
            Value::String(at) => Some(at.as_str()),
            _ => None,
        })
        .collect();
    let mut out = BTreeMap::new();
    for (k, v) in m {
        let at = format!("/{}", crate::definition::token(k));
        let place = format!("/expected{at}");
        let v = match v {
            Value::Object(ids) => cut.entries(&place, ids.iter().collect(), |id| {
                wrong.contains(format!("{at}/{}", crate::definition::token(id)).as_str())
            }),
            _ => cut.value(&place, v),
        };
        out.insert(k.clone(), v);
    }
    Value::Object(out)
}

/// `out` with the members of [`super::report`] and what `cut` left out.
fn with_report(
    mut out: BTreeMap<String, Value>,
    diagnostics: &[super::Diagnostic],
    mut cut: Cut,
) -> Value {
    out.extend(cut.report(diagnostics));
    cut.finish(out)
}
