/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Reference computations for spec/ops.md (tessellation and mesh rules) and
// spec/transforms-identity.md (frames and generated identity). Every step is the binary64
// operation the text writes, in its order. sin and cos are parameters: the text requires the
// ADR 0004 functions, which trig.mjs gives and the engine's Math does not.

import { uuidv5, ID_NS, globalId } from '../../docs/examples/tools/canon.mjs';
import { r6 as round6 } from '../../docs/examples/tools/mesh.mjs';
import { AXIS_BOUND, dot, length, normalAxis, orthogonal } from '../../docs/examples/tools/frames.mjs';

export { AXIS_BOUND, dot, length, normalAxis, orthogonal, round6 };

export class GeometryError extends Error {}
const fail = (m) => { throw new GeometryError(m); };

// ---- Frames (transforms-identity.md, Frames) ----

// The validity tests, normalAxis and orthogonal, and their bound are in docs/examples/tools/frames.mjs.
const norm = (a) => {
  if (!normalAxis(a)) fail('length not normal');
  const l = length(a);
  return [a[0] / l, a[1] / l, a[2] / l];
};

// An evaluated frame {origin?, axis?, refDirection?}, numbers in SI, to {o, x, y, z}.
export function frame(f) {
  // Annex C item 72: a missing origin is [0, 0, 0]; axis without refDirection is a load error.
  const o = f.origin ?? [0, 0, 0];
  if ((f.axis === undefined) !== (f.refDirection === undefined)) fail('axis without refDirection, or the reverse');
  if (f.axis === undefined) return { o, x: [1, 0, 0], y: [0, 1, 0], z: [0, 0, 1] };
  const a = f.axis; const r = f.refDirection;
  const z = norm(a); const x = norm(r);
  if (!orthogonal(a, r)) fail('not orthogonal');
  const y = [z[1] * x[2] - z[2] * x[1], z[2] * x[0] - z[0] * x[2], z[0] * x[1] - z[1] * x[0]];
  return { o, x, y, z };
}

// The reflection through the plane normal to `axis` at `c`, as a frame: that axis negated and the origin
// at 2 × c on it (transforms-identity.md, Mirror planes), so that applying it gives 2 × c − p there.
export function mirrorPlane(axis, c) {
  const F = { ...frame({}), o: [0, 0, 0], mirrors: true }; const i = 'xyz'.indexOf(axis);
  F.o[i] = 2 * c; F[axis] = F[axis].map((v) => (v === 1 ? -1 : 0));
  return F;
}
// A frame of a record: an evaluated `at`, or the plane of a `mirror` as {mirror: {x: c}}.
export const recordFrame = (f) => (f.mirror === undefined ? frame(f) : mirrorPlane(...Object.entries(f.mirror)[0]));
// Whether frames turn an outward mesh inside out: an odd number of them are mirror planes.
const reflects = (frames) => frames.filter((F) => F.mirrors).length % 2 === 1;

export const apply = (F, p) =>
  [0, 1, 2].map((i) => F.o[i] + p[0] * F.x[i] + p[1] * F.y[i] + p[2] * F.z[i]);

// Frames listed innermost first.
export const applyAll = (frames, p) => frames.reduce((q, F) => apply(F, q), p);

// The member of a profile op's own frame that takes a point out of the profile plane, or undefined:
// the origin's z, the axis' x and y and the refDirection's z are each 0 (Profile frames).
const OUT_OF_PLANE = { axis: [0, 1], origin: [2], refDirection: [2] };
export const leavesPlane = (f) =>
  Object.keys(OUT_OF_PLANE).find((m) => f[m] !== undefined && OUT_OF_PLANE[m].some((k) => f[m][k] !== 0));

// A direction through a frame: rotation only.
const rotate = (F, v) => [0, 1, 2].map((i) => v[0] * F.x[i] + v[1] * F.y[i] + v[2] * F.z[i]);

// A frame carried outwards through the enclosing frames, innermost first; none is the identity. Local x
// is negated where they reflect, so the result is rigid (Reflection and winding).
export const compose = (frames) => {
  const [inner = frame({}), ...outer] = frames;
  const C = outer.reduce((D, F) => ({ o: apply(F, D.o), x: rotate(F, D.x), y: rotate(F, D.y), z: rotate(F, D.z) }), inner);
  return reflects(frames) ? { ...C, x: C.x.map((v) => -v) } : C;
};

// usd::xformop transform: row-vector, rows x, y, z, origin; -0 written as 0.
const noNegZero = (v) => (v === 0 ? 0 : v);
export const xformop = (C) => [[...C.x, 0], [...C.y, 0], [...C.z, 0], [...C.o, 1]].map((r) => r.map(noNegZero));

// ---- Segment-count rule (ops.md, Tessellation) ----

export const RING = 32;
const TWO_PI = 2 * Math.PI;
export function sweepSegments(a) {
  if (!(a > 0 && a <= TWO_PI)) fail('revolve angle outside (0, 360 deg]');
  return 8 * Math.ceil(a / (Math.PI / 2));
}

// ---- Profiles (ops.md, Profiles) ----

// A point coordinate that is not finite is the sketch's non-finite evaluation error.
const finite = (v, what = 'point') => (Number.isFinite(v) ? v : fail(`${what} not finite`));

const orient = (a, b, c) => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);

// The points of L as integers on one scale, every difference and product of which is exact.
const bits = new DataView(new ArrayBuffer(8));
export function integers(L) {
  // A finite binary64 number as [m, e], its value m × 2^e.
  const parts = (x) => {
    bits.setFloat64(0, x);
    const w = bits.getBigUint64(0); const e = Number((w >> 52n) & 2047n); const f = w & ((1n << 52n) - 1n);
    const m = e ? f | (1n << 52n) : f;
    return [w >> 63n ? -m : m, Math.max(e, 1) - 1075];
  };
  const P = L.map((p) => p.map(parts)); const low = Math.min(...P.flat().map(([, e]) => e));
  return P.map((p) => p.map(([m, e]) => m << BigInt(e - low)));
}

export function signedArea2(L) {
  let s = 0;
  for (let i = 0; i < L.length; i++) { const j = (i + 1) % L.length; s = s + (L[i][0] * L[j][1] - L[j][0] * L[i][1]); }
  return s;
}

// The self-intersection test (ops.md, Outlines, O3) on the counter-clockwise outline L: every pair
// of edges i < j, edge k running from L[k] to L[k + 1], in that order of arguments.
const inBox = (a, b, x) => [0, 1].every((k) => Math.min(a[k], b[k]) <= x[k] && x[k] <= Math.max(a[k], b[k]));
const boxesMeet = (p, q, r, s) => [0, 1].every((k) =>
  Math.min(r[k], s[k]) <= Math.max(p[k], q[k]) && Math.min(p[k], q[k]) <= Math.max(r[k], s[k]));
const fold = (p, v, s) => orient(p, v, s) === 0 && (p[0] - v[0]) * (s[0] - v[0]) + (p[1] - v[1]) * (s[1] - v[1]) > 0;
const across = (a, b) => (a > 0 && b < 0) || (a < 0 && b > 0);
export function edgesTouch(L, i, j) {
  const n = L.length; const end = (k) => L[(k + 1) % n];
  const [p, q, r, s] = [L[i], end(i), L[j], end(j)];
  if (!boxesMeet(p, q, r, s)) return false;
  if (j === i + 1) return fold(p, q, s);
  if (i === 0 && j === n - 1) return fold(r, p, q);
  const d1 = orient(r, s, p); const d2 = orient(r, s, q); const d3 = orient(p, q, r); const d4 = orient(p, q, s);
  return (across(d1, d2) && across(d3, d4)) || (d1 === 0 && inBox(r, s, p)) || (d2 === 0 && inBox(r, s, q)) ||
    (d3 === 0 && inBox(p, q, r)) || (d4 === 0 && inBox(p, q, s));
}
export function selfIntersects(L) {
  for (let i = 0; i < L.length; i++) for (let j = i + 1; j < L.length; j++) if (edgesTouch(L, i, j)) return true;
  return false;
}

// Ear clipping: triangles as index triples into L, which is counter-clockwise, or undefined when a
// pass finds no ear. L holds binary64 numbers, or integers whose orients are exact.
export function clipEars(L) {
  const rem = L.map((_, i) => i); const tris = [];
  while (rem.length >= 3) {
    const n = rem.length; let found = false;
    for (let s = 1; s <= n && !found; s++) {
      const a = rem[(s - 1) % n]; const b = rem[s % n]; const c = rem[(s + 1) % n];
      if (!(orient(L[a], L[b], L[c]) > 0)) continue;
      const blocked = rem.some((q) => q !== a && q !== b && q !== c &&
        orient(L[a], L[b], L[q]) >= 0 && orient(L[b], L[c], L[q]) >= 0 && orient(L[c], L[a], L[q]) >= 0);
      if (blocked) continue;
      tris.push([a, b, c]); rem.splice(s % n, 1); found = true;
    }
    if (!found) return undefined;
  }
  return tris;
}
export const earClip = (L, none = 'no ear') => clipEars(L) ?? fail(none);
// A polygon's ears: by orients in binary64 or, when a pass finds none, from the start by exact ones.
const polygonEars = (L) => clipEars(L) ?? earClip(integers(L));

// The cap of the rectangle L, corners in order: a `rectangle` profile's or a `block`'s. Its width
// and height are finite, or an orient would be inf × 0 (O7, ruled 2026-12-11). With both finite
// none is NaN: one product of each orient has a factor 0.
function finiteExtent(L) {
  if (![L[1][0] - L[0][0], L[2][1] - L[1][1]].every(Number.isFinite)) fail('cap extent not finite');
}
const rectangleCap = (L) => { finiteExtent(L); return earClip(L); };

// O7, ruled 2026-12-11: with e the larger of the width and height of P, 2 × (e × e) is finite, so
// no orient or fold product over it overflows, whatever order a tool tests in.
function boundedExtent(P, what) {
  const span = (k) => P.reduce((m, q) => Math.max(m, q[k]), -Infinity) - P.reduce((m, q) => Math.min(m, q[k]), Infinity);
  const e = Math.max(span(0), span(1));
  if (!Number.isFinite((e * e) * 2)) fail(what);
}

const positive = (v, what) => { if (!(v > 0)) fail(`${what} not positive`); };

// Outline loops of a profile op with evaluated members, in the profile plane and placed by its own
// frame `at`, each point checked finite before and after. A polygon checks its own points and clips its cap inside outlines(), since ear clipping
// is one of its conditions (O7); a rectangle profile's cap is clipped only by capOf, for a mesh with caps, and so is any placed outline's.
export function profileOutlines(p, trig) {
  const F = p.at === undefined ? null : profileFrame(p.at);
  const lp = outlines(p, trig);
  finiteLoops(lp, 'point');
  return F ? placeLoops(lp, F) : lp;
}
const finiteLoops = (lp, what) => { for (const v of [lp.outer, lp.inner ?? [], lp.centre ? [lp.centre] : []].flat(2)) finite(v, what); };

// A profile op's own frame: a valid frame that keeps the profile plane.
export function profileFrame(at) {
  const F = frame(at); const m = leavesPlane(at);
  if (m) fail(`profile ${m} out of the plane`);
  return F;
}

// The loops placed by the profile's own frame (ops.md, Placed outlines). A frame whose local z is
// the plane's -z turns the profile over, so each loop is then taken as p0, pn-1, ..., p1.
function placeLoops(lp, F) {
  const point = ([u, v]) => apply(F, [u, v, 0]).slice(0, 2);
  const over = F.z[2] < 0;
  const order = ([first, ...rest]) => [first, ...(over ? rest.reverse() : rest)];
  const loop = (L) => order(L.map(point));
  const placed = { placed: true, over, outer: loop(lp.outer) };
  // The cap is clipped on the outline as given, and the self-intersection test reads the placed points
  // in that order (Cap triangulation).
  if (lp.capped) { placed.capped = true; placed.given = lp; placed.unreversed = lp.outer.map(point); }
  if (lp.inner) placed.inner = loop(lp.inner);
  if (lp.centre) placed.centre = point(lp.centre);
  finiteLoops(placed, 'placed point');
  return placed;
}

// As profileOutlines, polygonal outlines with their cap.
export function profileLoops(p, trig) {
  const lp = profileOutlines(p, trig);
  return lp.capped ? { outer: lp.outer, cap: capOf(lp) } : lp;
}

// The test of a polygonal outline's extent before its cap is clipped. A placed outline's sides need
// not be parallel to the axes, so it takes the bound of a polygon.
export const capExtent = (lp) => (lp.placed ? boundedExtent(lp.outer, 'placed cap extent overflows') : finiteExtent(lp.outer));

// The triangles T of the n points as given, for the placed points. A frame that turns the profile over
// leaves point k at (n - k) mod n, and the last two corners swap to keep each triangle counter-clockwise.
const remap = (T, n) => T.map(([a, b, c]) => [a, c, b].map((k) => (n - k) % n));

// A polygonal outline's cap after its extent test. A placed one is clipped on the outline as given, a
// polygon's already in outlines(); then the placed outline, its points in the order given, must not touch
// itself, and the placed triangles' orients, summed from 0 in their order, must be positive. One reason for all three, since they share a code and path.
export function capEars(lp) {
  if (!lp.placed) return earClip(lp.outer);
  const none = 'placed cap has no ear'; const L = lp.outer;
  const T = lp.given.cap ?? earClip(lp.given.outer, none);
  const tris = lp.over ? remap(T, L.length) : T;
  if (selfIntersects(lp.unreversed)) fail(none);
  if (!(tris.reduce((s, [a, b, c]) => s + orient(L[a], L[b], L[c]), 0) > 0)) fail(none);
  return tris;
}

// A polygonal outline's cap: a polygon's without a frame, clipped in outlines(), or one clipped here.
function capOf(lp) {
  if (lp.cap) return lp.cap;
  capExtent(lp);
  return capEars(lp);
}

function outlines(p, trig) {
  const [ou, ov] = p.origin ?? [0, 0];
  const ring = (r) => Array.from({ length: RING }, (_, k) => {
    const t = (TWO_PI * k) / RING; return [ou + r * trig.cos(t), ov + r * trig.sin(t)];
  });
  const rect = (x, y) => [[ou, ov], [ou + x, ov], [ou + x, ov + y], [ou, ov + y]];
  const solid = (L) => ({ outer: L, capped: true });
  switch (p.op) {
    case 'rectangle': positive(p.x, 'x'); positive(p.y, 'y'); return solid(rect(p.x, p.y));
    case 'rectangleHollow': {
      positive(p.x, 'x'); positive(p.y, 'y'); positive(p.wall, 'wall');
      if (!(p.wall < Math.min(p.x, p.y) / 2)) fail('wall not below half the smaller side');
      const w = p.wall;
      return { outer: rect(p.x, p.y), inner: [[ou + w, ov + w], [ou + p.x - w, ov + w], [ou + p.x - w, ov + p.y - w], [ou + w, ov + p.y - w]] };
    }
    case 'circle': positive(p.radius, 'radius'); return { outer: ring(p.radius), centre: [ou, ov] };
    case 'circleHollow':
      positive(p.radius, 'radius'); positive(p.wall, 'wall');
      if (!(p.wall < p.radius)) fail('wall not below radius');
      return { outer: ring(p.radius), inner: ring(p.radius - p.wall) };
    case 'polygon': {
      const last = p.points.at(-1); const first = p.points[0];
      const P = p.points.length > 1 && last[0] === first[0] && last[1] === first[1] ? p.points.slice(0, -1) : p.points;
      if (P.length < 3) fail('fewer than 3 points');
      if (P.some((q, i) => P.some((r, j) => j > i && q[0] === r[0] && q[1] === r[1]))) fail('two points equal');
      for (const v of P.flat()) finite(v); // ahead of the area test (O7)
      const a = signedArea2(P);
      // O7: an overflowing area would otherwise pick the winding.
      if (!Number.isFinite(a)) fail('signed area not finite');
      boundedExtent(P, 'outline extent overflows');
      if (a === 0) fail('zero area');
      const L = a > 0 ? P : [P[0], ...P.slice(1).reverse()];
      if (selfIntersects(L)) fail('outline intersects itself'); // after the area, before ear clipping (O7)
      return { ...solid(L), cap: polygonEars(L) };
    }
    default: return fail(`not a profile: ${p.op}`);
  }
}

// ---- Solids, in the op's local frame (ops.md, Meshes) ----

// Two levels of the loops at local z0 and z1. block passes its z bounds; extrude 0 and depth.
function prism(lp, z0, z1) {
  const n = lp.outer.length; const P = []; const F = [];
  const lvl = (L, z) => { for (const [u, v] of L) P.push([u, v, z]); };
  lvl(lp.outer, z0); lvl(lp.outer, z1);
  if (lp.inner) {
    lvl(lp.inner, z0); lvl(lp.inner, z1);
    const O = (j, k) => j * n + (k % n); const I = (j, k) => 2 * n + j * n + (k % n);
    for (let k = 0; k < n; k++) F.push(
      O(0, k), O(0, k + 1), O(1, k + 1), O(0, k), O(1, k + 1), O(1, k),
      I(0, k), I(1, k + 1), I(0, k + 1), I(0, k), I(1, k), I(1, k + 1),
      O(0, k), I(0, k + 1), O(0, k + 1), O(0, k), I(0, k), I(0, k + 1),
      O(1, k), O(1, k + 1), I(1, k + 1), O(1, k), I(1, k + 1), I(1, k));
  } else if (lp.centre) {
    const c0 = P.length; P.push([lp.centre[0], lp.centre[1], z0]); const c1 = P.length; P.push([lp.centre[0], lp.centre[1], z1]);
    for (let k = 0; k < n; k++) { const k1 = (k + 1) % n; F.push(k, k1, n + k1, k, n + k1, n + k, c0, k1, k, c1, n + k, n + k1); }
  } else {
    const T = lp.cap;
    for (const [a, b, c] of T) F.push(a, c, b);
    for (const [a, b, c] of T) F.push(n + a, n + b, n + c);
    for (let k = 0; k < n; k++) { const k1 = (k + 1) % n; F.push(k, k1, n + k1, k, n + k1, n + k); }
  }
  return { points: P, faces: F };
}

export function block(b) {
  const [[x0, x1], [y0, y1], [z0, z1]] = [b.x, b.y, b.z];
  for (const [lo, hi] of [b.x, b.y, b.z]) if (!(lo < hi)) fail('interval bounds not increasing');
  const L = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
  return prism({ outer: L, cap: rectangleCap(L) }, z0, z1);
}

export function extrude(e, trig) {
  positive(e.depth, 'depth');
  return prism(profileLoops(e.profile, trig), 0, e.depth);
}

// An envelope (docs/spec-sketch.md, Envelopes): a cutOut is one extrude of a circle, any other kind
// one block. Both follow the rules of the ops of that name.
export function envelope(kind, op, trig) {
  if (kind === 'cutOut' ? op.op !== 'extrude' || op.profile.op !== 'circle' : op.op !== 'block') fail(`a ${kind} envelope of another op`);
  return kind === 'cutOut' ? extrude(op, trig) : block(op);
}

// Why a `revolve` has no solid for the loops (ops.md, Ops): a point lies at local x < 0, or none of
// the outer loop's at x > 0, so that all of it lies on the axis. Undefined for a sound profile.
export function revolveFault(lp) {
  if ([lp.outer, lp.inner ?? []].some((L) => L.some(([u]) => u < 0))) return 'profile reaches x < 0';
  return lp.outer.some(([u]) => u > 0) ? undefined : 'profile on the axis';
}

// A full turn has no caps, so a rectangle's cap is clipped only for a partial one. A point on the
// axis is one point of the mesh, in ring 0. A side triangle with that point twice is left out, and a cap
// triangle with all three corners on the axis.
export function revolve(r, trig) {
  const lp = profileOutlines(r.profile, trig);
  const m = sweepSegments(r.angle);
  const fault = revolveFault(lp);
  if (fault) fail(fault);
  const full = r.angle === TWO_PI;
  const rings = full ? m : m + 1;
  const n = lp.outer.length; const P = []; const F = [];
  // cos and sin of tj = (a × j) / m, j = 0 to m; the point (u, v) turned to tj.
  const cs = Array.from({ length: m + 1 }, (_, j) => { const t = (r.angle * j) / m; return [trig.cos(t), trig.sin(t)]; });
  const turn = ([u, v], j) => { const [c, s] = cs[j]; return P.push([u * c, v, -(u * s)]) - 1; };
  // The index of point k of a loop in ring j; one on the axis has that of ring 0 in every ring.
  const sweep = (L) => {
    const at = Array.from({ length: rings }, () => []);
    at.forEach((ring, j) => L.forEach((p, k) => { ring[k] = j > 0 && p[0] === 0 ? at[0][k] : turn(p, j); }));
    return (j, k) => at[j % rings][k % n];
  };
  const O = sweep(lp.outer); const I = lp.inner && sweep(lp.inner);
  const side = (a, b, c) => { if (a !== b && b !== c && a !== c) F.push(a, b, c); };
  for (let j = 0; j < m; j++) for (let k = 0; k < n; k++) {
    side(O(j, k), O(j + 1, k), O(j + 1, k + 1)); side(O(j, k), O(j + 1, k + 1), O(j, k + 1));
    if (I) { side(I(j, k), I(j + 1, k + 1), I(j + 1, k)); side(I(j, k), I(j, k + 1), I(j + 1, k + 1)); }
  }
  if (full) return { points: P, faces: F };
  // The cap triangle of these three outline points, unless all are on the axis.
  const cap = (corners, ...t) => { if (corners.some(([u]) => u !== 0)) F.push(...t); };
  if (lp.inner) {
    for (let k = 0; k < n; k++) {
      const [p, p1, q, q1] = [lp.outer[k], lp.outer[(k + 1) % n], lp.inner[k], lp.inner[(k + 1) % n]];
      cap([p, p1, q1], O(0, k), O(0, k + 1), I(0, k + 1)); cap([p, q1, q], O(0, k), I(0, k + 1), I(0, k));
      cap([p, q1, p1], O(m, k), I(m, k + 1), O(m, k + 1)); cap([p, q, q1], O(m, k), I(m, k), I(m, k + 1));
    }
  } else if (lp.centre) {
    const c0 = turn(lp.centre, 0); const cm = turn(lp.centre, m);
    for (let k = 0; k < n; k++) {
      const ends = [lp.centre, lp.outer[k], lp.outer[(k + 1) % n]];
      cap(ends, c0, O(0, k), O(0, k + 1)); cap(ends, cm, O(m, k + 1), O(m, k));
    }
  } else {
    const T = capOf(lp); const corners = (t) => t.map((k) => lp.outer[k]);
    for (const [a, b, c] of T) cap(corners([a, b, c]), O(0, a), O(0, b), O(0, c));
    for (const [a, b, c] of T) cap(corners([a, b, c]), O(m, a), O(m, c), O(m, b));
  }
  return { points: P, faces: F };
}

// Points to object coordinates through the frames (innermost first), then rounded. Where the frames
// reflect, each triangle (a, b, c) becomes (a, c, b).
export const bake = (mesh, frames) => ({
  faceVertexIndices: reflects(frames) ? mesh.faces.map((_, i, all) => all[i % 3 === 0 ? i : i % 3 === 1 ? i + 1 : i - 1]) : mesh.faces,
  points: mesh.points.map((p) => applyAll(frames, p).map((v) => finite(round6(v), 'mesh point'))),
});

// ---- Generated identity (transforms-identity.md, Generated identity) ----

const KEY = /^[A-Za-z0-9_.-]{1,64}$/;
// The id grammar (Annex C item 46).
const OP_ID = /^(?!(?:true|false)$)[A-Za-z][A-Za-z0-9_]*$/;

// steps: [{op, keys: [...]}], the enclosing non-shared uses then the use op itself.
export function identity(parentPath, steps) {
  for (const s of steps) {
    if (!OP_ID.test(s.op)) fail(`op id ${JSON.stringify(s.op)}`);
    for (const k of s.keys) if (typeof k !== 'string' || !KEY.test(k)) fail(`key ${JSON.stringify(k)}`);
  }
  const useSite = steps.map((s) => [s.op, ...s.keys].join(':')).join('/');
  const preimage = parentPath + steps.map((s) => ['', s.op, ...s.keys].join('/')).join('');
  const path = uuidv5(ID_NS, preimage);
  return { useSite, childName: useSite.replaceAll('/', '~'), preimage, path, globalId: globalId(path) };
}
