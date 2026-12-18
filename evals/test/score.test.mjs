/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The scorer on right answers and on wrong ones, and the seeds and hidden cases it uses. No model.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import * as evaluator from '../../npm/index.js';
import { registry } from '../../npm/pkg/tool-data.js';
import { isLimit, isOwn, readSession } from '../claude.mjs';
import { findingMatches, parseReply, score, scorer } from '../score.mjs';
import { UNSEEDED, buildSeeds } from '../seeds.mjs';
import { buildTasks } from '../tasks.mjs';

evaluator.initSync(readFileSync(new URL('../../npm/pkg/ifcx_param_wasm_bg.wasm', import.meta.url)));
const { tasks, bundle } = buildTasks(evaluator);
const scoring = scorer(evaluator, bundle);
const { tools } = scoring;
const task = (id) => tasks.find((t) => t.id === id);
const { seeds } = buildSeeds(evaluator);
const mm = (q) => ({ q: String(q), u: 'mm' });

const lever = task('author-lever-handle');
/** The lever handle as another author would write it, not the stored target. */
const handle = () => ({
  form: 'source', kind: 'definition', language: 'ifcx-param/1.0', id: 'example.org/hardware/lever-handle', version: '1.0.0',
  class: 'IfcDiscreteAccessory',
  inputs: {
    projection: { type: 'length', default: mm(65), range: [mm(40), mm(100)] },
    leverLength: { type: 'length', default: mm(120) },
    roseDiameter: { type: 'length', default: mm(52) },
    material: { type: 'material', default: { uri: 'https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/STEEL' } },
  },
  derived: { half: { type: 'length', expr: '= 0.5 * roseDiameter' } },
  interface: { anchors: { spindle: { point: ['= 0 mm', '= 0 m', '= 0 cm'] } } },
  representations: [{ identifier: 'Body', ops: [
    { id: 'rose', op: 'block', material: '= material', x: ['= -half', '= half'], y: ['= -half', '= half'], z: ['= 0 mm', '= 1 cm'] },
    { id: 'neck', op: 'block', material: '= material', x: ['= -8 mm', '= 8 mm'], y: ['= -8 mm', '= 8 mm'], z: ['= 1 cm', '= projection - 2 cm'] },
    { id: 'lever', op: 'block', material: '= material', x: ['= -10 mm', '= 10 mm'], y: ['= -8 mm', '= leverLength'], z: ['= projection - 2 cm', '= projection'] },
  ] }],
});
const edited = (change) => { const doc = handle(); change(doc); return doc; };
const failed = ({ pass, parts }) => {
  assert.equal(pass, false);
  return Object.keys(parts).filter((k) => !parts[k]);
};

test('a right definition passes, however it is written', () => {
  for (const doc of [handle(), JSON.stringify(handle())]) {
    const r = score(scoring, lever, doc);
    assert.deepEqual([r.pass, r.notes], [true, []]);
  }
});

test('a wrong definition fails by the rule it breaks', () => {
  const fails = (change) => failed(score(scoring, lever, edited(change)));
  const ops = (d) => d.representations[0].ops;
  // Wrong at the defaults.
  assert.deepEqual(fails((d) => { ops(d)[2].y[0] = '= -8 mm'; ops(d)[0].y = ['= -half', '= 200 mm']; }), ['bounds', 'solids']);
  assert.deepEqual(fails((d) => { d.inputs.projection.default = mm(66); }), ['bounds', 'solids']);
  // Right at the defaults only.
  assert.deepEqual(fails((d) => { ops(d)[2].y[1] = '= 120 mm'; }), ['bounds', 'solids']);
  assert.deepEqual(fails((d) => { ops(d)[0].x = ['= -26 mm', '= 26 mm']; }), ['bounds', 'solids']);
  // No range, and one a little too wide: the bounds and the cases both see it.
  assert.deepEqual(fails((d) => { delete d.inputs.projection.range; }), ['bounds', 'solids', 'values', 'cases']);
  assert.deepEqual(fails((d) => { d.inputs.projection.range[1] = mm(101); }), ['bounds', 'solids', 'values', 'cases']);
  // Another id for an input.
  assert.deepEqual(fails((d) => { d.inputs.steel = d.inputs.material; delete d.inputs.material; for (const op of ops(d)) op.material = '= steel'; }), ['bounds', 'solids', 'values', 'cases']);
  // A millimetre lost to a unit.
  assert.deepEqual(fails((d) => { ops(d)[0].z[1] = '= 1 mm'; ops(d)[2].z[1] = '= projection + 0.001 mm'; }), ['bounds', 'solids']);
  // What the outer bounds hide: a missing neck, a thinner rose.
  assert.deepEqual(fails((d) => { ops(d).splice(1, 1); }), ['solids', 'values']);
  assert.deepEqual(fails((d) => { ops(d)[0].z[1] = '= 9 mm'; }), ['solids']);
  assert.deepEqual(fails((d) => { for (const op of ops(d)) delete op.material; }), ['values']);
  // Another product.
  for (const change of [(d) => { d.id = 'example.org/x/y'; }, (d) => { d.version = '9.9.9'; }, (d) => { d.class = 'IfcWall'; }]) {
    assert.deepEqual(fails(change), ['identity']);
  }
  assert.deepEqual(fails((d) => { delete d.interface; }), ['values']);
  // Not clean, not covered, no document.
  for (const change of [(d) => { ops(d)[0].x[0] = '= -haf'; }, (d) => { ops(d)[0].op = 'loft'; }, (d) => { ops(d).push({ id: 'cut', op: 'difference', of: ['rose', 'neck'] }); }]) {
    assert.ok(fails(change).includes('check'));
  }
  for (const reply of [undefined, [], {}, 7, '']) assert.deepEqual(failed(score(scoring, lever, reply)), ['check', 'identity', 'bounds', 'solids', 'values', 'cases']);
});

test('the cases an agent writes are reported and do not count', () => {
  const r = score(scoring, lever, edited((d) => { d.flex = [{ values: {}, expect: { derived: { half: mm(1) } } }]; }));
  assert.deepEqual([r.pass, r.own], [true, { cases: 1, passed: 0, failed: 1, pending: 0 }]);
});

const withCase = (doc) => ({ ...structuredClone(doc), flex: [...doc.flex, { values: { width: mm(710) }, expect: {} }] });

test('the basin feature: the target passes and near misses fail', () => {
  const feature = task('feature-basin-upstand');
  assert.equal(score(scoring, feature, withCase(feature.target)).pass, true);
  assert.deepEqual(failed(score(scoring, feature, feature.target)), ['own']);
  assert.deepEqual(failed(score(scoring, feature, { ...feature.target, flex: Array(4).fill({ values: {}, expect: {} }) })), ['own']);
  const fails = (change) => { const doc = withCase(feature.target); change(doc); return failed(score(scoring, feature, doc)); };
  assert.deepEqual(fails((d) => { d.derived.hasUpstand.expr = '= width >= 700 mm'; }), ['bounds', 'solids', 'values', 'cases']);
  assert.deepEqual(fails((d) => { delete d.representations[0].ops[2].when; }), ['bounds', 'solids', 'values']);
  assert.deepEqual(fails((d) => { d.interface.envelopes.installation.z[1] = '= upstandHeight'; }), ['bounds']);
  assert.deepEqual(fails((d) => { delete d.checks.wasteFits; }), ['values', 'cases', 'own']);
  assert.ok(fails((d) => { d.representations[0].ops[2].x = ['= 0 mm', '= width']; }).includes('bounds'));
});

test('every registry code is seeded or has a reason not to be', () => {
  const listed = [...seeds.map((s) => s.code), ...Object.values(UNSEEDED).flat()];
  assert.deepEqual(listed.toSorted(), Object.keys(registry).sort());
});

for (const { code, path, doc } of seeds) {
  test(`the seed of ${code} raises it, and its target is right`, () => {
    const seed = task(`repair-${code}`);
    const entries = [
      ...(tools.param_check({ doc }).diagnostics ?? []), ...(tools.param_preview({ doc }).diagnostics ?? []),
      ...(tools.param_cases({ doc }).cases ?? []).flatMap((c) => c.diagnostics ?? []),
    ].map((e) => e.diagnostic);
    assert.ok(entries.length);
    // One error, at one place.
    for (const d of entries) assert.deepEqual([d.code, d.path ?? d.attribute], [code, path]);

    const reply = { code, ...(path && { path }), doc: seed.target };
    const right = score(scoring, seed, reply);
    assert.deepEqual([right.pass, right.notes], [true, []]);
    // Left as it was, and the finding alone wrong.
    assert.equal(score(scoring, seed, { ...reply, doc }).pass, false);
    assert.deepEqual(failed(score(scoring, seed, { ...reply, code: code === 'load' ? 'range' : 'load' })), ['finding']);
    assert.deepEqual(failed(score(scoring, seed, { ...reply, path: '#/elsewhere' })), ['finding']);
  });
}

test('a repair that silences the error without the product said is wrong', () => {
  const fails = (id, change) => { const t = task(id); const doc = structuredClone(t.target); change(doc); return failed(score(scoring, t, { ...t.finding, doc })); };
  // The failing case deleted instead of the range widened.
  const range = task('repair-range');
  const { doc } = seeds.find((s) => s.code === 'range');
  assert.deepEqual(failed(score(scoring, range, { ...range.finding, doc: { ...doc, flex: [] } })), ['bounds', 'solids', 'values', 'cases', 'own']);
  const key = task('repair-undeclaredKey');
  assert.deepEqual(failed(score(scoring, key, { ...key.finding, doc: { ...key.target, flex: [] } })), ['own']);
  assert.deepEqual(fails('repair-divisionByZero', (d) => { d.derived.pitch.expr = '= width / hooks'; }), ['values']);
  assert.deepEqual(fails('repair-ifcBound', (d) => { d.ifc.occurrence.NominalLength = '= length'; }), ['values']);
  assert.deepEqual(fails('repair-ifcEnumeration', (d) => { d.ifc.occurrence.PredefinedType = '= "FLOOR"'; }), ['values']);
  assert.deepEqual(fails('repair-nonPositiveSize', (d) => { d.representations[0].ops.pop(); }), ['bounds', 'solids', 'values']);
  assert.deepEqual(fails('repair-duplicateKey', (d) => { d.representations[0].ops[0].count = '= 1'; }), ['bounds', 'solids', 'values']);
  assert.deepEqual(fails('repair-partMaterial', (d) => { d.representations[0].ops.pop(); }), ['bounds', 'solids', 'values']);
});

test('solids are compared by op id, shape and place', () => {
  const fails = (id, change) => { const t = task(id); const doc = structuredClone(t.target); change(doc); return failed(score(scoring, t, { ...t.finding, doc })); };
  const op = (d) => d.representations[0].ops[0];
  // Each has the bounds of the target.
  assert.deepEqual(fails('repair-hollowWall', (d) => { op(d).profile.wall = '= 5 mm'; }), ['solids']);
  assert.deepEqual(fails('repair-hollowWall', (d) => { delete op(d).profile.wall; op(d).profile.op = 'circle'; }), ['solids']);
  assert.deepEqual(fails('repair-polygon', (d) => { op(d).profile.points.splice(op(d).profile.points.findIndex((p) => p.join() === '= 10 mm,= 10 mm'), 1); }), ['solids']);
  assert.deepEqual(fails('repair-meshDigest', (d) => { d.representations[0].ops = [{ id: 'part', op: 'block', x: ['= 0 mm', '= 100 mm'], y: ['= 0 mm', '= 100 mm'], z: ['= 0 mm', '= 100 mm'] }]; }), ['solids']);
  assert.deepEqual(fails('repair-interval', (d) => { op(d).id = 'other'; }), ['solids']);
});

test('a turned box, a canonical reply and a doubled case are wrong', () => {
  const turned = edited((d) => { d.representations[0].ops[1] = { id: 'neck', op: 'extrude', material: '= material', depth: '= projection - 30 mm', at: { origin: ['= 0 mm', '= 0 mm', '= 10 mm'], axis: [0, 0, 1], refDirection: [1, 1, 0] }, profile: { op: 'rectangle', origin: ['= -8 mm / sqrt(2.0)', '= -8 mm / sqrt(2.0)'], x: '= 16 mm / sqrt(2.0)', y: '= 16 mm / sqrt(2.0)' } }; });
  assert.deepEqual(failed(score(scoring, lever, turned)), ['solids']);
  assert.deepEqual(failed(score(scoring, lever, lever.target)), ['identity']);
  const feature = task('feature-basin-upstand');
  assert.deepEqual(failed(score(scoring, feature, { ...feature.target, flex: [...feature.target.flex, feature.target.flex[0]] })), ['own']);
});

test('a right answer in other words passes', () => {
  // Another order, an anchor with a label and an expression, a box as an extruded rectangle.
  const doc = edited((d) => {
    const [rose, neck, lever_] = d.representations[0].ops;
    d.representations[0].ops = [lever_, { id: 'rose', op: 'extrude', material: rose.material, depth: '= 10 mm', profile: { op: 'rectangle', origin: ['= -half', '= -half'], x: '= roseDiameter', y: '= roseDiameter' } }, neck];
    d.interface.anchors.spindle = { label: { en: 'Spindle' }, point: ['= 0 * projection', '= 0 mm', '= 0 mm'] };
  });
  const r = score(scoring, lever, doc);
  assert.deepEqual([r.pass, r.notes], [true, []]);
});

test('an error of the service is not an answer of the agent', () => {
  const end = (e) => readSession([{ type: 'result', is_error: true, usage: {}, ...e }]);
  assert.equal(end({ result: '', subtype: 'error_during_execution' }).error, 'error_during_execution');
  assert.ok(isLimit(end({ errors: ['429 rate limit'] }).error));
  assert.equal(isOwn(end({ result: '401 sign-in expired' }), true), false);
  assert.equal(isOwn(end({ result: 'response exceeded the 32000 output token maximum' }), true), true);
  const silent = { ...readSession([]), timedOut: true };
  assert.equal(isOwn(silent, true), false);
  assert.equal(isOwn({ ...silent, answered: true }, true), true);
  assert.equal(isOwn({ ...silent, answered: true }, false), false);
});

test('a repair may keep or add derived values the target does not declare', () => {
  const t = task('repair-limitString');
  const doc = structuredClone(t.target);
  doc.derived.helper = { type: 'string', expr: '= "AB"' };
  assert.ok(score(scoring, t, { ...t.finding, doc }).pass);
  doc.derived.code.expr = '= helper';
  assert.deepEqual(failed(score(scoring, t, { ...t.finding, doc })), ['values']);
  delete doc.derived.code;
  doc.properties = { ...t.target.properties, [Object.keys(t.target.properties)[0]]: t.target.derived.code.expr };
  assert.deepEqual(failed(score(scoring, t, { ...t.finding, doc })), ['values']);
});

test('an explanation is judged by code and path, or by the check', () => {
  for (const t of tasks.filter((x) => x.id.startsWith('explain-'))) {
    const [failing] = tools.param_cases({ doc: t.doc }).cases;
    assert.equal(failing.pass, false);
    assert.ok(failing.diagnostics.some(({ diagnostic: d }) => (t.finding.check ? d.check === t.finding.check : d.code === t.finding.code && d.path === t.finding.path)), t.id);
    assert.equal(failing.diagnostics.length, 1, t.id);
    assert.equal(score(scoring, t, t.finding).pass, true);
    for (const wrong of [undefined, {}, { ...t.finding, code: 'range' }, { ...t.finding, path: '#/x' }, { message: 'the width' }]) {
      if (!t.finding.check || wrong?.check === undefined) assert.equal(score(scoring, t, wrong).pass, false);
    }
  }
  assert.equal(findingMatches({ check: '#/checks/gapOpen' }, { check: '#/checks/widthListed' }), false);
  assert.equal(findingMatches({ code: 'limitRecords', path: null }, { code: 'limitRecords', path: undefined }), true);
  assert.equal(findingMatches({ code: 'limitRecords', path: '#' }, { code: 'limitRecords', path: undefined }), false);
});

test('a reply is its last fenced block, or all of it', () => {
  assert.deepEqual(parseReply('a\n```json\n{"a": 1}\n```\nb\n```json\n{"a": 2}\n```\n'), { a: 2 });
  assert.deepEqual(parseReply('{"a": 3}'), { a: 3 });
  for (const text of ['', 'none', '```json\n{"a": \n```', '```json\n[1]\n```']) assert.equal(parseReply(text), undefined);
});

test('the hidden cases agree with the target, and their bounds by hand with the preview', () => {
  const { cases } = JSON.parse(readFileSync(new URL('../hidden/lever-handle.json', import.meta.url), 'utf8'));
  for (const { values, bounds } of cases) {
    const r = tools.param_preview({ doc: lever.target, values });
    assert.equal(r.ok, bounds !== null);
    if (!bounds) continue;
    const { min, max } = r.representations[0].bounds;
    for (const [got, want] of [[min, bounds[0]], [max, bounds[1]]]) got.forEach((v, i) => assert.ok(Math.abs(v - want[i]) < 1e-9));
  }
});
