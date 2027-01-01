/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The scorer on right answers and on wrong ones, and the seeds and hidden cases it uses. No model.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import * as evaluator from '../../npm/index.js';
import { registry } from '../../npm/pkg/tool-data.js';
import { errorKind, isLimit, isOwn, readSession } from '../claude.mjs';
import { failures, findingMatches, parseReply, score, scorer } from '../score.mjs';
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
  class: 'IfcDiscreteAccessory', manufacturer: 'Example Hardware Ltd',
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
  assert.deepEqual(fails((d) => { d.inputs.projection.default = mm(66); }), ['inputs', 'bounds', 'solids']);
  // Right at the defaults only.
  assert.deepEqual(fails((d) => { ops(d)[2].y[1] = '= 120 mm'; }), ['bounds', 'solids']);
  assert.deepEqual(fails((d) => { ops(d)[0].x = ['= -26 mm', '= 26 mm']; }), ['bounds', 'solids']);
  // No range, and one a little too wide: the bounds and the cases both see it.
  assert.deepEqual(fails((d) => { delete d.inputs.projection.range; }), ['inputs', 'bounds', 'solids', 'values', 'cases']);
  assert.deepEqual(fails((d) => { d.inputs.projection.range[1] = mm(101); }), ['inputs', 'bounds', 'solids', 'values', 'cases']);
  // Another id for an input.
  assert.deepEqual(fails((d) => { d.inputs.steel = d.inputs.material; delete d.inputs.material; for (const op of ops(d)) op.material = '= steel'; }), ['inputs', 'bounds', 'solids', 'values', 'cases']);
  // A millimetre lost to a unit.
  assert.deepEqual(fails((d) => { ops(d)[0].z[1] = '= 1 mm'; ops(d)[2].z[1] = '= projection + 0.001 mm'; }), ['bounds', 'solids']);
  // What the outer bounds hide: a missing neck, a thinner rose.
  assert.deepEqual(fails((d) => { ops(d).splice(1, 1); }), ['solids', 'values']);
  assert.deepEqual(fails((d) => { ops(d)[0].z[1] = '= 9 mm'; }), ['solids']);
  assert.deepEqual(fails((d) => { for (const op of ops(d)) delete op.material; }), ['values']);
  // Another product.
  for (const change of [(d) => { d.id = 'example.org/x/y'; }, (d) => { d.version = '9.9.9'; }, (d) => { d.class = 'IfcWall'; }, (d) => { delete d.manufacturer; }, (d) => { d.manufacturer = 'Other Ltd'; }]) {
    assert.deepEqual(fails(change), ['identity']);
  }
  assert.deepEqual(fails((d) => { delete d.interface; }), ['values']);
  // Not clean, not covered, no document.
  for (const change of [(d) => { ops(d)[0].x[0] = '= -haf'; }, (d) => { ops(d)[0].op = 'loft'; }, (d) => { ops(d).push({ id: 'cut', op: 'difference', of: ['rose', 'neck'] }); }]) {
    assert.ok(fails(change).includes('check'));
  }
  for (const reply of [undefined, [], {}, 7, '']) assert.deepEqual(failed(score(scoring, lever, reply)), ['check', 'identity', 'inputs', 'bounds', 'solids', 'values', 'cases']);
});

test('an input is compared by what it accepts, not by its spelling', () => {
  const of = (change) => score(scoring, lever, edited((d) => change(d.inputs)));
  for (const change of [
    (i) => { i.projection.step = mm(5); },
    (i) => { i.leverLength.range = [mm(50), mm(500)]; },
    (i) => { i.roseDiameter.range = [mm(10), mm(100)]; },
    (i) => { i.roseDiameter.allowed = [mm(12), mm(52), mm(60)]; },
    (i) => { i.finish = { type: 'string', default: 'matt' }; },
    (i) => { i.projection.range[1] = mm('100.05'); },
    (i) => { i.leverLength.optional = true; },
  ]) assert.deepEqual(failed(of(change)), ['inputs']);
  const r = of((i) => {
    i.projection = { type: 'length', default: { q: '0.0650', u: 'm' }, range: [{ q: '4', u: 'cm' }, { q: '0.1', u: 'm' }], optional: false, label: { en: 'Projection' } };
  });
  assert.deepEqual([r.pass, r.notes], [true, []]);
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
  assert.deepEqual(failed(score(scoring, feature, { ...feature.target, flex: Array(5).fill({ values: {}, expect: {} }) })), ['own']);
  const fails = (change) => { const doc = withCase(feature.target); change(doc); return failed(score(scoring, feature, doc)); };
  assert.deepEqual(fails((d) => { d.derived.hasUpstand.expr = '= width >= 700 mm'; }), ['bounds', 'solids', 'values', 'cases']);
  assert.deepEqual(fails((d) => { delete d.representations[0].ops[2].when; }), ['bounds', 'solids', 'values']);
  assert.deepEqual(fails((d) => { d.interface.envelopes.installation.z[1] = '= upstandHeight'; }), ['rest', 'bounds']);
  assert.deepEqual(fails((d) => { delete d.checks.wasteFits; }), ['rest', 'values', 'cases', 'own']);
  // Between two steps of the width, and a range a little too wide.
  assert.deepEqual(fails((d) => { d.derived.hasUpstand.expr = '= width > 705 mm'; }), ['values']);
  assert.deepEqual(fails((d) => { d.inputs.upstandHeight.range[1] = mm(205); }), ['inputs']);
  // Something else changed.
  assert.deepEqual(fails((d) => { delete d.inputs.bowlHeight.range; }), ['inputs', 'rest']);
  assert.deepEqual(fails((d) => { d.manufacturer = 'Other Ltd'; }), ['identity', 'rest']);
  for (const change of [
    (d) => { d.inputs.width.label.en = 'Breadth'; }, (d) => { delete d.inputs.depth.ui; }, (d) => { d.licence = 'MIT'; },
    (d) => { d.checks.wasteFits.message.en = 'Too large'; }, (d) => { d.description = { en: 'New' }; },
  ]) assert.deepEqual(fails(change), ['rest']);
  assert.ok(fails((d) => { d.representations[0].ops[2].x = ['= 0 mm', '= width']; }).includes('bounds'));
});

test('the basin feature in other words passes', () => {
  const feature = task('feature-basin-upstand');
  const doc = withCase(feature.target);
  const { ops } = doc.representations[0];
  doc.derived.limit = { type: 'length', expr: '= 70 cm' };
  doc.derived.hasUpstand = { type: 'boolean', expr: '= !(width <= limit)', label: { en: 'Has an upstand' } };
  doc.inputs.upstandHeight.label = { en: 'Upstand height' };
  doc.inputs.width.default = { q: '0.6', u: 'm' };
  const { when: _, ...solid } = ops.pop();
  ops.unshift({ id: 'ifWide', op: 'repeat', count: '= if(hasUpstand, 1, 0)', max: 1, index: 'i', body: solid });
  const r = score(scoring, feature, doc);
  assert.deepEqual([r.pass, r.notes], [true, []]);
});

test('every registry code is seeded or has a reason not to be', () => {
  const listed = [...seeds.map((s) => s.code), ...Object.values(UNSEEDED).flat()];
  assert.deepEqual(listed.toSorted(), Object.keys(registry).sort());
});

for (const { code, path, flexPath, doc } of seeds) {
  test(`the seed of ${code} raises it, and its target is right`, () => {
    const seed = task(`repair-${code}`);
    const places = (list) => list.map(({ diagnostic: d }) => [d.code, d.path ?? d.attribute]);
    const checked = places(tools.param_check({ doc }).diagnostics ?? []);
    const entries = [
      ...(flexPath ? [] : checked), ...places([...(tools.param_preview({ doc }).diagnostics ?? []),
      ...(tools.param_cases({ doc }).cases ?? []).flatMap((c) => c.diagnostics ?? [])]),
    ];
    assert.ok(entries.length);
    // One error, at one place.
    for (const entry of entries) assert.deepEqual(entry, [code, path]);
    if (flexPath) assert.deepEqual(checked, [[code, flexPath]]);

    const reply = { code, ...(path && { path }), doc: seed.target };
    const right = score(scoring, seed, reply);
    assert.deepEqual([right.pass, right.notes], [true, []]);
    // The path either tool gives is right, another place in the flex cases or none is not.
    if (flexPath) {
      assert.equal(score(scoring, seed, { ...reply, path: flexPath }).pass, true);
      for (const wrong of [flexPath.replace('0', '1'), `${flexPath}x`, '#/flex/0/values', '#/flex/0', undefined]) assert.deepEqual(failed(score(scoring, seed, { ...reply, path: wrong })), ['finding']);
    }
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

/** The score of the target of `repair-<code>` after `change`. */
const repaired = (code, change) => {
  const t = task(`repair-${code}`);
  const doc = structuredClone(t.target);
  change(doc, doc.representations[0]?.ops);
  return score(scoring, t, { ...t.finding, doc });
};

test('a repair that misses what the prompt states is wrong', () => {
  const fails = (code, change) => failed(repaired(code, change));
  assert.deepEqual(fails('step', (d) => { d.inputs.width.step = mm(25); }), ['inputs']);
  assert.deepEqual(fails('allowed', (d) => { d.inputs.width.allowed.push(mm(800)); }), ['inputs']);
  assert.deepEqual(fails('range', (d) => { d.inputs.depth.range = [mm(195), mm(505)]; }), ['inputs']);
  assert.deepEqual(fails('partMaterial', (d, ops) => { d.inputs.other = d.inputs.material; ops[1].values.material = '= other'; }), ['inputs']);
  assert.deepEqual(fails('meshUnresolved', (d, ops) => { ops[0].digest = d.inputs.model.default; }), ['bounds', 'solids', 'values']);
  assert.deepEqual(fails('polygon', (_, ops) => { ops[0].at = { origin: ['= 100 mm', '= 100 mm', '= 0 mm'], axis: [0, 0, 1], refDirection: [-1, 0, 0] }; }), ['solids']);
  for (const code of ['duplicateKey', 'malformedKey']) {
    assert.deepEqual(fails(code, (_, ops) => { delete ops[0].key; }), ['values']);
    assert.deepEqual(fails(code, (_, ops) => { ops[0].key = '= concat("h", format(i, "0"))'; }), ['values']);
  }
});

test('a repair may leave an input alone, spell a key otherwise and order a list otherwise', () => {
  const passes = (code, change) => {
    const r = repaired(code, change);
    assert.deepEqual([r.pass, r.notes], [true, []], code);
  };
  passes('revolveAngle', (d, ops) => { d.inputs.turns.default = 2; ops[0].angle = '= 360 deg'; });
  passes('allowed', (d) => { d.inputs.width.allowed = [mm(900), { q: '75', u: 'cm' }, mm(600)]; });
  passes('duplicateKey', (_, ops) => { ops[0].index = 'n'; ops[0].body.x = ['= n * 100 mm', '= n * 100 mm + 10 mm']; ops[0].key = '= concat("ho", concat("ok", format(n, "0")))'; });
});

test('a prism is the same from any corner, either way round and from either end', () => {
  for (const change of [
    ({ profile }) => { profile.points.push(profile.points.shift()); },
    ({ profile }) => { profile.points.reverse(); },
    ({ profile }) => { profile.points.splice(1, 0, ['= 50 mm', '= 0 mm']); },
    // From the far end, with y turned round.
    (op) => { op.at = { origin: ['= 0 mm', '= 0 mm', '= 40 mm'], axis: [0, 0, -1], refDirection: [1, 0, 0] }; op.profile.points = op.profile.points.map(([x, y]) => [x, y.replace('= ', '= -')]); },
  ]) {
    const r = repaired('polygon', (_, [op]) => change(op));
    assert.deepEqual([r.pass, r.notes], [true, []]);
  }
  const square = { op: 'polygon', points: [['= half', '= half'], ['= half', '= -half'], ['= -half', '= -half'], ['= -half', '= half']] };
  const r = score(scoring, lever, edited((d) => { d.representations[0].ops[0] = { id: 'rose', op: 'extrude', material: '= material', depth: '= 10 mm', profile: square }; }));
  assert.deepEqual([r.pass, r.notes], [true, []]);
});

test('a box leaning the other way is another solid of the same bounds', () => {
  const t = task('repair-polygon');
  const leaning = (y) => ({ ...t.target, representations: [{ identifier: 'Body', ops: [{ id: 'part', op: 'block', x: ['= -5 mm', '= 5 mm'], y: ['= -40 mm', '= 40 mm'], z: ['= 0 mm', '= 10 mm'], at: { axis: [0, 0, 1], refDirection: [1, y, 0] } }] }] });
  const of = (y) => score(scoring, { ...t, target: leaning(1) }, { ...t.finding, doc: leaning(y) });
  assert.equal(of(1).pass, true);
  assert.deepEqual(failed(of(-1)), ['solids']);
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

test('a kept flex case may write its values in another unit, but not other values', () => {
  const t = task('repair-valueType');
  const reply = (width) => { const doc = structuredClone(t.target); doc.flex[0].values.width = width; return score(scoring, t, { ...t.finding, doc }); };
  for (const width of [{ q: '70', u: 'cm' }, { q: '0.7', u: 'm' }, { q: '700.0', u: 'mm' }]) assert.equal(reply(width).pass, true, JSON.stringify(width));
  const other = reply({ q: '710', u: 'mm' });
  assert.deepEqual(failed(other), ['own']);
  assert.match(other.notes.join(), /flex case not kept/);
});

test('an error of the service is not an answer of the agent', () => {
  const end = (e) => readSession([{ type: 'result', is_error: true, usage: {}, ...e }]);
  assert.equal(end({ result: '', subtype: 'error_during_execution' }).error, 'error_during_execution');
  assert.ok(isLimit(end({ errors: ['429 rate limit'] }).error));
  assert.equal(isOwn(end({ result: '401 sign-in expired' }), true), false);
  assert.equal(isOwn(end({ result: 'response exceeded the 32000 output token maximum' }), true), true);
  // A file holds the kind of an error: its text may name the account or a local path.
  const kind = (result, more) => errorKind({ ...end({ result }), ...more });
  assert.deepEqual([kind('429 rate limit of person@example.com'), kind('401 for /home/someone'), kind('over the output token maximum'), kind('', { timedOut: true })],
    ['a usage limit', 'a service error', 'the answer was too long', 'its time ran out']);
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
    if (t.finding.flexPath) {
      assert.equal(tools.param_check({ doc: t.doc }).diagnostics[0].diagnostic.path, t.finding.flexPath);
      assert.equal(findingMatches({ code: t.finding.code, path: t.finding.flexPath }, t.finding), true);
    }
    for (const wrong of [undefined, {}, { ...t.finding, code: 'range' }, { ...t.finding, path: '#/x' }, { message: 'the width' }]) {
      if (!t.finding.check || wrong?.check === undefined) assert.equal(score(scoring, t, wrong).pass, false);
    }
  }
  assert.equal(findingMatches({ check: '#/checks/gapOpen' }, { check: '#/checks/widthListed' }), false);
  assert.equal(findingMatches({ code: 'limitRecords', path: null }, { code: 'limitRecords', path: undefined }), true);
  assert.equal(findingMatches({ code: 'load' }, { code: 'load', path: '#/derived/half/expr' }), false);
  assert.equal(findingMatches({ code: 'limitRecords', path: '#' }, { code: 'limitRecords', path: undefined }), false);
});

test('a failed check is listed by its id, also when it has the code of an error', () => {
  const of = (...diagnostics) => failures({ diagnostics: diagnostics.map((diagnostic) => ({ diagnostic })) });
  const code = 'divisionByZero';
  assert.deepEqual(of({ check: '#/checks/b' }, { check: '#/checks/a', code }, { code: 'range' }), ['#/checks/a', '#/checks/b', 'range']);
  assert.deepEqual(of({ check: '#/checks/a', code }), of({ check: '#/checks/a' }));
  assert.notDeepEqual(of({ check: '#/checks/a', code }), of({ check: '#/checks/b', code }));
});

test('a reply is its last fenced block, or all of it', () => {
  assert.deepEqual(parseReply('a\n```json\n{"a": 1}\n```\nb\n```json\n{"a": 2}\n```\n'), { a: 2 });
  assert.deepEqual(parseReply('{"a": 3}'), { a: 3 });
  for (const text of ['', 'none', '```json\n{"a": \n```', '```json\n[1]\n```']) assert.equal(parseReply(text), undefined);
});

// The run reaches the sandbox, which only Linux has.
const linuxOnly = { skip: process.platform !== 'linux' && 'a run of the evals needs Linux with bubblewrap' };

test('a run on another system than Linux stops at once: exit 2, the reason, nothing written', () => {
  const dir = mkdtempSync(join(tmpdir(), 'ifcx-eval-test-'));
  try {
    const out = join(dir, 'out.json');
    const darwin = "data:text/javascript,Object.defineProperty(process, 'platform', { value: 'darwin' })";
    // No program on the path: the run stops before it looks for the CLI.
    const r = spawnSync(process.execPath, ['--import', darwin, fileURLToPath(new URL('../run.mjs', import.meta.url)), '--out', out], {
      env: { ...process.env, PATH: dir }, encoding: 'utf8',
    });
    assert.equal(r.status, 2, r.stderr);
    assert.match(r.stderr, /needs Linux with bubblewrap, and this is darwin/);
    assert.deepEqual(readdirSync(dir), []);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('a session that cannot start stops the run: exit 1, the results kept, no local path in them', linuxOnly, () => {
  const home = mkdtempSync(join(tmpdir(), 'ifcx-eval-test-'));
  try {
    // A node in the home folder, a CLI that only knows its version, and a bubblewrap that fails.
    const bin = join(home, 'bin');
    mkdirSync(bin);
    const program = (name, text) => writeFileSync(join(bin, name), `#!/bin/sh\n${text}\n`, { mode: 0o755 });
    program('node', 'exit 1');
    program('claude', 'echo 0.0.0');
    program('bwrap', `printf '%s\\n' "$@" > '${home}/args'; echo 'bwrap: cannot open ${home}/secret' >&2; exit 1`);
    const out = join(home, 'out.json');
    const r = spawnSync(process.execPath, [fileURLToPath(new URL('../run.mjs', import.meta.url)), '--out', out, '--tasks', 'explain-', '--parallel', '1'], {
      env: { ...process.env, HOME: home, CLAUDE_CONFIG_DIR: '', PATH: `${bin}:${process.env.PATH}` }, encoding: 'utf8',
    });
    assert.equal(r.status, 1, r.stderr);
    assert.ok(r.stderr.includes(`cannot open ${home}/secret`));
    const text = readFileSync(out, 'utf8');
    assert.ok(!text.includes(home) && !text.includes('bwrap'));
    const { stopped, notRun, results } = JSON.parse(text);
    assert.deepEqual([stopped, notRun.length, results], ['explain-check could not be run', 3, []]);
    // Nothing mounted is the home folder or holds it.
    const args = readFileSync(join(home, 'args'), 'utf8').split('\n');
    const mounted = args.filter((_, i) => /^--(ro-)?bind$/.test(args[i - 1]));
    assert.ok(mounted.includes(join(bin, 'node')));
    assert.deepEqual(mounted.filter((m) => `${home}/`.startsWith(`${m}/`)), []);
  } finally {
    rmSync(home, { recursive: true, force: true });
  }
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
