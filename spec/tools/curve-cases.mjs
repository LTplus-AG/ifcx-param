/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Hand calculations in metres. Do not derive either records or points from the implementations.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  lower, evaluator, jcs, sha, digestOf, uuidv5, ID_NS, bakedNode, bakeProfileDigest, sourcePreimage, inputsHash, CORE_SCHEMAS,
} from '../../docs/examples/tools/lib.mjs';
import { curveBudget, drawCurves } from '../../docs/examples/tools/curves.mjs';
import { verify } from '../../docs/examples/tools/verify.mjs';
import { emitInstance, emitRecords, instanceBudget, partition, bakeCurves, bakeInstanceCurves } from './emit.mjs';
import { compose, recordFrame, xformop } from './geometry.mjs';

const doc = (...representations) => ({
  form: 'source', kind: 'definition', id: 'example.org/test/curves', version: '1.0.0',
  language: 'ifcx-param/1.1', class: 'IfcDoor', inputs: {}, representations,
});
const plan = (...ops) => ({ identifier: 'FootPrint', targetView: 'PLAN_VIEW', ops });
const p = (x, y) => ['= ' + x + ' m', '= ' + y + ' m'];
const role = { style: 'frame', class: 'cut' };
const line = { id: 'edge', op: 'line', ...role, from: p(0, 0), to: p(1, 0) };
const arc = { id: 'swing', op: 'arc', style: 'door-swing', class: 'projection', center: p(0, 0), radius: '= 1 m', start: '= 0 deg', end: '= 90 deg' };
const poly = { id: 'outline', op: 'polyline', ...role, points: [p(0, 0), p(1, 0), p(1, 1)] };
const key = 'FootPrint@PLAN_VIEW'; const note = 'Annotation@ELEVATION_VIEW';
const part = (representation, ...records) => ({ representation, records, inherits: {} });
const runs = (curveVertexCounts, points) => ({ curveVertexCounts, points, type: 'linear', wrap: 'nonperiodic' });
const at = '#/representations/0/ops/0';
const bad = (id, op, member, code = 'curvePoints') => ({ id, document: doc(plan(op)), code, path: at + '/' + member });
export const curves = [
  {
    id: 'quarter-turn-in-x-one',
    document: doc(plan(arc, { op: 'mirror', plane: { x: '= 1 m' }, of: ['swing'] })),
    records: { representations: { [key]: [{ record: 'arc', path: at, frames: [{ mirror: { x: 1 } }],
      class: 'projection', style: 'door-swing', center: [0, 0], radius: 1, start: 0, end: 1.5707963267948966 }] } },
    partition: { [key + '.door-swing.projection']: part(key, 0) },
    // (2 - cos t, sin t), t from 90 to 0 in steps of 11.25 degrees, rounded once.
    baked: { [key + '.door-swing.projection']: runs([9], [
      [2, 1, 0], [1.80491, 0.980785, 0], [1.617317, 0.92388, 0], [1.44443, 0.83147, 0],
      [1.292893, 0.707107, 0], [1.16853, 0.55557, 0], [1.07612, 0.382683, 0], [1.019215, 0.19509, 0], [1, 0, 0],
    ]) },
  },
  {
    id: 'styles-and-disconnected-runs',
    document: doc(plan(line), plan({ ...poly, closed: true, at: { origin: p(2, 0) } }, { ...line, id: 'top', class: 'projection' }),
      { identifier: 'Annotation', targetView: 'ELEVATION_VIEW', ops: [{ ...poly, id: 'mark' }] }),
    records: { representations: {
      [key]: [
        { record: 'line', path: at, frames: [], ...role, from: [0, 0], to: [1, 0] },
        { record: 'polyline', path: '#/representations/1/ops/0', frames: [{ origin: [2, 0, 0] }], ...role, closed: true, points: [[0, 0], [1, 0], [1, 1]] },
        { record: 'line', path: '#/representations/1/ops/1', frames: [], style: 'frame', class: 'projection', from: [0, 0], to: [1, 0] },
      ],
      [note]: [{ record: 'polyline', path: '#/representations/2/ops/0', frames: [], ...role, closed: false, points: [[0, 0], [1, 0], [1, 1]] }],
    } },
    partition: { [key + '.frame.cut']: part(key, 0, 1), [key + '.frame.projection']: part(key, 2), [note + '.frame.cut']: part(note, 0) },
    baked: {
      [key + '.frame.cut']: runs([2, 4], [[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0], [3, 1, 0], [2, 0, 0]]),
      [key + '.frame.projection']: runs([2], [[0, 0, 0], [1, 0, 0]]),
      [note + '.frame.cut']: runs([3], [[0, 0, 0], [1, 0, 0], [1, 1, 0]]),
    },
  },
  // Unit circle, angles in degrees. Counts include the first point and the closing copy.
  ...[
    [60, 420, 33, [0.5, 0.866025, 0], [0.5, 0.866025, 0]],
    [5, 95, 9, [0.996195, 0.087156, 0], [-0.087156, 0.996195, 0]],
    [5, 95.001, 17, [0.996195, 0.087156, 0], [-0.087173, 0.996193, 0]],
  ].map(([start, end, count, first, last]) => ({
    id: 'degrees-' + start + '-' + end,
    document: doc(plan({ ...arc, start: '= ' + start + ' deg', end: '= ' + end + ' deg' })),
    samples: [count, first, last],
  })),
  bad('over-full-turn', { ...arc, start: '= 60 deg', end: '= 420.001 deg' }, 'end', 'arcSweep'),
  bad('rounded-line', { ...line, to: p('0.0000001', 0) }, 'to'),
  bad('rounded-after-placement', { ...line, at: { origin: p('0.0000003', 0) },
    from: p('0.0000003', 0), to: p('0.0000007', 0) }, 'to'),
  bad('rounded-polyline', { ...poly, points: [...poly.points, p(0, '0.0000002')] }, 'points'),
  bad('zero-line', { ...line, to: line.from }, 'to'),
  bad('zero-radius', { ...arc, radius: '= 0 m' }, 'radius', 'nonPositiveSize'),
  bad('zero-sweep', { ...arc, end: arc.start }, 'end', 'arcSweep'),
  bad('over-turn', { ...arc, end: '= 361 deg' }, 'end', 'arcSweep'),
  bad('one-point', { ...poly, points: [p(1, 1)] }, 'points'),
  bad('repeated-point', { ...poly, points: [...poly.points, p(0, 0)] }, 'points'),
  bad('short-ring', { ...poly, closed: true, points: poly.points.slice(0, 2) }, 'points'),
  ...['line', 'arc', 'polyline'].map((op) => ({
    id: 'incomplete-' + op + '-in-1-0',
    document: { ...doc({ identifier: 'Body', ops: [{ op }] }), language: 'ifcx-param/1.0' }, load: at + '/op',
  })),
  { id: 'plan-in-1-2-needs-view', document: { ...doc({ identifier: 'FootPrint', ops: [line] }), language: 'ifcx-param/1.2' }, load: '#/representations/0/targetView' },
  { id: 'plan-in-1-3-needs-style', document: { ...doc(plan({ ...line, style: 'a.b' })), language: 'ifcx-param/1.3' }, load: at + '/style' },
  { id: 'no-third-coordinate', document: doc(plan({ ...line, at: { origin: [...p(0, 0), '= 3 m'] } })), load: at + '/at/origin' },
  { id: 'no-closed-line', document: doc(plan({ ...line, closed: true })), load: at + '/closed' },
  { id: 'no-plan-in-1-0', document: { ...doc(plan()), language: 'ifcx-param/1.0' }, load: '#/representations/0/identifier' },
  { id: 'no-plan-material', document: doc(plan({ ...line, part: 'metal' })), load: at + '/part' },
  { id: 'no-style-separator', document: doc(plan({ ...line, style: 'a.b' })), load: at + '/style' },
  { id: 'no-solid', document: doc(plan({ op: 'block', x: p(0, 1), y: p(0, 1), z: p(0, 1) })), load: at + '/op' },
  { id: 'no-curve-body', document: doc({ identifier: 'Body', ops: [line] }), load: at + '/op' },
  // Wrong units and point arity on curve and planar placement expressions (checked when lowering).
  { id: 'arc-end-in-metres', document: doc(plan({ ...arc, end: '= 1 m' })), load: at + '/end' },
  { id: 'arc-start-in-metres', document: doc(plan({ ...arc, start: '= 1 m' })), load: at + '/start' },
  { id: 'arc-radius-in-degrees', document: doc(plan({ ...arc, radius: '= 1 deg' })), load: at + '/radius' },
  { id: 'arc-center-3d', document: doc(plan({ ...arc, center: [...p(0, 0), '= 0 m'] })), load: at + '/center' },
  { id: 'line-from-in-degrees', document: doc(plan({ ...line, from: ['= 0 deg', '= 0 m'] })), load: at + '/from' },
  { id: 'line-to-1d', document: doc(plan({ ...line, to: ['= 1 m'] })), load: at + '/to' },
  { id: 'polyline-point-in-degrees', document: doc(plan({ ...poly, points: [p(0, 0), ['= 1 deg', '= 0 m']] })), load: at + '/points' },
  { id: 'polyline-point-3d', document: doc(plan({ ...poly, points: [p(0, 0), [...p(1, 0), '= 0 m']] })), load: at + '/points' },
  { id: 'origin-in-degrees', document: doc(plan({ ...line, at: { origin: ['= 1 deg', '= 0 m'] } })), load: at + '/at/origin' },
  { id: 'mirror-plane-in-degrees', document: doc(plan(line, { op: 'mirror', plane: { x: '= 1 deg' }, of: ['edge'] })), load: '#/representations/0/ops/1/plane/x' },
  // Control op static typing, enum membership, repeat key/count errors, and polyline point check order.
  { id: 'repeat-count-boolean', document: doc(plan({ op: 'repeat', index: 'i', count: true, max: 1, body: line })), load: at + '/count' },
  { id: 'repeat-key-integer', document: doc(plan({ op: 'repeat', index: 'i', count: 1, max: 1, key: '= i', body: line })), load: at + '/key' },
  { id: 'switch-on-string', document: doc(plan({ op: 'switch', on: '= "a"', cases: { a: line } })), load: at + '/on' },
  { id: 'switch-unknown-case', document: { ...doc(plan({ op: 'switch', on: '= E.a', cases: { b: line } })), enums: { E: ['a'] } }, load: at + '/cases/b' },
  bad('repeat-count-over-max', { op: 'repeat', index: 'i', count: 2, max: 1, body: line }, 'count', 'repeatCount'),
  bad('repeat-key-duplicate', { op: 'repeat', index: 'i', count: 2, max: 2, key: '= "same"', body: line }, 'key', 'duplicateKey'),
  bad('repeat-key-malformed', { op: 'repeat', index: 'i', count: 1, max: 1, key: '= "bad/key"', body: line }, 'key', 'malformedKey'),
  bad('duplicate-before-overflow', { ...poly, points: [p(0, 0), p(0, 0), ['= 1' + '0'.repeat(305) + ' m', '= 0 m']] }, 'points', 'curvePoints'),
  { id: 'body-when-integer', document: { ...doc({ identifier: 'Body', ops: [{ op: 'block', when: 1, x: p(0, 1), y: p(0, 1), z: p(0, 1) }] }), language: 'ifcx-param/1.0' }, load: at + '/when' },
  { id: 'context-in-1-0', document: { ...doc({ identifier: 'Body', ops: [] }), language: 'ifcx-param/1.0', context: { host: { from: 'parent' } } }, load: '#/context' },
  {
    id: 'shared-use-in-1-0-repeat',
    document: {
      ...doc({ identifier: 'Body', ops: [{ op: 'repeat', index: 'i', count: 1, max: 1, key: '= "a"', body: { op: 'use', id: 'u', slot: 's', shared: true } }] }),
      language: 'ifcx-param/1.0',
      inputs: { s: { type: { slot: { class: 'IfcDiscreteAccessory', requires: {} } }, optional: true } },
    },
    load: at + '/body/shared',
  },
  { id: 'unknown-member-escaped', document: { ...doc({ identifier: 'Body', ops: [] }), language: 'ifcx-param/1.0', 'x/y': 1 }, load: '#/x~1y' },
];

// Build a minimal single-occurrence IFCX file from a lowered definition and baked instance curves for verify().
function curveLayer(def, profile, baked) {
  const defText = jcs(def);
  const defDigest = sha(defText);
  const defPath = uuidv5(ID_NS, 'definition/' + defDigest);
  const occPath = 'occ-1';
  const occAttrs = {
    'bsi::ifc::class': { code: def.class },
    'ifcxparam::ref': { definition: `${def.id}@${def.version}`, digest: defDigest },
  };
  const outputDigest = {};
  const extraNodes = [];
  const bakedMap = new Map();
  const addBaked = (curves, prefix, childMap) => {
    for (const [name, value] of Object.entries(curves)) {
      const b = bakedNode({ 'usd::usdgeom::basiscurves': value }, {});
      outputDigest[prefix + name] = b.outputDigest;
      childMap[name] = b.path;
      if (!bakedMap.has(b.path)) { bakedMap.set(b.path, b.node); extraNodes.push(b.node); }
    }
  };
  const addElements = (parentPath, els, prefix, parentChildren) => {
    for (const [id, el] of Object.entries(els)) {
      const elPath = uuidv5(ID_NS, `${parentPath}/${id}`);
      parentChildren[id] = elPath;
      const elChildren = {};
      addBaked(el.curves, `${prefix}${id}/`, elChildren);
      addElements(elPath, el.elements, `${prefix}${id}/`, elChildren);
      extraNodes.push({ path: elPath, attributes: { 'bsi::ifc::class': { code: el.class }, 'usd::xformop': { transform: el.transform } }, children: elChildren });
    }
  };
  const occChildren = {};
  addBaked(baked.curves, '', occChildren);
  addElements(occPath, baked.elements, '', occChildren);
  const derived = {
    bakeProfileDigest: bakeProfileDigest(def, profile),
    inputsHash: inputsHash(occAttrs, def),
    sourceHash: digestOf(sourcePreimage(def, { values: {}, profile })),
    dependencies: { definition: defDigest, uses: {}, packages: {} },
    outputDigest,
    evaluator: 'ifcx-param@0.6.1',
    language: def.language,
  };
  return {
    header: { id: 'curve-test', ifcxVersion: 'ifcx_alpha', dataVersion: '1.0.0', author: 'test', timestamp: '2027-01-01T00:00:00Z' },
    imports: [],
    schemas: {
      ...CORE_SCHEMAS,
      'bsi::ifc::class': { value: { dataType: 'Object' } },
      'usd::usdgeom::basiscurves': {
        value: {
          dataType: 'Object',
          objectRestrictions: {
            values: {
              points: { dataType: 'Array', arrayRestrictions: { value: { dataType: 'Array', arrayRestrictions: { value: { dataType: 'Real' } } } } },
              curveVertexCounts: { dataType: 'Array', arrayRestrictions: { value: { dataType: 'Integer' } } },
              type: { dataType: 'String' },
              wrap: { dataType: 'String' },
            },
          },
        },
      },
    },
    data: [
      { path: 'project', attributes: { 'bsi::ifc::class': { code: 'IfcProject' }, 'ifcxparam::bakeProfile': profile }, children: { ['definition:' + defDigest.slice(7)]: defPath, occ: occPath } },
      { path: defPath, attributes: { 'ifcxparam::definition': defText } },
      { path: occPath, attributes: { ...occAttrs, 'ifcxparam::derived': derived }, children: occChildren },
      ...extraNodes,
    ],
  };
}

const attachClasses = (inst, baked) => ({
  curves: baked.curves,
  elements: Object.fromEntries(Object.entries(inst.elements).map(([id, el]) => [id, {
    class: el.class, transform: xformop(compose(el.frames.map(recordFrame))), ...attachClasses(el, baked.elements[id]),
  }])),
});

export function checkDrawings() {
  // A shared child's own frame reflects about x = 0, independent of the parent's placement.
  const child = lower(doc(plan(arc))).doc;
  const mirrored = emitRecords(child, {}, { representations: ['FootPrint'] }, {}, { $mirrorX: true });
  const reader = { ...evaluator(child, {}), mirrorX: true };
  const symbol = key + '.door-swing.projection';
  const expected = bakeCurves(mirrored);
  // A solid with a material URI beside the curves changes nothing about them.
  const solid = { record: 'extrude', path: '#/representations/9/ops/0', frames: [], material: { uri: 'https://example.org/steel' } };
  assert.deepEqual(bakeCurves({ representations: { ...mirrored.representations, Body: [solid] } }), expected);
  assert.deepEqual(expected[symbol].points[0], [0, 1, 0]);
  assert.deepEqual(expected[symbol].points.at(-1), [-1, 0, 0]);
  const bytes = Buffer.byteLength(JSON.stringify(expected[symbol]));
  for (const run of [(n) => bakeCurves(mirrored, 9, n), (n) => drawCurves(child.representations, reader, 9, n)]) {
    assert.deepEqual(run(bytes), expected);
    assert.throws(() => run(bytes - 1), { code: 'limitOutput' });
  }
  for (const c of curves) {
    if (c.load) {
      assert.throws(() => lower(c.document), (e) => e.code === 'load' && '#' + e.path === c.load, c.id);
      continue;
    }
    const d = lower(c.document).doc;
    const emit = () => emitRecords(d, {}, { representations: ['FootPrint', 'Annotation'] });
    const draw = () => drawCurves(d.representations, evaluator(d, {}));
    if (c.code) {
      for (const run of [emit, draw]) assert.throws(run, { code: c.code, path: c.path }, c.id);
      continue;
    }
    const set = emit();
    if (c.samples) {
      for (const baked of [draw(), bakeCurves(set)]) {
        const { points, curveVertexCounts } = baked[key + '.door-swing.projection'];
        assert.deepEqual(curveVertexCounts, [c.samples[0]]);
        assert.deepEqual([points.length, points[0], points.at(-1)], c.samples, c.id);
      }
      continue;
    }
    assert.deepEqual(set, c.records, c.id);
    assert.deepEqual(partition(set), c.partition, c.id);
    assert.deepEqual(bakeCurves(set), c.baked, c.id);
    assert.deepEqual(draw(), c.baked, c.id);
  }

  // Element mirror parity through verification: single mirror, double mirror, nested elements.
  const unitArc = { op: 'arc', style: 'door-swing', class: 'projection', center: p(0, 0), radius: '= 1 m', start: '= 0 deg', end: '= 90 deg' };
  const profile = { representations: ['Body', 'FootPrint'] };
  const elMirrored = lower(doc({
    identifier: 'Body',
    ops: [
      { id: 'leaf', op: 'element', class: 'IfcMember', representations: [
        plan(unitArc),
        { identifier: 'Body', ops: [
          { id: 'innerSame', op: 'element', class: 'IfcMember', representations: [plan(unitArc)] },
          { id: 'innerFlip', op: 'element', class: 'IfcMember', representations: [plan(unitArc)] },
          { id: 'mInner', op: 'mirror', plane: { x: '= 2 m' }, of: ['innerFlip'] },
        ] },
      ] },
      { id: 'mOuter', op: 'mirror', plane: { x: '= 1 m' }, of: ['leaf'] },
      { id: 'leafDouble', op: 'element', class: 'IfcMember', representations: [plan(unitArc)] },
      { id: 'm1', op: 'mirror', plane: { x: '= 1 m' }, of: ['leafDouble'] },
      { id: 'm2', op: 'mirror', plane: { x: '= 2 m' }, of: ['m1'] },
    ],
  })).doc;
  const inst = emitInstance(elMirrored, {}, profile);
  const bakedInst = attachClasses(inst, bakeInstanceCurves(inst));
  assert.deepEqual(bakedInst.elements.leaf.curves[symbol].points[0], [0, 1, 0]);
  assert.deepEqual(bakedInst.elements.leaf.elements.innerSame.curves[symbol].points[0], [0, 1, 0]);
  assert.deepEqual(bakedInst.elements.leaf.elements.innerFlip.curves[symbol].points[0], [1, 0, 0]);
  assert.deepEqual(bakedInst.elements.leafDouble.curves[symbol].points[0], [1, 0, 0]);
  const validLayer = curveLayer(elMirrored, profile, bakedInst);
  assert.equal(verify(validLayer).fails, 0, 'mirrored, nested and double-reflected elements verify');
  // Replacing a mirrored element's curve with the unmirrored one must fail verification.
  const wrongBaked = structuredClone(bakedInst);
  wrongBaked.elements.leaf.curves[symbol] = bakedInst.elements.leafDouble.curves[symbol];
  assert.ok(verify(curveLayer(elMirrored, profile, wrongBaked)).fails > 0, 'unmirrored curve on mirrored element fails verification');
  const wrongInner = structuredClone(bakedInst);
  wrongInner.elements.leaf.elements.innerFlip.curves[symbol] = bakedInst.elements.leaf.curves[symbol];
  assert.ok(verify(curveLayer(elMirrored, profile, wrongInner)).fails > 0, 'mirrored curve on double-reflected nested element fails verification');

  // Frame depth boundary: 64 accepted, 65 refused with limitFrames (including mirror plane and mirrored child).
  const nestAt = (n, inner, origin = p(0, 0)) => {
    let op = inner;
    for (let i = 0; i < n; i++) op = { op: 'group', at: { origin }, ops: [op] };
    return op;
  };
  const d64 = lower(doc(plan(nestAt(64, line)))).doc;
  const d65 = lower(doc(plan(nestAt(65, line)))).doc;
  assert.ok(emitRecords(d64, {}, { representations: ['FootPrint'] }));
  assert.ok(drawCurves(d64.representations, evaluator(d64, {})));
  assert.throws(() => emitRecords(d65, {}, { representations: ['FootPrint'] }), { code: 'limitFrames' });
  assert.throws(() => drawCurves(d65.representations, evaluator(d65, {})), { code: 'limitFrames' });
  // Mirrored child starts with 1 frame: 63 more is 64 (ok), 64 more is 65 (limitFrames).
  const d63 = lower(doc(plan(nestAt(63, line)))).doc;
  assert.ok(emitRecords(d63, {}, { representations: ['FootPrint'] }, {}, { $mirrorX: true }));
  assert.ok(drawCurves(d63.representations, { ...evaluator(d63, {}), mirrorX: true }));
  assert.throws(() => emitRecords(d64, {}, { representations: ['FootPrint'] }, {}, { $mirrorX: true }), { code: 'limitFrames' });
  assert.throws(() => drawCurves(d64.representations, { ...evaluator(d64, {}), mirrorX: true }), { code: 'limitFrames' });
  // Mirror plane counts as a frame: 63 groups + mirror = 64 (ok), 64 groups + mirror = 65 (limitFrames).
  const dm64 = lower(doc(plan(line, nestAt(63, { op: 'mirror', plane: { x: '= 1 m' }, of: ['edge'] })))).doc;
  const dm65 = lower(doc(plan(line, nestAt(64, { op: 'mirror', plane: { x: '= 1 m' }, of: ['edge'] })))).doc;
  assert.ok(emitRecords(dm64, {}, { representations: ['FootPrint'] }));
  assert.ok(drawCurves(dm64.representations, evaluator(dm64, {})));
  assert.throws(() => emitRecords(dm65, {}, { representations: ['FootPrint'] }), { code: 'limitFrames' });
  assert.throws(() => drawCurves(dm65.representations, evaluator(dm65, {})), { code: 'limitFrames' });
  // Element placement frame depth in verifier: 64 accepted, 65 refused.
  const o3 = [...p(0, 0), '= 0 m'];
  const el64 = lower(doc({ identifier: 'Body', ops: [nestAt(64, { id: 'e', op: 'element', class: 'IfcMember', representations: [plan(line)] }, o3)] })).doc;
  const el65 = lower(doc({ identifier: 'Body', ops: [nestAt(64, { id: 'e', op: 'element', class: 'IfcMember', at: { origin: o3 }, representations: [plan(line)] }, o3)] })).doc;
  const inst64 = emitInstance(el64, {}, profile);
  assert.equal(verify(curveLayer(el64, profile, attachClasses(inst64, bakeInstanceCurves(inst64)))).fails, 0);
  assert.throws(() => emitInstance(el65, {}, profile), { code: 'limitFrames' });
  // Verifier also refuses an element placed past 64 frames even if its baked node matches.
  assert.ok(verify(curveLayer(el65, profile, attachClasses(inst64, bakeInstanceCurves(inst64)))).fails > 0);

  // Shared per-instance budget across root and element (expansion and baking, plus shared curveBudget).
  const twoGroup = lower(doc(
    plan(unitArc),
    { identifier: 'Body', ops: [{ id: 'e', op: 'element', class: 'IfcMember', at: { origin: [...p(0, 0), '= 0 m'] }, representations: [plan(unitArc)] }] },
  )).doc;
  const twoInst = emitInstance(twoGroup, {}, profile, {}, {}, instanceBudget({ records: 2, frames: 1, points: 18 }));
  const twoBaked = bakeInstanceCurves(twoInst, 18);
  const twoBytes = Buffer.byteLength(JSON.stringify(twoBaked.curves[symbol])) + Buffer.byteLength(JSON.stringify(twoBaked.elements.e.curves[symbol]));
  // Exact boundaries accepted; one less refused during expansion (before bakeCurves) or during bake.
  assert.throws(() => emitInstance(twoGroup, {}, profile, {}, {}, instanceBudget({ records: 1 })), { code: 'limitRecords' });
  assert.throws(() => emitInstance(twoGroup, {}, profile, {}, {}, instanceBudget({ frames: 0 })), { code: 'limitFrames' });
  assert.throws(() => emitInstance(twoGroup, {}, profile, {}, {}, instanceBudget({ points: 17 })), { code: 'limitOutput' });
  assert.ok(bakeInstanceCurves(twoInst, 18, twoBytes));
  assert.throws(() => bakeInstanceCurves(twoInst, 17, twoBytes), { code: 'limitOutput' });
  assert.throws(() => bakeInstanceCurves(twoInst, 18, twoBytes - 1), { code: 'limitOutput' });
  // Shared curveBudget across two drawCurves calls (as verify.mjs does across root + element).
  const evTwo = evaluator(twoGroup, {});
  const okBudget = curveBudget(18, twoBytes);
  drawCurves(twoGroup.representations, { ...evTwo, budget: okBudget });
  drawCurves(twoGroup.representations[1].ops[0].representations, { ...evTwo, budget: okBudget, basePath: '#/representations/1/ops/0/representations' });
  const tightPts = curveBudget(17, twoBytes);
  drawCurves(twoGroup.representations, { ...evTwo, budget: tightPts });
  assert.throws(() => drawCurves(twoGroup.representations[1].ops[0].representations, { ...evTwo, budget: tightPts, basePath: '#/representations/1/ops/0/representations' }), { code: 'limitOutput' });
  const tightBytes = curveBudget(18, twoBytes - 1);
  drawCurves(twoGroup.representations, { ...evTwo, budget: tightBytes });
  assert.throws(() => drawCurves(twoGroup.representations[1].ops[0].representations, { ...evTwo, budget: tightBytes, basePath: '#/representations/1/ops/0/representations' }), { code: 'limitOutput' });

  // Exact default limit boundaries: 250,000 vs 250,001 total frames and 100,000 vs 100,001 records, charged during expansion.
  const bareLine = { op: 'line', ...role, from: p(0, 0), to: p(1, 0) };
  const rep = (count, body) => ({ op: 'repeat', index: 'i', count, max: count, body });
  const f250k = lower(doc(plan(nestAt(64, rep(3906, bareLine)), nestAt(16, bareLine)))).doc;
  const f250k1 = lower(doc(plan(nestAt(64, rep(3906, bareLine)), nestAt(17, bareLine)))).doc;
  assert.ok(emitRecords(f250k, {}, { representations: ['FootPrint'] }));
  assert.ok(drawCurves(f250k.representations, evaluator(f250k, {})));
  assert.throws(() => emitRecords(f250k1, {}, { representations: ['FootPrint'] }), { code: 'limitFrames' });
  assert.throws(() => drawCurves(f250k1.representations, evaluator(f250k1, {})), { code: 'limitFrames' });
  const r100k = lower(doc(plan(rep(10000, Array.from({ length: 10 }, () => bareLine))))).doc;
  const r100k1 = lower(doc(plan(rep(10000, Array.from({ length: 10 }, () => bareLine)), bareLine))).doc;
  assert.ok(emitRecords(r100k, {}, { representations: ['FootPrint'] }));
  assert.ok(drawCurves(r100k.representations, evaluator(r100k, {})));
  assert.throws(() => emitRecords(r100k1, {}, { representations: ['FootPrint'] }), { code: 'limitRecords' });
  assert.throws(() => drawCurves(r100k1.representations, evaluator(r100k1, {})), { code: 'limitRecords' });
  // Output points charged during expansion (before bakeCurves): 30,303 full turns = 999,999 (+1 line = 1,000,001).
  const fullArc = { ...unitArc, end: '= 360 deg' };
  const p1m = lower(doc(plan(rep(10000, fullArc), rep(10000, fullArc), rep(10000, fullArc), rep(303, fullArc)))).doc;
  const p1m1 = lower(doc(plan(rep(10000, fullArc), rep(10000, fullArc), rep(10000, fullArc), rep(303, fullArc), bareLine))).doc;
  assert.ok(emitRecords(p1m, {}, { representations: ['FootPrint'] }));
  assert.throws(() => emitRecords(p1m1, {}, { representations: ['FootPrint'] }), { code: 'limitOutput' });

  // Exact spec/vectors/limits.json boundaries (shared with Rust): limitRecordText and limitOutput.
  const limits = JSON.parse(readFileSync(new URL('../vectors/limits.json', import.meta.url), 'utf8'));
  for (const [id, want] of [
    ['curve-text-33554432', null], ['curve-text-33554433', 'limitRecordText'],
    ['curve-points-1000000', null], ['curve-points-1000001', 'limitOutput'],
  ]) {
    const d = lower(limits.cases.find((x) => x.id === id).document).doc;
    for (const run of [() => emitRecords(d, {}, { representations: ['FootPrint'] }), () => drawCurves(d.representations, evaluator(d, {}))]) {
      if (want) assert.throws(run, { code: want }, id);
      else assert.ok(run(), id);
    }
  }

  // Reused boolean operand charges its assembled subtree once on copy, not its inner operands again.
  const blk = (id) => ({ id, op: 'block', x: p(0, 1), y: p(0, 1), z: p(0, 1) });
  const sharedOps = [blk('a'), blk('b'), blk('c'), blk('d'),
    { id: 'u', op: 'union', of: ['a', 'b'] },
    { id: 'o1', op: 'union', of: ['u', 'c'] },
    { id: 'o2', op: 'union', of: ['u', 'd'] }];
  const oneShared = lower({ ...doc({ identifier: 'Body', ops: sharedOps }), language: 'ifcx-param/1.0' }).doc;
  const oneBudget = instanceBudget();
  emitRecords(oneShared, {}, { representations: ['Body'] }, {}, {}, oneBudget);
  assert.equal(oneBudget.records, 10, 'two five-record trees sharing u charge 10 records');
  const repShared = lower({ ...doc({ identifier: 'Body', ops: [nestAt(64, rep(301, sharedOps), o3)] }), language: 'ifcx-param/1.0' }).doc;
  const repBudget = instanceBudget();
  emitRecords(repShared, {}, { representations: ['Body'] }, {}, {}, repBudget);
  assert.equal(repBudget.frames, 192640, '301 repeats of 10 records under 64 frames charge 192,640 frames');

  // Duplicate element placement (place + mirror of the same element) fails duplicateKey at /id before charging frames.
  const dupEl = lower(doc({
    identifier: 'Body',
    ops: [
      { id: 'e', op: 'element', class: 'IfcMember', representations: [plan(bareLine)] },
      { op: 'place', at: { origin: o3 }, of: ['e'] },
      { op: 'mirror', plane: { x: '= 1 m' }, of: ['e'] },
    ],
  })).doc;
  assert.throws(() => emitInstance(dupEl, {}, profile, {}, {}, instanceBudget({ frames: 1 })), {
    code: 'duplicateKey', path: '#/representations/0/ops/0/id',
  });

  // Hidden boolean inside emit: false group is not assembled or charged; hidden place emits nothing.
  const hiddenBool = lower({
    ...doc({
      identifier: 'Body',
      ops: [{ op: 'group', emit: false, ops: [blk('a'), blk('b'), { id: 'u', op: 'union', of: ['a', 'b'] }] }],
    }),
    language: 'ifcx-param/1.0',
  }).doc;
  const hiddenBudget = instanceBudget();
  const hiddenSet = emitRecords(hiddenBool, {}, { representations: ['Body'] }, {}, {}, hiddenBudget);
  assert.deepEqual(hiddenSet, { representations: {} });
  assert.equal(hiddenBudget.records, 2, 'consumed operands count once, hidden union is not charged');

  const hiddenPlace = lower(doc(plan(line, { op: 'place', emit: false, of: ['edge'] }))).doc;
  const hpBudget = instanceBudget();
  assert.deepEqual(emitRecords(hiddenPlace, {}, { representations: ['FootPrint'] }, {}, {}, hpBudget), { representations: {} });
  assert.equal(hpBudget.records, 0, 'hidden place emits and charges nothing');

  // Profile with when: false keeps solid checks (extrude depth, revolve angle) and skips profile members.
  const badDepth = lower({ ...doc({ identifier: 'Body', ops: [{ op: 'extrude', depth: '= 0 m', profile: { op: 'rectangle', when: false, x: '= 1 m / 0', y: '= 1 m' } }] }), language: 'ifcx-param/1.0' }).doc;
  assert.throws(() => emitRecords(badDepth, {}, { representations: ['Body'] }), { code: 'nonPositiveSize', path: '#/representations/0/ops/0/depth' });
  const badAngle = lower({ ...doc({ identifier: 'Body', ops: [{ op: 'revolve', angle: '= 0 deg', profile: { op: 'circle', when: false, radius: '= 0 m' } }] }), language: 'ifcx-param/1.0' }).doc;
  assert.throws(() => emitRecords(badAngle, {}, { representations: ['Body'] }), { code: 'revolveAngle', path: '#/representations/0/ops/0/angle' });
  const skippedExt = lower({ ...doc({ identifier: 'Body', ops: [{ id: 'a', op: 'extrude', depth: '= 1 m', profile: { op: 'rectangle', when: false, x: '= 1 m / 0', y: '= 1 m' } }, blk('b'), { id: 'd', op: 'difference', of: ['a', 'b'] }] }), language: 'ifcx-param/1.0' }).doc;
  const skipBudget = instanceBudget();
  assert.deepEqual(emitRecords(skippedExt, {}, { representations: ['Body'] }, {}, {}, skipBudget), { representations: {} });
  assert.equal(skipBudget.records, 1, 'skipped extrude and empty difference charge nothing; only consumed b counts');
}
