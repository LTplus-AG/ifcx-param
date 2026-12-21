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

/** The load errors in every `of` of a `difference` or `union` in `doc`, as {path, why}, sorted by
 * path, one per path. A cycle is reported at every `of` on it. */
export function ofErrors(doc) {
  const errors = new Map();
  const add = (path, why) => { if (!errors.has(`${path}/of`)) errors.set(`${path}/of`, why); };
  (doc.representations ?? []).forEach((entry, r) => {
    const names = new Map(); // boolean -> the ops its `of` names
    const all = [];
    for (const { ids, booleans } of scopes(listed(entry.ops).map((op, i) => [op, `/representations/${r}/ops/${i}`]))) {
      for (const [op, path] of booleans) {
        const of = listed(op.of);
        if (!of.length) add(path, 'an empty of');
        const missing = of.find((id) => !ids.has(id));
        if (missing !== undefined) add(path, `${missing} names no op of this entry in the boolean's scope`);
        names.set(op, of.filter((id) => ids.has(id)).map((id) => ids.get(id)));
        all.push([op, path]);
      }
    }
    const below = (op) => [...held(op, '').flatMap((h) => h.ops.map(([o]) => o)), ...(names.get(op) ?? [])];
    // Every op reached from the operands of `op` through what each holds and names.
    const reached = (op) => {
      const seen = new Set(); const stack = [...names.get(op)];
      while (stack.length) { const o = stack.pop(); if (!seen.has(o)) { seen.add(o); stack.push(...below(o)); } }
      return seen;
    };
    for (const [op, path] of all) {
      const from = reached(op);
      if (from.has(op)) add(path, 'a cycle of op references');
      if (op.op === 'difference' && [...from].some((o) => o?.op === 'mesh')) add(path, 'a supplied mesh in an operand of a difference');
    }
  });
  return [...errors].map(([path, why]) => ({ path, why })).sort((a, b) => (a.path < b.path ? -1 : 1));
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
