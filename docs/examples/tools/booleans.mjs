/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The load rules on the `of` of a `difference` or `union` (spec/ops.md, Solids and O2; the sketch's
// Supplied meshes, Union only), and on that of a `place` or `mirror` (ops.md, Placed ops), each read straight off the document by recursion. The loader of the
// crate resolves graph slots iteratively instead; neither was written from the other's output.

const isBoolean = (op) => op?.op === 'difference' || op?.op === 'union';
const isPlacing = (op) => op?.op === 'place' || op?.op === 'mirror';
const listed = (x) => (Array.isArray(x) ? x : x === undefined ? [] : [x]);
const token = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');

// The ops an op holds, as [op, path, whether they are a scope of their own].
export function held(op, path) {
  const body = (x, p) => (Array.isArray(x) ? x.map((o, i) => [o, `${p}/${i}`]) : [[x, p]]);
  if (op?.op === 'group') return [{ ops: body(listed(op.ops), `${path}/ops`), scope: false }];
  if (op?.op === 'repeat' && op.body !== undefined) return [{ ops: body(op.body, `${path}/body`), scope: true }];
  if (op?.op === 'switch') return Object.entries(op.cases ?? {}).map(([k, c]) => ({ ops: body(c, `${path}/cases/${token(k)}`), scope: true }));
  return [];
}

// The `element` ops in `ops`, a list of [op, path], at any depth but not those in another.
const elementsIn = (ops) => ops.flatMap(([op, path]) => (op?.op === 'element' ? [[op, path]] : held(op, path).flatMap((h) => elementsIn(h.ops))));
/** Each representation entry of `doc` as {entry, path, element}: its own, and after each those of the
 * `element` ops in it, at any depth, whose pointer `element` is. An entry of an element is a scope of its own,
 * as its parts are those of another node (ops.md, Child elements), so `held` does not go into it. */
export function everyEntry(doc) {
  const read = (list, base, element) => listed(list).flatMap((entry, i) => {
    const at = { entry, path: `${base}/${i}`, element };
    return [at, ...elementsIn(opsAt(at)).flatMap(([op, path]) => read(op.representations, `${path}/representations`, path))];
  });
  return read(doc?.representations, '/representations');
}
/** Those and each void of `interface.voids` (1.1), as {entry, path, list}: an entry of identifier `Void`, whose one op
 * stands at `path` and the ops of a list below it. */
export const everyTree = (doc) => [...everyEntry(doc), ...Object.entries(doc?.interface?.voids ?? {})
  .map(([id, v]) => ({ entry: { identifier: 'Void', targetView: id, ops: listed(v) }, path: `/interface/voids/${token(id)}`, list: Array.isArray(v) }))];
/** The pointer of the `op` of each `element` of `doc` in an entry other than `Body`. */
export const misplacedElements = (doc) => everyTree(doc).filter(({ entry }) => entry?.identifier !== 'Body')
  .flatMap((at) => elementsIn(opsAt(at)).map(([, path]) => `${path}/op`));
/** The ops at the top of an entry or a void, as [op, path]. */
export const opsAt = ({ entry, path, list }) => listed(entry?.ops).map((op, i) => [op, list === undefined ? `${path}/ops/${i}` : list ? `${path}/${i}` : path]);
// What is a node of its own where it stands: a shared `use`, and an `element`.
const isChild = (op) => (op?.op === 'use' && op.shared === true) || op?.op === 'element';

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

// Every op of `ops`, a list of [op, path], at any depth, as {op, path, lists}: the lists it stands in,
// its own first, each of [op, path], and `keys`, how many keyed `repeat`s enclose it.
function* standing(ops, around = [], keys = 0) {
  const lists = [ops, ...around];
  for (const [op, path] of ops) {
    yield { op, path, lists, keys };
    for (const h of held(op, path)) yield* standing(h.ops, lists, keys + (op.op === 'repeat' && op.key !== undefined ? 1 : 0));
  }
}
// The ops in `op`, itself among them.
const inside = (op) => new Set([...standing([[op, '']])].map((s) => s.op));

/** What no op of a void has, at any depth, as {path, what} sorted by path (spec/cuts.md, Voids): a material or a part, which
 * its child has no place for, and a supplied mesh, a `use` or an `element`. */
export const voidErrors = (doc) => everyTree(doc).filter(({ list }) => list !== undefined).flatMap((at) => [...standing(opsAt(at))]).flatMap(({ op, path }) => [
  ...['material', 'part'].filter((k) => Object.hasOwn(op ?? {}, k)).map((k) => ({ path: `${path}/${k}`, what: `a ${k} in a void` })),
  ...(['use', 'element', 'mesh'].includes(op?.op) ? [{ path: `${path}/op`, what: `a ${op.op} in a void` }] : []),
]).sort((a, b) => (a.path < b.path ? -1 : 1));

/** What each `place` and `mirror` in `ops`, a list of [op, path], draws, by that op: for each name in its
 * `of`, in that order, {id, op, with, keys}. `op` is the op of that name in a list that encloses the `place`,
 * undefined where there is none. `with` lists that op and the operands beside it that the booleans drawn
 * name, as [op, path] in document order, and is undefined when one of them stands elsewhere. `keys` is
 * how many keyed `repeat`s enclose the op where it stands. */
export function placements(ops) {
  const all = [...standing(ops)]; const ids = new Map(all.filter((s) => s.op?.id !== undefined).map((s) => [s.op.id, s]));
  const drawnWith = ({ op, lists: [list] }) => {
    const drawn = new Set([op]);
    for (;;) {
      const within = new Set([...drawn].flatMap((o) => [...inside(o)])); const before = drawn.size;
      const wanted = [...within].filter(isBoolean).flatMap((b) => listed(b.of)).map((id) => ids.get(id)?.op).filter((o) => o && !within.has(o));
      for (const o of wanted) if (list.some(([x]) => x === o)) drawn.add(o);
      if (drawn.size === before) return wanted.length ? undefined : list.filter(([x]) => drawn.has(x));
    }
  };
  return new Map(all.filter((s) => isPlacing(s.op)).map(({ op, lists }) => [op, listed(op.of).map((id) => {
    const found = lists.flat().find(([o]) => o?.id === id);
    return { id, op: found?.[0], ...(found && { with: drawnWith(ids.get(id)), keys: ids.get(id).keys }) };
  })]));
}

/** The ids that every `of` of a `place` or `mirror` in `x` names and no `of` of a boolean does: the ops
 * that are evaluated only where those draw them. */
export function placedIds(x) {
  const out = new Set(); const consumed = consumedIds(x);
  const visit = (v) => {
    if (Array.isArray(v)) return v.forEach(visit);
    if (!v || typeof v !== 'object') return undefined;
    if (isPlacing(v)) listed(v.of).forEach((id) => consumed.has(id) || out.add(id));
    return Object.values(v).forEach(visit);
  };
  visit(x);
  return out;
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

/** The load errors in every `of` in `doc`, as {path, why, cycle},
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
  everyTree(doc).forEach((at) => {
    const { entry } = at;
    const names = new Map(); // boolean -> the ops its `of` names
    const paths = new Map(); // boolean -> its path
    const top = opsAt(at);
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
    const placed = placements(top); const where = new Map([...standing(top)].map((s) => [s.op, s.path]));
    for (const [op, draws] of placed) {
      const path = where.get(op); const of = listed(op.of);
      if (!of.length) add(path, 'an empty of');
      const missing = draws.find((d) => !d.op);
      if (missing) add(path, `${missing.id} names no op of a list that encloses this op`);
      const again = of.find((id, i) => of.indexOf(id) !== i);
      if (again !== undefined) add(path, `${again} is named twice`);
      names.set(op, [...new Set(draws.filter((d) => d.op).map((d) => d.op))]);
      paths.set(op, path);
    }
    const known = errors.size;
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
    if (placed.size && errors.size === known) {
      for (const [op, draws] of placed) if (draws.some((d) => d.op && !d.with)) add(where.get(op), 'a boolean it draws names an operand that stands elsewhere than the op named');
      const only = placedIds(entry); const undrawn = [...where.keys()].filter((op) => only.has(op?.id)).map(inside);
      for (const [op, path] of paths) {
        const lost = (o) => undrawn.some((ops) => ops.has(o) && o !== [...ops][0] && !ops.has(op));
        if (isBoolean(op) && names.get(op).some(lost)) add(path, 'an operand in an op that only a place or mirror draws');
      }
    }
    const key = keyOf(entry);
    for (const [op, path] of paths) {
      if (!isBoolean(op)) continue;
      const has = (test) => names.get(op).some((o) => reaches(o, test, names, key, nested));
      if (op.op === 'difference' && has((o) => o?.op === 'mesh')) add(path, 'a supplied mesh in an operand of a difference');
      if (has(isChild)) add(path, 'a shared use or an element in an operand');
    }
  });
  return [...errors].map(([path, e]) => ({ path, ...e })).sort((a, b) => (a.path < b.path ? -1 : 1));
}

/** The path of each `emit: false` in `doc` that hides a shared `use` or an `element`, sorted: on that op itself, or on
 * an op that holds one at any depth, whatever its `when`, a non-shared `use` with `ref` followed as
 * above, and a `place` or `mirror` to what it draws. One on an op that an `of` names hides nothing
 * (Annex C item 126). */
export function hiddenSharedUses(doc, nested = () => undefined) {
  const paths = [];
  everyTree(doc).forEach((at) => {
    const { entry } = at; const top = opsAt(at);
    const consumed = new Set();
    for (const { ids, booleans } of scopes(top)) for (const [op] of booleans) for (const id of listed(op.of)) consumed.add(ids.get(id));
    const drawn = new Map([...placements(top)].map(([op, draws]) => [op, draws.map((d) => d.op).filter(Boolean)]));
    for (const ops of drawn.values()) ops.forEach((op) => consumed.add(op));
    const shared = (op) => reaches(op, isChild, drawn, keyOf(entry), nested);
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
  for (const entry of everyTree(doc)) for (const op of opsAt(entry)) { const at = find(op); if (at) return at; }
  return undefined;
}

/** Booleans(doc) of spec/limits.md, The static recurrence, for a document without a cycle: the most
 * booleans one record nests. `nested(pin)` gives the document a `ref` pins, and `done` holds each
 * document counted so far, so one is counted once. */
export function booleanDepth(doc, nested = () => undefined, done = new Map()) {
  if (done.has(doc)) return done.get(doc);
  const most = (xs, f) => xs.reduce((m, x) => Math.max(m, f(x)), 0);
  const depth = most(everyTree(doc), ({ entry }) => {
    const names = new Map();
    for (const { ids, booleans } of scopes(listed(entry.ops).map((op) => [op, '']))) {
      for (const [op] of booleans) names.set(op, listed(op.of).filter((id) => ids.has(id)).map((id) => ids.get(id)));
    }
    for (const [op, draws] of placements(listed(entry.ops).map((op) => [op, '']))) names.set(op, draws.map((d) => d.op).filter(Boolean));
    const known = new Map();
    const of = (op) => {
      if (known.has(op)) return known.get(op);
      let n = most(held(op, '').flatMap((h) => h.ops), ([o]) => of(o));
      if (isBoolean(op)) n = 1 + most(names.get(op), (o) => of(o) + (['group', 'switch', 'repeat', 'place', 'mirror', 'use'].includes(o.op) ? 1 : 0));
      if (isPlacing(op)) n = most(names.get(op), of);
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

// The sites actually drawn, following a placed group through the selected switch cases.
// A use named in a placement is absent where it stands, even when no case places it.
export function generatedSites(entries, evWith) {
  const sites = new Map();
  for (const entry of entries) {
    if (entry.when !== undefined && !evWith({}, entry.when)) continue;
    const top = opsAt({ entry, path: '' });
    const refs = new Map([...placements(top)].map(([op, draws]) => [op, draws.map((d) => d.op)]));
    const only = placedIds(entry);
    const active = new Set(); const leads = new Map();
    function visit(op, locals, key, placed = false) {
      if (!placed && (op.emit === false || only.has(op.id))) return;
      if (!leads.has(op)) leads.set(op, reaches(op, isChild, refs, keyOf(entry), () => undefined));
      if (!leads.get(op)) return;
      if (active.has(op)) throw new Error('cycle in generated child placement');
      const read = (expr) => evWith(locals, expr);
      if (op.when !== undefined && !read(op.when)) return;
      active.add(op);
      if (isChild(op)) {
        const name = key === undefined ? op.id : op.id + ':' + key;
        if (sites.has(name)) throw new Error(op.id + ' emits the generated child name ' + name + ' twice');
        sites.set(name, op);
      } else if (refs.has(op)) {
        for (const target of refs.get(op)) visit(target, locals, key, true);
      } else if (op.op === 'repeat') {
        if (key !== undefined) throw new Error('generated child under a nested repeat');
        const count = read(op.count);
        if (!Number.isInteger(count) || count < 0 || count > op.max || count > 10000) throw new Error('repeatCount');
        for (let i = 0; i < count; i++) {
          const bound = { ...locals, [op.index]: i };
          const next = evWith(bound, op.key);
          for (const child of listed(op.body)) visit(child, bound, next);
        }
      } else if (op.op === 'switch') {
        const value = read(op.on);
        if (Object.hasOwn(op.cases, value)) for (const child of listed(op.cases[value])) visit(child, locals, key);
      } else if (op.op === 'group') {
        for (const child of op.ops) visit(child, locals, key);
      }
      active.delete(op);
    }
    for (const [op] of top) visit(op, {}, undefined);
  }
  return sites;
}
