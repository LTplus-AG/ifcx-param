/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Scores a reply by what the tools say about it (docs/authoring-plan.md, Corpus, skill and evals).
// Messages and hints are never read: a verdict rests on codes, field paths and numbers.
import { isDeepStrictEqual } from 'node:util';

import { isObject } from '../npm/tools/document.js';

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

/** The bounds of each representation and envelope, and with `each` of every op that
 * gives a solid on its own, in order, or what stopped the evaluation. */
function bounds(tools, doc, values, { each }) {
  const r = tools.param_preview({ doc, values });
  if (!r.ok) return { failed: failures(r) };
  const of = (list, key) => Object.fromEntries(list.map((e) => [e[key], e.bounds && { min: e.bounds.min, max: e.bounds.max }]));
  const alone = !each ? [] : doc.representations.flatMap((entry, at) => entry.ops.map((op) => {
    const one = tools.param_preview({ doc: { ...doc, representations: [{ ...entry, ops: [op] }] }, values });
    const b = one.representations?.[0]?.bounds;
    return b ? [{ entry: at, min: b.min, max: b.max }] : [];
  }).flat());
  return { representations: of(r.representations, 'key'), envelopes: of(r.envelopes, 'id'), alone };
}

/** The values a person reads off an instance, and the parts its solids belong to. Of the derived
 * values only those in `ids` count: a reply may keep or add helpers. */
function values(tools, doc, given, { ids }) {
  // The tools do not return the `ifc` attributes, so each is read as a property too.
  const ifc = Object.entries(doc.ifc ?? {}).flatMap(([scope, attributes]) => (
    Object.entries(attributes).map(([name, expr]) => [`org.example::prop::${scope}_${name}`, expr])));
  const r = tools.param_flex({ doc: { ...doc, properties: { ...doc.properties, ...Object.fromEntries(ifc) } }, values: given });
  if (!r.ok) return { failed: failures(r) };
  const { checks, properties, ports = {} } = r;
  const derived = Object.fromEntries(Object.entries(r.derived).filter(([id]) => ids.has(id)));
  const parts = tools.param_preview({ doc, values: given }).representations?.flatMap((e) => e.partition.map(({ name, material, records }) => ({ name, material, records })));
  return { derived, checks, properties, ports, parts };
}

/** What names the product and its origin: id, version, class and anchors, in canonical form. */
function identity(tools, doc) {
  const { id, version, class: ifcClass, interface: face } = JSON.parse(tools.param_print({ doc, form: 'canonical' }).doc);
  return { id, version, ifcClass, anchors: face?.anchors };
}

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
 * - `identity`: id, version, class and anchors are the target's.
 * - `bounds`: `param_preview` gives the target's bounds at the defaults and at `task.inputs`, or
 *   fails with the same code where the target fails. Where `task.each` is set, every op of the
 *   representations that gives a solid is compared on its own too, in order.
 * - `cases`: the hidden `task.cases` pass in place of the document's own.
 * - `values`, where `task.values` is set: checks, properties, IFC attributes, ports, parts and the derived values
 *   the target declares are the target's at the same inputs.
 * - `own`, where `task.own` is set: the document still holds the cases `own.given` and at least
 *   `own.more` others, and all of them pass.
 *
 * The result's `own` counts the document's own cases for every task.
 */
export function score(tools, task, reply) {
  const parts = {};
  const notes = [];
  if (task.finding) parts.finding = findingMatches(reply, task.finding);
  if (!task.target) return { pass: parts.finding, parts, notes };

  Object.assign(parts, { check: false, identity: false, bounds: false, cases: false, ...(task.values && { values: false }), ...(task.own && { own: false }) });
  const doc = parsed(task.finding ? reply?.doc : reply);
  if (!doc) return { pass: false, parts, notes: ['the reply holds no document'] };
  let own;
  try {
    const checked = tools.param_check({ doc });
    parts.check = checked.ok;
    if (!checked.ok) return { pass: false, parts, notes: [`param_check: ${failures(checked).join(', ') || 'refused'}`] };

    parts.identity = isDeepStrictEqual(identity(tools, task.target), identity(tools, doc));
    const how = { each: task.each, ids: new Set(Object.keys(task.target.derived ?? {})) };
    const compare = (read, near) => [{}, ...task.inputs].every((given) => {
      const [want, got] = [read(tools, task.target, given, how), read(tools, doc, given, how)];
      if (same(want, got, near)) return true;
      notes.push(`at ${JSON.stringify(given)}: expected ${JSON.stringify(want)}, got ${JSON.stringify(got)}`.slice(0, 1200));
      return false;
    });
    parts.bounds = compare(bounds, nearMm);
    if (task.values) parts.values = compare(values, nearValue);

    const hidden = tools.param_edit({ doc, ops: [{ op: 'add', path: '/flex', value: task.cases }], check: false });
    const run = tools.param_cases({ doc: hidden.doc });
    parts.cases = run.ok && run.summary.cases === task.cases.length;
    for (const c of run.cases?.filter((x) => !x.pass) ?? []) notes.push(`hidden case ${c.index}: ${c.mismatches?.join(', ')}`);
    const mine = tools.param_cases({ doc });
    own = mine.summary;
    if (task.own) {
      const { given, more } = task.own;
      parts.own = mine.ok && own.cases >= given.length + more
        && given.every((c) => doc.flex.some((d) => isDeepStrictEqual(c, d)));
    }
  } catch (e) {
    notes.push(`the tools stopped: ${e.message}`);
    return { pass: false, parts, notes };
  }
  return { pass: Object.values(parts).every(Boolean), parts, notes, own };
}
