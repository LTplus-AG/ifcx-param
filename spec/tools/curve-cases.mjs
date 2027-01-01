/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Hand calculations in metres. Do not derive either records or points from the implementations.
import assert from 'node:assert/strict';
import { lower, evaluator } from '../../docs/examples/tools/lib.mjs';
import { drawCurves } from '../../docs/examples/tools/curves.mjs';
import { emitRecords, partition, bakeCurves } from './emit.mjs';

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
];

export function checkDrawings() {
  // A shared child's own frame reflects about x = 0, independent of the parent's placement.
  const child = lower(doc(plan(arc))).doc;
  const mirrored = emitRecords(child, {}, { representations: ['FootPrint'] }, {}, { $mirrorX: true });
  const reader = { ...evaluator(child, {}), mirrorX: true };
  const symbol = key + '.door-swing.projection';
  const expected = bakeCurves(mirrored);
  assert.deepEqual(expected[symbol].points[0], [0, 1, 0]);
  assert.deepEqual(expected[symbol].points.at(-1), [-1, 0, 0]);
  const bytes = Buffer.byteLength(JSON.stringify(expected[symbol]));
  for (const run of [(n) => bakeCurves(mirrored, 9, n), (n) => drawCurves(child.representations, reader, 9, n)]) {
    assert.deepEqual(run(bytes), expected);
    assert.throws(() => run(bytes - 1), { code: 'limitOutput' });
  }
  for (const c of curves) {
    if (c.load) { assert.throws(() => lower(c.document), undefined, c.id); continue; }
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
}
