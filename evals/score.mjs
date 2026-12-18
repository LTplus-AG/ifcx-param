/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Scores a reply by what the tools say about it (docs/authoring-plan.md, Corpus, skill and evals).
// Messages and hints are never read: a verdict rests on codes, field paths and numbers.
import { isDeepStrictEqual } from 'node:util';

import { bounds as boundsOf } from '../npm/tools/bounds.js';
import { Bundle, child, isObject, tokens } from '../npm/tools/document.js';
import { createTools } from '../npm/tools/index.js';

/** What `score` asks: the tools by name, over `bundle`, and `solids`. */
export function scorer(evaluator, bundle) {
  const files = new Bundle(evaluator, bundle);
  return {
    tools: Object.fromEntries(createTools(evaluator, { bundle }).map((t) => [t.name, t.call])),
    solids: (doc, values) => solids(files, doc, values),
  };
}

/** What a record is besides its place: a box by its sizes in mm, whether a `block` or a rectangle
 * extruded. */
function shape({ block, record, depth, angle, profile, digest }) {
  const box = block ? Object.values(block).map(([a, b]) => b - a) : record === 'extrude' && profile.profile === 'rectangle' && [profile.x, profile.y, depth];
  if (box) return { box: box.map((v) => v * 1000).sort((a, b) => a - b) };
  return JSON.parse(JSON.stringify({ record, depth, angle, profile, digest }));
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
    return { key, id: site || tokens(pointer).reduce(child, doc).id, shape: shape(r), min, max };
  })).sort((a, b) => a.id.localeCompare(b.id) || [...a.min, ...a.max].map((v, i) => v - [...b.min, ...b.max][i]).find((d) => d) || 0);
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
const nearValue = (a, b) => a === b || Math.abs(a - b) <= RELATIVE * Math.max(Math.abs(a), Math.abs(b));

/** What failed, by code, or by check where a check failed, in a fixed order. */
const failures = ({ diagnostics = [], unsupported = [] }) => (
  [...new Set([...diagnostics, ...unsupported].map((e) => e.diagnostic.code ?? e.diagnostic.check))].sort());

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

const identity = ({ id, version, class: ifcClass }, form) => [id, version, ifcClass, form];

/** How many of `cases` differ from each other. */
const distinct = (cases = []) => cases.filter((c, i) => cases.findIndex((d) => isDeepStrictEqual(c, d)) === i).length;

/** Whether the finding names the expected code and place, or the failed check. */
export function findingMatches(reply, expected) {
  if (!isObject(reply)) return false;
  return expected.check !== undefined
    ? reply.check === expected.check
    : reply.code === expected.code && (reply.path ?? undefined) === expected.path;
}

/**
 * The score of `reply`, the parsed object of a task: `{pass, parts, notes}`. `parts` holds one
 * boolean for each rule the task has:
 *
 * - `finding`: the reply names `task.finding`.
 * - `check`: `param_check` is clean.
 * - `identity`: id, version and class are the target's, and the form is `task.form` where that is set.
 * - `bounds`: `param_preview` gives the target's bounds at the defaults and at `task.inputs`, or
 *   fails with the same code where the target fails.
 * - `solids`: at the same inputs, each solid has the op id, shape and bounds of one of the target's.
 * - `values`: at the same inputs, checks, properties, IFC attributes, anchors, ports, parts and the
 *   derived values the target declares are the target's.
 * - `cases`: the hidden `task.cases` pass in place of the document's own.
 * - `own`, where `task.own` is set: the document still holds the cases `own.given` and at least
 *   `own.more` others, and all of them pass.
 *
 * The result's `own` counts the document's own cases for every task.
 */
export function score({ tools, solids: solidsOf }, task, reply) {
  const parts = {};
  const notes = [];
  if (task.finding) parts.finding = findingMatches(reply, task.finding);
  if (!task.target) return { pass: parts.finding, parts, notes };

  Object.assign(parts, { check: false, identity: false, bounds: false, solids: false, values: false, cases: false, ...(task.own && { own: false }) });
  const doc = parsed(task.finding ? reply?.doc : reply);
  if (!doc) return { pass: false, parts, notes: ['the reply holds no document'] };
  let own;
  try {
    const checked = tools.param_check({ doc });
    parts.check = checked.ok;
    if (!checked.ok) return { pass: false, parts, notes: [`param_check: ${failures(checked).join(', ') || 'refused'}`] };

    parts.identity = isDeepStrictEqual(identity(task.target, task.form), identity(doc, task.form && doc.form));
    const ids = new Set(Object.keys(task.target.derived ?? {}));
    const compare = (read, near) => [{}, ...task.inputs].every((given) => {
      const [want, got] = [read(task.target, given), read(doc, given)];
      if (same(want, got, near)) return true;
      notes.push(`at ${JSON.stringify(given)}: expected ${JSON.stringify(want)}, got ${JSON.stringify(got)}`.slice(0, 1200));
      return false;
    });
    parts.bounds = compare((d, given) => bounds(tools, d, given), nearMm);
    parts.solids = compare(solidsOf, nearMm);
    parts.values = compare((d, given) => values(tools, d, given, ids), nearValue);

    const hidden = tools.param_edit({ doc, ops: [{ op: 'add', path: '/flex', value: task.cases }], check: false });
    const run = tools.param_cases({ doc: hidden.doc });
    parts.cases = run.ok && run.summary.cases === task.cases.length;
    for (const c of run.cases?.filter((x) => !x.pass) ?? []) notes.push(`hidden case ${c.index}: ${c.mismatches?.join(', ')}`);
    const mine = tools.param_cases({ doc });
    own = mine.summary;
    if (task.own) {
      const { given, more } = task.own;
      parts.own = mine.ok && distinct(doc.flex) >= given.length + more
        && given.every((c) => doc.flex.some((d) => isDeepStrictEqual(c, d)));
    }
  } catch (e) {
    notes.push(`the tools stopped: ${e.message}`);
    return { pass: false, parts, notes };
  }
  return { pass: Object.values(parts).every(Boolean), parts, notes, own };
}
