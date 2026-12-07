// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One evaluation of a [`Definition`]: resolved values, checks, procedural records, the material
//! partition and `sourceHash`, in the canonical order of `spec/evaluation.md`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::{refs, token, Definition, Frame, Member, Op, Solid};
use crate::expr::{evaluate, typecheck, EvalError, Node, Type, Val, Values};
use crate::hash::{evaluation_projection, value_digest};
use crate::jcs::Value;

/// Why an instance did not evaluate.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Failure {
    /// A validation error of a given value, which leaves the instance not evaluable: its
    /// registry code and the input.
    Validation {
        /// The registry code (`undeclaredKey`, `nullValue`, `valueType`, `enumMember`,
        /// `missingMaterial`).
        code: &'static str,
        /// The input id the value names.
        input: String,
    },
    /// The first root check in id order that failed with severity `error`.
    Check(String),
    /// An evaluation error: its registry code, the field path where it arose and, for an
    /// error in a derived value, the field path where it took effect.
    Evaluation {
        /// The registry code.
        code: &'static str,
        /// The field path, `#/representations/0/ops/1/depth`.
        path: String,
        /// The field path of the vertex that read the derived value, when one did.
        at: Option<String>,
    },
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Validation { code, input } => write!(f, "{code} on input {input}"),
            Self::Check(id) => write!(f, "check {id} failed"),
            Self::Evaluation { code, path, at } => {
                write!(f, "{code} at {path}")?;
                at.iter().try_for_each(|at| write!(f, ", read at {at}"))
            }
        }
    }
}

impl std::error::Error for Failure {}

/// A successful evaluation.
#[derive(Debug, Clone, PartialEq)]
pub struct Evaluation {
    records: Value,
    partition: Value,
    source_preimage: Value,
    source_hash: String,
}

impl Evaluation {
    /// The record set, `{"representations": {...}, "envelopes"?: {...}}`.
    pub fn records(&self) -> &Value {
        &self.records
    }

    /// The material partition: each baked child name to its `representation`, `part`,
    /// `records` (indices into that representation's list) and `inherits`, or for an envelope
    /// its `envelope` and empty `inherits`.
    pub fn partition(&self) -> &Value {
        &self.partition
    }

    /// The `sourceHash` preimage.
    pub fn source_preimage(&self) -> &Value {
        &self.source_preimage
    }

    /// `sourceHash`.
    pub fn source_hash(&self) -> &str {
        &self.source_hash
    }
}

fn obj<const N: usize>(members: [(&str, Value); N]) -> Value {
    Value::Object(members.map(|(k, v)| (k.to_string(), v)).into())
}

fn json(v: &Val) -> Value {
    match v {
        Val::Number(x) => Value::Number(*x),
        Val::Integer(i) => Value::Number(*i as f64),
        Val::Boolean(b) => Value::Bool(*b),
        Val::String(s) | Val::Enum(s) => Value::String(s.clone()),
        Val::List(items) => Value::Array(items.iter().map(json).collect()),
    }
}

fn numbers(v: &Val) -> Vec<f64> {
    match v {
        Val::List(items) => items
            .iter()
            .map(|i| match i {
                Val::Number(x) => *x,
                Val::Integer(n) => *n as f64,
                _ => f64::NAN,
            })
            .collect(),
        _ => Vec::new(),
    }
}

impl Definition {
    /// Evaluates an instance. `values` maps input ids to their resolved stored values, as a
    /// composed node holds them (a quantity in SI, a material as `{ref}`); an input it leaves
    /// out takes its default or is unset. `profile` is the requested bake profile's
    /// representations.
    pub fn evaluate(
        &self,
        values: &BTreeMap<String, Value>,
        profile: &[String],
    ) -> Result<Evaluation, Failure> {
        let (resolved, source_values) = self.resolve(values)?;
        let mut run = Run {
            def: self,
            values: resolved,
            derived: BTreeMap::new(),
        };
        run.checks()?;
        let profile = self.effective_profile(profile);
        let mut representations = BTreeMap::new();
        for entry in self
            .entries
            .iter()
            .filter(|e| profile.contains(&e.identifier))
        {
            if let Some(when) = &entry.when {
                if !run.boolean(when, &format!("{}/when", entry.path))? {
                    continue;
                }
            }
            let mut list = Vec::new();
            for op in &entry.ops {
                if let Some(r) = run.record(op, false)? {
                    list.push(r);
                }
            }
            if !list.is_empty() {
                representations
                    .entry(entry.key.clone())
                    .or_insert_with(Vec::new)
                    .extend(list);
            }
        }
        let mut envelopes = BTreeMap::new();
        if profile.iter().any(|p| p == "Clearance") {
            for (id, op) in &self.envelopes {
                if let Some(r) = run.record(op, true)? {
                    envelopes.insert(id.clone(), r);
                }
            }
        }
        let partition = partition(&representations, &envelopes);
        let mut set = BTreeMap::from([(
            "representations".to_string(),
            Value::Object(
                representations
                    .into_iter()
                    .map(|(k, v)| (k, Value::Array(v)))
                    .collect(),
            ),
        )]);
        if !envelopes.is_empty() {
            set.insert("envelopes".into(), Value::Object(envelopes));
        }
        let context = match self.reads_handedness {
            true => obj([("handedness", Value::String("normal".into()))]),
            false => obj([]),
        };
        let source_preimage = obj([
            ("v", Value::String("ifcx-param-source/1".into())),
            ("language", Value::String(self.language.clone())),
            ("definition", Value::String(self.evaluation_digest())),
            ("uses", obj([])),
            ("packages", obj([])),
            (
                "bakeProfile",
                obj([(
                    "representations",
                    Value::Array(profile.into_iter().map(Value::String).collect()),
                )]),
            ),
            ("values", Value::Object(source_values)),
            ("context", context),
            ("cuts", Value::Array(Vec::new())),
        ]);
        let source_hash = value_digest(&source_preimage).map_err(|_| Failure::Evaluation {
            code: "nonFinite",
            path: "#/inputs".into(),
            at: None,
        })?;
        Ok(Evaluation {
            records: Value::Object(set),
            partition,
            source_preimage,
            source_hash,
        })
    }

    /// The evaluation digest of this definition.
    pub fn evaluation_digest(&self) -> String {
        value_digest(&evaluation_projection(&self.document)).expect("a parsed document is finite")
    }

    /// Each input's expression value, and its `sourceHash` form.
    #[allow(clippy::type_complexity)]
    fn resolve(
        &self,
        given: &BTreeMap<String, Value>,
    ) -> Result<(Values, BTreeMap<String, Value>), Failure> {
        let fail = |code, input: &str| Failure::Validation {
            code,
            input: input.to_string(),
        };
        if let Some(k) = given.keys().find(|k| !self.inputs.contains_key(*k)) {
            return Err(fail("undeclaredKey", k));
        }
        let mut values = Values::new();
        let mut source = BTreeMap::new();
        for (id, input) in &self.inputs {
            let v = match (given.get(id), &input.ty) {
                (Some(Value::Null), _) => return Err(fail("nullValue", id)),
                (Some(Value::Object(m)), Type::Material) => match m.get("ref") {
                    Some(Value::String(r)) if m.len() == 1 => Some(Val::String(r.clone())),
                    _ => return Err(fail("valueType", id)),
                },
                (None, Type::Material) => return Err(fail("missingMaterial", id)),
                (Some(v), ty) => Some(stored(v, ty).ok_or_else(|| fail("valueType", id))?),
                (None, _) => input.default.as_ref().map(Val::from_lit),
            };
            if let (Some(Val::Enum(m)), Type::Enum(_)) = (&v, &input.ty) {
                if !self.enum_member(&input.ty, m) {
                    return Err(fail("enumMember", id));
                }
            }
            source.insert(id.clone(), v.as_ref().map_or(Value::Null, json));
            values.input(id, v);
        }
        Ok((values, source))
    }

    fn enum_member(&self, ty: &Type, member: &str) -> bool {
        let Type::Enum(name) = ty else { return false };
        let members = match self
            .document
            .get_member("enums")
            .and_then(|e| e.get_member(name))
        {
            Some(Value::Array(m)) => m,
            _ => return false,
        };
        members.iter().any(|m| match m {
            Value::String(s) => s == member,
            o => matches!(o.get_member("id"), Some(Value::String(s)) if s == member),
        })
    }
}

/// A stored value of an input type, in the form expressions read.
fn stored(v: &Value, ty: &Type) -> Option<Val> {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    Some(match (v, ty) {
        (Value::Number(x), Type::Quantity(_)) if x.is_finite() => Val::Number(*x),
        (Value::Number(x), Type::Integer) if x.fract() == 0.0 && x.abs() <= MAX_SAFE => {
            Val::Integer(*x as i64)
        }
        (Value::Bool(b), Type::Boolean) => Val::Boolean(*b),
        (Value::String(s), Type::String) => Val::String(s.clone()),
        (Value::String(s), Type::Enum(_)) => Val::Enum(s.clone()),
        _ => return None,
    })
}

struct Run<'d> {
    def: &'d Definition,
    values: Values,
    /// Derived values computed so far, or the error each raised.
    derived: BTreeMap<String, Result<Val, (String, &'static str)>>,
}

fn code(e: &EvalError) -> &'static str {
    e.code.registry_code().unwrap_or("evaluation")
}

impl Run<'_> {
    /// Evaluates the expression at field path `path`, computing first the derived values it
    /// reads; an error in one takes effect here.
    fn eval(&mut self, node: &Node, path: &str) -> Result<Val, Failure> {
        let mut needed = BTreeSet::new();
        refs(node, &mut needed);
        for name in needed {
            if self.def.derived.contains_key(&name) {
                if let Err((p, c)) = self.derive(&name) {
                    return Err(Failure::Evaluation {
                        code: c,
                        path: p,
                        at: Some(path.to_string()),
                    });
                }
            }
        }
        let typed = typecheck(node, &self.def.env)
            .ok()
            .flatten()
            .expect("typed at load");
        evaluate(&typed, &self.values).map_err(|e| Failure::Evaluation {
            code: code(&e),
            path: path.to_string(),
            at: None,
        })
    }

    /// Computes a derived value and those it reads, in an order the edges allow: an iterative
    /// walk, since load rejected cycles; each value is computed once.
    fn derive(&mut self, name: &str) -> Result<(), (String, &'static str)> {
        let mut stack = vec![(name.to_string(), false)];
        while let Some((n, ready)) = stack.pop() {
            if self.derived.contains_key(&n) {
                continue;
            }
            let (_, node) = &self.def.derived[&n];
            let mut reads = BTreeSet::new();
            refs(node, &mut reads);
            let pending: Vec<String> = reads
                .into_iter()
                .filter(|r| self.def.derived.contains_key(r) && !self.derived.contains_key(r))
                .collect();
            if !ready && !pending.is_empty() {
                stack.push((n, true));
                stack.extend(pending.into_iter().map(|p| (p, false)));
                continue;
            }
            let path = format!("#/derived/{}/expr", token(&n));
            // An error in a value this one reads is this one's error too.
            let failed = node_reads_failed(node, &self.derived);
            let result = match failed {
                Some(e) => Err(e),
                None => {
                    let typed = typecheck(node, &self.def.env)
                        .ok()
                        .flatten()
                        .expect("typed at load");
                    evaluate(&typed, &self.values).map_err(|e| (path, code(&e)))
                }
            };
            if let Ok(v) = &result {
                self.values.value(&n, v.clone());
            }
            self.derived.insert(n, result);
        }
        self.derived[name].clone().map(|_| ())
    }

    fn boolean(&mut self, node: &Node, path: &str) -> Result<bool, Failure> {
        Ok(matches!(self.eval(node, path)?, Val::Boolean(true)))
    }

    /// Step 5: every root check in id order; the first that fails with severity `error`.
    fn checks(&mut self) -> Result<(), Failure> {
        let mut first = None;
        for (id, (node, error)) in &self.def.checks {
            let path = format!("#/checks/{}", token(id));
            let fails_as_error = match self.eval(node, &path) {
                Ok(Val::Boolean(true)) => false,
                Ok(_) => *error,
                Err(_) => true,
            };
            if fails_as_error && first.is_none() {
                first = Some(id.clone());
            }
        }
        first.map_or(Ok(()), |id| Err(Failure::Check(id)))
    }

    fn fail(path: String, code: &'static str) -> Failure {
        Failure::Evaluation {
            code,
            path,
            at: None,
        }
    }

    /// One op's record, or none when its `when` is false. Members evaluate in name order.
    fn record(&mut self, op: &Op, envelope: bool) -> Result<Option<Value>, Failure> {
        let p = |m: &str| format!("{}/{m}", op.path);
        if let Some(when) = &op.when {
            if !self.boolean(when, &p("when"))? {
                return Ok(None);
            }
        }
        let mut frames = Vec::new();
        if let Some(at) = &op.at {
            frames.push(self.frame(at, &p("at"))?);
        }
        let mut r = BTreeMap::from([
            ("record".to_string(), Value::String("extrude".into())),
            ("path".to_string(), Value::String(op.path.clone())),
            ("frames".to_string(), Value::Array(frames)),
        ]);
        match &op.solid {
            Solid::Block(intervals) => {
                let mut block = BTreeMap::new();
                for (k, node) in ["x", "y", "z"].into_iter().zip(intervals) {
                    let v = self.eval(node, &p(k))?;
                    let b = numbers(&v);
                    if b[0].partial_cmp(&b[1]) != Some(Ordering::Less) {
                        return Err(Self::fail(p(k), "interval"));
                    }
                    block.insert(k.to_string(), json(&v));
                }
                r.insert("block".into(), Value::Object(block));
            }
            Solid::Extrude { profile, depth } => {
                let d = self.eval(depth, &p("depth"))?;
                if !matches!(d, Val::Number(x) if x > 0.0) {
                    return Err(Self::fail(p("depth"), "nonPositiveSize"));
                }
                r.insert("depth".into(), json(&d));
                let pp = |m: &str| format!("{}/profile/{m}", op.path);
                let mut prof =
                    BTreeMap::from([("profile".to_string(), Value::String(profile.op.into()))]);
                let origin = match &profile.origin {
                    Some(o) => json(&self.eval(o, &pp("origin"))?),
                    None => Value::Array(vec![Value::Number(0.0), Value::Number(0.0)]),
                };
                prof.insert("origin".into(), origin);
                let mut sorted: Vec<_> = profile.members.iter().collect();
                sorted.sort_by_key(|(k, _)| *k);
                let mut got = BTreeMap::new();
                for (k, node) in sorted {
                    let v = self.eval(node, &pp(k))?;
                    let x = match v {
                        Val::Number(x) => x,
                        _ => f64::NAN,
                    };
                    if *k != "wall" && x.partial_cmp(&0.0) != Some(Ordering::Greater) {
                        return Err(Self::fail(pp(k), "nonPositiveSize"));
                    }
                    got.insert(*k, x);
                    prof.insert(k.to_string(), json(&v));
                }
                if let Some(&wall) = got.get("wall") {
                    let limit = match got.get("radius") {
                        Some(&r) => r,
                        None => got["x"].min(got["y"]) / 2.0,
                    };
                    if wall.partial_cmp(&limit) != Some(Ordering::Less) {
                        return Err(Self::fail(pp("wall"), "hollowWall"));
                    }
                }
                r.insert("profile".into(), Value::Object(prof));
            }
        }
        if !envelope {
            if let Some(m) = &op.material {
                r.insert("material".into(), obj([("ref", self.material(m))]));
                r.insert("part".into(), Value::String(m.clone()));
            }
        }
        Ok(Some(Value::Object(r)))
    }

    fn material(&self, input: &str) -> Value {
        // A material input always holds `{ref}` here: resolve() rejects a missing one.
        let node = Node::Ref(vec![input.to_string()]);
        let typed = typecheck(&node, &self.def.env)
            .ok()
            .flatten()
            .expect("typed at load");
        match evaluate(&typed, &self.values) {
            Ok(Val::String(s)) => Value::String(s),
            _ => Value::Null,
        }
    }

    /// An `at` as the record writes it, unnormalised, after the frame tests.
    fn frame(&mut self, at: &Frame, path: &str) -> Result<Value, Failure> {
        let mut f = BTreeMap::new();
        if let Some((axis, ref_direction)) = &at.axes {
            let a = self.eval(axis, &format!("{path}/axis"))?;
            let r = self.eval(ref_direction, &format!("{path}/refDirection"))?;
            for (v, m) in [(&a, "axis"), (&r, "refDirection")] {
                let v = numbers(v);
                let sum = (v[0] * v[0] + v[1] * v[1]) + v[2] * v[2];
                if !sum.is_normal() {
                    return Err(Self::fail(format!("{path}/{m}"), "frameAxis"));
                }
            }
            let (av, rv) = (numbers(&a), numbers(&r));
            if (av[0] * rv[0] + av[1] * rv[1]) + av[2] * rv[2] != 0.0 {
                return Err(Self::fail(format!("{path}/refDirection"), "frameAxis"));
            }
            f.insert("axis".to_string(), json(&a));
            f.insert("refDirection".to_string(), json(&r));
        }
        let origin = match &at.origin {
            Some(o) => json(&self.eval(o, &format!("{path}/origin"))?),
            None => Value::Array(vec![Value::Number(0.0); 3]),
        };
        f.insert("origin".to_string(), origin);
        Ok(Value::Object(f))
    }
}

/// The first error among the derived values `node` reads, if any.
fn node_reads_failed(
    node: &Node,
    derived: &BTreeMap<String, Result<Val, (String, &'static str)>>,
) -> Option<(String, &'static str)> {
    let mut reads = BTreeSet::new();
    refs(node, &mut reads);
    reads
        .iter()
        .find_map(|r| derived.get(r).and_then(|d| d.clone().err()))
}

/// The material partition (`spec/hashes-records.md`, Material partition).
fn partition(
    representations: &BTreeMap<String, Vec<Value>>,
    envelopes: &BTreeMap<String, Value>,
) -> Value {
    let mut children = BTreeMap::new();
    for (key, list) in representations {
        // Part to (record indices, material node path), in first-appearance order.
        let mut parts: Vec<(String, Vec<Value>, Option<Value>)> = Vec::new();
        for (i, r) in list.iter().enumerate() {
            let part = r.get_member("part").cloned().unwrap_or(Value::Null);
            let material = r
                .get_member("material")
                .and_then(|m| m.get_member("ref"))
                .cloned();
            let name = match &part {
                Value::String(s) => s.clone(),
                _ => String::new(),
            };
            match parts.iter_mut().find(|(n, ..)| *n == name) {
                Some((_, records, _)) => records.push(Value::Number(i as f64)),
                None => parts.push((name, vec![Value::Number(i as f64)], material)),
            }
        }
        let split = parts.len() > 1;
        for (part, records, material) in parts {
            let inherits = match material {
                Some(m) => obj([("material", m)]),
                None => obj([]),
            };
            let name = if split {
                format!("{key}.{part}")
            } else {
                key.clone()
            };
            children.insert(
                name,
                obj([
                    ("representation", Value::String(key.clone())),
                    ("part", Value::String(part)),
                    ("records", Value::Array(records)),
                    ("inherits", inherits),
                ]),
            );
        }
    }
    for id in envelopes.keys() {
        children.insert(
            format!("Clearance.{id}"),
            obj([
                ("envelope", Value::String(id.clone())),
                ("inherits", obj([])),
            ]),
        );
    }
    Value::Object(children)
}
