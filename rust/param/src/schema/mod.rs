// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The wire schema check (`spec/wire-schemas.md`, Use): a canonical definition document against
//! `definition-canonical-1.schema.json`, which `document-1.schema.json` selects for one. The
//! schemas are copies of `spec/schemas`, which a test keeps equal, compiled once ([`compile`])
//! and read by a JSON Schema 2020-12 interpreter for the keywords they use. Each `pattern` is a
//! small matcher ([`pattern`]).
//!
//! A member or an item is not checked by recursion but put on the work list of the current
//! scope, which drains it in a loop. A probe (an `anyOf` or `oneOf` branch, a `not`, an `if`
//! that does not only pick by a constant) opens a scope of its own, drained before it answers,
//! so probes nest as deep as the document nests alternatives. That nesting is on the heap: each
//! check is an `async` task, and a check that needs another pushes it onto the walk's task
//! stack and waits, so the machine stack holds one task's frames whatever the depth.

mod compile;
pub(crate) mod pattern;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::mem::ManuallyDrop;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, Wake, Waker};

use crate::definition::token;
use crate::jcs::{parse, Value};
use compile::{Compiled, Node, Pick};

const COMMON: &str = include_str!("common-1.schema.json");
const COMMON_ID: &str = "urn:ifcx-param:schema:common:1";
const DEFINITION: &str = include_str!("definition-canonical-1.schema.json");
const DEFINITION_ID: &str = "urn:ifcx-param:schema:definition-canonical:1";

/// Where a document fails the schema and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failure {
    /// The JSON Pointer of the failing value.
    pub(crate) path: String,
    pub(crate) message: Cow<'static, str>,
}

/// Checks a canonical definition document against its schema.
pub(crate) fn check_definition(doc: &Value) -> Result<(), Failure> {
    let compiled = compiled();
    Walk::new(&compiled.nodes)
        .run(compiled.roots[DEFINITION_ID], doc, false)
        .map(|_| ())
        .map_err(|m| {
            let (path, message) = m.detail.map(|d| *d).unwrap_or_default();
            Failure { path, message }
        })
}

/// The schemas by `$id`, parsed and compiled once.
fn compiled() -> &'static Compiled {
    static SCHEMAS: OnceLock<BTreeMap<&'static str, Value>> = OnceLock::new();
    static COMPILED: OnceLock<Compiled> = OnceLock::new();
    COMPILED.get_or_init(|| {
        let schemas = SCHEMAS.get_or_init(|| {
            [(COMMON_ID, COMMON), (DEFINITION_ID, DEFINITION)]
                .into_iter()
                .map(|(id, text)| (id, parse(text).expect("the embedded schemas parse")))
                .collect()
        });
        compile::compile(schemas)
    })
}

/// A location in the document, written out only on failure: the root, or a value taken from a
/// work list (its entry in the walk's arena, and its depth).
#[derive(Clone, Copy)]
enum Loc {
    Root,
    Placed(usize, usize),
}

/// One step from a value to a member or item of it.
enum Token<'v> {
    Member(&'v str),
    Item(usize),
}

/// A location the walk keeps for a value on a work list: its parent's entry, if any, and the
/// step from there.
struct Place<'v> {
    up: Option<usize>,
    token: Token<'v>,
}

impl Loc {
    fn depth(self) -> usize {
        match self {
            Loc::Root => 0,
            Loc::Placed(_, depth) => depth,
        }
    }

    /// The JSON Pointer of the value, or of its member `member`, its tokens escaped, the
    /// entries of a placed value read from `arena`.
    fn pointer(self, member: Option<&str>, arena: &[Place]) -> String {
        let mut tokens: Vec<String> = member.map(token).into_iter().collect();
        let mut placed = match self {
            Loc::Root => None,
            Loc::Placed(i, _) => Some(i),
        };
        while let Some(i) = placed {
            let place = &arena[i];
            tokens.push(match place.token {
                Token::Member(k) => token(k),
                Token::Item(i) => i.to_string(),
            });
            placed = place.up;
        }
        tokens.iter().rev().map(|t| format!("/{t}")).collect()
    }
}

/// A check put off to the scope's work list.
struct Pending<'v> {
    node: usize,
    v: &'v Value,
    /// The value's entry in the arena (0 when the walk is probing) and its depth.
    place: usize,
    depth: usize,
}

/// The member names a schema evaluated at one instance, for `unevaluatedProperties`.
type Evaluated<'v> = BTreeSet<&'v str>;

/// A failure inside the walk: how deep in the document, and where and why unless the walk
/// was only probing (an `if`, a `not`, an alternative), which needs neither.
struct Miss {
    depth: usize,
    /// Boxed, so a `Result` carrying it stays small in the walk's frames.
    detail: Option<Box<(String, Cow<'static, str>)>>,
}

type Checked<'v> = Result<Evaluated<'v>, Miss>;

/// A selector with the `then` and `else` it picks between.
type Picker = (
    &'static [(&'static str, Pick)],
    Option<usize>,
    Option<usize>,
);

/// A check on the walk's task stack.
type Task<'v> = Pin<Box<dyn Future<Output = ()> + 'v>>;

struct Walk<'v> {
    nodes: &'static [Node],
    /// Probing: failures carry no detail and no location is kept.
    quiet: Cell<bool>,
    /// Rerunning a failed value for detail: alternatives below are checked with detail at once,
    /// not probed first, so the rerun walks each value once.
    rerun: Cell<bool>,
    /// The current scope's work list.
    pending: RefCell<Vec<Pending<'v>>>,
    /// The locations of the values put on work lists.
    arena: RefCell<Vec<Place<'v>>>,
    /// The task a waiting check asked for, until [`Walk::run`] puts it on the stack. A task
    /// borrows the walk, so the walk must not drop one: it is empty whenever the walk is idle.
    called: Cell<Option<ManuallyDrop<Task<'v>>>>,
    /// The answer of the task that finished last, for the check that waited on it.
    answer: Cell<Option<Checked<'v>>>,
}

/// The waker of [`Walk::run`], which polls without waiting for wakes.
struct Unused;

impl Wake for Unused {
    fn wake(self: Arc<Self>) {}
}

/// Pending once, then ready: where a check waits for the task it called.
struct Yield(bool);

impl Future for Yield {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        match std::mem::replace(&mut self.0, true) {
            true => Poll::Ready(()),
            false => Poll::Pending,
        }
    }
}

fn type_matches(name: &str, v: &Value) -> bool {
    match (name, v) {
        ("null", Value::Null)
        | ("boolean", Value::Bool(_))
        | ("number", Value::Number(_))
        | ("string", Value::String(_))
        | ("array", Value::Array(_))
        | ("object", Value::Object(_)) => true,
        ("integer", Value::Number(n)) => n.is_finite() && n.fract() == 0.0,
        _ => false,
    }
}

impl<'v> Walk<'v> {
    fn new(nodes: &'static [Node]) -> Self {
        Walk {
            nodes,
            quiet: Cell::new(false),
            rerun: Cell::new(false),
            pending: RefCell::new(Vec::new()),
            arena: RefCell::new(Vec::new()),
            called: Cell::new(None),
            answer: Cell::new(None),
        }
    }

    /// Checks `v` at the root against `node` in a scope of its own, quietly when `quiet`. The
    /// tasks wait on each other only last in, first out, so the stack's top is the one to poll.
    fn run(&'v self, node: usize, v: &'v Value, quiet: bool) -> Checked<'v> {
        self.quiet.set(quiet);
        let waker = Waker::from(Arc::new(Unused));
        let mut cx = Context::from_waker(&waker);
        let mut stack: Vec<Task<'v>> = vec![Box::pin(async move {
            let answer = self.scoped(node, v, Loc::Root).await;
            self.answer.set(Some(answer));
        })];
        while let Some(top) = stack.last_mut() {
            match top.as_mut().poll(&mut cx) {
                Poll::Ready(()) => drop(stack.pop()),
                Poll::Pending => stack.push(ManuallyDrop::into_inner(
                    self.called.take().expect("a waiting check called a task"),
                )),
            }
        }
        self.answer.take().expect("the walk answers")
    }

    /// Whether `v` at `at` passes the schema `node`, and the member names it evaluated; the
    /// checks of its members and items are put off to the scope's work list. A schema that
    /// applies others at `v` is checked as a task of its own, so the nesting is on the heap;
    /// one that applies none, only refers to another or only picks a branch by constants is
    /// checked here.
    async fn call(&'v self, node: usize, v: &'v Value, at: Loc) -> Checked<'v> {
        let mut evaluated = Evaluated::new();
        let mut next = Some(node);
        while let Some(node) = next {
            let n = &self.nodes[node];
            next = None;
            if n.alias {
                next = n.reference;
            } else if let Some((picks, then, other)) = self.picker(n) {
                self.own(n, v, at, &mut evaluated)?;
                next = match selects(picks, v) {
                    Some(e) => {
                        evaluated.extend(e);
                        then
                    }
                    None => other,
                };
            } else if !n.applies() {
                self.own(n, v, at, &mut evaluated)?;
                self.unevaluated(n, v, at, &mut evaluated);
            } else {
                let task: Task<'v> = Box::pin(async move {
                    let answer = self.check(node, v, at).await;
                    self.answer.set(Some(answer));
                });
                self.called.set(Some(ManuallyDrop::new(task)));
                Yield(false).await;
                evaluated.extend(self.answer.take().expect("a called task answers")?);
            }
        }
        Ok(evaluated)
    }

    /// For a node whose only applicator is an `if` that picks by constants: its selector and
    /// the `then` and `else` it picks between.
    fn picker(&self, n: &Node) -> Option<Picker> {
        let (cond, then, other) = n.cond?;
        let alone = n.reference.is_none()
            && n.all_of.is_empty()
            && n.any_of.is_empty()
            && n.one_of.is_empty()
            && n.not.is_none()
            && n.unevaluated.is_none();
        let picks = self.nodes[cond].selector.as_deref()?;
        alone.then_some((picks, then, other))
    }

    fn miss(&self, at: Loc, message: impl Into<Cow<'static, str>>) -> Miss {
        self.missed(at, None, message)
    }

    /// A failure at `at`, or at its member `member`.
    fn missed(&self, at: Loc, member: Option<&str>, message: impl Into<Cow<'static, str>>) -> Miss {
        Miss {
            depth: at.depth() + usize::from(member.is_some()),
            detail: (!self.quiet.get())
                .then(|| Box::new((at.pointer(member, &self.arena.borrow()), message.into()))),
        }
    }

    /// [`Walk::scoped`] with failures left undetailed: the evaluated names when `v` passes.
    async fn probe(&'v self, node: usize, v: &'v Value, at: Loc) -> Option<Evaluated<'v>> {
        let quiet = self.quiet.replace(true);
        let rerun = self.rerun.replace(false);
        let passed = self.scoped(node, v, at).await.ok();
        self.quiet.set(quiet);
        self.rerun.set(rerun);
        passed
    }

    /// [`Walk::call`] in a scope of its own: the checks it puts off run before it answers.
    async fn scoped(&'v self, node: usize, v: &'v Value, at: Loc) -> Checked<'v> {
        let outer = self.pending.take();
        let result = self.drain(node, v, at).await;
        *self.pending.borrow_mut() = outer;
        result
    }

    /// [`Walk::scoped`] past taking the scope's work list.
    async fn drain(&'v self, node: usize, v: &'v Value, at: Loc) -> Checked<'v> {
        let evaluated = self.call(node, v, at).await?;
        // Each check's own work is reversed onto the stack, so it pops in document order.
        self.pending.borrow_mut().reverse();
        loop {
            let Some(p) = self.pending.borrow_mut().pop() else {
                return Ok(evaluated);
            };
            let mark = self.pending.borrow().len();
            self.call(p.node, p.v, Loc::Placed(p.place, p.depth))
                .await?;
            self.pending.borrow_mut()[mark..].reverse();
        }
    }

    /// Puts off the check of `x`, the member or item `token` of the value at `at`.
    fn defer(&self, node: usize, x: &'v Value, at: Loc, token: Token<'v>) {
        let place = match self.quiet.get() {
            true => 0,
            false => {
                let up = self.place(at);
                let mut arena = self.arena.borrow_mut();
                arena.push(Place { up, token });
                arena.len() - 1
            }
        };
        self.pending.borrow_mut().push(Pending {
            node,
            v: x,
            place,
            depth: at.depth() + 1,
        });
    }

    /// The arena entry of `at`.
    fn place(&self, at: Loc) -> Option<usize> {
        match at {
            Loc::Root => None,
            Loc::Placed(i, _) => Some(i),
        }
    }

    /// [`Walk::call`] for a schema that applies others at `v`.
    async fn check(&'v self, node: usize, v: &'v Value, at: Loc) -> Checked<'v> {
        let n = &self.nodes[node];
        let mut evaluated = match n.reference {
            Some(r) => self.call(r, v, at).await?,
            None => Evaluated::new(),
        };
        self.own(n, v, at, &mut evaluated)?;
        self.applicators(n, v, at, &mut evaluated).await?;
        self.unevaluated(n, v, at, &mut evaluated);
        Ok(evaluated)
    }

    /// The keywords that apply no other schema at `v`, members and items put off.
    fn own(
        &self,
        n: &Node,
        v: &'v Value,
        at: Loc,
        evaluated: &mut Evaluated<'v>,
    ) -> Result<(), Miss> {
        match n.verdict {
            Some(true) => return Ok(()),
            Some(false) => return Err(self.miss(at, "unknown member")),
            None => {}
        }
        self.assertions(n, v, at)?;
        match v {
            Value::Array(items) => self.array(n, items, at),
            Value::Object(m) => self.object(n, m, at, evaluated)?,
            _ => {}
        }
        Ok(())
    }

    /// The keywords that only test `v`: `type`, `const`, `enum` and those of strings, numbers,
    /// arrays and objects that do not descend.
    fn assertions(&self, n: &Node, v: &Value, at: Loc) -> Result<(), Miss> {
        if !n.types.is_empty() && !n.types.iter().any(|t| type_matches(t, v)) {
            let message = match self.quiet.get() {
                true => Cow::Borrowed(""),
                false => format!("not of type {}", n.types.join(" or ")).into(),
            };
            return Err(self.miss(at, message));
        }
        if n.constant.is_some_and(|c| c != v) {
            return Err(self.miss(at, "not the required constant"));
        }
        if n.allowed.is_some_and(|a| !a.contains(v)) {
            return Err(self.miss(at, "not one of the allowed values"));
        }
        match v {
            Value::String(text) => {
                if let Some(matches) = n.pattern {
                    if !matches(text) {
                        return Err(self.miss(at, "does not match its pattern"));
                    }
                }
            }
            Value::Number(x) => {
                if n.minimum.is_some_and(|m| *x < m)
                    || n.exclusive_minimum.is_some_and(|m| *x <= m)
                    || n.maximum.is_some_and(|m| *x > m)
                {
                    return Err(self.miss(at, "out of range"));
                }
            }
            Value::Array(items) => {
                if n.min_items.is_some_and(|l| items.len() < l) {
                    return Err(self.miss(at, "too few items"));
                }
                if n.max_items.is_some_and(|l| items.len() > l) {
                    return Err(self.miss(at, "too many items"));
                }
            }
            Value::Object(m) => {
                if let Some(r) = n.required.iter().find(|r| !m.contains_key(**r)) {
                    return Err(self.missed(at, Some(r), "missing"));
                }
                if n.min_properties.is_some_and(|l| m.len() < l) {
                    return Err(self.miss(at, "too few members"));
                }
                if n.max_properties.is_some_and(|l| m.len() > l) {
                    return Err(self.miss(at, "too many members"));
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Puts off the checks of the items.
    fn array(&self, n: &Node, items: &'v [Value], at: Loc) {
        for (i, (&sub, x)) in n.prefix.iter().zip(items).enumerate() {
            self.defer(sub, x, at, Token::Item(i));
        }
        if let Some(rest) = n.items {
            for (i, x) in items.iter().enumerate().skip(n.prefix.len()) {
                self.defer(rest, x, at, Token::Item(i));
            }
        }
    }

    /// Checks the member names and puts off the checks of the members.
    fn object(
        &self,
        n: &Node,
        m: &'v BTreeMap<String, Value>,
        at: Loc,
        evaluated: &mut Evaluated<'v>,
    ) -> Result<(), Miss> {
        if let Some(names) = n.names {
            for k in m.keys() {
                // A name is a string, so its walk does not nest.
                let name = Value::String(k.clone());
                if Walk::new(self.nodes).run(names, &name, true).is_err() {
                    return Err(self.missed(at, Some(k), "not an allowed member name"));
                }
            }
        }
        for (k, x) in m {
            if let Some(&sub) = n.properties.get(k.as_str()).or(n.additional.as_ref()) {
                self.defer(sub, x, at, Token::Member(k));
                evaluated.insert(k.as_str());
            }
        }
        Ok(())
    }

    /// `allOf`, `anyOf`, `oneOf`, `not` and `if`.
    async fn applicators(
        &'v self,
        n: &Node,
        v: &'v Value,
        at: Loc,
        evaluated: &mut Evaluated<'v>,
    ) -> Result<(), Miss> {
        for &sub in &n.all_of {
            evaluated.extend(self.call(sub, v, at).await?);
        }
        if !n.any_of.is_empty() {
            evaluated.extend(self.alternatives(&n.any_of, v, at, false).await?);
        }
        if !n.one_of.is_empty() {
            evaluated.extend(self.alternatives(&n.one_of, v, at, true).await?);
        }
        if let Some(not) = n.not {
            if self.probe(not, v, at).await.is_some() {
                return Err(self.miss(at, "matches a schema it must not"));
            }
        }
        if let Some((cond, then, other)) = n.cond {
            let passed = match &self.nodes[cond].selector {
                Some(picks) => selects(picks, v),
                None => self.probe(cond, v, at).await,
            };
            let next = match passed {
                Some(e) => {
                    evaluated.extend(e);
                    then
                }
                None => other,
            };
            if let Some(next) = next {
                evaluated.extend(self.call(next, v, at).await?);
            }
        }
        Ok(())
    }

    /// Puts off the checks of the members no other keyword evaluated.
    fn unevaluated(&self, n: &Node, v: &'v Value, at: Loc, evaluated: &mut Evaluated<'v>) {
        let (Some(rest), Value::Object(m)) = (n.unevaluated, v) else {
            return;
        };
        for (k, x) in m {
            if !evaluated.contains(k.as_str()) {
                self.defer(rest, x, at, Token::Member(k));
            }
        }
        evaluated.extend(m.keys().map(String::as_str));
    }

    /// `anyOf`, or `oneOf` when `one`. Every branch is tried, so each passing branch of an
    /// `anyOf` adds its evaluated names; a `oneOf` stops at a second passing branch. Branches are
    /// probed quietly, and when none passes they are tried again with detail, the rerun checking
    /// every alternative below with detail at once; the failure deepest in the document stands
    /// for them, if it lies below `at`.
    async fn alternatives(
        &'v self,
        subs: &[usize],
        v: &'v Value,
        at: Loc,
        one: bool,
    ) -> Checked<'v> {
        let direct = self.rerun.get();
        let mut passed = Vec::new();
        let mut misses = Vec::new();
        for &s in subs {
            if one && passed.len() > 1 {
                break;
            }
            // A quiet probe's failure carries nothing the rerun would keep.
            let tried = match direct {
                true => self.scoped(s, v, at).await.map_err(Some),
                false => self.probe(s, v, at).await.ok_or(None),
            };
            match tried {
                Ok(e) => passed.push(e),
                Err(m) => misses.extend(m),
            }
        }
        if one && passed.len() > 1 {
            return Err(self.miss(at, "matches more than one alternative"));
        }
        if !passed.is_empty() {
            return Ok(passed.into_iter().flatten().collect());
        }
        if !self.quiet.get() && !direct {
            self.rerun.set(true);
            misses.clear();
            for &s in subs {
                misses.extend(self.scoped(s, v, at).await.err());
            }
            self.rerun.set(false);
        }
        let here = at.depth();
        let deepest = match self.quiet.get() {
            true => None,
            false => misses
                .into_iter()
                .filter(|m| m.depth > here)
                .reduce(|a, b| if b.depth > a.depth { b } else { a }),
        };
        Err(deepest.unwrap_or_else(|| self.miss(at, "matches none of the alternatives")))
    }
}

/// A selector's verdict on `v`, with the names it evaluated when it passes: a member it names
/// that `v` lacks passes, as `properties` does.
fn selects<'v>(picks: &[(&'static str, Pick)], v: &'v Value) -> Option<Evaluated<'v>> {
    let Value::Object(m) = v else {
        return Some(Evaluated::new());
    };
    let mut evaluated = Evaluated::new();
    for (k, pick) in picks {
        let Some((key, x)) = m.get_key_value(*k) else {
            continue;
        };
        let pass = match pick {
            Pick::Is(c) => x == *c,
            Pick::IsNot(e) => !e.contains(x),
        };
        if !pass {
            return None;
        }
        evaluated.insert(key.as_str());
    }
    Some(evaluated)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The schemas compile: every keyword is one the interpreter reads, every `$ref` resolves
    /// and every `pattern` has a matcher.
    #[test]
    fn the_schemas_compile() {
        assert!(compiled().nodes.len() > 100);
    }
}
