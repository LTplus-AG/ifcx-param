/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The load rules on the `of` of a `difference` or `union` (spec/ops.md, Solids and O2; the sketch's
// Supplied meshes, Union only), each read straight off the document by recursion. The loader of the
// crate resolves graph slots iteratively instead; neither was written from the other's output.

const isBoolean = (op) => op?.op === 'difference' || op?.op === 'union';
const listed = (x) => (Array.isArray(x) ? x : x === undefined ? [] : [x]);
const token = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');

// The ops an op holds, as [op, path, whether they are a scope of their own].
function held(op, path) {
  const body = (x, p) => (Array.isArray(x) ? x.map((o, i) => [o, `${p}/${i}`]) : [[x, p]]);
  if (op?.op === 'group') return [{ ops: body(listed(op.ops), `${path}/ops`), scope: false }];
  if (op?.op === 'repeat' && op.body !== undefined) return [{ ops: body(op.body, `${path}/body`), scope: true }];
  if (op?.op === 'switch') return Object.entries(op.cases ?? {}).map(([k, c]) => ({ ops: body(c, `${path}/cases/${token(k)}`), scope: true }));
  return [];
}

// Each boolean of one scope with the ops an `of` in that scope may name, by id; then those of the
// scopes inside it.
function* scopes(ops) {
  const ids = new Map(); const booleans = []; const inner = [];
  const visit = ([op, path]) => {
    if (typeof op?.id === 'string' && !ids.has(op.id)) ids.set(op.id, op);
    if (isBoolean(op)) booleans.push([op, path]);
    for (const h of held(op, path)) { if (h.scope) inner.push(h.ops); else h.ops.forEach(visit); }
  };
  ops.forEach(visit);
  yield { ids, booleans };
  for (const x of inner) yield* scopes(x);
}

// Whether `op` or an op it holds or names, at any depth, passes `test`. A non-shared `use` by `ref`
// holds the ops of the entries of its definition with the record-set key `key`, which it merges in;
// `nested` gives the definition, or undefined where it is not known.
const keyOf = (entry) => (entry.targetView === undefined ? entry.identifier : `${entry.identifier}@${entry.targetView}`);
function reaches(op, test, names, key, nested) {
  const seen = new Set(); const stack = [op];
  while (stack.length) {
    const o = stack.pop();
    if (seen.has(o)) continue;
    seen.add(o);
    if (test(o)) return true;
    stack.push(...held(o, '').flatMap((h) => h.ops.map(([x]) => x)), ...(names.get(o) ?? []));
    if (o?.op === 'use' && !o.shared && o.ref) {
      for (const e of nested(o.ref.definition)?.representations ?? []) if (keyOf(e) === key) stack.push(...listed(e.ops));
    }
  }
  return false;
}

/** The load errors in every `of` of a `difference` or `union` in `doc`, as {path, why, cycle},
 * sorted by path, one per path; `cycle` says that a cycle closes there, whatever else is wrong. A
 * cycle is reported once, at the `of` that closes it: walking the ops of an entry in document order,
 * from each op to those it holds and then to those its `of` names, the last `of` on the way when it
 * returns to an op it comes from. `nested(pin)` gives the document a `ref` pins, where the caller has
 * it. */
export function ofErrors(doc, nested = () => undefined) {
  const errors = new Map();
  const add = (path, why, cycle = false) => {
    const known = errors.get(`${path}/of`);
    if (known) known.cycle ||= cycle; else errors.set(`${path}/of`, { why, cycle });
  };
  (doc.representations ?? []).forEach((entry, r) => {
    const names = new Map(); // boolean -> the ops its `of` names
    const paths = new Map(); // boolean -> its path
    const top = listed(entry.ops).map((op, i) => [op, `/representations/${r}/ops/${i}`]);
    for (const { ids, booleans } of scopes(top)) {
      for (const [op, path] of booleans) {
        const of = listed(op.of);
        if (!of.length) add(path, 'an empty of');
        const missing = of.find((id) => !ids.has(id));
        if (missing !== undefined) add(path, `${missing} names no op of this entry in the boolean's scope`);
        const again = of.find((id, i) => of.indexOf(id) !== i);
        if (again !== undefined) add(path, `${again} is named twice`);
        names.set(op, [...new Set(of)].filter((id) => ids.has(id)).map((id) => ids.get(id)));
        paths.set(op, path);
      }
    }
    const done = new Set(); const way = [];
    const visit = (op) => {
      if (done.has(op)) return;
      if (way.includes(op)) { add(paths.get(way.findLast((o) => paths.has(o))), 'a cycle of op references', true); return; }
      way.push(op);
      held(op, '').forEach((h) => h.ops.forEach(([o]) => visit(o)));
      (names.get(op) ?? []).forEach(visit);
      way.pop(); done.add(op);
    };
    top.forEach(([op]) => visit(op));
    const key = keyOf(entry);
    for (const [op, path] of paths) {
      const has = (test) => names.get(op).some((o) => reaches(o, test, names, key, nested));
      if (op.op === 'difference' && has((o) => o?.op === 'mesh')) add(path, 'a supplied mesh in an operand of a difference');
      if (has((o) => o?.op === 'use' && o.shared === true)) add(path, 'a shared use in an operand');
    }
  });
  return [...errors].map(([path, e]) => ({ path, ...e })).sort((a, b) => (a.path < b.path ? -1 : 1));
}

/** The path of each `emit: false` in `doc` that hides a shared `use`, sorted: on the `use` itself, or on
 * an op that holds one at any depth, whatever its `when`, a non-shared `use` with `ref` followed as
 * above. One on an op that an `of` in its scope names hides nothing (Annex C item 126). */
export function hiddenSharedUses(doc, nested = () => undefined) {
  const paths = [];
  (doc.representations ?? []).forEach((entry, r) => {
    const top = listed(entry.ops).map((op, i) => [op, `/representations/${r}/ops/${i}`]);
    const consumed = new Set();
    for (const { ids, booleans } of scopes(top)) for (const [op] of booleans) for (const id of listed(op.of)) consumed.add(ids.get(id));
    const shared = (op) => reaches(op, (o) => o?.op === 'use' && o.shared === true, new Map(), keyOf(entry), nested);
    const visit = ([op, path]) => {
      if (op?.emit === false && !consumed.has(op) && shared(op)) paths.push(`${path}/emit`);
      for (const h of held(op, path)) h.ops.forEach(visit);
    };
    top.forEach(visit);
  });
  return paths.sort();
}

/** The path of the first boolean of `doc`, in document order, whose `of` names the op `id`; an id is
 * unique in its document. */
export function firstNaming(doc, id) {
  const find = ([op, path]) => {
    if (isBoolean(op) && listed(op.of).includes(id)) return path;
    for (const h of held(op, path)) for (const o of h.ops) { const at = find(o); if (at) return at; }
    return undefined;
  };
  for (const [r, entry] of (doc.representations ?? []).entries()) {
    for (const [i, op] of listed(entry.ops).entries()) { const at = find([op, `/representations/${r}/ops/${i}`]); if (at) return at; }
  }
  return undefined;
}

/** Booleans(doc) of spec/limits.md, The static recurrence, for a document without a cycle: the most
 * booleans one record nests. `nested(pin)` gives the document a `ref` pins, and `done` holds each
 * document counted so far, so one is counted once. */
export function booleanDepth(doc, nested = () => undefined, done = new Map()) {
  if (done.has(doc)) return done.get(doc);
  const most = (xs, f) => xs.reduce((m, x) => Math.max(m, f(x)), 0);
  const depth = most(doc.representations ?? [], (entry) => {
    const names = new Map();
    for (const { ids, booleans } of scopes(listed(entry.ops).map((op) => [op, '']))) {
      for (const [op] of booleans) names.set(op, listed(op.of).filter((id) => ids.has(id)).map((id) => ids.get(id)));
    }
    const known = new Map();
    const of = (op) => {
      if (known.has(op)) return known.get(op);
      let n = most(held(op, '').flatMap((h) => h.ops), ([o]) => of(o));
      if (isBoolean(op)) n = 1 + most(names.get(op), (o) => of(o) + (['group', 'switch', 'repeat', 'use'].includes(o.op) ? 1 : 0));
      const d = op.op === 'use' && op.ref ? nested(op.ref.definition) : undefined;
      if (d) n = booleanDepth(d, nested, done);
      known.set(op, n);
      return n;
    };
    return most(listed(entry.ops), of);
  });
  done.set(doc, depth);
  return depth;
}

/** The ids every `of` of a `difference` or `union` in `x` names: the ops consumed. */
export function consumedIds(x, out = new Set()) {
  if (Array.isArray(x)) x.forEach((v) => consumedIds(v, out));
  else if (x && typeof x === 'object') {
    if (isBoolean(x)) listed(x.of).forEach((id) => out.add(id));
    Object.values(x).forEach((v) => consumedIds(v, out));
  }
  return out;
}
