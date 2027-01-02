/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cross-check the two JavaScript paths, and the written Rust layers when given their directory.
// With --write, draw the published plates from the runs, including the actual polygonal arcs.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { lower, evaluator, evalIfc } from './lib.mjs';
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

function draw(doc, values, height) {
  const context = { host: { thickness: 0.3 }, cut: { height } };
  const actual = drawCurves(doc.representations, evaluator(doc, values, {}, context));
  // Only the plan entries are in the scope of this comparison. Body uses shared hardware.
  const plan = { ...doc, interface: {}, representations: doc.representations.filter((r) => r.identifier === 'FootPrint') };
  const records = emitRecords(plan, values, { representations: ['FootPrint'] }, {}, context);
  assert.deepEqual(bakeCurves(records), actual);
  return actual;
}

function sitesOf(doc, values) {
  const { evWith } = evaluator(doc, values, {}, { host: { thickness: 0.3 }, cut: { height: 0.5 } });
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
    for (const [product, worldM, handles] of expectedHandles) {
      const parent = nodes.get(product);
      assert.deepEqual(parent.attributes['usd::xformop'].transform, worldM, `${product} placement`);
      for (const [name, expectedLocal, expectedWorld] of handles) {
        const child = nodes.get(parent.children[name]);
        assert.ok(child, `missing generated child ${name} on ${product}`);
        const local = child.attributes['usd::xformop'].transform;
        assertNear(local[3].slice(0, 3), expectedLocal, `${product}/${name} stored local origin`);
        assertNear(applyMatrix(worldM, local[3].slice(0, 3)), expectedWorld, `${product}/${name} stored world origin`);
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

  // Independently calculated door OperationType, handle positions, hinge, leaf and arc in world coordinates.
  const opType = hand === 'left' ? 'SINGLE_SWING_LEFT' : 'SINGLE_SWING_RIGHT';
  assert.equal(evalIfc(door, 'type', evaluator(door, { hinge: hand }, {}, { host: { thickness: 0.3 } }).ev).type.OperationType, opType);

  const doorLatchX = hand === 'left' ? 0.935 - 0.07 : 0.05 + 0.07;
  const doorLocalHandles = {
    handleInt: [doorLatchX, 0.3, 1.05],
    handleExt: [doorLatchX, 0.26, 1.05],
  };
  const doorWorldHandles = place === 'normal'
    ? (hand === 'left'
      ? { handleInt: [1.865, 0.3, 1.05], handleExt: [1.865, 0.26, 1.05] }
      : { handleInt: [1.12, 0.3, 1.05], handleExt: [1.12, 0.26, 1.05] })
    : (hand === 'left'
      ? { handleInt: [1.12, 0, 1.05], handleExt: [1.12, 0.04, 1.05] }
      : { handleInt: [1.865, 0, 1.05], handleExt: [1.865, 0.04, 1.05] });
  for (const name of ['handleInt', 'handleExt']) {
    const localOrigin = doorSites.get(name).transform[3].slice(0, 3);
    assertNear(localOrigin, doorLocalHandles[name], `door ${hand} ${place} ${name} local`);
    assertNear(applyMatrix(doorM, localOrigin), doorWorldHandles[name], `door ${hand} ${place} ${name} world`);
  }

  // Independently calculated window handle position: centered on the 60 mm latch stile.
  const winLocalHandle = [hand === 'left' ? 0.81 : 0.09, 0.175, 0.6];
  const winWorldHandle = [hand === 'left' ? 3.81 : 3.09, 0.175, 1.5];
  const winOrigin = winSites.get('handle:sash1').transform[3].slice(0, 3);
  assertNear(winOrigin, winLocalHandle, `window ${hand} handle local`);
  assertNear(applyMatrix(windowPlacement, winOrigin), winWorldHandle, `window ${hand} handle world`);

  const d = draw(door, { hinge: hand }, 1.4);
  const w = draw(windowDoc, { opening: hand }, 0.5);
  compareLayer(hand, place, 1.4, { door: d, window: w }, [
    ['door', doorM, ['handleInt', 'handleExt'].map((n) => [n, doorLocalHandles[n], doorWorldHandles[n]])],
    ['window', windowPlacement, [['handle:sash1', winLocalHandle, winWorldHandle]]],
  ], opType);

  assert.deepEqual(d[prefix + 'frame.cut'].curveVertexCounts, [5, 5]);
  // Compare world positions of hinge, leaf tip and arc ends for both hands in both placements.
  const [hingeW, freeW, tipW] = place === 'normal'
    ? (hand === 'left' ? [[1.05, 0.3], [1.935, 0.3], [1.05, 1.185]] : [[1.935, 0.3], [1.05, 0.3], [1.935, 1.185]])
    : (hand === 'left' ? [[1.935, 0], [1.05, 0], [1.935, -0.885]] : [[1.05, 0], [1.935, 0], [1.05, -0.885]]);
  const leafW = d[prefix + 'door-leaf.projection'].points.map((p) => applyMatrix(doorM, p).slice(0, 2));
  assertNear(leafW[0], hingeW, `door ${hand} ${place} hinge`, 1e-6);
  assertNear(leafW[1], tipW, `door ${hand} ${place} leaf tip`, 1e-6);
  const arcW = d[prefix + 'door-swing.projection'].points.map((p) => applyMatrix(doorM, p).slice(0, 2));
  const endsW = hand === 'left' ? [freeW, tipW] : [tipW, freeW];
  assert.equal(arcW.length, 9);
  assertNear(arcW[0], endsW[0], `door ${hand} ${place} arc start`, 1e-6);
  assertNear(arcW[8], endsW[1], `door ${hand} ${place} arc end`, 1e-6);
  for (const [a, b] of arcW) assert.ok(Math.abs(Math.hypot(a - hingeW[0], b - hingeW[1]) - 0.885) < 1e-6);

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

// Window and door cut heights: undercut (4 mm), below sill (800 mm), sill (930 mm), glazing (1300 mm),
// solid door head (2080 mm) and above both heads (2200 mm).
for (const [cut, winStyle, winCounts] of [
  [0.004, 'overhead.projection', [5]],
  [0.8, 'overhead.projection', [5]],
  [0.93, 'frame.cut', [5]],
  [1.3, 'glazing.cut', [2]],
  [2.08, 'frame.cut', [5]],
  [2.2, 'projection.projection', [5]],
]) {
  const w = draw(windowDoc, {}, cut - 0.9);
  const d = draw(door, {}, cut);
  assert.deepEqual(w[prefix + winStyle].curveVertexCounts, winCounts);
  assert.equal(Object.hasOwn(w, prefix + 'glazing.cut'), cut === 1.3);
  if (cut === 0.93) assert.deepEqual(w[prefix + 'window-swing.projection'].curveVertexCounts, [2, 9]);
  if (cut === 0.004) {
    // Undercut region: jambs cut, leaf sits above the cut plane.
    assert.deepEqual(d[prefix + 'frame.cut'].curveVertexCounts, [5, 5]);
    assert.equal(Object.hasOwn(d, prefix + 'door-leaf.projection'), false);
    assert.equal(Object.hasOwn(d, prefix + 'door-swing.projection'), false);
  } else if (cut === 2.08) {
    // Solid head region: one full rectangle across the opening, no jambs or leaf.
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
