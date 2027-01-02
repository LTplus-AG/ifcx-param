/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cross-check the two JavaScript paths, and the written Rust layers when given their directory.
// With --write, draw the published plates from the runs, including the actual polygonal arcs.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { lower, evaluator, evalIfc, checkValues, si } from './lib.mjs';
import { generatedSites } from './booleans.mjs';
import { drawCurves } from './curves.mjs';
import { emitRecords, bakeCurves } from '../../../spec/tools/emit.mjs';

const dir = process.argv[2];
const read = (path) => JSON.parse(readFileSync(path));
const load = (file) => lower(read(new URL('../' + file + '.json', import.meta.url))).doc;
const door = load('interior-door');
const windowDoc = load('casement-window');
const prefix = 'FootPrint@PLAN_VIEW.';
const hands = ['left', 'right'];
const placements = [
  ['normal', [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [1, 0, 0, 1]]],
  ['turned', [[-1, 0, 0, 0], [0, -1, 0, 0], [0, 0, 1, 0], [1.985, 0.3, 0, 1]]],
];
const windowPlacement = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [3, 0, 0.9, 1]];

const applyMatrix = (m, [x, y, z = 0]) => [0, 1, 2].map((k) => m[3][k] + x * m[0][k] + y * m[1][k] + z * m[2][k]);
const near = (a, b, tol = 1e-12) => a.length === b.length && a.every((v, i) => Math.abs(v - b[i]) <= tol);
const assertNear = (actual, expected, msg, tol = 1e-12) => {
  assert.ok(near(actual, expected, tol), `${msg}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
};

function draw(doc, values, height, thickness = 0.3) {
  const context = { host: { thickness }, cut: { height } };
  const actual = drawCurves(doc.representations, evaluator(doc, values, {}, context));
  // Only the plan entries are in the scope of this comparison. Body uses shared hardware.
  const plan = { ...doc, interface: {}, representations: doc.representations.filter((r) => r.identifier === 'FootPrint') };
  const records = emitRecords(plan, values, { representations: ['FootPrint'] }, {}, context);
  assert.deepEqual(bakeCurves(records), actual);
  return actual;
}

function sitesOf(doc, values, thickness = 0.3) {
  const { evWith } = evaluator(doc, values, {}, { host: { thickness }, cut: { height: 0.5 } });
  return generatedSites(doc.representations, evWith);
}

function compareLayer(hand, place, cut, expected, expectedHandles, operationType) {
  if (!dir || dir === '--write') return;
  const file = read(join(dir, 'openings-' + [hand, place, cut].join('-') + '.ifcx'));
  const nodes = new Map(file.data.map((node) => [node.path, node]));
  for (const [path, plan] of Object.entries(expected)) {
    const curves = {};
    for (const [name, child] of Object.entries(nodes.get(path).children)) {
      if (name.startsWith(prefix)) curves[name] = nodes.get(child).attributes['usd::usdgeom::basiscurves'];
    }
    assert.deepEqual(curves, plan, path + ' at ' + cut + ' m, ' + hand + ' ' + place);
  }
  if (operationType) {
    assert.equal(nodes.get('door-type').attributes['ifcxparam::ifc'].type.OperationType, operationType);
  }
  if (expectedHandles) {
    for (const [product, storeyM, handles] of expectedHandles) {
      const parent = nodes.get(product);
      assert.deepEqual(parent.attributes['usd::xformop'].transform, storeyM, `${product} placement`);
      for (const [name, expectedLocal, expectedStorey] of handles) {
        const child = nodes.get(parent.children[name]);
        assert.ok(child, `missing generated child ${name} on ${product}`);
        const local = child.attributes['usd::xformop'].transform;
        assertNear(local[3].slice(0, 3), expectedLocal, `${product}/${name} stored local origin`);
        assertNear(applyMatrix(storeyM, local[3].slice(0, 3)), expectedStorey, `${product}/${name} stored storey origin`);
      }
    }
  }
}

assert.deepEqual([...sitesOf(windowDoc, { opening: 'fixed' }).keys()], []);
const doors = []; const windows = [];
for (const [place, doorM] of placements) for (const hand of hands) {
  const doorSites = sitesOf(door, { hinge: hand });
  assert.deepEqual([...doorSites.keys()].sort(), ['handleExt', 'handleInt']);
  const winSites = sitesOf(windowDoc, { opening: hand });
  assert.deepEqual([...winSites.keys()].sort(), ['handle:sash1']);

  // Independently calculated door OperationType, handle positions, hinge, leaf and arc in storey coordinates.
  const opType = hand === 'left' ? 'SINGLE_SWING_LEFT' : 'SINGLE_SWING_RIGHT';
  assert.equal(evalIfc(door, 'type', evaluator(door, { hinge: hand }, {}, { host: { thickness: 0.3 } }).ev).type.OperationType, opType);

  const doorLatchX = hand === 'left' ? 0.935 - 0.07 : 0.05 + 0.07;
  const doorLocalHandles = {
    handleInt: [doorLatchX, 0.3, 1.05],
    handleExt: [doorLatchX, 0.26, 1.05],
  };
  const doorStoreyHandles = place === 'normal'
    ? (hand === 'left'
      ? { handleInt: [1.865, 0.3, 1.05], handleExt: [1.865, 0.26, 1.05] }
      : { handleInt: [1.12, 0.3, 1.05], handleExt: [1.12, 0.26, 1.05] })
    : (hand === 'left'
      ? { handleInt: [1.12, 0, 1.05], handleExt: [1.12, 0.04, 1.05] }
      : { handleInt: [1.865, 0, 1.05], handleExt: [1.865, 0.04, 1.05] });
  for (const name of ['handleInt', 'handleExt']) {
    const localOrigin = doorSites.get(name).transform[3].slice(0, 3);
    assertNear(localOrigin, doorLocalHandles[name], `door ${hand} ${place} ${name} local`);
    assertNear(applyMatrix(doorM, localOrigin), doorStoreyHandles[name], `door ${hand} ${place} ${name} storey`);
  }

  // Independently calculated window handle position: centered on the 60 mm latch stile.
  const winLocalHandle = [hand === 'left' ? 0.81 : 0.09, 0.175, 0.6];
  const winStoreyHandle = [hand === 'left' ? 3.81 : 3.09, 0.175, 1.5];
  const winOrigin = winSites.get('handle:sash1').transform[3].slice(0, 3);
  assertNear(winOrigin, winLocalHandle, `window ${hand} handle local`);
  assertNear(applyMatrix(windowPlacement, winOrigin), winStoreyHandle, `window ${hand} handle storey`);

  const d = draw(door, { hinge: hand }, 1.4);
  const w = draw(windowDoc, { opening: hand }, 0.5);
  compareLayer(hand, place, 1.4, { door: d, window: w }, [
    ['door', doorM, ['handleInt', 'handleExt'].map((n) => [n, doorLocalHandles[n], doorStoreyHandles[n]])],
    ['window', windowPlacement, [['handle:sash1', winLocalHandle, winStoreyHandle]]],
  ], opType);

  assert.deepEqual(d[prefix + 'frame.cut'].curveVertexCounts, [5, 5]);
  // Compare storey coordinates of hinge, leaf tip and arc ends for both hands in both placements.
  const [hingeS, freeS, tipS] = place === 'normal'
    ? (hand === 'left' ? [[1.05, 0.3], [1.935, 0.3], [1.05, 1.185]] : [[1.935, 0.3], [1.05, 0.3], [1.935, 1.185]])
    : (hand === 'left' ? [[1.935, 0], [1.05, 0], [1.935, -0.885]] : [[1.05, 0], [1.935, 0], [1.05, -0.885]]);
  const leafS = d[prefix + 'door-leaf.projection'].points.map((p) => applyMatrix(doorM, p).slice(0, 2));
  assertNear(leafS[0], hingeS, `door ${hand} ${place} hinge`, 1e-6);
  assertNear(leafS[1], tipS, `door ${hand} ${place} leaf tip`, 1e-6);
  const arcS = d[prefix + 'door-swing.projection'].points.map((p) => applyMatrix(doorM, p).slice(0, 2));
  const endsS = hand === 'left' ? [freeS, tipS] : [tipS, freeS];
  assert.equal(arcS.length, 9);
  assertNear(arcS[0], endsS[0], `door ${hand} ${place} arc start`, 1e-6);
  assertNear(arcS[8], endsS[1], `door ${hand} ${place} arc end`, 1e-6);
  for (const [a, b] of arcS) assert.ok(Math.abs(Math.hypot(a - hingeS[0], b - hingeS[1]) - 0.885) < 1e-6);

  // Transform door curves into the shared wall opening coordinates [0, 0.985] x [0, 0.3] for the SVG plate.
  const wallDoor = place === 'normal' ? d : Object.fromEntries(Object.entries(d).map(([k, v]) => [k, {
    ...v, points: v.points.map(([x, y, z]) => [Number((0.985 - x).toFixed(6)), Number((0.3 - y).toFixed(6)), z]),
  }]));
  doors.push([wallDoor, hand + ' hinge, ' + (place === 'normal' ? 'opening +Y' : 'turned 180°')]);

  if (place === 'normal') {
    assert.deepEqual(w[prefix + 'frame.cut'].curveVertexCounts, [5, 5, 5, 5]);
    assert.deepEqual(w[prefix + 'glazing.cut'].points, [[0.12, 0.15, 0], [0.78, 0.15, 0]]);
    const sash = w[prefix + 'window-swing.projection'];
    assert.deepEqual(sash.curveVertexCounts, [2, 9]);
    const hinge = hand === 'left' ? 0.06 : 0.84;
    assert.deepEqual(sash.points.slice(0, 2), [[hinge, 0.185, 0], [hinge, 0.965, 0]]);
    windows.push([w, hand + ' hinge']);
  }
}

// Window and door cut heights, including exact edges in storey coordinates.
for (const [cut, winStyle, winCounts] of [
  [0.004, 'overhead.projection', [5]],
  [0.8, 'overhead.projection', [5]],
  [0.93, 'frame.cut', [5]],
  [0.96, 'frame.cut', [5]],
  [1.02, 'frame.cut', [5, 5, 5]],
  [1.3, 'glazing.cut', [2]],
  [1.98, 'frame.cut', [5, 5, 5]],
  [2.04, 'frame.cut', [5]],
  [2.06, 'frame.cut', [5]],
  [2.08, 'frame.cut', [5]],
  [2.2, 'projection.projection', [5]],
]) {
  const w = draw(windowDoc, {}, cut - 0.9);
  const d = draw(door, {}, cut);
  assert.deepEqual(w[prefix + winStyle].curveVertexCounts, winCounts, `window at storey ${cut}`);
  assert.equal(Object.hasOwn(w, prefix + 'glazing.cut'), cut === 1.3);
  if (cut === 0.93 || cut === 0.96) assert.deepEqual(w[prefix + 'window-swing.projection'].curveVertexCounts, [2, 9]);
  if (cut === 0.004) {
    assert.deepEqual(d[prefix + 'frame.cut'].curveVertexCounts, [5, 5]);
    assert.equal(Object.hasOwn(d, prefix + 'door-leaf.projection'), false);
    assert.equal(Object.hasOwn(d, prefix + 'door-swing.projection'), false);
  } else if (cut === 2.06 || cut === 2.08) {
    assert.deepEqual(d[prefix + 'frame.cut'].curveVertexCounts, [5]);
    assert.deepEqual(d[prefix + 'frame.cut'].points, [[0, 0, 0], [0.985, 0, 0], [0.985, 0.3, 0], [0, 0.3, 0], [0, 0, 0]]);
    assert.equal(Object.hasOwn(d, prefix + 'door-leaf.projection'), false);
    assert.equal(Object.hasOwn(d, prefix + 'door-swing.projection'), false);
  } else if (cut === 2.2) {
    assert.deepEqual(d, {});
  } else {
    assert.deepEqual(d[prefix + 'frame.cut'].curveVertexCounts, [5, 5]);
    assert.deepEqual(d[prefix + 'door-leaf.projection'].curveVertexCounts, [2]);
    assert.deepEqual(d[prefix + 'door-swing.projection'].curveVertexCounts, [9]);
  }
  compareLayer('left', 'normal', cut, { door: d, window: w });
}
assert.deepEqual(draw(windowDoc, {}, 0.08)[prefix + 'frame.cut'].curveVertexCounts, [5, 5, 5]);
assert.ok(!draw(windowDoc, { opening: 'fixed' }, 0.5)[prefix + 'window-swing.projection']);
assert.deepEqual(draw(windowDoc, { width: 1.5 }, 0.5)[prefix + 'glazing.cut'].curveVertexCounts, [2, 2]);

// ---- Local vs storey cuts at every edge of both products (point 5) ----
for (const sill of [0.9, 1.1, 3.0]) {
  for (const edge of [0, 0.06, 0.12, 1.08, 1.14, 1.2]) {
    const local = draw(windowDoc, {}, edge);
    const storey = draw(windowDoc, {}, (sill + edge) - sill);
    assert.deepEqual(storey, local, `window edge ${edge} at sill ${sill}`);
  }
  // Symmetric lower and upper edges draw identically.
  assert.deepEqual(draw(windowDoc, {}, 0.06), draw(windowDoc, {}, 1.14));
  assert.deepEqual(draw(windowDoc, {}, 0.12), draw(windowDoc, {}, 1.08));
  assert.deepEqual(draw(windowDoc, {}, 0.06)[prefix + 'frame.cut'].curveVertexCounts, [5]);
  assert.deepEqual(draw(windowDoc, {}, 0.12)[prefix + 'frame.cut'].curveVertexCounts, [5, 5, 5]);
  assert.equal(Object.hasOwn(draw(windowDoc, {}, 0.12), prefix + 'glazing.cut'), false);
  assert.deepEqual(draw(windowDoc, {}, 0)[prefix + 'overhead.projection'].curveVertexCounts, [5]);
  assert.deepEqual(draw(windowDoc, {}, 1.2)[prefix + 'projection.projection'].curveVertexCounts, [5]);
}
for (const floorZ of [0, 0.9, 3.0]) {
  for (const edge of [0, 0.008, 2.06, 2.11]) {
    const local = draw(door, {}, edge);
    const storey = draw(door, {}, (floorZ + edge) - floorZ);
    assert.deepEqual(storey, local, `door edge ${edge} at floor ${floorZ}`);
  }
  assert.deepEqual(draw(door, {}, 0), {});
  assert.deepEqual(draw(door, {}, 0.008)[prefix + 'door-leaf.projection'].curveVertexCounts, [2]);
  assert.deepEqual(draw(door, {}, 2.06)[prefix + 'frame.cut'].curveVertexCounts, [5]);
  assert.equal(Object.hasOwn(draw(door, {}, 2.06), prefix + 'door-leaf.projection'), false);
  assert.deepEqual(draw(door, {}, 2.11), {});
}

// ---- Sweep min/default/max and meeting pairs: every combination fits and draws, or a named check refuses it ----
const rangePoints = (doc, id) => {
  const inp = doc.inputs[id];
  if (inp.type?.enum) return doc.enums[inp.type.enum].map((m) => m.id);
  if (!inp.range) return [si(inp.default)];
  return [...new Set([si(inp.range[0]), si(inp.default), si(inp.range[1])])];
};
const pairCases = (doc, pairs) => {
  const cases = [{}];
  for (const id of Object.keys(doc.inputs)) {
    const t = doc.inputs[id].type;
    if (t === 'material' || t?.slot) continue;
    for (const v of rangePoints(doc, id)) cases.push({ [id]: v });
  }
  for (const [a, b] of pairs) {
    for (const va of rangePoints(doc, a)) for (const vb of rangePoints(doc, b)) cases.push({ [a]: va, [b]: vb });
  }
  return cases;
};
const TOL = 1e-6;
const failedErrors = (doc, r) => Object.keys(r.checks).filter((id) => r.checks[id] === 'fail' && doc.checks[id].severity === 'error').sort();
const HANDLE = { projection: 0.065, roseDiameter: 0.052, leverLength: 0.12 };

function expectedWindowErrors(given, thickness) {
  const get = (id) => (Object.hasOwn(given, id) ? given[id] : windowDoc.inputs[id].default?.member ?? si(windowDoc.inputs[id].default));
  const [W, H, fw, fd, mw, sb, sd, gt, opening] = [
    'width', 'height', 'frameWidth', 'frameDepth', 'mullionWidth', 'sashBar', 'sashDepth', 'glazingThickness', 'opening',
  ].map(get);
  const sashes = W > 1.2 + TOL ? 2 : 1;
  const sashW = (W - 2 * fw - (sashes - 1) * mw) / sashes;
  const sashH = H - 2 * fw;
  const fail = [];
  if (!(fd <= thickness + TOL)) fail.push('fitsHost');
  if (!(sd + 0.01 <= fd + TOL)) fail.push('sashFits');
  if (!(sashW - 2 * sb >= 0.01 - TOL && sashH - 2 * sb >= 0.01 - TOL)) fail.push('sashRoom');
  if (opening !== 'fixed' && !(sb >= 0.052 - TOL && sashH >= 0.26 - TOL)) fail.push('handleOnStile');
  if (!(gt <= sd + TOL)) fail.push('glazingFits');
  return fail;
}

function verifyWindowCase(given, thickness = 0.3, expect = 'ok') {
  const rejected = checkValues(windowDoc, given);
  if (expect === 'range') { assert.equal(rejected, 'range', JSON.stringify(given)); return; }
  assert.equal(rejected, null, `unexpected value rejection ${rejected} for ${JSON.stringify(given)}`);
  const { ev, run } = evaluator(windowDoc, given, {}, { host: { thickness }, cut: { height: 0.5 } });
  const r = run();
  if (expect !== 'ok') {
    const wants = Array.isArray(expect) ? expect : [expect];
    assert.equal(r.geometry, false, `expected ${wants.join(', ')} to refuse ${JSON.stringify(given)}`);
    assert.deepEqual(failedErrors(windowDoc, r), [...wants].sort(), `refusing checks for ${JSON.stringify(given)}`);
    return;
  }
  assert.equal(r.geometry, true, `expected valid geometry for ${JSON.stringify(given)}, checks: ${JSON.stringify(r.checks)}`);
  const val = (name) => ev({ op: 'ref', args: [name] });
  const [W, H, fw, fd, mw, sb, sd, gt, sashes, sashW, sashH, opening] = [
    'width', 'height', 'frameWidth', 'frameDepth', 'mullionWidth', 'sashBar', 'sashDepth',
    'glazingThickness', 'sashes', 'sashWidth', 'sashHeight', 'opening',
  ].map(val);
  assert.ok(W - 2 * fw > 0.01 - TOL && H - 2 * fw > 0.01 - TOL, `frame opening degenerate: ${JSON.stringify(given)}`);
  assert.ok(sashW - 2 * sb >= 0.01 - TOL && sashH - 2 * sb >= 0.01 - TOL, `glass degenerate: ${JSON.stringify(given)}`);
  assert.ok(fd <= thickness + TOL && sd + 0.01 <= fd + TOL && gt <= sd + TOL, `depth collision: ${JSON.stringify(given)}`);
  if (opening !== 'fixed') {
    // Verify all three bound hardware dimensions (projection, roseDiameter, leverLength) and fit on stile/sill.
    const sites = sitesOf(windowDoc, given, thickness);
    assert.equal(sites.size, sashes, `handle count for ${JSON.stringify(given)}`);
    for (let i = 0; i < sashes; i++) {
      const site = sites.get(`handle:sash${i + 1}`);
      const proj = ev(site.op.values.projection);
      const rose = ev(site.op.values.roseDiameter);
      const lever = ev(site.op.values.leverLength);
      assert.equal(proj, HANDLE.projection, `window handle projection: ${JSON.stringify(given)}`);
      assert.equal(rose, HANDLE.roseDiameter, `window handle roseDiameter: ${JSON.stringify(given)}`);
      assert.equal(lever, HANDLE.leverLength, `window handle leverLength: ${JSON.stringify(given)}`);
      const [hx, , hz] = site.transform[3];
      const gx = fw + i * (sashW + mw);
      const stileLo = opening === 'left' ? gx + sashW - sb : gx;
      const stileHi = opening === 'left' ? gx + sashW : gx + sb;
      assert.ok(hx - rose / 2 >= stileLo - TOL && hx + rose / 2 <= stileHi + TOL, `window rose off stile: ${JSON.stringify(given)}`);
      assert.ok(hz + rose / 2 <= H - fw + TOL && hz - lever >= fw - TOL, `window handle hits sill/head: ${JSON.stringify(given)}`);
    }
  }
  for (const h of [-0.1, fw / 2, fw + sb / 2, H / 2, H + 0.1]) draw(windowDoc, given, h, thickness);
}

for (const c of pairCases(windowDoc, [
  ['width', 'frameWidth'], ['width', 'sashBar'], ['frameWidth', 'sashBar'], ['width', 'mullionWidth'],
  ['frameDepth', 'sashDepth'], ['sashDepth', 'glazingThickness'], ['height', 'frameWidth'], ['height', 'sashBar'],
  ['sashBar', 'opening'], ['height', 'opening'],
])) {
  const fails = expectedWindowErrors(c, 0.3);
  verifyWindowCase(c, 0.3, fails.length ? fails : 'ok');
}
// Exact float-noise, hardware collision and out-of-range boundary cases: each states 'ok' or the refusing check.
verifyWindowCase({ width: 0.4, frameWidth: 0.148, sashBar: 0.052 }, 0.3, 'sashRoom');
verifyWindowCase({ width: 0.4, frameWidth: 0.14, sashBar: 0.052 }, 0.3, 'ok');
verifyWindowCase({ frameDepth: 0.06, sashDepth: 0.05 }, 0.3, 'ok');
verifyWindowCase({ frameDepth: 0.059, sashDepth: 0.05 }, 0.3, 'sashFits');
verifyWindowCase({ height: 0.57, frameWidth: 0.155 }, 0.3, 'ok');
verifyWindowCase({ height: 0.4, frameWidth: 0.07, frameDepth: 0.14 }, 0.3, 'ok');
verifyWindowCase({ sashBar: 0.052, opening: 'left' }, 0.3, 'ok');
verifyWindowCase({ sashBar: 0.051, opening: 'left' }, 0.3, 'handleOnStile');
verifyWindowCase({ sashBar: 0.01 }, 0.3, 'range');

function expectedDoorErrors(given, thickness) {
  const get = (id) => (Object.hasOwn(given, id) ? given[id] : door.inputs[id].default?.member ?? si(door.inputs[id].default));
  const [W, H, fw, fdm, lt, uc, hh] = [
    'width', 'height', 'frameWidth', 'frameDepthMin', 'leafThickness', 'undercut', 'handleHeight',
  ].map(get);
  const fd = Math.max(thickness, fdm);
  const cw = W - 2 * fw;
  const fail = [];
  if (!(thickness >= 0.01 - TOL)) fail.push('hostPositive');
  if (!(cw >= 0.01 - TOL)) fail.push('clearWidthPositive');
  if (!(lt <= fd + TOL)) fail.push('leafFitsFrame');
  if (!(cw - 0.07 >= 0.026 - TOL)) fail.push('handleOnLeaf');
  if (!(hh >= Math.max(0.9, uc + 0.2) - TOL && hh <= H - fw - 0.2 + TOL)) fail.push('handleInLeaf');
  return fail;
}

function verifyDoorCase(given, thickness = 0.3, expect = 'ok') {
  const rejected = checkValues(door, given);
  if (expect === 'range') { assert.equal(rejected, 'range', JSON.stringify(given)); return; }
  assert.equal(rejected, null, `unexpected value rejection ${rejected} for ${JSON.stringify(given)}`);
  const { ev, run } = evaluator(door, given, {}, { host: { thickness }, cut: { height: 1.4 } });
  const r = run();
  if (expect !== 'ok') {
    const wants = Array.isArray(expect) ? expect : [expect];
    assert.equal(r.geometry, false, `expected ${wants.join(', ')} to refuse ${JSON.stringify(given)}`);
    assert.deepEqual(failedErrors(door, r), [...wants].sort(), `refusing checks for ${JSON.stringify(given)}`);
    return;
  }
  assert.equal(r.geometry, true, `expected valid geometry for ${JSON.stringify(given)}, checks: ${JSON.stringify(r.checks)}`);
  const val = (name) => ev({ op: 'ref', args: [name] });
  const [W, H, fw, lt, uc, fd, cw, lh] = [
    'width', 'height', 'frameWidth', 'leafThickness', 'undercut', 'frameDepth', 'clearWidth', 'leafHeight',
  ].map(val);
  assert.ok(thickness >= 0.01 - TOL && cw >= 0.01 - TOL && lh > 0.01 && lt <= fd + TOL, `door geometry invalid: ${JSON.stringify(given)}`);
  const sites = sitesOf(door, given, thickness);
  for (const name of ['handleInt', 'handleExt']) {
    const site = sites.get(name);
    const proj = ev(site.op.values.projection);
    const rose = ev(site.op.values.roseDiameter);
    const lever = ev(site.op.values.leverLength);
    assert.equal(proj, HANDLE.projection, `door ${name} projection: ${JSON.stringify(given)}`);
    assert.equal(rose, HANDLE.roseDiameter, `door ${name} roseDiameter: ${JSON.stringify(given)}`);
    assert.equal(lever, HANDLE.leverLength, `door ${name} leverLength: ${JSON.stringify(given)}`);
    const [hx, , hz] = site.transform[3];
    assert.ok(hx - rose / 2 >= fw - TOL && hx + rose / 2 <= W - fw + TOL, `door ${name} rose off leaf: ${JSON.stringify(given)}`);
    assert.ok(hz + rose / 2 <= H - fw + TOL && hz - lever >= uc - TOL, `door ${name} off leaf vertically: ${JSON.stringify(given)}`);
  }
  for (const h of [uc > 0.002 ? uc / 2 : 0.004, H / 2, H - fw / 2, H + 0.1]) draw(door, given, h, thickness);
}

for (const c of pairCases(door, [
  ['width', 'frameWidth'], ['frameDepthMin', 'leafThickness'], ['height', 'frameWidth'],
  ['height', 'undercut'], ['height', 'handleHeight'], ['frameWidth', 'handleHeight'], ['undercut', 'handleHeight'],
  ['width', 'hinge'], ['frameWidth', 'hinge'],
])) {
  const fails = expectedDoorErrors(c, 0.3);
  verifyDoorCase(c, 0.3, fails.length ? fails : 'ok');
}
verifyDoorCase({ leafThickness: 0.06, frameDepthMin: 0.06 }, 0.05, 'ok');
verifyDoorCase({ leafThickness: 0.061, frameDepthMin: 0.06 }, 0.05, 'leafFitsFrame');
verifyDoorCase({ handleHeight: 0.9 }, 0.3, 'ok');
verifyDoorCase({ handleHeight: 1.86 }, 0.3, 'ok');
verifyDoorCase({ handleHeight: 1.861 }, 0.3, 'handleInLeaf');
verifyDoorCase({ frameWidth: 0.46 }, 0.3, 'range');
verifyDoorCase({ undercut: -0.02 }, 0.3, 'range');

// Keep coverage for an instance-scoped enum and mirror in y on curves.
const mirroredY = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/mirror-y', version: '1.0.0',
  language: 'ifcx-param/1.1', class: 'IfcBuildingElementProxy',
  enums: { Face: ['front', 'back'] },
  inputs: { face: { type: { enum: 'Face' }, default: { enum: 'Face', member: 'front' }, scope: 'instance' } },
  representations: [{ identifier: 'FootPrint', targetView: 'PLAN_VIEW', ops: [
    { id: 'mark', op: 'group', emit: false, ops: [
      { id: 'seg', op: 'line', class: 'projection', style: 'swing', from: ['= 0 m', '= 0.3 m'], to: ['= 0 m', '= 1.3 m'] },
      { id: 'turn', op: 'arc', class: 'projection', style: 'swing', center: ['= 0 m', '= 0.3 m'], radius: '= 1 m', start: '= 0 deg', end: '= 90 deg' },
    ] },
    { id: 'placed', op: 'switch', on: '= face', cases: {
      front: { op: 'place', of: ['mark'] },
      back: { op: 'mirror', plane: { y: '= 0.15 m' }, of: ['mark'] },
    } },
  ] }],
}).doc;
const back = drawCurves(mirroredY.representations, evaluator(mirroredY, { face: 'back' }));
const backEmit = bakeCurves(emitRecords(mirroredY, { face: 'back' }, { representations: ['FootPrint'] }));
assert.deepEqual(back, backEmit);
const backPts = back[prefix + 'swing.projection'].points;
assert.deepEqual(backPts.slice(0, 2), [[0, 0, 0], [0, -1, 0]]);
assert.deepEqual([backPts[2], backPts[10]], [[0, -1, 0], [1, 0, 0]]);

function plate(product, title, width, panels) {
  const h = 88 + panels.length / 2 * 298;
  const lines = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="720" height="${h}" viewBox="0 0 720 ${h}">`,
    `<title>${title}, plan cut at 1400 mm</title>`,
    '<rect width="100%" height="100%" fill="#fafaf6"/>',
    '<g fill="#193345" font-family="sans-serif"><text x="30" y="36" font-size="21" font-weight="bold">' + title + '</text>',
    '<text x="30" y="61" font-size="14">Plan cut 1400 mm above floor   /   Wall 300 mm thick</text>',
    '<path d="M30 78H690" stroke="#a8bec2"/>',
  ];
  panels.forEach(([plan, label], i) => {
    const x = 180 + 360 * (i % 2); const y = 88 + 298 * Math.floor(i / 2);
    const base = product === 'window' ? 220 : i < 2 ? 245 : 74;
    lines.push(`<text x="${x}" y="${y + 276}" font-size="16" text-anchor="middle">${label}</text>`,
      `<g transform="translate(${x - width * 96} ${y + base}) scale(192 -192)" fill="none" stroke-linejoin="round">`,
      `<path d="M0 0h-.27v.3H0Z M${width} 0h.27v.3h-.27Z" fill="#dbe3e3"/>`);
    for (const [name, { points, curveVertexCounts }] of Object.entries(plan)) {
      let at = 0;
      for (const n of curveVertexCounts) {
        const xy = points.slice(at, at + n).map(([a, b]) => a + ',' + b).join(' ');
        at += n;
        const stroke = name.endsWith('frame.cut') ? '#193345' : name.endsWith('glazing.cut') ? '#177893' : '#bc4b24';
        const pen = n === 9 ? 'stroke-width=".009" stroke-dasharray=".034 .017"' : 'stroke-width=".015"';
        lines.push(`<polyline points="${xy}" stroke="${stroke}" ${pen}/>`);
      }
    }
    lines.push('</g>');
  });
  const svg = lines.join('\n') + '\n</g></svg>\n';
  const path = new URL('../plans/' + product + '.svg', import.meta.url);
  if (dir === '--write') writeFileSync(path, svg);
  else assert.equal(readFileSync(path, 'utf8'), svg, 'refresh the ' + product + ' plate with --write');
}

plate('door', 'Single-leaf door  /  985 × 2110 mm', 0.985, doors);
plate('window', 'Casement window  /  900 × 1200 mm', 0.9, windows);
