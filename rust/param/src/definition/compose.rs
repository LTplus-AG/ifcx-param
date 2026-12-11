// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loading the ops that expand others (`spec/ops.md`, Structure): `group`, `switch` and
//! `repeat`. Each loads into the op graph as an [`OpKind`] naming the ops it expands by their
//! graph slots; those ops are queued and load after it, depth first.

use std::collections::BTreeMap;

use super::{
    expr_error, invalid, present, str_member, token, unsupported, LoadError, Loader, Op, OpKind,
    Scoped, Work, MAX_REPEAT,
};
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
            "switch" => (self.switch(m, path, work), &["on", "cases"]),
            _ => (
                self.repeat(m, path, work),
                &["count", "max", "index", "key", "keyKind", "body"],
            ),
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
            Some(Value::Array(ops)) => {
                let scope = self.scope_id;
                Some(OpKind::Group(self.reserve(ops, &ops_path, scope, work)))
            }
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
            let scope = self.scope_id;
            out.insert(member.clone(), self.body(case, case_path, scope, work));
        }
        match (on, members, keys) {
            (Some(on), Some(_), true) => Some(OpKind::Switch { on, cases: out }),
            _ => None,
        }
    }

    /// A `repeat` (`spec/ops.md`, Structure; the sketch's `repeat`): `count` an integer, `max`
    /// an integer literal from 0 to `limitRepeat`, `key` a string, each type checked at load
    /// whether computed or not (Annex C item 58). `index` is bound in `key` and `body` only, and
    /// may not equal a name of the shared namespace or an enclosing repeat's index (Annex C
    /// item 46). A `use` or `element` in the body of a repeat without `key` is a load error.
    fn repeat<'v>(
        &mut self,
        m: &'v BTreeMap<String, Value>,
        path: &str,
        work: &mut Work<'v>,
    ) -> Option<OpKind> {
        let p = |k: &str| format!("{path}/{k}");
        let count = self.expr(m.get("count"), &p("count"), &Type::Integer);
        let max = match m.get("max") {
            Some(Value::Number(n)) if n.fract() == 0.0 && *n >= 0.0 => {
                if *n > MAX_REPEAT as f64 {
                    self.report(LoadError::Invalid {
                        code: "limitRepeat",
                        path: p("max"),
                        message: format!("a max past limitRepeat ({MAX_REPEAT})"),
                        source: None,
                    });
                    None
                } else {
                    Some(*n as i64)
                }
            }
            _ => {
                self.report(invalid(&p("max"), "not an integer literal of 0 or more"));
                None
            }
        };
        match m.get("keyKind") {
            None => {}
            Some(Value::String(kind)) if kind == "ordinal" => {}
            Some(Value::String(_)) => self.report(unsupported(
                &p("keyKind"),
                "a keyKind other than \"ordinal\": the set is not listed yet (Annex C item 42)",
            )),
            Some(_) => self.report(invalid(&p("keyKind"), "not a string")),
        }
        let index = self.keep(str_member(m, "index", path)).map(str::to_string);
        // The index is in scope in `key` and `body`. An index that cannot be bound is reported at
        // `index`, and they lower in the enclosing scope: a reader of an index that clashes with a
        // declared name reads that name, and may report its own type error.
        let inner = index.as_ref().and_then(|i| {
            let scope = self.scope.with_repeat_index(i);
            let scope = self.keep(scope.map_err(|e| expr_error(&p("index"), e)))?;
            // An index is an integer wherever it is in scope; two repeats that share an index
            // name are never nested, so the type environment can hold it throughout.
            self.env.value(i, Type::Integer);
            Some(scope)
        });
        let keyless = match m.contains_key("key") {
            true => self.keyless().cloned(),
            false => Some(format!("#{path}")),
        };
        let outer = self.scope_id;
        let scope = inner.unwrap_or_else(|| self.scope.clone());
        let scope = self.new_scope(Scoped { scope, keyless });
        self.use_scope(scope);
        let nodes = self.nodes;
        let key = m
            .get("key")
            .map(|key| self.expr(Some(key), &p("key"), &Type::String));
        // Cost(d) counts the key once per iteration, apart from the op's own nodes.
        self.key_nodes = (self.nodes - nodes) as u64;
        self.use_scope(outer);
        let body = match m.get("body") {
            Some(body) => Some(self.body(body, p("body"), scope, work)),
            None => {
                self.report(invalid(&p("body"), "missing"));
                None
            }
        };
        Some(OpKind::Repeat {
            count: count?,
            max: max?,
            index: index?,
            key: present(key)?,
            body: body?,
        })
    }
}
