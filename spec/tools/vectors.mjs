/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds the vectors in spec/vectors/ from geometry.mjs and checks that the files match.
//   node tools/vectors.mjs           check (CI)
//   node tools/vectors.mjs --write   regenerate
// Numbers whose exact binary64 value matters are strings, written as JavaScript writes them
// (shortest round trip; "-0" for negative zero). sin and cos are the pinned ones of trig.mjs.

import { readFileSync, writeFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import * as G from './geometry.mjs';
import * as pinned from './trig.mjs';
import * as axes from './frame-axes.mjs';
import { uuidv5, URL_NS, ID_NS, globalId } from '../../docs/examples/tools/canon.mjs';
import { cylinderDown, hollowBend, translate, usdMesh, box, stats } from '../../docs/examples/tools/mesh.mjs';

const DIR = new URL('../vectors/', import.meta.url);
const s = (x) => (Object.is(x, -0) ? '-0' : String(x));
const S = (v) => (Array.isArray(v) ? v.map(S) : typeof v === 'number' ? s(v) : v);
const N = (v) => (Array.isArray(v) ? v.map(N) : typeof v === 'string' ? Number(v) : v);
const errorOf = (f) => {
  try { f(); } catch (e) { if (e instanceof G.GeometryError) return e.message; throw e; }
  throw new Error('an error case did not fail');
};
const mapVals = (o, f) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, f(v, k)]));
const strFrame = (f) => mapVals(f, (v, k) => (k === 'mirror' ? mapVals(v, S) : S(v)));
const numFrame = (f) => mapVals(f, (v, k) => (k === 'mirror' ? mapVals(v, N) : N(v)));
const strOp = (o) => mapVals(o, (v, k) => (k === 'op' ? v : k === 'profile' ? strOp(v) : k === 'at' ? strFrame(v) : S(v)));
const SOLIDS = { block: G.block, extrude: G.extrude, revolve: G.revolve };
const solid = (op) => {
  if (!Object.hasOwn(SOLIDS, op.op)) throw new Error(`no solid op ${op.op}`);
  return SOLIDS[op.op](op, pinned);
};

// ---- identity.json ----

const OCC = 'aad3cf1a-bd58-4c55-825a-21ebfacaa264'; // the window occurrence in casement-in-wall.ifcx
const EXAMPLE = JSON.parse(readFileSync(new URL('../../docs/examples/casement-in-wall.ifcx', import.meta.url))).data;
const exampleNode = (path) => EXAMPLE.find((n) => n.path === path);
// Block bounds whose x1 rounds differently from x0 + (x1 - x0), as a rectangle of that size gives;
// x1 × 1e6 is 1.5000000000000002, not a tie, so the tie rule plays no part.
const KEPT = { name: 'block bounds kept, not origin plus size', op: { op: 'block', x: [-0.3, 0.0000015000000000000002], y: [0, 1], z: [0.5, 1] } };
const P = '0b9e3c52-7f0a-4d4e-9a51-3c1f8e2d6a70';
const idCase = (name, parentPath, steps) => ({ name, parentPath, steps, ...G.identity(parentPath, steps) });
const nested = G.identity(P, [{ op: 'sash', keys: [] }]).path;
const identity = {
  spec: 'spec/transforms-identity.md#generated-identity',
  namespace: { url: URL_NS, name: 'urn:ifcx-param:identity:1', uuid: uuidv5(URL_NS, 'urn:ifcx-param:identity:1') },
  cases: [
    idCase('casement handle, first sash (casement-in-wall.ifcx)', OCC, [{ op: 'handle', keys: ['sash1'] }]),
    idCase('casement handle, second sash (casement-in-wall.ifcx)', OCC, [{ op: 'handle', keys: ['sash2'] }]),
    idCase('shared use outside a repeat', P, [{ op: 'handle', keys: [] }]),
    idCase('two nested repeats, outermost key first', P, [{ op: 'post', keys: ['r1', 'c2'] }]),
    idCase('through a non-shared use, keys at both levels', P, [{ op: 'leaf', keys: ['left'] }, { op: 'handle', keys: ['h1'] }]),
    idCase('the same use through a second non-shared use', P, [{ op: 'leaf', keys: ['right'] }, { op: 'handle', keys: ['h1'] }]),
    idCase('through a non-shared use, no repeats', P, [{ op: 'leaf', keys: [] }, { op: 'handle', keys: [] }]),
    idCase('parent is a generated child', nested, [{ op: 'handle', keys: [] }]),
    idCase('parent path with uppercase letters, taken as written', P.toUpperCase(), [{ op: 'handle', keys: [] }]),
    idCase('key with every allowed character class', P, [{ op: 'handle', keys: ['Az09_.-'] }]),
    idCase('key of 64 characters', P, [{ op: 'handle', keys: ['k'.repeat(64)] }]),
  ],
  errors: [
    ['empty key', ''], ['key of 65 characters', 'k'.repeat(65)], ['key with a slash', 'a/b'],
    ['key with a colon', 'a:b'], ['key with a tilde', 'a~b'], ['key with a space', 'a b'], ['key outside ASCII', 'é'],
  ].map(([name, key]) => ({ name, parentPath: P, steps: [{ op: 'handle', keys: [key] }],
    error: errorOf(() => G.identity(P, [{ op: 'handle', keys: [key] }])) })),
  globalIds: ['00000000-0000-0000-0000-000000000000', 'ffffffff-ffff-ffff-ffff-ffffffffffff',
    '00000000-0000-0000-0000-00000000003f', '40000000-0000-0000-0000-000000000000', ID_NS]
    .map((path) => ({ path, globalId: globalId(path) })),
};

// ---- transforms.json ----

const tCase = (name, frames, point) => {
  const F = frames.map(G.recordFrame);
  return { name, frames: frames.map(strFrame), point: S(point),
    axes: F.map((f) => ({ x: S(f.x), y: S(f.y), z: S(f.z) })), result: S(G.applyAll(F, point)) };
};
// The bound on |a · r| / (|a| × |r|), 2^-44 (Annex C item 35), and the next double. With axis
// [0, 0, 1] and refDirection [1, 0, z], |a| and |r| round to 1, so the test compares |z| with it.
const BOUND = G.AXIS_BOUND; const PAST = 5.684341886080803e-14;
const deg = (d) => d * 0.017453292519943295;
const quarter = (d, e) => ({ axis: [pinned.cos(deg(d)), pinned.sin(deg(d)), 0], refDirection: [pinned.cos(e), pinned.sin(e), 0] });
// Frames the bound accepts and the exact test a · r = 0 rejects.
const accepted = [
  ['orthogonal in decimals, not in binary64', { axis: [0.1, 1, 0], refDirection: [3, -0.3, 0] }],
  ['axes at t and t + 90 deg, the sum rounded: the worst of the search', quarter(227.9121, deg(227.9121) + deg(90))],
  ['axes at 221.8402 deg and 311.8402 deg, each its own literal: the worst of the search', quarter(221.8402, deg(221.8402 + 90))],
  ['axes multiplied out from three turns: the worst of the search', axes.turned(3.6343160045131087, 5.534077398199512, 5.8267537485662775)],
  ['axes of 64 composed frames of one turn', axes.repeated(...axes.WORST_REPEATED[1])],
  ['sin 180 deg the only product that is not 0', { axis: [0, 0, 1], refDirection: [pinned.cos(Math.PI), 0, pinned.sin(Math.PI)] }],
  ['skewed by the bound', { axis: [0, 0, 1], refDirection: [1, 0, BOUND] }],
  ['skewed by the bound the other way', { axis: [0, 0, 1], refDirection: [1, 0, -BOUND] }],
  ['long axes, whose a · r of 1e-8 is small beside their lengths', { axis: [1000, 0, 0], refDirection: [1e-11, 1000, 0] }],
  ['short axes, whose sums of squares would underflow multiplied', { axis: [1e-150, 0, 0], refDirection: [1e-166, 1e-150, 0] }],
  ['within the bound as rounded, past it with fused multiply-add', { axis: [0.92, -0.67, 0.72], refDirection: [0.81, -0.41, -1.4165277777775989] }],
  ['within the bound summed from the left, past it from the right', { axis: [-0.75, -0.7, -0.82], refDirection: [0.9, 0.08, -0.891463414634262] }],
];
const placement = (frames) => S(G.xformop(G.compose(frames.map(G.recordFrame))));
const pCase = (name, frames) => ({ name, frames: frames.map(strFrame), transform: placement(frames) });
const transforms = {
  spec: 'spec/transforms-identity.md#frames',
  cases: [
    tCase('origin only keeps the parent axes', [{ origin: [0.1, 0.2, 0.3] }], [1, 2, 3]),
    tCase('basin tail frame', [{ origin: [0, -0.2, -0.15], axis: [0, 0, -1], refDirection: [1, 0, 0] }], [0.02, 0.01, 0.1]),
    tCase('elbow frame', [{ origin: [-0.042, -0.042, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] }], [0.056, 0.0014, -0.03]),
    tCase('unnormalised integer axes', [{ origin: [1, 0, 0], axis: [0, 0, 2], refDirection: [3, 4, 0] }], [1, 1, 1]),
    tCase('diagonal axes', [{ origin: [0, 0, 0], axis: [1, 1, 0], refDirection: [1, -1, 0] }], [0.3, 0.7, 0.1]),
    tCase('signed zero in the origin', [{ origin: [-0, 0, -0], axis: [0, 0, 1], refDirection: [1, 0, 0] }], [-0, 0, 0.5]),
    tCase('op frame inside a group frame, innermost first', [
      { origin: [0.01, 0.02, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] },
      { origin: [1, 2, 3], axis: [0, 0, 1], refDirection: [0, 1, 0] }], [0.5, 0.25, 0.125]),
    ...accepted.map(([name, f]) => tCase(name, [{ origin: [0, 0, 0], ...f }], [1, 2, 3])),
    // The planes of a `mirror` (1.1): 2 × c, then minus p, each rounded once.
    tCase('mirror plane normal to x', [{ mirror: { x: 0.45 } }], [0.1, 0.2, 0.3]),
    tCase('mirror plane normal to y at 0', [{ mirror: { y: 0 } }], [0.1, 0.2, -0]),
    tCase('mirror plane normal to z, where c - p + c is another number', [{ mirror: { z: 0.1 } }], [0.1, 0.2, 0.7]),
    tCase('op frame, mirror plane, frame of the mirror, innermost first', [
      { origin: [0.01, 0.02, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] }, { mirror: { x: 0.3 } },
      { origin: [1, 2, 3], axis: [0, 0, 1], refDirection: [0, 1, 0] }], [0.5, 0.25, 0.125]),
  ],
  placements: [
    pCase('handle:sash1 (casement-in-wall.ifcx): use frame in the sash group', [
      { origin: [0.6499999999999999 - 0.06 / 2, 0.01 + 0.05, (1.2 - 2 * 0.06) / 2], axis: [0, 1, 0], refDirection: [1, 0, 0] },
      { origin: [0.06, 0.11499999999999999, 0.06] }]),
    pCase('rotated use frame inside a rotated group', [
      { origin: [0.1, 0.2, 0.3], axis: [0, 1, 0], refDirection: [1, 0, 0] },
      { origin: [1, 2, 3], axis: [0, 0, 1], refDirection: [0, 1, 0] },
      { origin: [-0.5, 0, 0], axis: [1, 1, 0], refDirection: [1, -1, 0] }]),
    // Under a `mirror` (1.1) local x is negated, which keeps the placement rigid.
    pCase('mirrored use, its own frame turned', [
      { origin: [0.61, 0.06, 0.54], axis: [0, 1, 0], refDirection: [1, 0, 0] }, { mirror: { x: 0.6 } },
      { origin: [0.06, 0.115, 0.06] }]),
    pCase('use without a frame, mirrored in y', [{ mirror: { y: 0.1 } }]),
    pCase('two mirror planes, which leave local x', [
      { origin: [0.1, 0.2, 0.3], axis: [0, 1, 0], refDirection: [1, 0, 0] }, { mirror: { x: 0.5 } },
      { origin: [1, 2, 3], axis: [0, 0, 1], refDirection: [0, 1, 0] }, { mirror: { z: 1 } }]),
    pCase('signed zero in a placement, written as 0', [{ origin: [-0, 0.1, -0] }]),
    pCase('signed zero in a placement axis, written as 0', [{ origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, -0, 0] }]),
  ],
  errors: [
    ['zero axis', { axis: [0, 0, 0], refDirection: [1, 0, 0] }],
    ['zero refDirection', { axis: [0, 0, 1], refDirection: [0, 0, 0] }],
    ['axes not orthogonal', { axis: [0, 0, 1], refDirection: [1, 0, 1] }],
    ['axis overflows', { axis: [1e300, 0, 0], refDirection: [0, 1, 0] }],
    ['axis underflows to a subnormal length', { axis: [3e-162, 0, 0], refDirection: [0, 1, 0] }],
    ['skewed by the double after the bound', { axis: [0, 0, 1], refDirection: [1, 0, PAST] }],
    ['skewed by the double after the bound the other way', { axis: [0, 0, 1], refDirection: [1, 0, -PAST] }],
    ['skewed by 0.001 deg', { axis: [0, 0, 1], refDirection: [1, 0, deg(0.001)] }],
    ['axes of three turns written to ten decimals', mapVals(axes.turned(0.5, 1, 1.5), (v) => v.map((x) => Number(x.toFixed(10))))],
    ['short axes 0.6 deg off, whose a · r of 1e-22 is large beside their lengths', { axis: [1e-10, 0, 0], refDirection: [1e-12, 1e-10, 0] }],
    ['shortest axes, 8 times past a bound that is subnormal: 0 for both if subnormals are flushed', { axis: [2 ** -511, 0, 0], refDirection: [2 ** -552, 2 ** -511, 0] }],
    ['long axes, whose sums of squares would overflow multiplied', { axis: [1e150, 0, 0], refDirection: [1e140, 1e150, 0] }],
    ['past the bound as rounded, within it with fused multiply-add', { axis: [-0.37, -0.12, -0.18], refDirection: [0.82, 0.98, -2.3388888888892496] }],
    ['past the bound summed from the left, within it from the right', { axis: [0.41, 0.96, -0.59], refDirection: [0.47, -0.28, -0.12898305084752268] }],
    // Annex C item 72: both or neither; one alone is a load error.
    ['axis without refDirection', { axis: [0, 0, 1] }],
    ['refDirection without axis', { refDirection: [1, 0, 0] }],
  ].map(([name, f]) => ({ name, frame: strFrame(f), error: errorOf(() => G.frame(f)) })),
};

// ---- meshes.json ----

// With `envelope`, a kind, the op is an envelope of it, whose one frame is its `at`.
const mCase = (name, op, frames = [], envelope) => {
  const baked = G.bake(envelope ? G.envelope(envelope, op, pinned) : solid(op), frames.map(G.recordFrame));
  return { name, ...(envelope && { envelope }), op: strOp(op), frames: frames.map(strFrame), points: S(baked.points), faceVertexIndices: baked.faceVertexIndices };
};
// The largest extent e with 2 × (e × e) finite, and the next double (O7, ruled 2026-12-11).
const EXTENT = 9.480751908109176e153; const EXTENT_OVER = 9.480751908109177e153;
const DEG90 = Math.PI / 2;
// Frames that keep the profile plane: turned about z, and turned over (local z along the plane's -z).
const turned = (origin, refDirection) => ({ origin, axis: [0, 0, 1], refDirection });
const over = (origin, refDirection) => ({ origin, axis: [0, 0, -1], refDirection });
const door = [[0, 0], [0.05, 0], [0.05, 2.05], [0.95, 2.05], [0.95, 0], [1, 0], [1, 2.1], [0, 2.1]];
// Rolled sections with parallel flanges: b wide, h high, a web w and a flange f thick. An I and a T
// with a corner of their box at the origin, and an HEA 200 (190 x 200 x 6.5 x 10 mm) about its centre.
const iSection = (b, h, w, f) => { const l = (b - w) / 2; const r = l + w;
  return [[0, 0], [b, 0], [b, f], [r, f], [r, h - f], [b, h - f], [b, h], [0, h], [0, h - f], [l, h - f], [l, f], [0, f]]; };
const tSection = (b, h, w, f) => { const l = (b - w) / 2; const r = l + w;
  return [[l, 0], [r, 0], [r, h - f], [b, h - f], [b, h], [0, h], [0, h - f], [l, h - f]]; };
const HEA200 = [[-0.1, -0.095], [0.1, -0.095], [0.1, -0.085], [0.00325, -0.085], [0.00325, 0.085], [0.1, 0.085],
  [0.1, 0.095], [-0.1, 0.095], [-0.1, 0.085], [-0.00325, 0.085], [-0.00325, -0.085], [-0.1, -0.085]];
const turnedBy = (frame, u, deg) => { const t = deg * 0.017453292519943295; return frame([u, 0, 0], [pinned.cos(t), pinned.sin(t), 0]); };
// Each section at an angle where the placed points have no ear, so a tool that clips them fails:
// extruded and revolved by 45 deg, turned and turned over.
const placedSections = [
  ...[['an I section', iSection], ['a T section', tSection]].flatMap(([name, section]) => { const big = section(1, 2, 0.2, 0.2); const small = section(0.3, 0.3, 0.02, 0.04);
    return [['extrude', 'turned', small, 0.25, 165], ['extrude', 'turned over', small, 0.25, 203],
      ['revolve', 'turned', big, 3, 267], ['revolve', 'turned over', small, 2, 249]].map((c) => [name, ...c]); }),
  ['an HEA 200', 'extrude', 'turned', HEA200, 0, 36], ['an HEA 200', 'extrude', 'turned over', HEA200, 0, 41],
  ['an HEA 200', 'revolve', 'turned', HEA200, 2, 127], ['an HEA 200', 'revolve', 'turned over', HEA200, 2, 127],
].map(([name, op, how, points, u, deg]) => [`${op} of ${name} ${how} by ${deg} deg, whose placed points have no ear`,
  { op, ...(op === 'extrude' ? { depth: 1 } : { angle: DEG90 / 2 }),
    profile: { op: 'polygon', at: turnedBy(how === 'turned' ? turned : over, u, deg), points } }]);
// Points on a slanted line, rounded off it so that the outline has ears as given and none once
// mirrored and reversed: a tool that clips the outline turned over fails.
const ONE_WAY = [[0, 0], [0.5, 0.3], [1, 0.6], [1.5, 0.9], [-0.4, 0]];
const oneWayEars = [
  ['extrude of a polygon turned over by its frame, with ears as given and none in the reversed order',
    { op: 'extrude', depth: 1, profile: { op: 'polygon', at: over([0, 0, 0], [1, 0, 0]), points: ONE_WAY } }],
  ['revolve of a polygon turned over by 30 deg, with ears as given and none in the reversed order',
    { op: 'revolve', angle: DEG90 / 2, profile: { op: 'polygon', at: turnedBy(over, 2, 30), points: ONE_WAY } }],
];

// Outlines with points on the axis (ops.md, Solids, revolve): an edge there, a point where the outline
// only touches it, an inner outline there, and a point that is only close to it and so keeps its ring.
const FULL = 2 * Math.PI;
const vessel = [[0, 0], [0.3, 0.1], [0.3, 0.8], [0, 0.9]];
// Three points on the line u = v, one a rounding away from it. A turn by 45 deg takes them to u = 0 in binary64.
const ON_LINE = [[1.3, 1.3], [4.3, 1.3], [3.4000000000000004, 3.4000000000000004], [1.7000000000000002, 1.7000000000000004]];
const touching = [[0, 0.5], [0.4, 0], [0.4, 1]];
const onAxis = [
  ['revolve of a rectangle on the axis by 90 deg: the two caps share the edge on the axis', { op: 'revolve', angle: DEG90,
    profile: { op: 'rectangle', x: 0.2, y: 0.1 } }],
  ['revolve of a polygon by 360 deg, a pole at each end', { op: 'revolve', angle: FULL, profile: { op: 'polygon', points: vessel } }],
  ['revolve of a polygon by 90 deg, a pole at each end, the first point off the axis', { op: 'revolve', angle: DEG90,
    profile: { op: 'polygon', points: [...vessel.slice(1), vessel[0]] } }],
  ['revolve of a polygon by 360 deg that touches the axis in one point', { op: 'revolve', angle: FULL, profile: { op: 'polygon', points: touching } }],
  ['revolve of a circle by 90 deg that touches the axis in one point of its ring', { op: 'revolve', angle: DEG90,
    profile: { op: 'circle', radius: 0.05, origin: [0.05, 0] } }],
  ['revolve of a hollow rectangle by 360 deg, its outer outline on the axis', { op: 'revolve', angle: FULL,
    profile: { op: 'rectangleHollow', x: 0.2, y: 0.1, wall: 0.02 } }],
  ['revolve of a hollow rectangle by 90 deg, its outer outline on the axis', { op: 'revolve', angle: DEG90,
    profile: { op: 'rectangleHollow', x: 0.2, y: 0.1, wall: 0.02 } }],
  ['revolve of a polygon by 90 deg that its frame turns over onto the axis', { op: 'revolve', angle: DEG90,
    profile: { op: 'polygon', at: over([0.3, 0, 0], [-1, 0, 0]), points: vessel.map(([u, v]) => [0.3 - u, v]) } }],
  ['revolve of a polygon by 360 deg with a point 1e-9 m from the axis, which keeps its ring', { op: 'revolve', angle: FULL,
    profile: { op: 'polygon', points: [[1e-9, 0], [0.3, 0.1], [0, 0.2]] } }],
  ['revolve of a polygon by 360 deg with a point at cos(90 deg) m from the axis, which keeps its ring', { op: 'revolve', angle: FULL,
    profile: { op: 'polygon', points: [[pinned.cos(Math.PI / 2), 0], [0.3, 0.1], [0, 0.2]] } }],
  ['revolve of a polygon by 360 deg with a point between two others on the axis, which no triangle uses', { op: 'revolve', angle: FULL,
    profile: { op: 'polygon', points: [[0, 0], [1, 0], [1, 1], [0, 1], [0, 0.5]] } }],
  // The frame moves points onto the axis or off it, so points counted before it are too many or too few.
  ['revolve of a rectangle by 360 deg that its frame moves off the axis', { op: 'revolve', angle: FULL,
    profile: { op: 'rectangle', at: { origin: [1, 0, 0] }, x: 2, y: 1 } }],
  ['revolve of a rectangle by 360 deg that its frame moves onto the axis', { op: 'revolve', angle: FULL,
    profile: { op: 'rectangle', at: { origin: [-1, 0, 0] }, x: 2, y: 1, origin: [1, 0] } }],
  ['revolve of a polygon by 90 deg whose frame rounds three points onto the axis: both caps leave out the triangle between them', { op: 'revolve', angle: DEG90,
    profile: { op: 'polygon', at: turned([0, 0, 0], [1, 1, 0]), points: ON_LINE } }],
];
// Valid outlines whose ears binary64 clips through a point, so that a later pass finds none: a duct
// valve of 1 mm sheet, 12 points, and two short ones. In the valve and in LEFT_OPEN binary64 leaves the
// sign of an orient open that is not 0, so a tool that takes 0 there gives other triangles.
const DUCT = [[0.297, -0.105], [0.297, -0.03], [0.3005, 0.12575], [0.3005, 0.43724999999999997], [0.299, 0.593], [0.299, 0.615],
  [0.298, 0.615], [0.298, 0.593], [0.2995, 0.43724999999999997], [0.2995, 0.12575], [0.296, -0.03], [0.296, -0.105]];
const LEFT_OPEN = [[1.4, 2.2], [0, 1.4], [0.3, 0], [1.9, 2.6], [0.6, 0.6], [2, 3]];
const FIVE = [[0.5, 2.1], [1.5, 0.9], [2.6, 2.3], [2, 0.3], [0.5, 0.4]];
const secondSearch = [
  ['extrude of an outline of 12 points that has ears only by exact orients', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: DUCT } }],
  ['the same outline revolved by 360 deg, without caps', { op: 'revolve', angle: FULL, profile: { op: 'polygon', points: DUCT } }],
  ['the same outline revolved by 90 deg, turned over by its frame', { op: 'revolve', angle: DEG90,
    profile: { op: 'polygon', at: over([0, 0, 0], [1, 0, 0]), points: DUCT } }],
  ['extrude of an outline of 6 points that has ears only by exact orients', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: LEFT_OPEN } }],
  ['extrude of an outline of 5 points that has ears only by exact orients', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: FIVE } }],
];
// Two points that nearly touch the edges beside them. Mirrored exactly and then reversed, the outline
// touches itself in binary64: a tool that tests it in that order fails.
const NEAR_TOUCH = [[2.7, 2.5], [2.3, 1.9], [0.4, 0.8], [2.34, 1.96], [0, 1.6]];
// Three points on a slanted line, off it by rounding alone.
const SLANTED = [[0, 0], [0.1, 0.3], [0.2, 0.6], [0.3, 0.9], [-0.4, 0.9]];
// The hole of an envelope of kind `cutOut`: one extrude of a circle.
const CUT_OUT = { op: 'extrude', depth: 0.1, profile: { op: 'circle', radius: 0.034 } };
const meshes = {
  spec: 'spec/ops.md#meshes',
  round6: [0, -0, 1.5e-6, 2.5e-6, -2.5e-6, 5e-7, -5e-7, -3.5e-6, 1.0000005, -1.0000005, 0.1 + 0.2, 1e-7, -4e-7]
    .map((v) => ({ v: s(v), rounded: s(G.round6(v)) })),
  segments: [15, 45, 90, 90.5, 180, 270, 360].map((deg) => {
    const a = deg * 0.017453292519943295; return { angle: s(a), segments: G.sweepSegments(a) };
  }),
  segmentErrors: [0, -0.5, 6.283185307179587].map((a) => ({ angle: s(a), error: errorOf(() => G.sweepSegments(a)) })),
  cases: [
    mCase('block, no frame (basin bowl)', { op: 'block', x: [-0.3, 0.3], y: [-0.45, 0], z: [-0.15, 0] }),
    mCase(KEPT.name, KEPT.op),
    mCase('block with x from 0 to 1e-7: both bounds round to 0, the triangles are kept',
      { op: 'block', x: [0, 0.0000001], y: [0, 1], z: [0, 1] }),
    // Under a `mirror` (1.1): each point reflected before rounding, each triangle (a, b, c) as (a, c, b).
    mCase('block reflected in x, its points rounded after the reflection', { op: 'block', x: [0.0000005, 0.5], y: [0, 0.03], z: [0.1, 1.2] },
      [{ mirror: { x: 0.0000015 } }]),
    mCase('block in a frame, reflected in y inside a group', { op: 'block', x: [0, 0.5], y: [0, 0.03], z: [0.1, 1.2] },
      [{ origin: [0.2, 0.1, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] }, { mirror: { y: 0.45 } }, { origin: [1, 2, 3] }]),
    mCase('extrude of an L shape reflected twice, which keeps its triangles', { op: 'extrude', depth: 0.1,
      profile: { op: 'polygon', points: [[0, 0], [2, 0], [2, 1], [1, 1], [1, 2], [0, 2]] } },
      [{ mirror: { x: 1 } }, { origin: [0.5, 0, 0] }, { mirror: { z: 0 } }]),
    mCase('revolve of a circle by 90 deg, reflected in z', { op: 'revolve', angle: DEG90,
      profile: { op: 'circle', radius: 0.05, origin: [0.2, 0] } }, [{ mirror: { z: 0.3 } }]),
    mCase('block in a frame', { op: 'block', x: [0, 0.5], y: [0, 0.03], z: [0.1, 1.2] },
      [{ origin: [0.2, 0.1, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] }]),
    mCase('extrude of a rectangle with an origin', { op: 'extrude', depth: 0.07,
      profile: { op: 'rectangle', x: 1.2, y: 0.9, origin: [0.1, 0.05] } },
      [{ origin: [0, 0.07, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] }]),
    mCase('extrude of a hollow rectangle (window frame)', { op: 'extrude', depth: 0.068,
      profile: { op: 'rectangleHollow', x: 1.2, y: 1.4, wall: 0.068 } },
      [{ origin: [-0.6, 0.1, 0.9], axis: [0, -1, 0], refDirection: [1, 0, 0] }]),
    mCase('extrude of a concave polygon (door frame)', { op: 'extrude', depth: 0.1, profile: { op: 'polygon', points: door } },
      [{ origin: [-0.5, 0.05, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] }]),
    mCase('extrude of a clockwise polygon, reversed', { op: 'extrude', depth: 1,
      profile: { op: 'polygon', points: [[0, 0], [0, 2], [1, 2], [1, 0]] } }),
    mCase('extrude of a polygon closed by repeating its first point, which is dropped', { op: 'extrude', depth: 1,
      profile: { op: 'polygon', points: [[0, 0], [1, 0], [1, 1], [0, 1], [0, 0]] } }),
    mCase('extrude of a polygon with a collinear point', { op: 'extrude', depth: 1,
      profile: { op: 'polygon', points: [[0, 0], [1, 0], [2, 0], [2, 2], [0, 2]] } }),
    mCase('extrude of a polygon at the extent bound (O7, ruled 2026-12-11)', { op: 'extrude', depth: 1,
      profile: { op: 'polygon', points: [[0, 0], [EXTENT, 0], [0, EXTENT]] } }),
    mCase('extrude of a polygon whose reflex point lies on a candidate ear\'s edge (blocking test inclusive)',
      { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [4, 0], [4, 4], [2, 2], [0, 4]] } }),
    mCase('extrude of a circle with an origin', { op: 'extrude', depth: 0.1, profile: { op: 'circle', radius: 0.02, origin: [0.3, -0.1] } }),
    mCase('extrude of a circle of radius 1e12, where most changes of one unit in the last place of sin or cos move a point',
      { op: 'extrude', depth: 1, profile: { op: 'circle', radius: 1e12 } }),
    mCase('extrude of a hollow circle in a frame (pipe)', { op: 'extrude', depth: 0.5,
      profile: { op: 'circleHollow', radius: 0.014, wall: 0.0012 } },
      [{ origin: [0.1, 0.2, 0.3], axis: [1, 1, 0], refDirection: [1, -1, 0] }]),
    mCase('revolve of a rectangle by 90 deg, 8 segments and two caps', { op: 'revolve', angle: DEG90,
      profile: { op: 'rectangle', x: 0.2, y: 0.1, origin: [0.3, 0] } }),
    mCase('revolve of a rectangle on the axis by 360 deg, no caps', { op: 'revolve', angle: 2 * Math.PI,
      profile: { op: 'rectangle', x: 0.2, y: 0.1 } }),
    ...onAxis.map(([name, op]) => mCase(name, op)),
    mCase('revolve of a circle by 90 deg, a centre point for each cap', { op: 'revolve', angle: DEG90,
      profile: { op: 'circle', radius: 0.05, origin: [0.2, 0] } }),
    mCase('revolve of a hollow circle by 45 deg in the frame of a group (pipe elbow)', { op: 'revolve', angle: DEG90 / 2,
      profile: { op: 'circleHollow', radius: 0.014, wall: 0.0012, origin: [0.042, 0] } },
      [{ origin: [-0.042, 0, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] }, { origin: [1, 2, 3], axis: [0, 0, 1], refDirection: [0, 1, 0] }]),
    // Ring 10 is at x -382683432.365089; (a x j) / m and a x (j / m) differ there after rounding.
    mCase('revolve of a triangle by 270 deg at radius 1e9, 24 segments: the sweep angle is (a x j) / m',
      { op: 'revolve', angle: 270 * 0.017453292519943295, profile: { op: 'polygon', points: [[1e9, 0], [1000000001, 0], [1e9, 1]] } }),
    // A profile op's own `at` (Annex C item 54).
    mCase('extrude of a rectangle in its own frame, inside the frame of the extrude', { op: 'extrude', depth: 0.5,
      profile: { op: 'rectangle', at: turned([0.5, 0.25, 0], [3, 4, 0]), x: 2, y: 1, origin: [-1, -0.5] } },
      [{ origin: [1, 2, 3], axis: [0, -1, 0], refDirection: [1, 0, 0] }]),
    mCase('extrude of a polygon whose cap differs once its frame has placed it: the ears read the outline as given',
      { op: 'extrude', depth: 1, profile: { op: 'polygon', at: turned([0.1, 0.2, 0], [2, 1, 0]), points: [[0, 0], [1, 0], [2, 0], [2, 2], [0, 2]] } }),
    mCase('extrude of a concave polygon turned over by its frame: the placed outline is reversed', { op: 'extrude', depth: 0.1,
      profile: { op: 'polygon', at: over([0.25, 0, 0], [1, 0, 0]), points: door } }),
    mCase('extrude of a hollow rectangle offset by its frame, which has an origin only', { op: 'extrude', depth: 1,
      profile: { op: 'rectangleHollow', at: { origin: [0.1, -0.2, 0] }, x: 2, y: 1, wall: 0.2 } }),
    mCase('extrude of a circle turned over by its frame', { op: 'extrude', depth: 1,
      profile: { op: 'circle', at: over([1, 2, 0], [0, 2, 0]), radius: 0.5, origin: [0.25, 0] } }),
    mCase('revolve of a rectangle that only its frame brings to x >= 0', { op: 'revolve', angle: DEG90,
      profile: { op: 'rectangle', at: turned([1, 0, 0], [0, 1, 0]), x: 1, y: 0.5, origin: [0, -0.5] } }),
    mCase('revolve of a circle offset by its frame, a centre point for each cap', { op: 'revolve', angle: DEG90,
      profile: { op: 'circle', at: { origin: [0.2, 0.1, 0] }, radius: 0.05 } }),
    mCase('revolve of a hollow circle turned over by its frame', { op: 'revolve', angle: DEG90 / 2,
      profile: { op: 'circleHollow', at: over([0.1, 0, 0], [3, 4, 0]), radius: 0.05, wall: 0.01 } }),
    mCase('revolve of a hollow rectangle turned over by its frame, by 360 deg', { op: 'revolve', angle: 2 * Math.PI,
      profile: { op: 'rectangleHollow', at: over([1, 1, 0], [1, 0, 0]), x: 0.2, y: 0.1, wall: 0.02 } }),
    mCase('revolve of a polygon turned over by its frame', { op: 'revolve', angle: DEG90,
      profile: { op: 'polygon', at: over([3, 0, 0], [-1, 0, 0]), points: [[0, 0], [2, 0], [2, 1]] } }),
    // The cap is clipped before the frame places the outline.
    ...placedSections.map(([name, op]) => mCase(name, op)),
    ...oneWayEars.map(([name, op]) => mCase(name, op)),
    ...secondSearch.map(([name, op]) => mCase(name, op)),
    mCase('extrude of a polygon with points on a slanted line: its frame turns a triangle of no height over, which is kept',
      { op: 'extrude', depth: 1, profile: { op: 'polygon', at: turnedBy(turned, 0, 38), points: SLANTED } }),
    mCase('extrude of a polygon whose points nearly touch its edges, turned over exactly: the touch test reads the placed points in the order given',
      { op: 'extrude', depth: 1, profile: { op: 'polygon', at: over([0, 0, 0], [1, 0, 0]), points: NEAR_TOUCH } }),
    mCase('cutOut envelope, upright: a bore of 68 mm along the op\'s local z', CUT_OUT, [], 'cutOut'),
    mCase('cutOut envelope in a frame whose local z leans in the y-z plane', CUT_OUT,
      [{ origin: [0.05, 0, 1.2], axis: [0, 4, 3], refDirection: [1, 0, 0] }], 'cutOut'),
  ],
  errors: [
    ['block interval not increasing', { op: 'block', x: [0, 0], y: [0, 1], z: [0, 1] }],
    ['extrude depth zero', { op: 'extrude', depth: 0, profile: { op: 'rectangle', x: 1, y: 1 } }],
    ['rectangle size negative', { op: 'extrude', depth: 1, profile: { op: 'rectangle', x: -1, y: 1 } }],
    ['hollow wall at half the smaller side', { op: 'extrude', depth: 1, profile: { op: 'rectangleHollow', x: 2, y: 1, wall: 0.5 } }],
    // Annex C item 67: a wall of zero or below.
    ...[['zero', 0], ['negative zero', -0], ['negative', -0.1]].flatMap(([what, wall]) => [
      [`rectangleHollow wall ${what}`, { op: 'extrude', depth: 1, profile: { op: 'rectangleHollow', x: 2, y: 1, wall } }],
      [`circleHollow wall ${what}`, { op: 'extrude', depth: 1, profile: { op: 'circleHollow', radius: 1, wall } }],
    ]),
    ['polygon of two points', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [1, 0]] } }],
    ['polygon with a repeated point that is not the closing one', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [1, 0], [1, 1], [1, 0], [0, 1]] } }],
    ['polygon of zero area', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [1, 0], [2, 0]] } }],
    // O3, ruled 2026-12-11: any contact between two edges.
    ['polygon whose edges cross', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [3, 2], [3, 0], [0, 3]] } }],
    ['polygon with a point on another edge', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [4, 0], [4, 4], [2, 0], [0, 4]] } }],
    ['polygon with an edge folding back along the one before it', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [4, 0], [2, 0], [2, 2]] } }],
    ['polygon whose last edge folds back along its first', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[2, 0], [1, 0], [1, 2], [0, 0]] } }],
    ['polygon with two edges overlapping along a line', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [3, 0], [3, 1], [2, 1], [2, 0], [1, 0], [1, 2], [0, 2]] } }],
    // O7, ruled 2026-12-11: the extent bound. The area is finite in each.
    ['polygon whose extent overflows the bound', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [EXTENT_OVER, 0], [0, EXTENT_OVER]] } }],
    ['polygon whose orient overflows while its area is finite', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[-1e154, -1e154], [1e154, 1e154], [1e154, 1.1e154]] } }],
    ['revolve profile reaching x < 0', { op: 'revolve', angle: 1.5707963267948966, profile: { op: 'rectangle', x: 1, y: 1, origin: [-0.5, 0] } }],
    ['rectangle whose origin plus size overflows', { op: 'extrude', depth: 1, profile: { op: 'rectangle', x: 1e308, y: 1, origin: [1e308, 0] } }],
    ['block bounds that overflow when scaled by 10^6', { op: 'block', x: [1e303, 2e303], y: [0, 1], z: [0, 1] }],
    ['extrude depth that overflows when scaled by 10^6', { op: 'extrude', depth: 1e303, profile: { op: 'rectangle', x: 1, y: 1 } }],
    ['polygon whose signed area overflows', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [1e200, 0], [0, 1e200]] } }],
    // x1 - x0 overflows, so an orient of the cap is inf x 0 (O7, ruled 2026-12-11).
    ['block whose width is not finite', { op: 'block', x: [-1e308, 1e308], y: [0, 1], z: [0, 1] }],
    ['block whose width and height are not finite', { op: 'block', x: [-1e308, 1e308], y: [-1e308, 1e308], z: [0, 1] }],
    // The rectangle's sides meet in binary64, and its frame takes them to x = 0.
    ['revolve profile that lies on the axis as a whole', { op: 'revolve', angle: 2 * Math.PI,
      profile: { op: 'rectangle', at: { origin: [-1, 0, 0] }, x: 1e-20, y: 1, origin: [1, 0] } }],
    ['revolve polygon with one point at x < 0', { op: 'revolve', angle: 1.5707963267948966,
      profile: { op: 'polygon', points: [[1, 0], [2, 0], [2, 1], [-0.1, 1]] } }],
    ['extrude depth zero with a polygon whose edges cross: the depth comes first (O7)', { op: 'extrude', depth: 0,
      profile: { op: 'polygon', points: [[0, 0], [1, 1], [1, 0], [0, 1]] } }],
    // A profile op's own `at` (Annex C item 54): it keeps the profile plane.
    ['profile frame whose axis leaves the plane', { op: 'extrude', depth: 1, profile: { op: 'rectangle', at: { axis: [0, 1, 0], refDirection: [1, 0, 0] }, x: 1, y: 1 } }],
    ['profile frame whose origin leaves the plane', { op: 'extrude', depth: 1, profile: { op: 'circle', at: { origin: [0, 0, 0.1] }, radius: 1 } }],
    // a . r passes: 1e-150 x 1e-200 is 0 in binary64, and 1e-17 is within the bound.
    ['profile frame whose refDirection leaves the plane by less than the orthogonality test sees', { op: 'extrude', depth: 1,
      profile: { op: 'rectangle', at: { axis: [0, 0, 1e-150], refDirection: [1, 0, 1e-200] }, x: 1, y: 1 } }],
    ['profile frame whose refDirection leaves the plane by less than the orthogonality bound', { op: 'extrude', depth: 1,
      profile: { op: 'rectangle', at: { axis: [0, 0, 1], refDirection: [1, 0, 1e-17] }, x: 1, y: 1 } }],
    ['profile frame out of the plane before the conditions of the polygon it places', { op: 'extrude', depth: 1,
      profile: { op: 'polygon', at: { origin: [0, 0, 1] }, points: [[0, 0], [1, 1], [1, 0], [0, 1]] } }],
    // The conditions of a polygon read its points as given; the tests after them the placed outline.
    ['polygon of zero area in a frame that would collapse it', { op: 'extrude', depth: 1,
      profile: { op: 'polygon', at: { origin: [1e17, 0, 0] }, points: [[0, 0], [1, 1], [1, 0], [0, 1]] } }],
    ['profile frame that takes an outline point past the largest number', { op: 'extrude', depth: 1,
      profile: { op: 'rectangle', at: { origin: [1e308, 0, 0] }, x: 1, y: 1, origin: [1e308, 0] } }],
    ['rectangle at x >= 0 that its frame takes to x < 0', { op: 'revolve', angle: DEG90, profile: { op: 'rectangle', at: { origin: [-0.5, 0, 0] }, x: 1, y: 1 } }],
    ['rectangle at x >= 0 that its frame turns over to x < 0', { op: 'revolve', angle: DEG90,
      profile: { op: 'rectangle', at: over([0, 0, 0], [-1, 0, 0]), x: 1, y: 1 } }],
    ['rectangle that collapses once its frame places it', { op: 'extrude', depth: 1, profile: { op: 'rectangle', at: { origin: [1e17, 0, 0] }, x: 1, y: 1 } }],
    ['polygon that collapses once its frame places it', { op: 'revolve', angle: DEG90,
      profile: { op: 'polygon', at: { origin: [1e17, 0, 0] }, points: [[0, 0], [1, 0], [0, 1]] } }],
    // Its area stays positive; only its web has gone.
    ['section whose web collapses once its frame places it, so its outline touches itself', { op: 'extrude', depth: 1,
      profile: { op: 'polygon', at: { origin: [1e14, 0, 0] }, points: HEA200 } }],
    // Its area is -8.9e-16 in binary64, so it is reversed, and above 0 exactly: no search finds an ear.
    ['polygon whose area has the wrong sign by rounding', { op: 'revolve', angle: 2 * Math.PI, profile: { op: 'polygon', points: [[3.6, 2.2], [1, 3.5], [3, 2.5]] } }],
    // Three equal points: no two edges fold back, so only the area tells.
    ['triangle that collapses to one point once its frame places it', { op: 'extrude', depth: 1,
      profile: { op: 'polygon', at: { origin: [1e17, 1e17, 0] }, points: [[0, 0], [1, 0], [0, 1]] } }],
    ['placed rectangle whose extent overflows the bound of a polygon', { op: 'extrude', depth: 1,
      profile: { op: 'rectangle', at: turned([0, 0, 0], [1, 1, 0]), x: 1e200, y: 1 } }],
  ].map(([name, op]) => ({ name, op: strOp(op), error: errorOf(() => G.bake(solid(op), [])) })),
};

// ---- Frame inputs survive the string form: each case recomputes from its own strings. ----

function recompute() {
  for (const c of transforms.placements) {
    if (!isDeepStrictEqual(placement(c.frames.map(numFrame)), c.transform)) throw new Error(c.name);
  }
  // The handle:sash1 placement vector is the transform stored in the example.
  const node = exampleNode(identity.cases.find((c) => c.useSite === 'handle:sash1').path);
  const stored = S(node.attributes['usd::xformop'].transform);
  if (!isDeepStrictEqual(stored, transforms.placements.find((c) => c.name.startsWith('handle:sash1')).transform)) {
    throw new Error('handle:sash1 transform differs from the example');
  }
  for (const c of transforms.cases) if (!isDeepStrictEqual(S(G.applyAll(c.frames.map((f) => G.recordFrame(numFrame(f))), N(c.point))), c.result)) throw new Error(c.name);
}

// Every accepted frame fails the exact test, or it would show nothing about the bound.
function boundIsNeeded() {
  if (!(PAST > BOUND) || (PAST + BOUND) / 2 !== BOUND) throw new Error('PAST is not the double after the bound');
  for (const [name, f] of accepted) if (G.dot(f.axis, f.refDirection) === 0) throw new Error(`${name}: a · r is 0`);
}

// The example tools' meshes follow the rules: the elbow at every allowed angle, the basin bowl and
// tail, and the handle Body.
// Uses V8's trig on both sides, so it checks structure and order, not trig.
function examplesFollowRules() {
  const trig = { sin: Math.sin, cos: Math.cos };
  const od = 0.028; const wall = 0.0012; const R = 0.042;
  for (let deg = 15; deg <= 90; deg += 15) {
    const a = deg * 0.017453292519943295; const setback = R * Math.tan(a / 2);
    const ex = usdMesh(translate(hollowBend(R, od / 2, od / 2 - wall, a, 8, 32), -R, -setback, 0));
    const ours = G.bake(G.revolve({ angle: a, profile: { op: 'circleHollow', radius: od / 2, wall, origin: [R, 0] } }, trig),
      [G.frame({ origin: [-R, -setback, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] })]);
    if (!isDeepStrictEqual(ex, ours)) throw new Error(`the example elbow at ${deg} deg does not follow the mesh rules`);
  }
  const bowl = G.bake(G.block({ x: [-0.3, 0.3], y: [-0.45, 0], z: [-0.15, 0] }), []);
  if (!isDeepStrictEqual(usdMesh(box(-0.3, 0.3, -0.45, 0, -0.15, 0)), bowl)) throw new Error('the example basin bowl does not follow the mesh rules');
  const tail = G.bake(G.extrude({ depth: 0.3, profile: { op: 'circle', radius: 0.016 } }, trig), [G.frame({ origin: [0, -0.225, -0.16], axis: [0, 0, -1], refDirection: [1, 0, 0] })]);
  if (!isDeepStrictEqual(usdMesh(cylinderDown(0, -0.225, -0.16, 0.3, 0.016, 32)), tail)) throw new Error('the example basin tail does not follow the mesh rules');
  // The handle Body is three blocks: each 8 points is rebaked from its own bounds and appended.
  const hPath = identity.cases.find((c) => c.useSite === 'handle:sash1').path;
  const body = exampleNode(exampleNode(hPath).children.Body).attributes['usd::usdgeom::mesh'];
  const ours = { faceVertexIndices: [], points: [] };
  for (let k = 0; k < body.points.length; k += 8) {
    const [lo, hi] = stats({ points: body.points.slice(k, k + 8), faceVertexIndices: [] }).bbox;
    const b = G.bake(G.block({ x: [lo[0], hi[0]], y: [lo[1], hi[1]], z: [lo[2], hi[2]] }), []);
    ours.faceVertexIndices.push(...b.faceVertexIndices.map((f) => f + k)); ours.points.push(...b.points);
  }
  if (!isDeepStrictEqual(body, ours)) throw new Error('the example handle Body does not follow the mesh rules');
}

// A block keeps its bounds: for KEPT its triangles equal those of a rectangle of size x1 - x0 at
// x0 and depth z1 - z0 from z0, and only its rounded points differ. In the control, x0 + (x1 - x0) is 0.49999999999999994, not 0.5,
// and rounds alike, so the two meshes are equal.
function blockKeepsBounds() {
  const viaRect = ({ x: [x0, x1], y: [y0, y1], z: [z0, z1] }) => G.bake(G.extrude({ depth: z1 - z0,
    profile: { op: 'rectangle', x: x1 - x0, y: y1 - y0, origin: [x0, y0] } }), [G.frame({ origin: [0, 0, z0] })]);
  const control = { x: [-0.303, 0.5], y: [0, 1], z: [0.5, 1] };
  if (!isDeepStrictEqual(viaRect(control), G.bake(G.block(control), []))) throw new Error('block bounds control differs');
  const kept = meshes.cases.find((m) => m.name === KEPT.name);
  const r = viaRect(KEPT.op);
  if (!isDeepStrictEqual(r.faceVertexIndices, kept.faceVertexIndices)) throw new Error('block and rectangle triangles differ');
  if (isDeepStrictEqual(S(r.points), kept.points)) throw new Error('block bounds vector does not tell a block from a rectangle');
}

// Every profile kind, extruded and revolved, in its own frame or none, must give a closed mesh (each directed edge once, its
// reverse once) with positive volume. No triangle of it has two corners at one place, before rounding.
function closedAndOutward() {
  const profiles = [
    { op: 'rectangle', x: 2, y: 1, origin: [1, 0.5] },
    { op: 'rectangleHollow', x: 2, y: 1, wall: 0.2, origin: [1, 0.5] },
    { op: 'circle', radius: 0.5, origin: [1, 0.5] },
    { op: 'circleHollow', radius: 0.5, wall: 0.1, origin: [1, 0.5] },
    { op: 'polygon', points: [[0, 0], [0.1, 0], [0.1, 1.9], [0.9, 1.9], [0.9, 0], [1, 0], [1, 2], [0, 2]] },
  ];
  const check = (name, m) => {
    const F = m.faces; const n = m.points.length; const E = new Map();
    for (let i = 0; i < F.length; i += 3) for (let e = 0; e < 3; e++) { const k = F[i + e] * n + F[i + (e + 1) % 3]; E.set(k, (E.get(k) ?? 0) + 1); }
    for (const [k, c] of E) if (c !== 1 || E.get((k % n) * n + Math.floor(k / n)) !== 1) throw new Error(`${name}: not closed`);
    if (!(stats(usdMesh(m)).volume > 0)) throw new Error(`${name}: not outward`);
    // Reflected by a `mirror`, it points outward still.
    const plane = G.recordFrame({ mirror: { x: 0.5 } });
    if (!(stats(G.bake(m, [plane])).volume > 0) || stats(G.bake(m, [])).volume * stats(G.bake(m, [plane, plane])).volume <= 0) throw new Error(`${name}: reflected, not outward`);
    const at = m.points.map((p) => p.map((v) => v + 0).join());
    for (let i = 0; i < F.length; i += 3) if (new Set([0, 1, 2].map((e) => at[F[i + e]])).size !== 3) throw new Error(`${name}: triangle ${i / 3} has no area`);
  };
  for (const [name, op] of [...placedSections, ...oneWayEars, ...onAxis, ...secondSearch]) check(name, solid(op));
  check('cutOut envelope', G.envelope('cutOut', CUT_OUT, pinned));
  // Each in no frame of its own, one turned about z and one turned over, all at x > 0.
  for (const [how, at] of [['', undefined], [' turned', turned([5, 0, 0], [3, 4, 0])], [' turned over', over([5, 0, 0], [3, 4, 0])]]) {
    for (const profile of profiles.map((p) => ({ ...p, at }))) {
      check(`extrude ${profile.op}${how}`, G.extrude({ profile, depth: 2 }, pinned));
      for (const deg of [30, 90, 200, 360]) check(`revolve ${profile.op}${how} ${deg} deg`, G.revolve({ profile, angle: deg * 0.017453292519943295 }, pinned));
    }
  }
}

// Each outline of the second search has no ears by binary64, or its cases would not show that search.
function secondSearchIsNeeded() {
  for (const [name, L] of Object.entries({ DUCT, LEFT_OPEN, FIVE })) {
    const T = G.signedArea2(L) > 0 ? L : [L[0], ...L.slice(1).reverse()];
    if (G.clipEars(T)) throw new Error(`${name} has ears by binary64`);
  }
}

// A circle extruded upright and a full revolve stood upright (ops.md, Revolve orientation) have the same
// corners, bit for bit, also in the frame of a group, and so have the hole of a tube and a turn of 90 deg
// (Annex C item 14).
function roundPartsFit() {
  const upright = { axis: [0, -1, 0], refDirection: [1, 0, 0] };
  const corners = (m, frames) => new Set(m.points.map((p) => G.applyAll(frames.map(G.frame), p)).map((p) => p.map((v) => v + 0).join()));
  for (const radius of [0.0145, 0.1095, 0.3, 1 / 3, 0.625]) for (const outer of [[], [{ origin: [1, 2, 3], axis: [1, 1, 1], refDirection: [1, -1, 0] }]]) {
    const pipe = G.extrude({ depth: 1, profile: { op: 'circle', radius } }, pinned);
    const turn = G.revolve({ angle: FULL, profile: { op: 'rectangle', x: radius, y: 1 } }, pinned);
    const [a, b] = [corners(pipe, outer), corners(turn, [upright, ...outer])];
    if (a.size !== b.size || [...a].some((p) => !b.has(p))) throw new Error(`a circle and a full revolve of radius ${radius} have other corners`);
    // A tube with its hole, turned in full and by a quarter.
    const wall = radius / 8; const inner = radius - wall;
    const tube = corners(G.extrude({ depth: 1, profile: { op: 'circleHollow', radius, wall } }, pinned), outer);
    for (const [angle, count] of [[FULL, 128], [DEG90, 36]]) {
      const part = corners(G.revolve({ angle, profile: { op: 'polygon', points: [[inner, 0], [radius, 0], [radius, 1], [inner, 1]] } }, pinned), [upright, ...outer]);
      if (part.size !== count || [...part].some((p) => !tube.has(p))) throw new Error(`a circleHollow and a revolve of radius ${radius} have other corners`);
    }
  }
}

// Arrays of scalars on one line, everything else indented.
function fmt(v, ind = '') {
  if (!Array.isArray(v) && (v === null || typeof v !== 'object')) return JSON.stringify(v);
  if (Array.isArray(v) && v.every((x) => x === null || typeof x !== 'object' || (Array.isArray(x) && x.every((y) => typeof y !== 'object')))) {
    return '[' + v.map((x) => JSON.stringify(x)).join(', ') + ']';
  }
  const i2 = ind + '  ';
  if (Array.isArray(v)) return '[\n' + v.map((x) => i2 + fmt(x, i2)).join(',\n') + '\n' + ind + ']';
  return '{\n' + Object.entries(v).map(([k, x]) => i2 + JSON.stringify(k) + ': ' + fmt(x, i2)).join(',\n') + '\n' + ind + '}';
}

pinned.checkTrig();
recompute();
boundIsNeeded();
axes.search(0.1);
examplesFollowRules();
blockKeepsBounds();
closedAndOutward();
secondSearchIsNeeded();
roundPartsFit();
const files = { 'identity.json': identity, 'transforms.json': transforms, 'meshes.json': meshes };
const read = (url) => { try { return readFileSync(url, 'utf8'); } catch { return null; } };
let failed = 0;
for (const [name, v] of Object.entries(files)) {
  const url = new URL(name, DIR); const text = fmt(v) + '\n';
  if (process.argv.includes('--write')) {
    writeFileSync(url, text); console.log(`wrote spec/vectors/${name}`);
  } else {
    const ok = read(url) === text;
    console.log(`${ok ? 'ok  ' : 'FAIL'} spec/vectors/${name}`);
    if (!ok) failed++;
  }
}
if (failed) { console.error('regenerate with: node tools/vectors.mjs --write, and review the diff'); process.exit(1); }
