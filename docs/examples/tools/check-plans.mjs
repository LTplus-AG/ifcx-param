/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cross-check the two JavaScript paths, and the written Rust layers when given their directory.
// With --write, draw the published plates from the runs, including the actual polygonal arcs.
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { lower, evaluator } from './lib.mjs';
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
const swings = ['inward', 'outward'];

function draw(doc, values, height) {
  const context = { host: { thickness: 0.3 }, cut: { height } };
  const actual = drawCurves(doc.representations, evaluator(doc, values, {}, context));
  // Only the plan entries are in the scope of this comparison. Body uses shared hardware.
  const plan = { ...doc, interface: {}, representations: doc.representations.filter((r) => r.identifier === 'FootPrint') };
  const records = emitRecords(plan, values, { representations: ['FootPrint'] }, {}, context);
  assert.deepEqual(bakeCurves(records), actual);
  return actual;
}

function compareLayer(hand, swing, cut, expected) {
  if (!dir || dir === '--write') return;
  const file = read(join(dir, 'openings-' + [hand, swing, cut].join('-') + '.ifcx'));
  const nodes = new Map(file.data.map((node) => [node.path, node]));
  for (const [path, plan] of Object.entries(expected)) {
    const curves = {};
    for (const [name, child] of Object.entries(nodes.get(path).children)) {
      if (name.startsWith(prefix)) curves[name] = nodes.get(child).attributes['usd::usdgeom::basiscurves'];
    }
    assert.deepEqual(curves, plan, path + ' at ' + cut + ' m, ' + hand + ' ' + swing);
  }
}

// Measure from the two jambs, independent of the evaluator's derived values.
const handles = (doc, values) => {
  const { evWith } = evaluator(doc, values, {}, { host: { thickness: 0.3 }, cut: { height: 0.5 } });
  return [...generatedSites(doc.representations, evWith).keys()].sort();
};
assert.deepEqual(handles(windowDoc, { opening: 'fixed' }), []);
const doors = []; const windows = [];
for (const swing of swings) for (const hand of hands) {
  assert.deepEqual(handles(door, { hinge: hand, swing }), ['handleExt', 'handleInt']);
  assert.deepEqual(handles(windowDoc, { opening: hand }), ['handle:sash1']);
  const d = draw(door, { hinge: hand, swing }, 1.4);
  const w = draw(windowDoc, { opening: hand }, 0.5);
  compareLayer(hand, swing, 1.4, { door: d, window: w });
  const [x, free] = hand === 'left' ? [0.05, 0.935] : [0.935, 0.05];
  const [face, tip] = swing === 'inward' ? [0.3, 1.185] : [0, -0.885];
  assert.deepEqual(d[prefix + 'frame.cut'].curveVertexCounts, [5, 5]);
  assert.deepEqual(d[prefix + 'door-leaf.projection'].points, [[x, face, 0], [x, tip, 0]]);
  const arc = d[prefix + 'door-swing.projection'].points;
  const ends = [[free, face, 0], [x, tip, 0]];
  if ((hand === 'right') !== (swing === 'outward')) ends.reverse();
  assert.equal(arc.length, 9);
  assert.deepEqual([arc[0], arc[8]], ends);
  for (const [a, b] of arc) assert.ok(Math.abs(Math.hypot(a - x, b - face) - 0.885) < 1e-6);
  doors.push([d, hand + ' hinge, ' + swing]);
  if (swing === 'inward') {
    assert.deepEqual(w[prefix + 'frame.cut'].curveVertexCounts, [5, 5, 5, 5]);
    assert.deepEqual(w[prefix + 'glazing.cut'].points, [[0.11, 0.15, 0], [0.79, 0.15, 0]]);
    const sash = w[prefix + 'window-swing.projection'];
    assert.deepEqual(sash.curveVertexCounts, [2, 9]);
    const hinge = hand === 'left' ? 0.06 : 0.84;
    assert.deepEqual(sash.points.slice(0, 2), [[hinge, 0.185, 0], [hinge, 0.965, 0]]);
    windows.push([w, hand + ' hinge']);
  }
}

for (const [cut, style, counts] of [[0.8, 'overhead.projection', [5]], [0.93, 'frame.cut', [5]],
  [1.3, 'glazing.cut', [2]], [2.2, 'projection.projection', [5]]]) {
  const w = draw(windowDoc, {}, cut - 0.9);
  const d = draw(door, {}, cut);
  assert.deepEqual(w[prefix + style].curveVertexCounts, counts);
  assert.equal(Object.hasOwn(w, prefix + 'glazing.cut'), cut === 1.3);
  if (cut === 0.93) assert.deepEqual(w[prefix + 'window-swing.projection'].curveVertexCounts, [2, 9]);
  if (cut === 2.2) assert.deepEqual(d, {});
  compareLayer('left', 'inward', cut, { door: d, window: w });
}
assert.deepEqual(draw(windowDoc, {}, 0.08)[prefix + 'frame.cut'].curveVertexCounts, [5, 5, 5]);
assert.ok(!draw(windowDoc, { opening: 'fixed' }, 0.5)[prefix + 'window-swing.projection']);
assert.deepEqual(draw(windowDoc, { width: 1.5 }, 0.5)[prefix + 'glazing.cut'].curveVertexCounts, [2, 2]);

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
