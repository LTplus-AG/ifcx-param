// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loading the ops that expand others (`spec/ops.md`, Structure): `group` and `switch`. Each
//! loads into the op graph as an [`OpKind`] naming the ops it expands by their graph slots; those
//! ops are queued and load after it, depth first.

use std::collections::BTreeMap;

use super::{expr_error, invalid, token, Loader, Op, OpKind, Work};
use crate::expr::{typecheck, Error, ErrorCode, Type};
use crate::jcs::Value;

impl Loader {
    /// A `group` or a `switch`: its own members, then those every op takes. The ops it holds
    /// are queued in `work`.
    pub(super) fn structure<'v>(
        &mut self,
        name: &str,
        m: &'v BTreeMap<String, Value>,
        path: &str,
        work: &mut Work<'v>,
    ) -> Option<Op> {
        let (kind, members): (_, &[&str]) = match name {
            "group" => (self.group(m, path, work), &["ops"]),
            _ => (self.switch(m, path, work), &["on", "cases"]),
        };
        let (when, at) = self.common(m, path, members, false)?;
        Some(Op {
            path: format!("#{path}"),
            when,
            at,
            kind: kind?,
        })
    }

    /// A `group`: `ops`, a list.
    fn group<'v>(
        &mut self,
        m: &'v BTreeMap<String, Value>,
        path: &str,
        work: &mut Work<'v>,
    ) -> Option<OpKind> {
        let ops_path = format!("{path}/ops");
        match m.get("ops") {
            Some(Value::Array(ops)) => Some(OpKind::Group(self.reserve(ops, &ops_path, work))),
            _ => {
                self.report(invalid(&ops_path, "missing or not an array"));
                None
            }
        }
    }

    /// A `switch`: `on` of an enum type, and `cases`, each keyed by a member id of that enum and
    /// holding one op or a list. Every case loads, whichever `on` selects. The case keys are
    /// checked only once `on` types as an enum, since its members are the keys allowed.
    fn switch<'v>(
        &mut self,
        m: &'v BTreeMap<String, Value>,
        path: &str,
        work: &mut Work<'v>,
    ) -> Option<OpKind> {
        let on_path = format!("{path}/on");
        let on = self.typed(m.get("on"), &on_path, None, true);
        // The members of `on`'s enum; None when `on` failed or is of another type.
        let members = on.as_ref().and_then(|node| {
            match typecheck(node, &self.env).ok().flatten().map(|t| t.ty) {
                Some(Type::Enum(e)) => self.enums.get(&e).cloned(),
                _ => {
                    let e = Error::new(ErrorCode::Type, "not of an enum type");
                    self.report(expr_error(&on_path, e));
                    None
                }
            }
        });
        let Some(Value::Object(cases)) = m.get("cases") else {
            self.report(invalid(
                &format!("{path}/cases"),
                "missing or not an object",
            ));
            return None;
        };
        let mut out = BTreeMap::new();
        let mut keys = true;
        // Queued last case first, so the cases load in document order.
        for (member, case) in cases.iter().rev() {
            let case_path = format!("{path}/cases/{}", token(member));
            if members.as_ref().is_some_and(|ids| !ids.contains(member)) {
                self.report(invalid(
                    &case_path,
                    format!("{member:?} is not a member of the enum `on` takes"),
                ));
                keys = false;
            }
            out.insert(member.clone(), self.body(case, case_path, work));
        }
        match (on, members, keys) {
            (Some(on), Some(_), true) => Some(OpKind::Switch { on, cases: out }),
            _ => None,
        }
    }
}
