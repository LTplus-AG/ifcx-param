/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds the vectors in spec/vectors/ from geometry.mjs and checks that the files match.
//   node tools/vectors.mjs           check (CI)
//   node tools/vectors.mjs --write   regenerate
// Numbers whose exact binary64 value matters are strings, written as JavaScript writes them
// (shortest round trip; "-0" for negative zero). Only trig-free cases are vectors.

import { readFileSync, writeFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import * as G from './geometry.mjs';
import { uuidv5, URL_NS, ID_NS, globalId } from '../../docs/examples/tools/canon.mjs';
import { hollowBend, translate, usdMesh, box } from '../../docs/examples/tools/mesh.mjs';

const DIR = new URL('../vectors/', import.meta.url);
const s = (x) => (Object.is(x, -0) ? '-0' : String(x));
const S = (v) => (Array.isArray(v) ? v.map(S) : typeof v === 'number' ? s(v) : v);
const N = (v) => (Array.isArray(v) ? v.map(N) : typeof v === 'string' ? Number(v) : v);
const errorOf = (f) => {
  try { f(); } catch (e) { if (e instanceof G.GeometryError) return e.message; throw e; }
  throw new Error('an error case did not fail');
};
const noTrig = { sin: () => { throw new Error('trig in a vector'); }, cos: () => { throw new Error('trig in a vector'); } };
const mapVals = (o, f) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, f(v, k)]));
const strFrame = (f) => mapVals(f, S);
const numFrame = (f) => mapVals(f, N);
const strOp = (o) => mapVals(o, (v, k) => (k === 'op' ? v : k === 'profile' ? strOp(v) : S(v)));
const solid = (op) => (op.op === 'block' ? G.block(op) : G.extrude(op, noTrig));

// ---- identity.json ----

const OCC = 'aad3cf1a-bd58-4c55-825a-21ebfacaa264'; // the window occurrence in casement-in-wall.ifcx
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
  const F = frames.map(G.frame);
  return { name, frames: frames.map(strFrame), point: S(point),
    axes: F.map((f) => ({ x: S(f.x), y: S(f.y), z: S(f.z) })), result: S(G.applyAll(F, point)) };
};
const pCase = (name, frames) => ({ name, frames: frames.map(strFrame), transform: S(G.xformop(G.compose(frames.map(G.frame)))) });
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
  ],
  placements: [
    pCase('handle:sash1 (casement-in-wall.ifcx): use frame in the sash group', [
      { origin: [0.6499999999999999 - 0.04, 0.01 + 0.05, (1.2 - 2 * 0.06) / 2], axis: [0, 1, 0], refDirection: [1, 0, 0] },
      { origin: [0.06, 0.11499999999999999, 0.06] }]),
    pCase('rotated use frame inside a rotated group', [
      { origin: [0.1, 0.2, 0.3], axis: [0, 1, 0], refDirection: [1, 0, 0] },
      { origin: [1, 2, 3], axis: [0, 0, 1], refDirection: [0, 1, 0] },
      { origin: [-0.5, 0, 0], axis: [1, 1, 0], refDirection: [1, -1, 0] }]),
  ],
  errors: [
    ['zero axis', { axis: [0, 0, 0], refDirection: [1, 0, 0] }],
    ['zero refDirection', { axis: [0, 0, 1], refDirection: [0, 0, 0] }],
    ['axes not orthogonal', { axis: [0, 0, 1], refDirection: [1, 0, 1] }],
    ['axis overflows', { axis: [1e300, 0, 0], refDirection: [0, 1, 0] }],
    ['axis underflows to a subnormal length', { axis: [3e-162, 0, 0], refDirection: [0, 1, 0] }],
    ['orthogonal in decimals, not in binary64', { axis: [0.1, 1, 0], refDirection: [3, -0.3, 0] }],
  ].map(([name, f]) => ({ name, frame: strFrame(f), error: errorOf(() => G.frame(f)) })),
};

// ---- meshes.json ----

const mCase = (name, op, frames = []) => {
  const baked = G.bake(solid(op), frames.map(G.frame));
  return { name, op: strOp(op), frames: frames.map(strFrame), points: S(baked.points), faceVertexIndices: baked.faceVertexIndices };
};
const door = [[0, 0], [0.05, 0], [0.05, 2.05], [0.95, 2.05], [0.95, 0], [1, 0], [1, 2.1], [0, 2.1]];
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
  ],
  errors: [
    ['block interval not increasing', { op: 'block', x: [0, 0], y: [0, 1], z: [0, 1] }],
    ['extrude depth zero', { op: 'extrude', depth: 0, profile: { op: 'rectangle', x: 1, y: 1 } }],
    ['rectangle size negative', { op: 'extrude', depth: 1, profile: { op: 'rectangle', x: -1, y: 1 } }],
    ['hollow wall at half the smaller side', { op: 'extrude', depth: 1, profile: { op: 'rectangleHollow', x: 2, y: 1, wall: 0.5 } }],
    ['polygon of two points', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [1, 0]] } }],
    ['polygon with a repeated point that is not the closing one', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [1, 0], [1, 1], [1, 0], [0, 1]] } }],
    ['polygon of zero area', { op: 'extrude', depth: 1, profile: { op: 'polygon', points: [[0, 0], [1, 0], [2, 0]] } }],
  ].map(([name, op]) => ({ name, op: strOp(op), error: errorOf(() => solid(op)) })),
};

// ---- Frame inputs survive the string form: each case recomputes from its own strings. ----

function recompute() {
  for (const c of transforms.placements) if (!isDeepStrictEqual(S(G.xformop(G.compose(c.frames.map((f) => G.frame(numFrame(f)))))), c.transform)) throw new Error(c.name);
  const occ = JSON.parse(readFileSync(new URL('../../docs/examples/casement-in-wall.ifcx', import.meta.url))).data
    .find((n) => n.path === identity.cases[0].path);
  if (!isDeepStrictEqual(S(occ.attributes['usd::xformop'].transform), transforms.placements[0].transform)) throw new Error('handle:sash1 transform differs from the example');
  for (const c of transforms.cases) if (!isDeepStrictEqual(S(G.applyAll(c.frames.map((f) => G.frame(numFrame(f))), N(c.point))), c.result)) throw new Error(c.name);
}

// The example tools' meshes follow the rules: the elbow at every allowed angle and the basin bowl.
// Uses V8's trig on both sides, so it checks structure and order, not trig.
function examplesFollowRules() {
  const trig = { sin: Math.sin, cos: Math.cos };
  const od = 0.028; const wall = 0.0012; const R = 0.042;
  for (let deg = 15; deg <= 90; deg += 15) {
    const a = deg * 0.017453292519943295; const setback = R * Math.tan(a / 2);
    const ex = usdMesh(translate(hollowBend(R, od / 2, od / 2 - wall, a, 8, 16), -R, -setback, 0));
    const ours = G.bake(G.revolve({ angle: a, profile: { op: 'circleHollow', radius: od / 2, wall, origin: [R, 0] } }, trig),
      [G.frame({ origin: [-R, -setback, 0], axis: [0, -1, 0], refDirection: [1, 0, 0] })]);
    if (!isDeepStrictEqual(ex, ours)) throw new Error(`the example elbow at ${deg} deg does not follow the mesh rules`);
  }
  const bowl = G.bake(G.block({ x: [-0.3, 0.3], y: [-0.45, 0], z: [-0.15, 0] }), []);
  if (!isDeepStrictEqual(usdMesh(box(-0.3, 0.3, -0.45, 0, -0.15, 0)), bowl)) throw new Error('the example basin bowl does not follow the mesh rules');
}

// Rules that need trig cannot be vectors: with V8's trig, every solid and profile kind must give a
// closed mesh (each directed edge once, its reverse once) with positive volume, and the counts the
// rules give.
function closedAndOutward() {
  const trig = { sin: Math.sin, cos: Math.cos };
  const profiles = [
    [{ op: 'rectangle', x: 2, y: 1, origin: [1, 0.5] }, 4, false],
    [{ op: 'rectangle', x: 2, y: 1 }, 4, false],
    [{ op: 'rectangleHollow', x: 2, y: 1, wall: 0.2, origin: [1, 0.5] }, 8, false],
    [{ op: 'circle', radius: 0.5, origin: [1, 0.5] }, 16, true],
    [{ op: 'circleHollow', radius: 0.5, wall: 0.1, origin: [1, 0.5] }, 32, false],
    [{ op: 'polygon', points: [[0, 0], [0.1, 0], [0.1, 1.9], [0.9, 1.9], [0.9, 0], [1, 0], [1, 2], [0, 2]] }, 8, false],
  ];
  const check = (name, m, points, tris) => {
    const F = m.faces; const P = m.points; const E = new Map();
    for (let i = 0; i < F.length; i += 3) for (let e = 0; e < 3; e++) { const k = `${F[i + e]},${F[i + (e + 1) % 3]}`; E.set(k, (E.get(k) ?? 0) + 1); }
    for (const [k, c] of E) { const [a, b] = k.split(','); if (c !== 1 || E.get(`${b},${a}`) !== 1) throw new Error(`${name}: not closed`); }
    let v = 0;
    for (let i = 0; i < F.length; i += 3) { const [a, b, c] = [P[F[i]], P[F[i + 1]], P[F[i + 2]]];
      v += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]); }
    if (!(v > 0)) throw new Error(`${name}: not outward`);
    if (P.length !== points || F.length / 3 !== tris) throw new Error(`${name}: ${P.length} points, ${F.length / 3} triangles`);
  };
  for (const [p, n, centre] of profiles) {
    const hollow = p.op.endsWith('Hollow'); const ring = hollow ? n / 2 : n;
    const capTris = ring - 2;
    check(`extrude ${p.op}`, G.extrude({ profile: p, depth: 2 }, trig), 2 * n + (centre ? 2 : 0), hollow ? 8 * ring : centre ? 4 * n : 2 * n + 2 * capTris);
    for (const deg of [30, 90, 200, 360]) {
      const a = deg * 0.017453292519943295; const m = G.sweepSegments(a); const full = deg === 360; const r = full ? m : m + 1;
      const caps = full ? 0 : hollow ? 4 * ring : centre ? 2 * n : 2 * capTris;
      check(`revolve ${p.op} ${deg} deg`, G.revolve({ profile: p, angle: a }, trig), r * n + (centre && !full ? 2 : 0), 2 * m * n + caps);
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

recompute();
examplesFollowRules();
closedAndOutward();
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
