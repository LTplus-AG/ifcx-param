// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The embedded schemas compiled once into [`Node`]s, each keyword read into a field and each
//! subschema and `$ref` into an index, so the walk does no keyword lookups.

use std::collections::BTreeMap;

use super::pattern;
use crate::jcs::Value;

/// One schema object, or `true` / `false`.
#[derive(Default)]
pub(super) struct Node {
    /// `Some` for a boolean schema.
    pub(super) verdict: Option<bool>,
    pub(super) reference: Option<usize>,
    /// The `type` names; empty for any type.
    pub(super) types: Vec<&'static str>,
    pub(super) constant: Option<&'static Value>,
    pub(super) allowed: Option<&'static [Value]>,
    pub(super) max_length: Option<usize>,
    pub(super) pattern: Option<fn(&str) -> bool>,
    pub(super) minimum: Option<f64>,
    pub(super) exclusive_minimum: Option<f64>,
    pub(super) maximum: Option<f64>,
    pub(super) min_items: Option<usize>,
    pub(super) max_items: Option<usize>,
    pub(super) prefix: Vec<usize>,
    pub(super) items: Option<usize>,
    pub(super) required: Vec<&'static str>,
    /// For each member named, the members an object that has it must have.
    pub(super) dependent: Vec<(&'static str, Vec<&'static str>)>,
    pub(super) min_properties: Option<usize>,
    pub(super) max_properties: Option<usize>,
    pub(super) names: Option<usize>,
    pub(super) properties: BTreeMap<&'static str, usize>,
    pub(super) additional: Option<usize>,
    pub(super) all_of: Vec<usize>,
    pub(super) any_of: Vec<usize>,
    pub(super) one_of: Vec<usize>,
    pub(super) not: Option<usize>,
    /// `if`, `then`, `else`.
    pub(super) cond: Option<(usize, Option<usize>, Option<usize>)>,
    pub(super) unevaluated: Option<usize>,
    /// For a node that only picks by members' constants, as the `if`s that pick an op do: each
    /// member with the values it must have (`const`) or must not have (`not` of `enum`).
    pub(super) selector: Option<Vec<(&'static str, Pick)>>,
    pub(super) shape: Shape,
}

/// How a node acts on the instance itself, which decides whether the walk can check it
/// without waiting on another check.
#[derive(Default, Clone, Copy)]
pub(super) enum Shape {
    /// Only a `$ref`: the node stands for its target.
    Alias(usize),
    /// Its only applicator is an `if` that picks by constants (the `if`, `then`, `else`).
    Pick(usize, Option<usize>, Option<usize>),
    /// It applies no other schema at the instance and has no `unevaluatedProperties`, so the
    /// names evaluated with it need not be its own.
    #[default]
    Plain,
    /// It applies other schemas at the instance, which may probe.
    Applies,
}

/// What a selector asks of one member.
pub(super) enum Pick {
    Is(&'static Value),
    IsNot(&'static [Value]),
}

/// The compiled schemas: every node reachable from the roots.
pub(super) struct Compiled {
    pub(super) nodes: Vec<Node>,
    /// The node of each root, by `$id`.
    pub(super) roots: BTreeMap<&'static str, usize>,
}

/// Compiles the schemas, each given by `$id`.
pub(super) fn compile(schemas: &'static BTreeMap<&'static str, Value>) -> Compiled {
    let mut c = Compiler {
        schemas,
        nodes: Vec::new(),
        seen: BTreeMap::new(),
    };
    let roots = schemas
        .iter()
        .map(|(id, root)| (*id, c.node(id, root)))
        .collect();
    no_cycle_at_one_instance(&c.nodes);
    Compiled {
        nodes: c.nodes,
        roots,
    }
}

/// Panics if the subschemas a node applies at the instance itself lead back to it, a loop the
/// walk would follow forever. Conservative: both branches of an `if` count, though one instance
/// takes only one.
fn no_cycle_at_one_instance(nodes: &[Node]) {
    #[derive(Clone, Copy, PartialEq)]
    enum Seen {
        No,
        OnPath,
        Done,
    }
    fn visit(i: usize, nodes: &[Node], seen: &mut [Seen]) {
        match seen[i] {
            Seen::OnPath => panic!("the schemas loop at one instance"),
            Seen::Done => return,
            Seen::No => {}
        }
        seen[i] = Seen::OnPath;
        let n = &nodes[i];
        let (cond, then, other) = match n.cond {
            Some((c, t, o)) => (Some(c), t, o),
            None => (None, None, None),
        };
        let next = [n.reference, n.not, cond, then, other]
            .into_iter()
            .flatten();
        let next = next.chain(n.all_of.iter().chain(&n.any_of).chain(&n.one_of).copied());
        for j in next {
            visit(j, nodes, seen);
        }
        seen[i] = Seen::Done;
    }
    let mut seen = vec![Seen::No; nodes.len()];
    for i in 0..nodes.len() {
        visit(i, nodes, &mut seen);
    }
}

struct Compiler {
    schemas: &'static BTreeMap<&'static str, Value>,
    nodes: Vec<Node>,
    /// Each schema object compiled so far, by address.
    seen: BTreeMap<usize, usize>,
}

fn strings(v: &'static Value) -> Vec<&'static str> {
    list(v)
        .iter()
        .filter_map(|x| match x {
            Value::String(s) => Some(s.as_str()),
            _ => None,
        })
        .collect()
}

fn list(v: &'static Value) -> &'static [Value] {
    match v {
        Value::Array(a) => a,
        _ => &[],
    }
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

fn count(v: &Value) -> Option<usize> {
    number(v).map(|n| n as usize)
}

impl Compiler {
    /// The node of `schema`, read in the document `base`; compiled on first sight. The schemas
    /// are the crate's own, so a keyword this interpreter does not read is a bug.
    fn node(&mut self, base: &'static str, schema: &'static Value) -> usize {
        let key = schema as *const Value as usize;
        if let Some(&i) = self.seen.get(&key) {
            return i;
        }
        let i = self.nodes.len();
        self.nodes.push(Node::default());
        self.seen.insert(key, i);
        let s = match schema {
            Value::Bool(b) => {
                self.nodes[i].verdict = Some(*b);
                return i;
            }
            Value::Object(s) => s,
            _ => panic!("a schema is an object or a boolean"),
        };
        let mut n = Node::default();
        let sub = |c: &mut Self, v: &'static Value| c.node(base, v);
        for (k, v) in s {
            match k.as_str() {
                "$ref" => {
                    let Value::String(r) = v else {
                        panic!("$ref is a string")
                    };
                    let (id, target) = self.resolve(base, r);
                    n.reference = Some(self.node(id, target));
                }
                "type" => {
                    n.types = match v {
                        Value::String(t) => vec![t.as_str()],
                        _ => strings(v),
                    }
                }
                "const" => n.constant = Some(v),
                "enum" => n.allowed = Some(list(v)),
                "maxLength" => n.max_length = count(v),
                "pattern" => {
                    let Value::String(p) = v else {
                        panic!("pattern is a string")
                    };
                    let m = pattern::matcher(p).unwrap_or_else(|| panic!("a matcher for {p}"));
                    n.pattern = Some(m);
                }
                "minimum" => n.minimum = number(v),
                "exclusiveMinimum" => n.exclusive_minimum = number(v),
                "maximum" => n.maximum = number(v),
                "minItems" => n.min_items = count(v),
                "maxItems" => n.max_items = count(v),
                "prefixItems" => n.prefix = list(v).iter().map(|x| sub(self, x)).collect(),
                "items" => n.items = Some(sub(self, v)),
                "required" => n.required = strings(v),
                "dependentRequired" => {
                    let Value::Object(d) = v else {
                        panic!("dependentRequired is an object")
                    };
                    n.dependent = d.iter().map(|(k, x)| (k.as_str(), strings(x))).collect();
                }
                "minProperties" => n.min_properties = count(v),
                "maxProperties" => n.max_properties = count(v),
                "propertyNames" => n.names = Some(sub(self, v)),
                "properties" => {
                    let Value::Object(p) = v else {
                        panic!("properties is an object")
                    };
                    n.properties = p.iter().map(|(k, x)| (k.as_str(), sub(self, x))).collect();
                }
                "additionalProperties" => n.additional = Some(sub(self, v)),
                "allOf" => n.all_of = list(v).iter().map(|x| sub(self, x)).collect(),
                "anyOf" => n.any_of = list(v).iter().map(|x| sub(self, x)).collect(),
                "oneOf" => n.one_of = list(v).iter().map(|x| sub(self, x)).collect(),
                "not" => n.not = Some(sub(self, v)),
                "if" => {
                    let then = s.get("then").map(|x| sub(self, x));
                    let other = s.get("else").map(|x| sub(self, x));
                    n.cond = Some((sub(self, v), then, other));
                }
                "unevaluatedProperties" => n.unevaluated = Some(sub(self, v)),
                "then" | "else" | "$schema" | "$id" | "$defs" | "title" | "description" => {}
                other => panic!("the schema keyword {other} is not read"),
            }
        }
        n.selector = selector(s);
        n.shape = self.shape(&n, s);
        self.nodes[i] = n;
        i
    }

    /// The [`Shape`] of `n`, compiled from the schema object `s`.
    fn shape(&self, n: &Node, s: &BTreeMap<String, Value>) -> Shape {
        let others =
            !n.all_of.is_empty() || !n.any_of.is_empty() || !n.one_of.is_empty() || n.not.is_some();
        match (n.reference, n.cond) {
            (Some(r), _)
                if s.keys()
                    .all(|k| matches!(k.as_str(), "$ref" | "title" | "description")) =>
            {
                Shape::Alias(r)
            }
            (None, Some((c, then, other)))
                if !others && n.unevaluated.is_none() && self.nodes[c].selector.is_some() =>
            {
                Shape::Pick(c, then, other)
            }
            (None, None) if !others && n.unevaluated.is_none() => Shape::Plain,
            _ => Shape::Applies,
        }
    }

    /// The schema `reference` names from the document `base`, and that schema's `$id`.
    fn resolve(&self, base: &'static str, reference: &str) -> (&'static str, &'static Value) {
        let (uri, fragment) = reference.split_once('#').unwrap_or((reference, ""));
        let id = if uri.is_empty() {
            base
        } else {
            self.schemas
                .get_key_value(uri)
                .map(|(k, _)| *k)
                .unwrap_or_else(|| panic!("an embedded schema has the $id {uri}"))
        };
        let mut node = &self.schemas[id];
        for token in fragment.split('/').skip(1) {
            let token = token.replace("~1", "/").replace("~0", "~");
            node = match node {
                Value::Object(m) => m.get(&token),
                _ => None,
            }
            .unwrap_or_else(|| panic!("the embedded schemas resolve {reference}"));
        }
        (id, node)
    }
}

/// The selector of a schema that is only `properties` whose members are each a `const` or a
/// `not` of an `enum`.
fn selector(s: &'static BTreeMap<String, Value>) -> Option<Vec<(&'static str, Pick)>> {
    let (1, Some(Value::Object(properties))) = (s.len(), s.get("properties")) else {
        return None;
    };
    properties
        .iter()
        .map(|(k, sub)| {
            let Value::Object(sub) = sub else { return None };
            let pick = match (sub.len(), sub.get("const"), sub.get("not")) {
                (1, Some(c), _) => Pick::Is(c),
                (1, _, Some(Value::Object(not))) => match (not.len(), not.get("enum")) {
                    (1, Some(Value::Array(e))) => Pick::IsNot(e),
                    _ => return None,
                },
                _ => return None,
            };
            Some((k.as_str(), pick))
        })
        .collect()
}
