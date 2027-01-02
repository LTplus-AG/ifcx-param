/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The load rules on the `of` of a `difference` or `union` (spec/ops.md, Solids and O2; the sketch's
// Supplied meshes, Union only), and on that of a `place` or `mirror` (ops.md, Placed ops), each read straight off the document by recursion. The loader of the
// crate resolves graph slots iteratively instead; neither was written from the other's output.

import { frame, mirrorPlane, reflects, compose, xformop } from './frames.mjs';

const isBoolean = (op) => op?.op === 'difference' || op?.op === 'union';
const isPlacing = (op) => op?.op === 'place' || op?.op === 'mirror';
const isObject = (x) => x !== null && typeof x === 'object' && !Array.isArray(x);
const listed = (x) => (Array.isArray(x) ? x : []);
const token = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');

// The ops an op holds, as [op, path, whether they are a scope of their own].
export function held(op, path) {
  const body = (x, p) => (Array.isArray(x) ? x.map((o, i) => [o, `${p}/${i}`]) : [[x, p]]);
  if (op?.op === 'group') return [{ ops: body(listed(op.ops), `${path}/ops`), scope: false }];
  if (op?.op === 'repeat' && op.body !== undefined) return [{ ops: body(op.body, `${path}/body`), scope: true }];
  if (op?.op === 'switch' && isObject(op.cases)) return Object.entries(op.cases).map(([k, c]) => ({ ops: body(c, `${path}/cases/${token(k)}`), scope: true }));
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
  .map(([id, v]) => ({ entry: { identifier: 'Void', targetView: id, ops: Array.isArray(v) ? v : [v] }, path: `/interface/voids/${token(id)}`, list: Array.isArray(v) }))];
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
export function placements(ops, meter = { count: 0 }) {
  const all = [...standing(ops)];
  if (!all.some((s) => isPlacing(s.op))) return new Map();
  const byList = new Map();
  const positions = new Map(all.map((s, i) => [s.op, i]));
  const targets = new Map();
  if (all.some((s) => isBoolean(s.op))) {
    for (const { ids, booleans } of scopes(ops)) for (const [op] of booleans) {
      targets.set(op, listed(op.of).map((id) => ids.get(id)).filter(Boolean));
    }
  }
  const find = (list, id) => {
    if (!byList.has(list)) {
      const index = new Map();
      for (const pair of list) if (typeof pair[0]?.id === 'string' && !index.has(pair[0].id)) index.set(pair[0].id, pair);
      byList.set(list, index);
    }
    return byList.get(list).get(id);
  };
  // One walk per distinct root, including roots in untaken cases
  // and walks that will fail the sibling check. The document owns the meter.
  const plans = new Map();
  const drawnWith = ({ op, lists: [list] }) => {
    const drawn = new Set([op]); const within = new Set(); const wanted = new Set();
    const stack = [op];
    while (stack.length) {
      const next = stack.pop();
      if (within.has(next)) continue;
      within.add(next);
      meter.count += 1 + (isBoolean(next) ? listed(next.of).length : 0);
      if (meter.count > MAX_DRAWN) {
        meter.count = MAX_DRAWN + 1;
        throw Object.assign(new Error(`more than ${MAX_DRAWN} units for placed ops`), { code: 'limitDrawn', path: '#' });
      }
      for (const h of held(next, '')) for (const [child] of h.ops) stack.push(child);
      for (const target of targets.get(next) ?? []) {
        if (all[positions.get(target)].lists[0] === list) {
          if (!drawn.has(target)) stack.push(target);
          drawn.add(target);
        } else wanted.add(target);
      }
    }
    for (const target of wanted) if (!within.has(target)) return undefined;
    return [...drawn].sort((a, b) => positions.get(a) - positions.get(b))
      .map((o) => [o, all[positions.get(o)].path]);
  };
  const draws = new Map(all.filter((s) => isPlacing(s.op)).map(({ op, lists }) => [op, listed(op.of).map((id) => {
    let found;
    for (const list of lists) {
      found = find(list, id);
      if (found) break;
    }
    if (!found) return { id, op: undefined };
    const s = all[positions.get(found[0])];
    if (!plans.has(s.op)) plans.set(s.op, drawnWith(s));
    return { id, op: s.op, with: plans.get(s.op), keys: s.keys };
  })]));
  return draws;
}

// As in the loader, 1.0 rejects the placement itself and never walks its targets.
const placementsIn = (doc, ops, meter) => doc.language === 'ifcx-param/1.0' ? new Map() : placements(ops, meter);

const MAX_DRAWN = 1_000_000;

// The recount stops at the first unit over, just as lowering does.
export function drawnCount(doc) {
  const meter = { count: 0 };
  try {
    ofErrors(doc, undefined, meter);
  } catch (error) {
    if (error.code !== 'limitDrawn') throw error;
  }
  return meter.count;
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

const keyOf = (entry) => (entry.targetView === undefined ? entry.identifier : `${entry.identifier}@${entry.targetView}`);

// Propagate the result back to every holder or reference, even in a cycle.
// A ref merges the entries with the same record-set key.
function reaching(roots, test, names, key, nested) {
  const seen = new Set(); const parents = new Map(); const found = new Set(); const stack = [...roots];
  while (stack.length) {
    const o = stack.pop();
    if (seen.has(o)) continue;
    seen.add(o);
    if (test(o)) found.add(o);
    const children = held(o, '').flatMap((h) => h.ops.map(([x]) => x)).concat(names.get(o) ?? []);
    if (o?.op === 'use' && !o.shared && o.ref) {
      for (const e of nested(o.ref.definition)?.representations ?? []) if (keyOf(e) === key) {
        for (const child of listed(e.ops)) children.push(child);
      }
    }
    for (const child of children) {
      stack.push(child);
      if (!parents.has(child)) parents.set(child, []);
      parents.get(child).push(o);
    }
  }
  for (const op of found) for (const parent of parents.get(op) ?? []) found.add(parent);
  return found;
}

const repeated = (of) => {
  const seen = new Set();
  for (const id of of) {
    if (seen.has(id)) return id;
    seen.add(id);
  }
  return undefined;
};

/** The load errors in every `of` in `doc`, as {path, why, cycle},
 * sorted by path, one per path; `cycle` says that a cycle closes there, whatever else is wrong. A
 * cycle is reported once, at the `of` that closes it: walking the ops of an entry in document order,
 * from each op to those it holds and then to those its `of` names, the last `of` on the way when it
 * returns to an op it comes from. `nested(pin)` gives the document a `ref` pins, where the caller has
 * it. */
export function ofErrors(doc, nested = () => undefined, meter = { count: 0 }) {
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
        const again = repeated(of);
        if (again !== undefined) add(path, `${again} is named twice`);
        names.set(op, [...new Set(of)].filter((id) => ids.has(id)).map((id) => ids.get(id)));
        paths.set(op, path);
      }
    }
    const placed = placementsIn(doc, top, meter); const where = new Map([...standing(top)].map((s) => [s.op, s.path]));
    for (const [op, draws] of placed) {
      const path = where.get(op); const of = listed(op.of);
      if (!of.length) add(path, 'an empty of');
      const missing = draws.find((d) => !d.op);
      if (missing) add(path, `${missing.id} names no op of a list that encloses this op`);
      const again = repeated(of);
      if (again !== undefined) add(path, `${again} is named twice`);
      names.set(op, [...new Set(draws.filter((d) => d.op).map((d) => d.op))]);
      paths.set(op, path);
    }
    const known = errors.size;
    const done = new Set(); const active = new Set(); const way = [];
    const visit = (op) => {
      if (done.has(op)) return;
      if (active.has(op)) { add(paths.get(way.findLast((o) => paths.has(o))), 'a cycle of op references', true); return; }
      active.add(op); way.push(op);
      held(op, '').forEach((h) => h.ops.forEach(([o]) => visit(o)));
      (names.get(op) ?? []).forEach(visit);
      way.pop(); active.delete(op); done.add(op);
    };
    top.forEach(([op]) => visit(op));
    if (placed.size && errors.size === known) {
      for (const [op, draws] of placed) if (draws.some((d) => d.op && !d.with)) add(where.get(op), 'a boolean it draws names an operand that stands elsewhere than the op named');
      const only = placedIds(entry); const ranges = new Map();
      const mark = ([op], holder) => {
        const range = { first: ranges.size, holder };
        ranges.set(op, range);
        for (const h of held(op, '')) for (const pair of h.ops) mark(pair, only.has(op?.id) ? range : holder);
        range.end = ranges.size;
      };
      for (const pair of top) mark(pair);
      for (const [op, path] of paths) {
        const lost = (o) => {
          const { holder } = ranges.get(o); const { first } = ranges.get(op);
          return holder && (first < holder.first || first >= holder.end);
        };
        if (isBoolean(op) && names.get(op).some(lost)) add(path, 'an operand in an op that only a place or mirror draws');
      }
    }
    const key = keyOf(entry);
    const operands = [...names].filter(([op]) => isBoolean(op)).flatMap(([, ops]) => ops);
    const meshes = reaching(operands, (o) => o?.op === 'mesh', names, key, nested);
    const children = reaching(operands, isChild, names, key, nested);
    for (const [op, path] of paths) {
      if (!isBoolean(op)) continue;
      const has = (set) => names.get(op).some((o) => set.has(o));
      if (op.op === 'difference' && has(meshes)) add(path, 'a supplied mesh in an operand of a difference');
      if (has(children)) add(path, 'a shared use or an element in an operand');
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
    const drawn = new Map([...placementsIn(doc, top)].map(([op, draws]) => [op, draws.map((d) => d.op).filter(Boolean)]));
    for (const ops of drawn.values()) ops.forEach((op) => consumed.add(op));
    const hidden = new Map();
    const visit = ([op, path]) => {
      if (op?.emit === false && !consumed.has(op)) hidden.set(op, `${path}/emit`);
      for (const h of held(op, path)) h.ops.forEach(visit);
    };
    top.forEach(visit);
    const shared = reaching(hidden.keys(), isChild, drawn, keyOf(entry), nested);
    for (const [op, path] of hidden) if (shared.has(op)) paths.push(path);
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
    for (const [op, draws] of placementsIn(doc, listed(entry.ops).map((op) => [op, '']))) names.set(op, draws.map((d) => d.op).filter(Boolean));
    const known = new Map();
    const of = (op) => {
      if (known.has(op)) return known.get(op);
      let n = most(held(op, '').flatMap((h) => h.ops), ([o]) => of(o));
      if (isBoolean(op)) n = 1 + most(names.get(op), (o) => of(o) + (['group', 'switch', 'repeat', 'place', 'mirror', 'use'].includes(o.op) ? 1 : 0));
      // In 1.0 the placement itself is a release error and draws nothing.
      if (isPlacing(op)) n = most(names.get(op) ?? [], of);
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

const REPEAT_KEY = /^[A-Za-z0-9_.-]{1,64}$/;
const MAX_FRAMES = 64;
const evalAt = (at, read) => frame({
  ...(at.origin !== undefined && { origin: read(at.origin) }),
  ...(at.axis !== undefined && { axis: read(at.axis) }),
  ...(at.refDirection !== undefined && { refDirection: read(at.refDirection) }),
});

// The sites actually drawn, following a placed group through the selected switch cases.
// A use named in a placement is absent where it stands, even when no case places it.
const NESTED = Symbol('the keys of two repeats');
export function generatedSites(entries, evWith, { mirrorX = false } = {}) {
  const sites = new Map();
  const childrenOf = (x) => (Array.isArray(x) ? x : x === undefined ? [] : [x]);
  const initial = mirrorX ? [mirrorPlane('x', 0)] : [];
  for (const entry of entries) {
    if (entry.when !== undefined && !evWith({}, entry.when)) continue;
    const top = opsAt({ entry, path: '' });
    const draws = placements(top);
    const refs = new Map([...draws].map(([op, list]) => [op, list.flatMap((d) => (d.with ?? []).map(([o]) => o))]));
    const only = placedIds(entry);
    const leads = reaching(top.map(([op]) => op), isChild, refs, keyOf(entry), () => undefined);
    const active = new Set();
    function visit(op, locals, key, placed = false, frames = initial) {
      if (!placed && (op.emit === false || only.has(op.id))) return;
      if (!leads.has(op)) return;
      if (active.has(op)) throw new Error('cycle in generated child placement');
      const read = (expr) => evWith(locals, expr);
      if (op.when !== undefined && !read(op.when)) return;
      let next = frames;
      if (op.at !== undefined) {
        if (next.length >= MAX_FRAMES) throw new Error('limitFrames');
        next = [evalAt(op.at, read), ...next];
      }
      if (op.plane !== undefined) {
        if (next.length >= MAX_FRAMES) throw new Error('limitFrames');
        const [axis, expr] = Object.entries(op.plane)[0];
        next = [mirrorPlane(axis, read(expr)), ...next];
      }
      active.add(op);
      if (isChild(op)) {
        if (key === NESTED) throw new Error('generated child under a nested repeat');
        const name = key === undefined ? op.id : op.id + ':' + key;
        if (sites.has(name)) throw new Error(op.id + ' emits the generated child name ' + name + ' twice');
        const mirrored = reflects(next);
        sites.set(name, { op, transform: xformop(compose(next)), mirrored, flipped: mirrored !== mirrorX, frames: next.length });
      } else if (draws.has(op)) {
        for (const d of draws.get(op)) for (const [target] of d.with ?? []) {
          visit(target, locals, d.keys ? key : undefined, target === d.op, next);
        }
      } else if (op.op === 'repeat') {
        const count = read(op.count);
        if (!Number.isInteger(count) || count < 0 || count > op.max || count > 10000) throw new Error('repeatCount');
        // Validate repeat key grammar and uniqueness before visiting the body, even if children do not clash.
        const seen = new Set();
        for (let i = 0; i < count; i++) {
          const bound = { ...locals, [op.index]: i };
          let nextKey = key;
          // Without a key the repeat names no child of its own; a `place` in it may still draw one from outside.
          if (op.key !== undefined) {
            const own = evWith(bound, op.key);
            if (typeof own !== 'string' || !REPEAT_KEY.test(own)) throw new Error(`malformedKey: repeat key ${JSON.stringify(own)}`);
            if (seen.has(own)) throw new Error(`duplicateKey: repeat key ${own} repeats`);
            seen.add(own);
            nextKey = key === undefined ? own : NESTED;
          }
          for (const child of childrenOf(op.body)) visit(child, bound, nextKey, false, next);
        }
      } else if (op.op === 'switch' && isObject(op.cases)) {
        const value = read(op.on);
        if (Object.hasOwn(op.cases, value)) for (const child of childrenOf(op.cases[value])) visit(child, locals, key, false, next);
      } else if (op.op === 'group') {
        for (const child of listed(op.ops)) visit(child, locals, key, false, next);
      }
      active.delete(op);
    }
    for (const [op] of top) visit(op, {}, undefined);
  }
  return sites;
}
