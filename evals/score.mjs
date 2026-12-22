/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Scores a reply by what the tools say about it (docs/authoring-plan.md, Corpus, skill and evals).
// Messages and hints are never read: a verdict rests on codes, field paths and numbers.
import { isDeepStrictEqual } from 'node:util';

import { quantity } from '../docs/examples/tools/units.mjs';
import { bounds as boundsOf, place } from '../npm/tools/bounds.js';
import { Bundle, child, isObject, tokens } from '../npm/tools/document.js';
import { createTools } from '../npm/tools/index.js';
import { scoreProduct } from './products.mjs';

/** What `score` asks: the tools by name, over `bundle`, `solids`, the records of the Body, and the canonical form. */
export function scorer(evaluator, bundle) {
  const files = new Bundle(evaluator, bundle);
  return {
    tools: Object.fromEntries(createTools(evaluator, { bundle }).map((t) => [t.name, t.call])),
    solids: (doc, values) => solids(files, doc, values),
    records: (doc, values) => {
      const { document } = files.load(JSON.stringify(doc));
      const { records } = document.flex(values);
      document.free();
      return records?.representations?.Body ?? [];
    },
    canonical: (doc) => {
      const { document } = files.load(JSON.stringify(doc));
      const json = JSON.parse(document.canonical);
      document.free();
      return json;
    },
  };
}

const sub = (a, b) => a.map((v, i) => v - b[i]);
const dot = (a, b) => a.reduce((n, v, i) => n + v * b[i], 0);

/** The corners of an outline: its points without those on a straight line between their neighbours. */
const cornersOf = (points) => points.filter((p, i) => {
  const [a, b] = [sub(p, points.at(i - 1)), sub(points[(i + 1) % points.length], p)];
  return Math.abs(a[0] * b[1] - a[1] * b[0]) > 1e-9 * Math.hypot(...a) * Math.hypot(...b);
});

/**
 * A record as a solid in mm, however it was drawn: `points` in no order, `outlines` in no order,
 * each a closed line from any of its points in either direction, and sizes. A box is its eight
 * corners, another prism its two ends, a round bar or tube the centres of its ends. A revolve is
 * compared by its profile before it is placed, since no target turns or places one.
 */
function shape({ block, record, frames, depth, angle, profile, digest }) {
  const at = place(frames);
  const scaled = (points) => points.map((p) => p.map((v) => v * 1000));
  if (record === 'mesh') return { digest, points: scaled([[0, 0, 0], [1, 0, 0], [0, 1, 0]].map(at)), outlines: [] };
  const { profile: kind, origin: [u, v] = [0, 0], x, y, radius, wall, frame } = profile ?? {};
  const inPlane = frame ? place([frame]) : (p) => p;
  const rectangle = ([x0, x1], [y0, y1]) => [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
  const round = radius !== undefined;
  let flat = [[u, v]];
  if (block) flat = rectangle(block.x, block.y);
  else if (kind === 'polygon') flat = cornersOf(profile.points);
  else if (!round) flat = rectangle([u, u + x], [v, v + y]);
  const line = flat.map(([a, b]) => inPlane([a, b, 0]));
  const sizes = { ...(round && { radius: radius * 1000 }), ...(wall !== undefined && { wall: wall * 1000 }) };
  if (record === 'revolve') return { angle, ...sizes, points: round ? scaled(line) : [], outlines: round ? [] : [scaled(line)] };
  const ends = (block ? block.z : [0, depth]).map((z) => scaled(line.map(([a, b]) => at([a, b, z]))));
  const [p, q, r, s] = flat;
  const box = wall === undefined && flat.length === 4 && Math.hypot(...sub(sub(q, p), sub(r, s))) < 1e-9
    && Math.abs(dot(sub(q, p), sub(s, p))) < 1e-9 * Math.hypot(...sub(q, p)) * Math.hypot(...sub(s, p));
  return round || box ? { ...sizes, points: ends.flat(), outlines: [] } : { ...sizes, points: [], outlines: ends };
}

/** Each solid by the id of its op, with its shape and bounds in mm, in no particular order. */
function solids(files, doc, values) {
  const loaded = files.load(JSON.stringify(doc));
  if (!loaded.ok) return undefined;
  const { records } = loaded.document.flex(values);
  loaded.document.free();
  const mesh = (digest) => files.entries.get(digest).json;
  return Object.entries(records?.representations ?? {}).flatMap(([key, list]) => list.map((r) => {
    const [site, pointer] = r.path.split('#');
    const { min, max } = boundsOf([r], [], mesh);
    return { key, id: site || tokens(pointer).reduce(child, doc).id, min, max, ...shape(r) };
  }));
}

/** Bounds in mm match within this; the same size written in another order differs by less. */
const MM = 1e-6;
/** Other numbers match within this share of the larger. */
const RELATIVE = 1e-9;

/** A document given as an object or as its JSON text, or undefined. */
function parsed(doc) {
  try {
    const value = typeof doc === 'string' ? JSON.parse(doc) : doc;
    return isObject(value) ? value : undefined;
  } catch {
    return undefined;
  }
}

/** The JSON object a reply ends with: its last fenced block, or the whole text. */
export function parseReply(text) {
  const fenced = [...text.matchAll(/^```[^\n]*\n([\s\S]*?)^```/gm)].at(-1)?.[1];
  return parsed(fenced ?? text);
}

/** Whether `a` and `b` are the same JSON, numbers by `near`. */
function same(a, b, near) {
  if (typeof a === 'number' && typeof b === 'number') return near(a, b);
  if (Array.isArray(a) && Array.isArray(b)) return a.length === b.length && a.every((v, i) => same(v, b[i], near));
  if (isObject(a) && isObject(b)) {
    const keys = Object.keys(a);
    return keys.length === Object.keys(b).length && keys.every((k) => Object.hasOwn(b, k) && same(a[k], b[k], near));
  }
  return isDeepStrictEqual(a, b);
}
const nearMm = (a, b) => Math.abs(a - b) <= MM;

/** Whether the lists hold the same items by `eq`, in any order. */
function unordered(a, b, eq) {
  const left = [...b];
  return a.length === b.length && a.every((x) => {
    const i = left.findIndex((y) => eq(x, y));
    return i >= 0 && left.splice(i, 1).length;
  });
}
/** Whether two points, or other JSON of sizes in mm, are the same. */
const sameMm = (a, b) => same(a, b, nearMm);
/** Whether two closed lines are the same, from whichever point and in whichever direction. */
const sameOutline = (a, b) => a.length === b.length
  && [b, b.toReversed()].some((c) => c.some((_, i) => a.every((p, j) => sameMm(p, c[(i + j) % c.length]))));
const sameSolid = ({ points, outlines, ...a }, { points: p, outlines: o, ...b }) => (
  same(a, b, nearMm) && unordered(points, p, sameMm) && unordered(outlines, o, sameOutline));
const sameSolids = (a, b) => unordered(a ?? [], b ?? [], sameSolid);

const nearValue = (a, b) => a === b || Math.abs(a - b) <= RELATIVE * Math.max(Math.abs(a), Math.abs(b));

/** What failed, in a fixed order: by check where a check failed, also one that an error reached, otherwise by code. */
export const failures = ({ diagnostics = [], unsupported = [] }) => (
  [...new Set([...diagnostics, ...unsupported].map((e) => e.diagnostic.check ?? e.diagnostic.code))].sort());

/** The bounds of each representation and envelope, or what stopped the evaluation. */
function bounds(tools, doc, values) {
  const r = tools.param_preview({ doc, values });
  if (!r.ok) return { failed: failures(r) };
  const of = (list, key) => Object.fromEntries(list.map((e) => [e[key], e.bounds && { min: e.bounds.min, max: e.bounds.max }]));
  return { representations: of(r.representations, 'key'), envelopes: of(r.envelopes, 'id') };
}

/** The values a person reads off an instance, and the parts its solids belong to. Of the derived
 * values only those in `ids` count: a reply may keep or add helpers. */
function values(tools, doc, given, ids) {
  // The tools return neither the `ifc` attributes nor the anchors, so each is read as a property too.
  const points = Object.entries(doc.interface?.anchors ?? {}).flatMap(([id, { point }]) => (
    [point].flat().map((expr, i) => [`org.example::prop::anchor_${id}_${i}`, expr])));
  const ifc = Object.entries(doc.ifc ?? {}).flatMap(([scope, attributes]) => (
    Object.entries(attributes).map(([name, expr]) => [`org.example::prop::${scope}_${name}`, expr])));
  const r = tools.param_flex({ doc: { ...doc, properties: { ...doc.properties, ...Object.fromEntries([...ifc, ...points]) } }, values: given });
  if (!r.ok) return { failed: failures(r) };
  const { checks, properties, ports = {} } = r;
  // A point is three properties, or one list in canonical form.
  const anchors = Object.fromEntries(Object.entries(Object.groupBy(points, ([key]) => key.replace(/_\d$/, ''))).map(([key, of]) => [key, of.flatMap(([k]) => properties[k])]));
  for (const [k] of points) delete properties[k];
  const derived = Object.fromEntries(Object.entries(r.derived).filter(([id]) => ids.has(id)));
  const parts = tools.param_preview({ doc, values: given }).representations?.flatMap((e) => e.partition.map(({ name, material, records }) => ({ name, material, records })));
  return { derived, checks, properties, anchors, ports, parts };
}

const identity = ({ id, version, class: ifcClass, manufacturer }, form) => [id, version, ifcClass, manufacturer, form];

/** `value` with each quantity as its SI value, however it was spelled. */
function inSi(value) {
  if (Array.isArray(value)) return value.map(inSi);
  if (!isObject(value)) return value;
  if (Object.keys(value).sort().join() === 'q,u') return quantity(value);
  return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, inSi(v)]));
}

/** What an input accepts: the members a sheet or a prompt states, without labels and the like. */
const accepts = ({ type, default: value, range, step, steps, allowed, optional = false }) => inSi(JSON.parse(JSON.stringify({
  type, default: value, range, step, steps, allowed, optional })));
/** Whether two inputs accept the same; the order of `allowed` says nothing. */
function sameInput(a, b) {
  const [{ allowed: x = [], ...want }, { allowed: y = [], ...got }] = [accepts(a), accepts(b)];
  return same(want, got, nearValue) && unordered(x, y, (v, w) => same(v, w, nearValue));
}

/** The canonical document `doc` without what it adds to `start`: inputs, derived values and ops with
 * other ids, and the flex cases. Other rules judge those. The order of the ops says nothing. */
function kept(doc, start) {
  const pick = (of, ids) => Object.fromEntries(Object.entries(of ?? {}).filter(([id]) => Object.hasOwn(ids ?? {}, id)));
  return inSi({
    ...doc, flex: [], inputs: pick(doc.inputs, start.inputs), derived: pick(doc.derived, start.derived),
    representations: doc.representations.map((r, i) => {
      const ids = new Set(start.representations[i]?.ops.map((o) => o.id));
      return { ...r, ops: r.ops.filter((o) => ids.has(o.id)).sort((a, b) => a.id.localeCompare(b.id)) };
    }),
  });
}

/** The keys that the repeats of `target` with a `key` have in `doc`, by op id: each `key` is read as
 * a property, once for each number of its index. */
function keys(tools, canonical, target, doc, given) {
  const json = canonical(doc);
  const at = (value, name, i) => {
    if (Array.isArray(value)) return value.map((v) => at(v, name, i));
    if (!isObject(value)) return value;
    if (value.op === 'ref' && value.args[0] === name) return { op: 'lit', args: [i] };
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, at(v, name, i)]));
  };
  const read = target.representations.flatMap((r, n) => r.ops.filter((o) => o.op === 'repeat' && o.key).map((o) => {
    const op = json.representations[n]?.ops.find((p) => p.id === o.id);
    if (!op?.key) return [o.id, undefined];
    const properties = Object.fromEntries(Array.from({ length: o.max }, (_, i) => [`org.example::prop::key_${i}`, at(op.key, op.index, i)]));
    return [o.id, tools.param_flex({ doc: { ...json, properties }, values: given }).properties];
  }));
  return Object.fromEntries(read);
}

/** How many of `cases` differ from each other. */
const distinct = (cases = []) => cases.filter((c, i) => cases.findIndex((d) => isDeepStrictEqual(c, d)) === i).length;

/** Whether the finding names the expected code and place, or the failed check. The place of a refused
 * flex value is `path`, as evaluation gives it, or `flexPath`, as `param_check` does. */
export function findingMatches(reply, expected) {
  if (!isObject(reply)) return false;
  if (expected.check !== undefined) return reply.check === expected.check;
  const path = reply.path ?? undefined;
  return reply.code === expected.code && (path === expected.path || (path !== undefined && path === expected.flexPath));
}

/**
 * The score of `reply`, the parsed object of a task: `{pass, parts, notes}`. `parts` holds one
 * boolean for each rule the task has:
 *
 * - `finding`: the reply names `task.finding`.
 * - `check`: `param_check` is clean.
 * - `identity`: id, version, class and manufacturer are the target's, and the form is `task.form`
 *   where that is set.
 * - `inputs`: the inputs are the target's by id, and each has the type, default, range, step, allowed
 *   values and optional of the target's, or is as `task.start`, the document of a repair, has it.
 * - `rest`, where `task.only` is set: what the document `task.only` holds is unchanged.
 * - `bounds`: `param_preview` gives the target's bounds at the defaults and at `task.inputs`, or
 *   fails with the same code where the target fails.
 * - `solids`: at the same inputs, each solid has the op id, shape and bounds of one of the target's.
 * - `values`: at the same inputs, checks, properties, IFC attributes, anchors, ports, parts and the
 *   derived values the target declares are the target's, and so are the keys of a repeat the target
 *   gives a `key`. At `task.between`, values off an input's step, the steps are left out of both.
 * - `cases`: the hidden `task.cases` pass in place of the document's own.
 * - `own`, where `task.own` is set: the document still holds the cases `own.given` and at least
 *   `own.more` others, and all of them pass.
 *
 * The result's `own` counts the document's own cases for every task. A task with a `product` has rules of
 * its own (products.mjs).
 */
export function score(scoring, task, reply) {
  if (task.product) return scoreProduct(scoring, task, reply);
  const { tools, solids: solidsOf, canonical } = scoring;
  const parts = {};
  const notes = [];
  if (task.finding) parts.finding = findingMatches(reply, task.finding);
  if (!task.target) return { pass: parts.finding, parts, notes };

  Object.assign(parts, { check: false, identity: false, inputs: false, ...(task.only && { rest: false }), bounds: false, solids: false, values: false, cases: false, ...(task.own && { own: false }) });
  const doc = parsed(task.finding ? reply?.doc : reply);
  if (!doc) return { pass: false, parts, notes: ['the reply holds no document'] };
  let own;
  try {
    const checked = tools.param_check({ doc });
    parts.check = checked.ok;
    if (!checked.ok) return { pass: false, parts, notes: [`param_check: ${failures(checked).join(', ') || 'refused'}`] };

    parts.identity = isDeepStrictEqual(identity(task.target, task.form), identity(doc, task.form && doc.form));
    const { target, start, only, between = [] } = task;
    const [wanted, declared] = [target.inputs ?? {}, doc.inputs ?? {}];
    const wrong = [...new Set([...Object.keys(wanted), ...Object.keys(declared)])].filter((id) => (
      !Object.hasOwn(wanted, id) || !Object.hasOwn(declared, id)
      || ![wanted[id], start?.inputs?.[id]].some((want) => want && sameInput(want, declared[id]))));
    parts.inputs = !wrong.length;
    if (wrong.length) notes.push(`inputs: ${wrong.join(', ')}`);
    if (only) {
      const [want, got] = [canonical(only), canonical(doc)].map((d, _, [first]) => kept(d, first));
      const changed = [...new Set([...Object.keys(want), ...Object.keys(got)])].filter((k) => !same(want[k], got[k], nearValue));
      parts.rest = !changed.length;
      if (changed.length) notes.push(`changed: ${changed.join(', ')}`);
    }
    const ids = new Set(Object.keys(target.derived ?? {}));
    const compare = (read, eq, [a, b] = [target, doc], at = [{}, ...task.inputs]) => at.every((given) => {
      const [want, got] = [read(a, given), read(b, given)];
      if (eq(want, got)) return true;
      notes.push(`at ${JSON.stringify(given)}: expected ${JSON.stringify(want)}, got ${JSON.stringify(got)}`.slice(0, 1200));
      return false;
    });
    parts.bounds = compare((d, given) => bounds(tools, d, given), sameMm);
    parts.solids = compare(solidsOf, sameSolids);
    const read = (d, given) => ({ ...values(tools, d, given, ids), keys: keys(tools, canonical, target, d, given) });
    const sameValues = (a, b) => same(a, b, nearValue);
    const stepless = (d) => ({ ...d, inputs: Object.fromEntries(Object.entries(d.inputs).map(([id, { step: _, ...input }]) => [id, input])) });
    parts.values = compare(read, sameValues) && (!between.length || compare(read, sameValues, [target, doc].map(stepless), between));

    const hidden = tools.param_edit({ doc, ops: [{ op: 'add', path: '/flex', value: task.cases }], check: false });
    const run = tools.param_cases({ doc: hidden.doc });
    parts.cases = run.ok && run.summary.cases === task.cases.length;
    for (const c of run.cases?.filter((x) => !x.pass) ?? []) notes.push(`hidden case ${c.index}: ${c.mismatches?.join(', ')}`);
    const mine = tools.param_cases({ doc });
    own = mine.summary;
    if (task.own) {
      const { given, more } = task.own;
      const lost = given.filter((c) => !doc.flex?.some((d) => same(inSi(c), inSi(d), nearValue)));
      parts.own = mine.ok && !lost.length && distinct(doc.flex) >= given.length + more;
      for (const c of lost) notes.push(`flex case not kept: ${JSON.stringify(c)}`);
    }
  } catch (e) {
    notes.push(`the tools stopped: ${e.message}`);
    return { pass: false, parts, notes };
  }
  return { pass: Object.values(parts).every(Boolean), parts, notes, own };
}
