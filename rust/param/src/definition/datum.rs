// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loading `datums` (1.1, `spec/datums.md`): each is a plane normal to an axis of the object frame,
//! and in an expression its signed offset along that axis. A datum loads into the graph of derived
//! values as the expression that gives its offset, so cycles, reads and failures are theirs.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    invalid, length, obj, refs, token, Derived, Frame, Loader, NameKind, Op, OpKind, Solid,
};
use crate::expr::{builtin, Lit, Node, NodeKind};
use crate::jcs::Value;

/// The axes a plane may be normal to, by number.
pub(super) const AXES: [&str; 3] = ["x", "y", "z"];

/// A datum that loaded.
#[derive(Debug, Clone)]
pub(super) struct Datum {
    /// The axis it is normal to, 0 for x.
    pub(super) axis: usize,
    /// The member its evaluation errors are at.
    pub(super) member: &'static str,
    /// The input an `offset` reads as its whole `by`: a labelled dimension.
    pub(super) input: Option<String>,
}

/// What a datum is written from: the axis it states, or the datums whose axis it takes.
enum From {
    Plane(usize),
    Datums(Vec<String>),
}

/// The datums of a document before their axes are known.
#[derive(Default)]
pub(super) struct Written(BTreeMap<String, (From, &'static str, Option<String>)>);

fn name(n: &str) -> Node {
    NodeKind::Ref(vec![n.to_string()]).into()
}

fn call(op: &str, a: Node, b: Node) -> Node {
    let op = builtin(op).expect("an operator");
    NodeKind::Call {
        op,
        args: vec![a, b],
    }
    .into()
}

fn two() -> Node {
    NodeKind::Lit(Lit::Integer(2)).into()
}

/// The name a bare reference reads.
fn bare(node: &Node) -> Option<&str> {
    match &node.kind {
        NodeKind::Ref(path) if path.len() == 1 => Some(&path[0]),
        _ => None,
    }
}

impl Loader<'_> {
    /// Declares the names of `datums`, each a length, and returns the members of those that are
    /// objects.
    pub(super) fn datum_names<'v>(
        &mut self,
        datums: Option<&'v Value>,
    ) -> BTreeMap<&'v str, &'v BTreeMap<String, Value>> {
        let mut out = BTreeMap::new();
        let Some(datums) = datums.and_then(|d| self.keep(obj(d, "/datums"))) else {
            return out;
        };
        // An id is ASCII, and the report sorts what is wrong with any other, so the order here does not show.
        for (id, d) in datums {
            let path = format!("/datums/{}", token(id));
            let declared = self.scope.declare(id, NameKind::Datum);
            let declared = self.keep(declared.map_err(|e| super::expr_error(&path, e)));
            match (declared, self.keep(obj(d, &path))) {
                (Some(()), Some(d)) => {
                    self.env.value(id, length());
                    out.insert(id.as_str(), d);
                }
                _ => {
                    self.broken.insert(id.clone());
                }
            }
        }
        out
    }

    /// Loads each datum of `datums` into `derived`, as the expression that gives its offset.
    /// `types` holds the names of the derived values and datums that were declared.
    pub(super) fn datums(
        &mut self,
        datums: &BTreeMap<&str, &BTreeMap<String, Value>>,
        declared: &BTreeSet<String>,
        derived: &mut BTreeMap<String, Derived>,
    ) -> Written {
        let mut written = Written::default();
        for (&id, d) in datums {
            let path = format!("/datums/{}", token(id));
            let Some((from, member, node)) = self.datum(d, &path, datums) else {
                continue;
            };
            let input = match &node.kind {
                NodeKind::Call { args, .. } if member == "by" => bare(&args[1])
                    .filter(|n| self.scope.get(n).is_some_and(NameKind::is_input))
                    .map(str::to_string),
                _ => None,
            };
            let mut reads = BTreeSet::new();
            refs(&node, &mut reads);
            reads.retain(|r| declared.contains(r));
            let reads = reads.into_iter().collect();
            derived.insert(id.to_string(), Derived { node, reads, path });
            written.0.insert(id.to_string(), (from, member, input));
        }
        written
    }

    /// One datum, in exactly one of its four forms: where its axis comes from, the member its
    /// evaluation errors are at, and its offset.
    fn datum(
        &mut self,
        d: &BTreeMap<String, Value>,
        path: &str,
        datums: &BTreeMap<&str, &BTreeMap<String, Value>>,
    ) -> Option<(From, &'static str, Node)> {
        // A frame datum, and a plane in one, are 1.3.
        let mut later = false;
        for k in ["frame", "in"] {
            if d.contains_key(k) {
                let e = self.beyond("1.3", &format!("{path}/{k}"), format!("a datum's {k}"));
                self.report(e);
                later = true;
            }
        }
        if later {
            return None;
        }
        const FORMS: [(&str, &[&str]); 4] = [
            ("plane", &["at"]),
            ("offset", &["by"]),
            ("midpoint", &[]),
            ("mirror", &["about"]),
        ];
        let mut forms = FORMS.iter().filter(|(k, _)| d.contains_key(*k));
        let (Some((form, with)), None) = (forms.next(), forms.next()) else {
            let message = "not exactly one of plane, offset, midpoint and mirror";
            self.report(invalid(path, message));
            return None;
        };
        let mut allowed = vec![*form, "label", "description"];
        allowed.extend(*with);
        self.only(d, &allowed, path);
        let p = |k: &str| format!("{path}/{k}");
        match *form {
            "plane" => {
                let axis = match d.get("plane") {
                    Some(Value::String(s)) => AXES.iter().position(|a| a == s),
                    _ => None,
                };
                if axis.is_none() {
                    self.report(invalid(&p("plane"), "not x, y or z"));
                }
                let at = self.expr(d.get("at"), &p("at"), &length());
                Some((From::Plane(axis?), "at", at?))
            }
            "offset" => {
                let of = self.datum_named(d.get("offset"), &p("offset"), datums);
                let by = self.expr(d.get("by"), &p("by"), &length());
                let of = of?;
                let node = call("+", name(&of), by?);
                Some((From::Datums(vec![of]), "by", node))
            }
            "midpoint" => {
                let Some(Value::Array(pair)) = d.get("midpoint").filter(|v| match v {
                    Value::Array(pair) => pair.len() == 2,
                    _ => false,
                }) else {
                    self.report(invalid(&p("midpoint"), "not a list of two datums"));
                    return None;
                };
                let a = self.datum_named(pair.first(), &p("midpoint/0"), datums);
                let b = self.datum_named(pair.get(1), &p("midpoint/1"), datums);
                let (a, b) = (a?, b?);
                let node = call("/", call("+", name(&a), name(&b)), two());
                Some((From::Datums(vec![a, b]), "midpoint", node))
            }
            _ => {
                let of = self.datum_named(d.get("mirror"), &p("mirror"), datums);
                let about = self.datum_named(d.get("about"), &p("about"), datums);
                let (of, about) = (of?, about?);
                let node = call("-", call("*", two(), name(&about)), name(&of));
                Some((From::Datums(vec![of, about]), "mirror", node))
            }
        }
    }

    /// The datum that `v` names. One whose own declaration failed is reported there and not here.
    fn datum_named(
        &mut self,
        v: Option<&Value>,
        path: &str,
        datums: &BTreeMap<&str, &BTreeMap<String, Value>>,
    ) -> Option<String> {
        match v {
            None => self.report(invalid(path, "missing")),
            Some(Value::String(s)) if datums.contains_key(s.as_str()) => return Some(s.clone()),
            Some(Value::String(s))
                if self.broken.contains(s) && self.scope.get(s) == Some(NameKind::Datum) => {}
            Some(_) => self.report(invalid(path, "not the name of a datum")),
        }
        None
    }

    /// The axis of each datum, in `order`, where each comes after those it reads. Datums that are
    /// not parallel have no midpoint and no mirror image along one axis.
    pub(super) fn datum_axes(
        &mut self,
        mut written: Written,
        order: &[String],
    ) -> BTreeMap<String, Datum> {
        let mut out: BTreeMap<String, Datum> = BTreeMap::new();
        for id in order {
            let Some((from, member, input)) = written.0.remove(id) else {
                continue;
            };
            let axis = match from {
                From::Plane(axis) => axis,
                From::Datums(of) => {
                    let axes: Option<Vec<usize>> =
                        of.iter().map(|d| out.get(d).map(|d| d.axis)).collect();
                    // One without an axis is in a cycle or failed, which is reported.
                    let Some(axes) = axes else { continue };
                    if axes.iter().any(|a| *a != axes[0]) {
                        let at = if member == "mirror" { "about" } else { member };
                        let message = format!("{} and {} are not parallel", of[0], of[1]);
                        self.report(invalid(&format!("/datums/{}/{at}", token(id)), message));
                        continue;
                    }
                    axes[0]
                }
            };
            out.insert(
                id.clone(),
                Datum {
                    axis,
                    member,
                    input,
                },
            );
        }
        self.datum_axis = out.iter().map(|(id, d)| (id.clone(), d.axis)).collect();
        out
    }

    /// Reports `node`, at `path`, when it is a bare reference to a datum normal to another axis
    /// than `axis`. An expression that only reads a datum is a length like any other.
    fn datum_slot(&mut self, axis: usize, node: &Node, path: &str) -> bool {
        let Some((id, of)) = bare(node).and_then(|n| self.datum_axis.get_key_value(n)) else {
            return true;
        };
        if *of == axis {
            return true;
        }
        let message = format!(
            "the datum {id} is normal to {}, not {}",
            AXES[*of], AXES[axis]
        );
        self.report(invalid(path.trim_start_matches('#'), message));
        false
    }

    /// As [`Loader::datum_slot`] for each component of a point written as a list, reporting the first.
    pub(super) fn datum_point(&mut self, point: &Node, path: &str) {
        if let NodeKind::List(items) = &point.kind {
            for (axis, item) in items.iter().enumerate().take(3) {
                if !self.datum_slot(axis, item, path) {
                    return;
                }
            }
        }
    }

    /// Reports each bare reference to a datum in a slot of another axis, in the ops of `roots` and
    /// those they hold, where the axes are those of the object frame: not where an `at` with axes of its
    /// own encloses the slot.
    pub(super) fn datum_slots(&mut self, roots: &[usize]) {
        if self.datum_axis.is_empty() {
            return;
        }
        let graph = std::mem::take(&mut self.graph);
        let mut stack: Vec<usize> = roots.to_vec();
        while let Some(slot) = stack.pop() {
            let Some(op) = graph[slot].as_ref() else {
                continue;
            };
            // The origin of an `at` is in the frame around the op.
            if let Some(Frame {
                origin: Some(origin),
                ..
            }) = &op.at
            {
                self.datum_point(origin, &format!("{}/at/origin", op.path));
            }
            if op.at.as_ref().is_some_and(|at| at.axes.is_some()) {
                continue;
            }
            self.datum_op(op);
            match &op.kind {
                OpKind::Group(ops) | OpKind::Repeat { body: ops, .. } => stack.extend(ops),
                OpKind::Switch { cases, .. } => stack.extend(cases.values().flatten()),
                OpKind::Element(element) => stack.extend(element.ops()),
                OpKind::Solid { .. } | OpKind::Place { .. } | OpKind::Use { .. } => {}
            }
        }
        self.graph = graph;
    }

    fn datum_op(&mut self, op: &Op) {
        match &op.kind {
            OpKind::Solid {
                solid: Solid::Block(bounds),
                ..
            } => {
                for (axis, bound) in bounds.iter().enumerate() {
                    if let NodeKind::List(ends) = &bound.kind {
                        let path = format!("{}/{}", op.path, AXES[axis]);
                        let _ = ends.iter().all(|end| self.datum_slot(axis, end, &path));
                    }
                }
            }
            OpKind::Place {
                mirror: Some((axis, at)),
                ..
            } => {
                let path = format!("{}/plane/{}", op.path, AXES[*axis]);
                self.datum_slot(*axis, at, &path);
            }
            _ => {}
        }
    }
}

impl super::Definition {
    /// The datums by id: the axis each is normal to, and of a labelled dimension, an `offset` whose
    /// `by` is a bare input, that input.
    pub(crate) fn datum_axes(&self) -> impl Iterator<Item = (&str, &'static str, Option<&str>)> {
        (self.datums.iter()).map(|(id, d)| (id.as_str(), AXES[d.axis], d.input.as_deref()))
    }
}
