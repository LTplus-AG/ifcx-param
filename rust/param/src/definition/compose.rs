// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loading the ops that expand others (`spec/ops.md`, Structure): `group`, `switch`, `repeat`,
//! `place`, `mirror` and `use`. Each loads into the op graph as an [`OpKind`] naming the ops it expands by their
//! graph slots, which are queued and load after it, depth first, or for a `use` the nested
//! definition, loaded before the document.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::cost::{Bounds, Past};
use super::nest::Nested;
use super::{
    after, coded, expr_error, invalid, length, obj, present, str_member, token, unsupported,
    utf16_order, Fate, Input, LoadError, Loader, Op, OpKind, Scoped, SourceSpan, Target, Work,
    MAX_REPEAT,
};
use crate::expr::{typecheck, Error, ErrorCode, Node, Type};
use crate::jcs::Value;
use crate::schema::listed;

impl Loader<'_> {
    /// A `group`, `switch`, `repeat`, `place` or `mirror`: its own members, then those every op takes. The ops it holds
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
            "place" => (self.placing(m, path, false), &["of"]),
            "mirror" => (self.placing(m, path, true), &["of", "plane"]),
            _ => (
                self.repeat(m, path, work),
                &["count", "max", "index", "key", "keyKind", "body"],
            ),
        };
        let (when, at) = self.common(m, path, members, false)?;
        Some(Op {
            path: super::OpPath::default(),
            when,
            at,
            fate: Fate::of(m.get("emit")),
            rank: 0,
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

    /// A `place`, or with `mirror` a `mirror`: `of`, whose ids [`Loader::booleans`] resolves, and the
    /// `plane` of a `mirror`, an object with one of `x`, `y` and `z`, a length. No expression of a
    /// release this crate knows gives a plane.
    fn placing(&mut self, m: &BTreeMap<String, Value>, path: &str, mirror: bool) -> Option<OpKind> {
        let named = self.op_ids(m.get("of"), path);
        let plane = match mirror {
            true => Some(self.plane(m.get("plane"), &format!("{path}/plane"))),
            false => None,
        };
        let mirror = present(plane)?;
        named.then(|| OpKind::Place {
            of: Vec::new(),
            mirror,
        })
    }

    fn plane(&mut self, v: Option<&Value>, path: &str) -> Option<(usize, Node)> {
        let Some(v) = v else {
            self.report(invalid(path, "missing"));
            return None;
        };
        if self.expression(v) {
            self.report(invalid(path, "no expression gives a plane"));
            return None;
        }
        let m = self.keep(obj(v, path))?;
        self.only(m, &["x", "y", "z"], path);
        let axes = ["x", "y", "z"].iter().enumerate();
        let mut given = axes.filter_map(|(axis, name)| Some((axis, *name, m.get(*name)?)));
        let (Some((axis, name, at)), None) = (given.next(), given.next()) else {
            self.report(invalid(path, "not exactly one of x, y and z"));
            return None;
        };
        if axis == 2 && self.planar() {
            self.report(invalid(path, "a 2D mirror needs x or y"));
            return None;
        }
        let at = self.expr(Some(at), &format!("{path}/{name}"), &length())?;
        Some((axis, at))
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
                    let message = format!("a max past limitRepeat ({MAX_REPEAT})");
                    self.report(coded("limitRepeat", &p("max"), message));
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
            Some(kind) if listed("keyKind", kind) => {}
            Some(_) => self.report(invalid(
                &p("keyKind"),
                "not a keyKind, whose one value is \"ordinal\"",
            )),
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
        let scope = self.new_scope(Scoped {
            scope,
            keyless,
            repeat: Some(format!("#{path}")),
        });
        self.use_scope(scope);
        let weight = self.weight;
        let key = m
            .get("key")
            .map(|key| self.expr(Some(key), &p("key"), &Type::String));
        let key_nodes = self.weight - weight;
        self.use_scope(outer);
        let body = match m.get("body") {
            Some(body) => Some(self.body(body, p("body"), scope, work)),
            None => {
                self.report(invalid(&p("body"), "missing"));
                None
            }
        };
        let key = present(key)?;
        Some(OpKind::Repeat {
            count: count?,
            max: max?,
            index: index?,
            key_nodes,
            key,
            body: body?,
        })
    }

    /// The binding `v`, at `at`, of input `id` of `target`, which is of the enum `takes` there. Its
    /// type is an enum of this definition, and what it passes is a member's id, so every id of that
    /// enum is one of `takes` (Annex C item 150). A nested definition is compared here,
    /// a candidate by its carrier checks ([`super::slot::lacks_member`]).
    fn enum_binding(
        &mut self,
        v: &Value,
        at: &str,
        target: &Target,
        (id, takes): (&str, &str),
    ) -> Option<Node> {
        let node = self.typed(Some(v), at, None, true)?;
        let typed = typecheck(&node, &self.env).ok().flatten();
        let refused = match typed.map(|t| t.ty) {
            Some(Type::Enum(own)) => match target {
                Target::Slot(s) => {
                    let bound = self.slot_bound.entry(s.clone()).or_default();
                    bound.entry(id.to_string()).or_default().insert(own);
                    None
                }
                Target::Ref(d) => {
                    // An enum here that failed to load has reported its error.
                    let (ids, nested) = (self.enums.get(&own), d.enums.get(takes));
                    let pair = (own.clone(), Arc::as_ptr(d) as usize, takes.to_string());
                    let lacks = self
                        .enum_lacks
                        .entry(pair)
                        .or_insert_with(|| ids?.difference(nested?).next().cloned());
                    lacks
                        .as_ref()
                        .map(|m| format!("every member of {own} must be a member of the nested enum {takes}, which lacks {m:?}"))
                }
            },
            _ => Some("not of an enum type, as the nested input is".to_string()),
        };
        let Some(message) = refused else {
            return Some(node);
        };
        self.report(LoadError::Invalid {
            code: "load",
            path: at.to_string(),
            message,
            // The whole text, when the binding is one string.
            source: SourceSpan::of(at.to_string(), node.span),
        });
        None
    }

    /// A `use`: exactly one of `ref` and `slot`, then `values`, each binding typed in this
    /// scope as the nested input it binds: an input of the definition `ref` pins, or one the
    /// slot input `slot` names requires, since its candidate is known only at evaluation.
    /// A pin that did not resolve to a definition that
    /// loads is reported at `ref`, but where a nested definition passes a limit of the static
    /// recurrence and this one passes it too, that is reported at `#`.
    pub(super) fn use_op(
        &mut self,
        m: &BTreeMap<String, Value>,
        path: &str,
        inputs: &BTreeMap<String, Input>,
    ) -> Option<Op> {
        let p = |k: &str| format!("{path}/{k}");
        let members = ["ref", "slot", "values", "shared", "context"];
        let common = self.common(m, path, &members, false);
        if !m.contains_key("id") {
            self.report(invalid(&p("id"), "missing: a use needs an id"));
        }
        if m.contains_key("context") && after("1.1", self.release) {
            let e = self.beyond("1.1", &p("context"), "member \"context\"");
            self.report(e);
        }
        match m.get("shared") {
            None | Some(Value::Bool(false)) => {}
            // In a repeat's body, at any depth, a shared use is 1.1 (`spec/ops.md`, `repeat`).
            Some(Value::Bool(true)) => {
                let repeat = self.in_repeat().filter(|_| after("1.1", self.release));
                if let Some(r) = repeat.cloned() {
                    let what = format!("a shared use in the body of the repeat at {r}");
                    let e = self.beyond("1.1", &p("shared"), what);
                    self.report(e);
                }
            }
            Some(_) => self.report(invalid(&p("shared"), "not a boolean")),
        }
        let target = match (m.get("ref"), m.get("slot")) {
            (Some(r), None) => self.pinned(r, &p("ref")).map(Target::Ref),
            (None, Some(Value::String(s))) => match inputs.get(s) {
                Some(input) if input.slot.is_some() => Some(Target::Slot(s.clone())),
                // A slot input that failed to load has reported its error.
                None if self.broken.contains(s) => None,
                _ => {
                    self.report(invalid(&p("slot"), format!("{s:?} is not a slot input")));
                    None
                }
            },
            (None, Some(_)) => {
                self.report(invalid(&p("slot"), "not a string"));
                None
            }
            _ => {
                self.report(invalid(path, "a use takes exactly one of ref and slot"));
                None
            }
        };
        let values = match (m.get("values"), &target) {
            (Some(Value::Object(v)), Some(target)) => {
                let what = match target {
                    Target::Ref(_) => "the nested definition has",
                    Target::Slot(s) => {
                        let bound = self.slot_bound.entry(s.clone()).or_default();
                        for id in v.keys() {
                            bound.entry(id.clone()).or_default();
                        }
                        "the slot requires"
                    }
                };
                let type_of = |id: &str| match target {
                    Target::Ref(d) => d.inputs.get(id).map(|i| &i.ty),
                    Target::Slot(s) => inputs[s].slot.as_ref().and_then(|spec| spec.inputs.get(id)),
                };
                let mut out = BTreeMap::new();
                for (id, v) in utf16_order(v) {
                    let at = format!("{}/{}", p("values"), token(id));
                    let Some(ty) = type_of(id) else {
                        self.report(invalid(&at, format!("{what} no input {id:?}")));
                        continue;
                    };
                    let node = match ty {
                        Type::Enum(takes) => self.enum_binding(v, &at, target, (id, takes)),
                        _ => self.expr(Some(v), &at, ty),
                    };
                    let Some(node) = node else {
                        continue;
                    };
                    // A nested slot input takes a parent slot input's value, passed whole: typing
                    // gives a slot only to a bare reference to a slot input and refuses a slot
                    // read anywhere else, so any other binding is a load error here (ruled
                    // 2026-12-11, `spec/value-resolution.md`, Slots and nested values).
                    out.insert(id.clone(), node);
                }
                Some(out)
            }
            (Some(Value::Object(_)), None) | (None, _) => Some(BTreeMap::new()),
            (Some(_), _) => {
                self.report(invalid(&p("values"), "not an object"));
                None
            }
        };
        let context = match (m.get("context"), &target) {
            (Some(names), Some(target)) if !after("1.1", self.release) => {
                let nested = match target {
                    Target::Ref(d) => Some(Arc::clone(d)),
                    Target::Slot(_) => None,
                };
                self.passed_contexts(names, &p("context"), nested.as_deref())
            }
            _ => Some(Vec::new()),
        };
        let values = values.zip(context);
        let id = match m.get("id") {
            Some(Value::String(id)) => Some(id.clone()),
            _ => None,
        };
        match (common, target, values, id) {
            (Some((when, at)), Some(target), Some((values, context)), Some(id)) => Some(Op {
                path: super::OpPath::default(),
                when,
                at,
                fate: Fate::of(m.get("emit")),
                rank: 0,
                kind: OpKind::Use {
                    id,
                    target,
                    values,
                    context,
                    shared: m.get("shared") == Some(&Value::Bool(true)),
                    within: self.arounds[self.place.entry].within.clone(),
                },
            }),
            (_, target, _, _) => {
                // The empty slot still counts a definition that loaded.
                if let Some(Target::Ref(d)) = target {
                    let bounds = Bounds {
                        uses: d.uses,
                        cost: d.cost,
                        slots: d.slots,
                        placed: d.placed,
                        booleans: d.boolean_depth,
                    };
                    self.use_past = Some(Past {
                        bounds,
                        errors: Vec::new(),
                        placed: false,
                    });
                }
                // A shared child has body keys of its own, which hold its slots.
                if m.get("shared") == Some(&Value::Bool(true)) {
                    if let Some(past) = &mut self.use_past {
                        past.bounds.placed = past.bounds.slot_bytes();
                        past.bounds.slots = Default::default();
                    }
                }
                None
            }
        }
    }

    /// The definition a `ref` pins, loaded before this document, or None with the reason
    /// reported.
    fn pinned(&mut self, r: &Value, path: &str) -> Option<std::sync::Arc<super::Definition>> {
        let Some((pin, digest)) = super::nest::pin(r) else {
            self.report(invalid(path, "not a {definition, digest} pin"));
            return None;
        };
        let at = |code, message: String| coded(code, path, message);
        let (bounds, errors) = match self.nested.uses.get(&(pin.clone(), digest)).cloned() {
            Some(Nested::Loaded(d)) => return Some(d),
            Some(Nested::Unresolved) | None => {
                let e = at("unresolved", format!("{pin} is found nowhere"));
                (Bounds::default(), vec![e])
            }
            Some(Nested::PinMismatch(found)) => {
                let e = at("pinMismatch", format!("{pin} resolved to {found}"));
                (Bounds::default(), vec![e])
            }
            Some(Nested::Cycle) => {
                let e = at("load", format!("{pin} is on a cycle of refs"));
                (Bounds::default(), vec![e])
            }
            Some(Nested::Pending) => {
                let path = path.to_string();
                (Bounds::default(), vec![LoadError::Pending { path }])
            }
            // Past `limitUseDepth`, Depth(d) passes it too, at `#`.
            Some(Nested::Failed(codes, bounds)) => {
                let errors = codes
                    .into_iter()
                    .filter(|c| *c != "limitUseDepth")
                    .map(|code| {
                        if code == "unsupported" {
                            let what = format!("{pin}, which uses what this evaluator does not");
                            unsupported(path, what)
                        } else {
                            at(code, format!("{pin} fails to load with {code}"))
                        }
                    });
                (bounds, errors.collect())
            }
        };
        // The errors wait for this definition's bounds, to which the use still adds one use
        // and its definition's bounds as far as they are known.
        self.use_past = Some(Past {
            bounds,
            errors,
            placed: false,
        });
        None
    }
}
