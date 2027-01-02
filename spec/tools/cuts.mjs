/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The cut contract of spec/cuts.md: builds spec/vectors/cuts.json and checks it, and searches every state of a
// small wall with two openings.
//   node tools/cuts.mjs           check (CI)
//   node tools/cuts.mjs --write   regenerate

import { readFileSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { digestOf, jcs } from '../../docs/examples/tools/canon.mjs';
import { bakedNode } from '../../docs/examples/tools/records.mjs';

// ---- The rules ----

const key = (c) => JSON.stringify([c.child, c.void]);
// JavaScript compares strings by UTF-16 code units.
const order = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
export const sorted = (cuts) => [...cuts].sort((a, b) => order(a.child, b.child) || order(a.void, b.void));
const same = (a, b) => a.digest === b.digest && a.transform.every((row, i) => row.every((x, j) => x === b.transform[i][j]));

const after = (a, b) => order(a.child, b.child) > 0 || (a.child === b.child && order(a.void, b.void) > 0);

/** What differs between the `cuts` of a host, which are in order, and the voids of its openings as composed, in any. */
export function differences(stored, composed) {
  const changed = new Set(stored.filter((c, i) => i > 0 && !after(c, stored[i - 1])).map(key));
  const [a, b] = [stored, composed].map((cuts) => {
    const map = new Map();
    for (const c of cuts) {
      if (map.has(key(c))) changed.add(key(c));
      map.set(key(c), c);
    }
    return map;
  });
  return sorted([...a.values(), ...[...b.values()].filter((c) => !a.has(key(c)))]).flatMap((c) => {
    const [was, is] = [a.get(key(c)), b.get(key(c))];
    const change = changed.has(key(c)) ? 'changed' : !was ? 'added' : !is ? 'removed' : same(was, is) ? null : 'changed';
    return change ? [{ child: c.child, void: c.void, change }] : [];
  });
}

/** What a recut cuts from what, and the `cuts` it stamps; or the void it is refused at. */
export function recut(baseKnown, stored, composed) {
  const all = sorted(composed);
  const twice = all.find((c, i) => i > 0 && key(c) === key(all[i - 1]));
  if (twice) return { error: 'duplicateCut', child: twice.child, void: twice.void };
  if (baseKnown) return { from: 'BodyBase', voids: all, cuts: all };
  const found = differences(stored, composed);
  const fault = found.find((d) => d.change !== 'added');
  if (fault) return { error: 'baseUnknown', child: fault.child, void: fault.void };
  const added = new Set(found.map(key));
  return { from: 'Body', voids: all.filter((c) => added.has(key(c))), cuts: all };
}

/** The `sourceHash` preimage of a plain host. */
export const plainSource = (base, cuts) => ({ v: 'ifcx-param-source/1', ...(base && { base }), cuts: sorted(cuts) });

// ---- A host, its openings and the writers, step by step ----

// The state: what the host evaluates to now, its openings, its record, what its Body was cut from, and the recut that
// is under way. `wrong` breaks one rule.
const start = ({ base, baseKnown, openings }) => {
  const cuts = sorted(openings.map(({ stale, ...c }) => c));
  return { base, baseKnown, openings, record: { base, cuts }, body: { base, voids: cuts }, job: null };
};
const composed = (s) => s.openings.map(({ stale, ...c }) => c);
const pending = (s, wrong) => differences(s.record.cuts, composed(s)).some((d) => wrong !== 'pathsOnly' || d.change !== 'changed');
const current = (s, wrong) => jcs(s.record.base) === jcs(s.base) && !pending(s, wrong) && (wrong === 'staleOpening' || s.openings.every((o) => !o.stale));

function step(s, x, wrong) {
  switch (x.do) {
    case 'host': return { ...s, base: x.base, openings: s.openings.map((o) => ({ ...o, stale: x.stale.includes(o.child) })) };
    case 'opening': {
      const { do: _, ...c } = x;
      const rest = s.openings.filter((o) => o.child !== c.child);
      return { ...s, openings: c.digest ? [...rest, { ...c, stale: false }].sort((a, b) => order(a.child, b.child)) : rest };
    }
    case 'read': {
      const plan = recut(s.baseKnown, s.record.cuts, composed(s));
      if (plan.error && wrong !== 'unknownBase') return { ...s, refused: plan };
      return { ...s, job: { base: s.base, plan: plan.error ? { from: 'Body', voids: composed(s), cuts: sorted(composed(s)) } : plan } };
    }
    case 'write': {
      // After a read that was refused there is nothing to write.
      if (!s.job) return s;
      const { base, plan } = s.job;
      // What a cut from the stored Body leaves: every void that was ever cut from it.
      const fromBody = plan.from === 'Body' || wrong === 'fromBody';
      const kept = fromBody ? s.body.voids.filter((v) => !plan.voids.some((c) => key(c) === key(v) && same(c, v))) : [];
      const stamp = wrong === 'stampAtWrite' ? { base: s.base, cuts: sorted(composed(s)) } : { base, cuts: plan.cuts };
      return { ...s, job: null, record: stamp, body: { base, voids: sorted([...kept, ...plan.voids]) } };
    }
    // The cut did not finish.
    case 'stop': return { ...s, job: null, ...(wrong === 'stampOnStop' && { record: { base: s.job.base, cuts: s.job.plan.cuts } }) };
    default: throw new Error(`no step ${x.do}`);
  }
}
// What `current` promises: the Body is that of the present host, cut by the present voids and nothing else, each
// made for the present host.
const right = (s) => jcs(s.body) === jcs({ base: s.base, voids: sorted(composed(s)) }) && s.openings.every((o) => !o.stale);

// ---- The cases ----

const sha = (s) => `sha256-${createHash('sha256').update(s).digest('hex')}`;
const at = (x, y = 0, z = 0) => [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [x, y, z, 1]];
const cut = (child, digest, x, name = 'Void') => ({ child, void: name, digest: sha(digest), transform: at(x) });
const [A, B] = [cut('a', 'window', 1), cut('b', 'door', 3)];
const A2 = { ...A, digest: sha('wide window') };
const A3 = { ...A, transform: at(1.5) };
const base = (s) => ({ BodyBase: sha(s) });
const thin = base('thin wall'); const thick = base('thick wall');

const compare = [
  ['the same', [A, B], [A, B]],
  ['a repeated stamp key cannot be current', [A2, A], [A]],
  ['the same opening twice', [A], [A, A]],
  ['the same, in another order', [A, B], [B, A]],
  ['a stamp out of order cannot be current', [B, A], [A, B]],
  ['a stamp out of order, its void gone', [B, A], [B]],
  ['none', [], []],
  ['one added', [A], [A, B]],
  ['one removed', [A, B], [B]],
  ['another void at the same path', [A], [A2]],
  ['moved', [A], [A3]],
  ['moved by the last bit', [cut('a', 'window', 0.3)], [cut('a', 'window', 0.1 + 0.2)]],
  ['replaced by one at another path', [A], [{ ...A, child: 'c' }]],
  ['two voids of one opening, one changed', [A, cut('a', 'sill', 1, 'Void.sill')], [A, cut('a', 'deep sill', 1, 'Void.sill')]],
  ['in the order of UTF-16 code units', [], [cut('\uFF5E', 'x', 1), cut('\u{1F6AA}', 'x', 2)]],
].map(([name, stored, now]) => ({ name, stored, composed: now, differs: differences(stored, now) }));

const recuts = [
  ['repeated openings in cut order, with conflicting digests', true, [], [B, B, A2, A]],
  ['no base, identical repeated opening before a removal', false, [B], [A, A]],
  ['a clean recut from the base replaces a repeated stamp', true, [A2, A], [A]],
  ['a moved opening from the base', true, [A], [A3]],
  ['all voids from the base', true, [A], [B, A2]],
  ['the last opening removed', true, [A], []],
  ['no base, nothing differs', false, [A], [A]],
  ['no base, one added', false, [A], [B, A]],
  ['a clean recut from the base replaces a stamp out of order', true, [B, A], [A, B]],
  ['no base, a stamp out of order', false, [B, A], [A, B]],
  ['no base, one removed', false, [A, B], [B]],
  ['no base, one moved', false, [A, B], [A3, B]],
  ['no base, one added and a later one changed', false, [B], [A, { ...B, digest: sha('wide door') }]],
].map(([name, baseKnown, stored, now]) => {
  const r = recut(baseKnown, stored, now);
  return { name, baseKnown, stored, composed: now, result: r };
});

const sources = [
  ['one opening', thin, [A]],
  ['in the order of cuts', thin, [B, A]],
  ['a wall with two parts', { 'BodyBase.brick': sha('brick'), 'BodyBase.plaster': sha('plaster') }, [A]],
  ['no base', null, [A]],
  ['no opening', thin, []],
].map(([name, of, cuts]) => {
  const preimage = plainSource(of, cuts);
  return { name, ...(of && { base: of }), cuts, preimage, digest: digestOf(preimage) };
});

// ---- The cut ----

// A mesh of an upright prism over `outline`, counter-clockwise seen from above, from z0 to z1. `mirrored` is that of the mirror
// image in x: each point with -x, each triangle turned round, as a mirrored instance is baked.
const prism = (outline, [z0, z1], turn = (p) => p) => {
  const n = outline.length; const points = [z0, z1].flatMap((z) => outline.map(([x, y]) => turn([x, y, z])));
  const triangles = [];
  for (let i = 1; i + 1 < n; i++) triangles.push([0, i + 1, i], [n, n + i, n + i + 1]);
  for (let i = 0; i < n; i++) { const j = (i + 1) % n; triangles.push([i, j, n + j], [i, n + j, n + i]); }
  return { points, triangles };
};
const block = ([x0, x1], [y0, y1], z) => prism([[x0, y0], [x1, y0], [x1, y1], [x0, y1]], z);
const mirrored = ({ points, triangles }) => ({ points: points.map(([x, y, z]) => [x === 0 ? 0 : -x, y, z]), triangles: triangles.map(([a, b, c]) => [a, c, b]) });
const both = (a, b) => ({ points: [...a.points, ...b.points], triangles: [...a.triangles, ...b.triangles.map((t) => t.map((i) => i + a.points.length))] });

const minus = (a, b) => a.map((x, i) => x - b[i]);
const dot = (a, b) => a.reduce((s, x, i) => s + x * b[i], 0);
const cross = ([a, b, c], [d, e, f]) => [b * f - c * e, c * d - a * f, a * e - b * d];
const unit = (v) => { const n = Math.sqrt(dot(v, v)); return v.map((x) => x / n); };
const corners = (mesh) => mesh.triangles.map((t) => t.map((i) => mesh.points[i]));
const place = (m, { points, triangles }) => ({ triangles, points: points.map((p) => [0, 1, 2].map((i) => ((m[3][i] + p[0] * m[0][i]) + p[1] * m[1][i]) + p[2] * m[2][i])) });

// What is left of the convex polygon `ring`, points of any dimension, where `side(p)` is not above 0.
const clip = (ring, side) => ring.flatMap((p, i) => {
  const q = ring[(i + 1) % ring.length]; const [a, b] = [side(p), side(q)];
  return [...(a <= 0 ? [p] : []), ...((a < 0 && b > 0) || (a > 0 && b < 0) ? [p.map((x, k) => x + (q[k] - x) * (a / (a - b)))] : [])];
});
// The numbers of spec/cuts.md, Overshoot, and of its placement.
const [NEAR, ALONG, OVERLAP, UPRIGHT] = [0.000998, 0.1, 0.00002, 1e-6];
// The distance between the two nearest parallel lines that hold the convex polygon `ring`: for each edge how far the rest
// reaches from it, the least of them.
const width = (ring) => Math.min(...ring.map((a, i) => {
  const b = ring[(i + 1) % ring.length]; const e = [b[0] - a[0], b[1] - a[1]]; const long = Math.hypot(...e);
  return long ? Math.max(...ring.map((p) => Math.abs(e[0] * (p[1] - a[1]) - e[1] * (p[0] - a[0])) / long)) : Infinity;
}));
// Whether the triangle `v` of a void falls short at the triangle `h` of the host: along it, over it, and nearer than 1 mm at a
// point of `h` under it. The crate cuts `v` down to `h` and carries its heights along. Here `h` is cut down to what `v` covers,
// and the height there is where the normal of `h` meets the plane of `v`.
function fallsShort(v, h) {
  const n = unit(cross(minus(h[1], h[0]), minus(h[2], h[0]))); const m = unit(cross(minus(v[1], v[0]), minus(v[2], v[0])));
  const facing = dot(n, m); const turned = cross(n, m);
  if (Math.sqrt(dot(turned, turned)) > ALONG * Math.abs(facing)) return false;
  const u = unit(minus(h[1], h[0])); const w = cross(n, u);
  const flat = (t) => t.map((p) => [dot(minus(p, h[0]), u), dot(minus(p, h[0]), w)]);
  const over = flat(v); if (facing < 0) over.reverse();
  let ring = flat(h);
  for (let i = 0; i < 3; i++) { const [a, b] = [over[i], over[(i + 1) % 3]]; ring = clip(ring, (p) => (p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])); }
  if (ring.length < 3 || !(width(ring) > OVERLAP)) return false;
  const heights = ring.map(([x, y]) => { const p = h[0].map((c, k) => c + x * u[k] + y * w[k]); return dot(m, minus(v[0], p)) / facing; });
  return Math.min(...heights) < NEAR && Math.max(...heights) > -NEAR;
}

// The volume and the first moments of a mesh of convex solids minus convex voids: each solid is split into tetrahedra from a
// point inside it, and from each the part behind every face of a void is taken away. The moments are the volume times its middle, so they
// tell where a hole is.
const tetVolume = ([a, b, c, d]) => dot(minus(b, a), cross(minus(c, a), minus(d, a))) / 6;
const centre = (ps) => [0, 1, 2].map((i) => ps.reduce((s, p) => s + p[i], 0) / ps.length);
// The two halves of a tetrahedron at a plane, as tetrahedra: in front of it and behind it.
function split(tet, side) {
  const d = tet.map(side); const out = tet.filter((_, i) => d[i] > 1e-12); const back = tet.filter((_, i) => d[i] <= 1e-12);
  if (!out.length) return [[], [tet]];
  if (!back.length || back.every((p) => side(p) > -1e-12)) return [[tet], []];
  const at = (p, q) => { const [a, b] = [side(p), side(q)]; return p.map((x, k) => x + (q[k] - x) * (a / (a - b))); };
  const wedge = ([a, b, c], [e, f, g]) => [[a, b, c, e], [b, c, e, f], [c, e, f, g]];
  const one = (p, others) => { const cutAt = others.map((q) => at(p, q)); return [[[p, ...cutAt]], wedge(others, cutAt)]; };
  if (out.length === 1) return one(out[0], back);
  if (back.length === 1) return one(back[0], out).reverse();
  const [[p, q], [r, s]] = [out, back]; const [pr, ps, qr, qs] = [at(p, r), at(p, s), at(q, r), at(q, s)];
  return [wedge([p, pr, ps], [q, qr, qs]), wedge([r, pr, qr], [s, ps, qs])];
}
// The connected pieces of a mesh.
function piecesOf(mesh) {
  const groups = [];
  for (const t of mesh.triangles) {
    const hit = groups.filter((g) => t.some((i) => g.points.has(i)));
    const all = { points: new Set([...t, ...hit.flatMap((g) => [...g.points])]), triangles: [...hit.flatMap((g) => g.triangles), t] };
    groups.splice(0, groups.length, ...groups.filter((g) => !hit.includes(g)), all);
  }
  return groups.map((g) => ({ points: mesh.points, triangles: g.triangles, used: [...g.points].map((i) => mesh.points[i]) }));
}
// Six times the volume of a mesh, below 0 where its faces look inwards.
const volume6 = (mesh) => { const all = corners(mesh); return all.reduce((s, [a, b, c]) => s + dot(minus(a, all[0][0]), cross(minus(b, all[0][0]), minus(c, all[0][0]))), 0); };
// The solids of a part that are cut one by one: its pieces, or the whole part where one of them is not closed, each edge once in each
// direction, or looks inwards, such as the inner shell of a hollow.
function solidsOf(mesh) {
  const pieces = piecesOf(mesh);
  const closed = ({ triangles }) => {
    const edges = new Set(triangles.flatMap(([a, b, c]) => [`${a} ${b}`, `${b} ${c}`, `${c} ${a}`]));
    return edges.size === triangles.length * 3 && [...edges].every((e) => edges.has(e.split(' ').reverse().join(' ')));
  };
  return pieces.length < 2 || pieces.every((p) => closed(p) && volume6(p) > 0) ? pieces : [mesh];
}
export function left(mesh, voids) {
  const planes = voids.map((v) => corners(v).map(([a, b, c]) => { const n = unit(cross(minus(b, a), minus(c, a))); return (p) => dot(n, minus(p, a)); }));
  return piecesOf(mesh).reduce((total, solid) => {
    const sign = Math.sign(volume6(solid)); const middle = centre(solid.used); let tets = corners(solid).map(([a, b, c]) => [middle, a, b, c]);
    for (const sides of planes) tets = tets.flatMap((tet) => {
      const kept = []; let inside = [tet];
      for (const side of sides) { const halves = inside.map((t) => split(t, side)); kept.push(...halves.flatMap((h) => h[0])); inside = halves.flatMap((h) => h[1]); }
      return kept;
    });
    for (const t of tets) { const v = sign * Math.abs(tetVolume(t)); [1, ...centre(t)].forEach((x, k) => { total[k] += v * x; }); }
    return total;
  }, [0, 0, 0, 0]);
}
const limitOf = (code) => Number(new RegExp(`\`${code}\` \\| [^|]* \\| ([\\d,]+) `).exec(readFileSync(new URL('../limits.md', import.meta.url), 'utf8'))[1].replaceAll(',', ''));
const [PAIRS, WORK] = ['limitCutPairs', 'limitCutWork'].map(limitOf);
const pairsFit = (parts, voids) => BigInt(parts.reduce((s, n) => s + n, 0)) * BigInt(voids.reduce((s, n) => s + n, 0)) <= BigInt(PAIRS);
// `limitCutWork`, in whole numbers of any size: only the sum is cut off, one past the limit. The crate cuts off every count.
const TOGETHER = 0.0001;
const unitsOf = (host, triangles, near) => {
  const [h, v] = [BigInt(host), BigInt(triangles)];
  const sum = near.reduce((s, [own, count, theirs]) => s + BigInt(own) * BigInt(theirs) * BigInt(count) ** 2n, v * v + h * h / 100n + 200n * (h + v));
  return Number(sum > BigInt(WORK) ? BigInt(WORK) + 1n : sum);
};
// A loop, since a mesh can have more corners than a call takes arguments.
const boxOf = (mesh) => {
  const box = [0, 1, 2].map(() => [Infinity, -Infinity]);
  for (const t of mesh.triangles) for (const k of t) box.forEach((b, i) => { const x = mesh.points[k][i]; b[0] = Math.min(b[0], x); b[1] = Math.max(b[1], x); });
  return box;
};
// For each of the placed voids its triangles, the number of those near it, itself included, and their triangles.
function nearOf(placed) {
  const boxes = placed.map(boxOf); const n = placed.map((v) => v.triangles.length);
  const near = (a, b) => a.every(([low, high], i) => low - TOGETHER <= b[i][1] && b[i][0] - TOGETHER <= high);
  return boxes.map((a, i) => { const all = boxes.flatMap((b, k) => (k === i || near(a, b) ? [n[k]] : [])); return [n[i], all.length, all.reduce((s, x) => s + x, 0)]; });
}
// The units of a host: each solid with the voids that reach it is a call. Boxes are compared only once the terms without them fit.
function unitsOfHost(parts, placed) {
  const boxes = placed.map(boxOf);
  const calls = parts.flatMap(solidsOf).flatMap((solid) => {
    const own = boxOf(solid); const reach = placed.filter((_, k) => boxes[k].every(([low, high], i) => low < own[i][1] && own[i][0] < high));
    return reach.length ? [{ host: solid.triangles.length, triangles: reach.reduce((s, v) => s + v.triangles.length, 0), reach }] : [];
  });
  const sum = (near) => Math.min(calls.reduce((s, c) => s + unitsOf(c.host, c.triangles, near(c)), 0), WORK + 1);
  const least = sum(() => []);
  return least > WORK ? least : sum((c) => nearOf(c.reach));
}
const upright = (m) => [0, 1].every((i) => m[i][2] === 0 && m[2][i] === 0 && Math.abs(Math.sqrt(m[i][0] * m[i][0] + m[i][1] * m[i][1]) - 1) <= UPRIGHT) && m[2][2] === 1
  && m.every((row, i) => row[3] === (i === 3 ? 1 : 0)) && Math.abs(m[0][0] * m[1][0] + m[0][1] * m[1][1]) <= UPRIGHT && m[0][0] * m[1][1] - m[0][1] * m[1][0] > 0 && m[3].every(Number.isFinite);
/** What cutting `parts` with `voids` gives: the volume and the first moments of each part that is left, or the error. */
function cutParts(parts, voids) {
  const all = sorted(voids); const names = Object.keys(parts).sort();
  const twice = all.find((v, i) => i > 0 && key(v) === key(all[i - 1]));
  if (twice) return { error: 'duplicateCut', child: twice.child, void: twice.void };
  const tilted = all.find((v) => !upright(v.transform));
  if (tilted) return { error: 'voidPlacement', child: tilted.child };
  if (!pairsFit(names.map((n) => parts[n].triangles.length), all.map((v) => v.mesh.triangles.length))) return { error: 'limitCutPairs' };
  const placed = all.map((v) => place(v.transform, v.mesh));
  for (const [i, v] of all.entries()) for (const part of names) {
    if (corners(placed[i]).some((t) => corners(parts[part]).some((h) => fallsShort(t, h)))) return { error: 'voidOvershoot', child: v.child, void: v.void, part };
  }
  if (unitsOfHost(names.map((n) => parts[n]), placed) > WORK) return { error: 'limitCutWork' };
  return { left: Object.fromEntries(names.map((n) => [n, left(parts[n], placed)]).filter(([, [v]]) => v > 1e-9)) };
}

// A wall 4 m long, 0.3 m thick and 3 m high, and openings through it that reach 10 mm past both of its faces.
const wall = { BodyBase: block([0, 4], [0, 0.3], [0, 3]) };
const THROUGH = [-0.01, 0.31];
// The digest of the child a void is baked as: its mesh, invisible, without a material.
const outputDigest = ({ points, triangles }) => bakedNode({ 'usd::usdgeom::mesh': { points, faceVertexIndices: triangles.flat() }, 'usd::usdgeom::visibility': { visibility: 'invisible' } }, {}).outputDigest;
const voidOf = (child, mesh, transform, name = 'Void') => ({ child, void: name, digest: outputDigest(mesh), transform, mesh });
// An opening `w` wide and `h` high with its lower left corner at (x, z).
const opening = (child, x, z, w, h, through = THROUGH) => voidOf(child, block([0, w], through, [0, h]), at(x, 0, z));
// A wall under a roof: 3 m high at x = 0 and 2 m at x = 4, drawn on its side and set upright.
const upend = ([x, z, y]) => [x, 0.3 - y, z];
const gable = prism([[0, 0], [4, 0], [4, 2], [0, 3]], [0, 0.3], upend);
// A window half a metre wide that stands out over the slope, which is 2.25 m high at x = 3 and 2.125 m at x = 3.5.
const sloped = opening('a', 3, 1.5, 0.5, 1.5);
const turned = (c, s, x, y, z) => [[c, s, 0, 0], [-s, c, 0, 0], [0, 0, 1, 0], [x, y, z, 1]];
const layers = { 'BodyBase.brick': block([0, 4], [0, 0.2], [0, 3]), 'BodyBase.insulation': block([0, 4], [0.2, 0.28], [0, 3]), 'BodyBase.plaster': block([0, 4], [0.28, 0.3], [0, 3]) };
// A wall 2.4 m long, 0.3 m thick and 1 m high that stands at an angle: its thickness runs along (4, 5) / sqrt(41). Its points, and those of
// the openings in it, are stored, so they are rounded to 10^-6.
const R41 = Math.sqrt(41); const stored = ({ points, triangles }) => ({ triangles, points: points.map((p) => p.map((x) => Math.round(x * 1e6) / 1e6 + 0)) });
const askew = ([x, y, z]) => [(5 * x + 4 * y) / R41, (-4 * x + 5 * y) / R41, z];
const slab = (x, y, z) => stored(prism([[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]], z, askew));
const oblique = { BodyBase: slab([0, 2.4], [0, 0.3], [0, 1]) };
// Where the point (x, y, z) of that wall is.
const askewAt = (x, y, z) => [`(5 * ${x} + 4 * ${y}) / 41 ** 0.5`, `(5 * ${y} - 4 * ${x}) / 41 ** 0.5`, z];
// A void over `outline`, seen from above, between 1 m and 2 m up.
const plan = (outline) => voidOf('a', stored(prism(outline, [0, 1])), at(0, 0, 1));
// A void 1 m wide whose end runs from `y0` to `y1` across the far face of the wall.
const ends = (y0, y1) => plan([[1, -0.01], [2, -0.01], [2, y1], [1, y0]]);
// An opening 1 m square whose placement has these first two rows.
const placed = (x, y) => voidOf('a', block([0, 1], THROUGH, [0, 1]), [[...x, 0, 0], [...y, 0, 0], [0, 0, 1, 0], [1, 0, 1, 1]]);
const short = (part = 'BodyBase') => ({ calls: 0, error: { error: 'voidOvershoot', child: 'a', void: 'Void', part } });
const tilt = { calls: 0, error: { error: 'voidPlacement', child: 'a' } };
// Each worked by hand: for each part the solids it is made of, those taken away with a minus, each as a formula of its volume and its
// middle; a part cut away whole without one; or the error. `volumes` and `moments`, each volume times its middle, are their sums. `calls`
// is how many kernel calls the cut takes, and `same` names the parts that must come out byte for byte as they went in. `rough` is a case
// whose stored points are rounded, which the formulas are not.
const WALL = ['4 * 0.3 * 3', [2, 0.15, 1.5]];
const less = (volume, ...middle) => [`-(${volume})`, middle];
const GABLE = (m) => [['4 * 0.3 * 2', [m * 2, 0.15, 1]], ['4 * 1 / 2 * 0.3', [`${m} * 4 / 3`, 0.15, '2 + 1 / 3']],
  less('0.5 * 0.3 * (2.125 - 1.5)', m * 3.25, 0.15, '(1.5 + 2.125) / 2'), less('0.5 * 0.125 / 2 * 0.3', `${m} * (3 + 0.5 / 3)`, 0.15, '2.125 + 0.125 / 3')];
const BRICK = ['4 * 0.2 * 3', [2, 0.1, 1.5]]; const INSULATION = ['4 * 0.08 * 3', [2, 0.24, 1.5]]; const PLASTER = ['4 * 0.02 * 3', [2, 0.29, 1.5]];
const cutCases = [
  ['no opening: every part as it was', wall, [], { calls: 0, same: ['BodyBase'], worked: { BodyBase: [WALL] } }],
  ['no opening in a wall of layers', layers, [], { calls: 0, same: Object.keys(layers), worked: { 'BodyBase.brick': [BRICK], 'BodyBase.insulation': [INSULATION], 'BodyBase.plaster': [PLASTER] } }],
  ['one opening', wall, [opening('a', 1, 1, 1, 1.2)], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1.2', 1.5, 0.15, 1.6)] } }],
  ['two openings apart', wall, [opening('b', 2.5, 0.5, 1, 2), opening('a', 1, 1, 1, 1.2)], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1.2', 1.5, 0.15, 1.6), less('1 * 0.3 * 2', 3, 0.15, 1.5)] } }],
  ['two openings that overlap by half a metre', wall, [opening('a', 1, 1, 1, 1), opening('b', 1.5, 1, 1, 1)], { calls: 1, worked: { BodyBase: [WALL, less('1.5 * 0.3 * 1', 1.75, 0.15, 1.5)] } }],
  ['two openings that share an edge', wall, [opening('a', 1, 0.5, 1, 1), opening('b', 2, 1.5, 1, 1)], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1', 1.5, 0.15, 1), less('1 * 0.3 * 1', 2.5, 0.15, 2)] } }],
  ['two openings side by side, with one face in common', wall, [opening('a', 1, 1, 1, 1), opening('b', 2, 1, 1, 1)], { calls: 1, worked: { BodyBase: [WALL, less('2 * 0.3 * 1', 2, 0.15, 1.5)] } }],
  ['two voids of one opening', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), at(1, 0, 1), 'Void.hole'), voidOf('a', block([-0.1, 1.1], [-0.01, 0.1], [-0.1, 0.1]), at(1, 0, 1), 'Void.sill')],
    { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1', 1.5, 0.15, 1.5), less('1.2 * 0.1 * 0.2', 1.5, 0.05, 1), ['1 * 0.1 * 0.1', [1.5, 0.05, 1.05]]] } }],
  ['an opening flush with a face of its host', wall, [opening('a', 1, 1, 1, 1, [0, 0.31])], short()],
  ['a door that ends at the foot of the wall', wall, [opening('a', 1, 0, 1, 2)], short()],
  ['an opening 0.99 mm past a face', wall, [opening('a', 1, 1, 1, 1, [-0.00099, 0.31])], short()],
  ['an opening 1 mm past both faces', wall, [opening('a', 1, 1, 1, 1, [-0.001, 0.301])], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1', 1.5, 0.15, 1.5)] } }],
  ['a niche that ends 0.99 mm before the other face', wall, [opening('a', 1, 1, 1, 1, [-0.01, 0.29901])], short()],
  ['a niche that ends 1 mm before the other face', wall, [opening('a', 1, 1, 1, 1, [-0.01, 0.299])], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.299 * 1', 1.5, 0.1495, 1.5)] } }],
  ['a niche', wall, [opening('a', 1, 1, 1, 1, [-0.01, 0.1])], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.1 * 1', 1.5, 0.05, 1.5)] } }],
  ['the end of a void slopes across the face, from 0.5 mm before it to 1.5 mm past it', wall, [ends(0.2995, 0.3015)], short()],
  ['the end of a void slopes, all of it 1 mm past the face or more', wall, [ends(0.301, 0.303)], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1', 1.5, 0.15, 1.5)] } }],
  ['the end of a void slopes, one edge of it 0.99 mm past the face', wall, [ends(0.30099, 0.303)], short()],
  // Rise 0.09 per metre. The host normal gives 0.996 mm at x = 1, the void normal about 1.000026 mm.
  ['a slope of 0.09 starts 0.996 mm beyond the host along its normal', wall, [ends(0.300996, 0.390996)], short()],
  ['a slope of 0.09 starts 1 mm beyond the host along its normal', wall, [ends(0.301, 0.391)], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1', 1.5, 0.15, 1.5)] } }],
  ['the end of a niche slopes, its far edge 1 mm before the other face', wall, [ends(0.289, 0.299)], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.289 * 1', 1.5, 0.1445, 1.5), less('1 * 0.01 / 2 * 1', '1 + 2 / 3', '0.289 + 0.01 / 3', 1.5)] } }],
  ['the end of a niche slopes, its far edge 0.99 mm before the other face', wall, [ends(0.289, 0.29901)], short()],
  // It crosses the face 0.5 m along: at 1 in 11 it is an end that falls short, at 1 in 8 a side of the cut.
  ['the end of a void crosses the face at 1 in 11', wall, [ends(0.3 - 0.5 / 11, 0.3 + 0.5 / 11)], short()],
  ['the end of a void crosses the face at 1 in 8', wall, [ends(0.2375, 0.3625)], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1', 1.5, 0.15, 1.5), ['0.5 * 0.0625 / 2 * 1', ['1 + 0.5 / 3', '0.3 - 0.0625 / 3', 1.5]]] } }],
  ['an opening with splayed sides, at 45 degrees', wall, [plan([[1.51, -0.01], [2.49, -0.01], [2.81, 0.31], [1.19, 0.31]])],
    { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1', 2, 0.15, 1.5), less('0.3 * 0.3 / 2 * 1', 1.4, 0.2, 1.5), less('0.3 * 0.3 / 2 * 1', 2.6, 0.2, 1.5)] } }],
  ['a wall at an angle, its opening 1 mm past both faces', oblique, [voidOf('a', slab([0.6, 1.6], [-0.001, 0.301], [0.2, 0.8]), at(0))],
    { calls: 1, rough: true, worked: { BodyBase: [['2.4 * 0.3 * 1', askewAt(1.2, 0.15, 0.5)], less('1 * 0.3 * 0.6', ...askewAt(1.1, 0.15, 0.5))] } }],
  ['a wall at an angle, its opening 0.99 mm past a face', oblique, [voidOf('a', slab([0.6, 1.6], [-0.00099, 0.301], [0.2, 0.8]), at(0))], short()],
  ['a wall at an angle, the end of the void sloping across its face', oblique, [voidOf('a', stored(prism([[0.5, -0.01], [1.5, -0.01], [1.5, 0.3015], [0.5, 0.2995]], [0.2, 0.8], askew)), at(0))], short()],
  ['a void that touches its host along an edge only', wall, [opening('a', 4, 3, 1, 1)], { calls: 0, same: ['BodyBase'], worked: { BodyBase: [WALL] } }],
  ['a void whose edge is 0.03 mm inside its host', wall, [opening('a', 3.99997, 2.99997, 1, 1)], short()],
  ['the first of two that fall short, in the order of cuts', wall, [opening('b', 1, 0, 1, 1), opening('a', 2.5, 0, 1, 1)], short()],
  ['an opening half outside its host', wall, [opening('a', -0.5, 1, 1, 1)], { calls: 1, worked: { BodyBase: [WALL, less('0.5 * 0.3 * 1', 0.25, 0.15, 1.5)] } }],
  ['an opening beside its host', wall, [opening('a', 5, 1, 1, 1)], { calls: 0, same: ['BodyBase'], worked: { BodyBase: [WALL] } }],
  ['an opening wider than its host: two pieces are left', wall, [opening('a', -1, 1, 6, 1)], { calls: 1, worked: { BodyBase: [WALL, less('4 * 0.3 * 1', 2, 0.15, 1.5)] } }],
  ['an opening that takes everything away', wall, [opening('a', -1, -1, 6, 5)], { calls: 1, worked: {} }],
  ['a host under a roof, with an opening that stands out over the slope', { BodyBase: gable }, [sloped], { calls: 1, worked: { BodyBase: GABLE(1) } }],
  ['the same host mirrored, with its opening', { BodyBase: mirrored(gable) }, [voidOf('a', mirrored(sloped.mesh), at(-3, 0, 1.5))], { calls: 1, worked: { BodyBase: GABLE(-1) } }],
  ['a mirrored host, its mirrored void sloping across its face', { BodyBase: mirrored(wall.BodyBase) }, [voidOf('a', mirrored(ends(0.2995, 0.3015).mesh), at(0, 0, 1))], short()],
  // Turned by the angle whose cosine is 0.8: a strip 0.8 wide takes 0.8 / 0.8 of the length of the wall, and drifts by 0.75 of its depth.
  ['an opening at an angle to its host', wall, [voidOf('a', block([0, 0.8], [-1, 1.5], [0, 1]), turned(0.8, 0.6, 2, 0, 1))], { calls: 1, worked: { BodyBase: [WALL, less('0.8 / 0.8 * 0.3 * 1', '2.5 - 0.75 * 0.15', 0.15, 1.5)] } }],
  ['an opening turned round', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), turned(-1, 0, 2, 0.3, 1))], { calls: 1, worked: { BodyBase: [WALL, less('1 * 0.3 * 1', 1.5, 0.15, 1.5)] } }],
  ['a wall of layers with an opening through all', layers, [opening('a', 1, 1, 1, 1)], { calls: 3, worked: { 'BodyBase.brick': [BRICK, less('1 * 0.2 * 1', 1.5, 0.1, 1.5)], 'BodyBase.insulation': [INSULATION, less('1 * 0.08 * 1', 1.5, 0.24, 1.5)], 'BodyBase.plaster': [PLASTER, less('1 * 0.02 * 1', 1.5, 0.29, 1.5)] } }],
  ['a niche in the two inner layers', layers, [opening('a', 1, 1, 1, 1, [0.25, 0.31])], { calls: 2, same: ['BodyBase.brick'], worked: { 'BodyBase.brick': [BRICK], 'BodyBase.insulation': [INSULATION, less('1 * 0.03 * 1', 1.5, 0.265, 1.5)], 'BodyBase.plaster': [PLASTER, less('1 * 0.02 * 1', 1.5, 0.29, 1.5)] } }],
  ['an opening that takes a whole layer away', layers, [opening('a', -1, -1, 6, 5, [0.27, 0.31])], { calls: 2, same: ['BodyBase.brick'], worked: { 'BodyBase.brick': [BRICK], 'BodyBase.insulation': [['4 * 0.07 * 3', [2, 0.235, 1.5]]] } }],
  ['a niche that ends where two layers meet', layers, [opening('a', 1, 1, 1, 1, [0.2, 0.31])], short('BodyBase.brick')],
  ['two parts that fall short: the first by UTF-16 code units', { 'BodyBase.\uFF5E': layers['BodyBase.brick'], 'BodyBase.\u{1F6AA}': layers['BodyBase.plaster'] }, [opening('a', 1, 0, 1, 1)], short('BodyBase.\u{1F6AA}')],
  // Two solids in one part, a corner of walls that overlap: each is cut by itself, and one that no void reaches is not passed on.
  ['a part of two solids, one of them cut', { BodyBase: both(block([0, 4], [0, 0.3], [0, 3]), block([3.7, 4], [0.1, 2], [0, 3])) }, [opening('a', 1, 1, 1, 1)], { calls: 1, worked: { BodyBase: [WALL, ['0.3 * 1.9 * 3', [3.85, 1.05, 1.5]], less('1 * 0.3 * 1', 1.5, 0.15, 1.5)] } }],
  ['a host without its base, cut from its Body', { Body: wall.BodyBase }, [opening('a', 1, 1, 1, 1)], { calls: 1, worked: { Body: [WALL, less('1 * 0.3 * 1', 1.5, 0.15, 1.5)] } }],
  ['an opening that leans', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), [[1, 0, 0, 0], [0, 0.8, 0.6, 0], [0, -0.6, 0.8, 0], [1, 0, 1, 1]])], tilt],
  ['the same opening twice', wall, [placed([1, 0], [0, 1]), placed([1, 0], [0, 1])], { calls: 0, error: { error: 'duplicateCut', child: 'a', void: 'Void' } }],
  ['an opening that is sheared', wall, [placed([1, 0], [0.6, 0.8])], tilt],
  ['an opening placed by a reflection', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), [[-1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [2, 0, 1, 1]])], tilt],
  ['an opening made twice as wide by its placement', wall, [placed([2, 0], [0, 1])], tilt],
  ['an axis 0.75 x 10^-6 too long', wall, [placed([1.00000075, 0], [0, 1])], { calls: 1, worked: { BodyBase: [WALL, less('1.00000075 * 0.3 * 1', '1 + 1.00000075 / 2', 0.15, 1.5)] } }],
  ['an axis 1.25 x 10^-6 too long', wall, [placed([1.00000125, 0], [0, 1])], tilt],
  ['an axis 1.25 x 10^-6 too short', wall, [placed([1, 0], [0, 0.99999875])], tilt],
  ['axes 0.75 x 10^-6 off a right angle', wall, [placed([1, 0], [0.00000075, 1])], { calls: 1, rough: true, worked: { BodyBase: [WALL, less('1 * 0.3 * 1', 1.5, 0.15, 1.5)] } }],
  ['axes 1.25 x 10^-6 off a right angle', wall, [placed([1, 0], [0.00000125, 1])], tilt],
].map(([name, parts, voids, { calls, same: kept = [], worked, error, rough }]) => {
  // A formula holds numbers and + - * / ( ) only.
  const value = (f) => { if (!/^[\d.+\-*/() ]+$/.test(f)) throw new Error(f); return new Function(`return ${f}`)(); };
  const sums = worked && Object.entries(worked).map(([part, solids]) => [part, solids.reduce((sum, [volume, middle]) => {
    const v = value(volume); return [1, ...middle.map(value)].map((x, k) => sum[k] + v * x);
  }, [0, 0, 0, 0]).map((x) => Number(x.toPrecision(12)))]);
  const of = (pick) => Object.fromEntries(sums.map(([part, sum]) => [part, pick(sum)]));
  return { rough, vector: { name, parts, voids, calls, ...(error ?? { same: kept, worked, volumes: of(([v]) => v), moments: of(([, ...m]) => m) }) } };
});
// The triangles of the parts and of the voids, and whether `limitCutPairs` allows them.
const pairCases = [
  ['at the limit', [4000, 1000], [3000, 1000]],
  ['one past the limit', [1, 2], [6666667]],
  ['no opening', [1000000], []],
].map(([name, parts, voids]) => ({ name, triangles: { parts, voids }, fits: pairsFit(parts, voids) }));

// The units of one call, whose voids are given by [triangles, voids near it, their triangles]. Each `worked` is the sum by hand.
const workCases = [
  ['a wall with one window', 12, [[12, 1, 12]], '12^2 + 12 * 12 + 1 + 200 * 24'],
  ['the square of the host over 100 is rounded down', 19, [[4, 1, 4]], '4^2 + 4 * 4 + 3 + 200 * 23'],
  ['the square of 9 triangles over 100 is nothing', 9, [[4, 1, 4]], '4^2 + 4 * 4 + 200 * 13'],
  ['two voids apart', 12, [[12, 1, 12], [12, 1, 12]], '24^2 + 2 * 12 * 12 + 1 + 200 * 36'],
  ['two voids together', 12, [[12, 2, 24], [12, 2, 24]], '24^2 + 2 * 12 * 24 * 2^2 + 1 + 200 * 36'],
  ['three in a row, of three sizes', 12, [[12, 2, 40], [28, 3, 132], [92, 2, 120]], '132^2 + 12 * 40 * 2^2 + 28 * 132 * 3^2 + 92 * 120 * 2^2 + 1 + 200 * 144'],
  ['518 windows apart', 12, Array(518).fill([12, 1, 12]), '6216^2 + 518 * 12 * 12 + 1 + 200 * 6228'],
  ['519 windows apart', 12, Array(519).fill([12, 1, 12]), null],
  ['67 round holes of 24 corners apart', 12, Array(67).fill([92, 1, 92]), '6164^2 + 67 * 92 * 92 + 1 + 200 * 6176'],
  ['68 round holes of 24 corners apart', 12, Array(68).fill([92, 1, 92]), null],
  ['at the limit', 36000, [[3100, 1, 3100]], '3100^2 + 3100 * 3100 + 12960000 + 200 * 39100'],
  ['one past the limit', 53990, [[120, 1, 120]], null],
  ['a host alone at the largest that fits', 54031, [], '29193489 + 200 * 54031'],
  ['a host alone past it', 54032, [], null],
  ['a host whose square is past 2^53', 94906267, [[4, 1, 4]], null],
  ['voids whose square is past 2^53', 12, [[94906267, 1, 94906267]], null],
  ['a void whose product is past 2^53', 12, [[20000, 5000, 20000]], null],
  ['a void whose product is past 2^64', 12, [[2 ** 20, 2 ** 20, 2 ** 20]], null],
].map(([name, host, near, worked]) => ({ worked, vector: { name, host, triangles: near.reduce((s, [n]) => s + n, 0), near, units: unitsOf(host, near.reduce((s, [n]) => s + n, 0), near) } }));
// Which voids are near each other: a block 1 m wide and high, and others beside it.
const beside = (x, z = 1, name = 'b') => opening(name, x, z, 1, 1);
const first = opening('a', 1, 1, 1, 1); const [alone, pair] = [[12, 1, 12], [12, 2, 24]];
const nearCases = [
  ['0.099 mm apart', [first, beside(2.000099)], [pair, pair]],
  ['0.1 mm apart', [first, beside(2.0001)], [pair, pair]],
  ['0.101 mm apart', [first, beside(2.000101)], [alone, alone]],
  ['0.101 mm apart, on the other side', [first, beside(-0.000101)], [alone, alone]],
  ['0.1 mm apart, one over the other', [first, beside(1, 2.0001)], [pair, pair]],
  ['0.101 mm apart, one over the other', [first, beside(1, 2.000101)], [alone, alone]],
  ['touching at a face', [first, beside(2)], [pair, pair]],
  ['touching at an edge', [first, beside(2, 2)], [pair, pair]],
  ['one in the other', [first, opening('b', 1.25, 1.25, 0.5, 0.5)], [pair, pair]],
  ['a row of three: the middle one is near both', [first, beside(2), beside(3, 1, 'c')], [pair, [12, 3, 36], pair]],
  // Turned by the angle whose cosine is 0.8, a void 1 m deep has its nearest corner at x = 2.4 - 0.6, where y is 0.8. At y = 0.31, where
  // the first ends, it is at x = 2.4 - 0.75 * 0.31, 0.17 m from it.
  ['boxes that meet, of voids that do not', [first, voidOf('b', block([0, 1], [0, 1], [0, 1]), turned(0.8, 0.6, 2.4, 0, 1))], [pair, pair]],
  ['a point that no triangle has is in no box', [first, voidOf('b', { points: [...first.mesh.points, [-1, 0, 0]], triangles: first.mesh.triangles }, at(2.5, 0, 1))], [alone, alone]],
].map(([name, voids, near]) => ({ worked: near, vector: { name, voids: voids.map(({ mesh, transform }) => ({ mesh, transform })), near: nearOf(voids.map((v) => place(v.transform, v.mesh))) } }));
// The units of a whole host: which calls it takes, each of them by the sum above.
const [hollow, open] = [
  both(wall.BodyBase, { ...block([0.5, 3.5], [0.1, 0.2], [0.5, 2.5]), triangles: block([0.5, 3.5], [0.1, 0.2], [0.5, 2.5]).triangles.map(([a, b, c]) => [a, c, b]) }),
  both(wall.BodyBase, { ...block([5, 6], [0, 0.3], [0, 3]), triangles: block([5, 6], [0, 0.3], [0, 3]).triangles.slice(1) }),
];
const ONE = '12^2 + 12 * 12 + 1 + 200 * 24';
const hostCases = [
  ['a wall with one window', wall, [first], ONE],
  ['a wall with two windows that touch', wall, [first, beside(2)], '24^2 + 2 * 12 * 24 * 2^2 + 1 + 200 * 36'],
  ['a wall without openings', wall, [], '0'],
  ['a window beside its wall', wall, [opening('a', 5, 1, 1, 1)], '0'],
  ['a wall of three layers: a call for each', layers, [first], `3 * (${ONE})`],
  ['a part of two solids, one of them reached', { BodyBase: both(block([0, 2.5], [0, 0.3], [0, 3]), block([3, 4], [0, 0.3], [0, 3])) }, [first], ONE],
  ['a part of two solids with a window in each', { BodyBase: both(block([0, 2], [0, 0.3], [0, 3]), block([2.001, 4], [0, 0.3], [0, 3])) }, [opening('a', 1, 1, 0.9, 1), opening('b', 2.1, 1, 1, 1)], `2 * (${ONE})`],
  ['a part of two solids with one window through both', { BodyBase: both(block([0, 1.5], [0, 0.3], [0, 3]), block([1.6, 4], [0, 0.3], [0, 3])) }, [first], `2 * (${ONE})`],
  ['a solid with a hollow in it is one call', { BodyBase: hollow }, [first], '12^2 + 12 * 12 + 5 + 200 * 36'],
  ['a part with a piece that is not closed is one call', { BodyBase: open }, [first], '12^2 + 12 * 12 + 5 + 200 * 35'],
].map(([name, parts, voids, worked]) => ({ worked, vector: { name, parts, voids: voids.map(({ mesh, transform }) => ({ mesh, transform })), units: unitsOfHost(Object.keys(parts).sort().map((n) => parts[n]), voids.map((v) => place(v.transform, v.mesh))) } }));
// Which hosts have a result, when each occurrence by itself has the outcome of `own`. Hosts settle from the inside out: one with an
// opening that has neither a result nor failed is pending and names the first, and one without is cut by the openings that have a result. Those of `uncut` are not
// cut, so their result does not depend on the openings in them.
function settle(hosts, own, uncut) {
  const outcome = {};
  const of = (path) => {
    if (outcome[path]) return outcome[path];
    if (uncut.includes(path)) return (outcome[path] = { status: own[path] });
    const inside = [...(hosts[path] ?? [])].sort(order).map((o) => [o, of(o).status]);
    const waits = own[path] === 'result' && inside.find(([, status]) => status !== 'result' && status !== 'failed');
    if (waits) return (outcome[path] = { status: 'pending', opening: waits[0] });
    return (outcome[path] = { status: own[path], ...(own[path] === 'result' && hosts[path] && { cuts: inside.filter(([, status]) => status === 'result').map(([o]) => o) }) });
  };
  Object.keys(own).forEach(of);
  return outcome;
}
// `worked` is each host by hand: the openings that cut it, `waits` and the pending one that it names, or `whole`.
const [ok, failed, waiting, unsupported] = ['result', 'failed', 'pending', 'unsupported'];
const settleCases = [
  ['every opening has a result', { wall: ['b', 'a'] }, { a: ok, b: ok }, { wall: 'a b' }],
  ['one opening of two is pending', { wall: ['a', 'b'] }, { a: ok, b: waiting }, { wall: 'waits b' }],
  ['every opening is pending: the first is named', { wall: ['b', 'a'] }, { a: waiting, b: waiting }, { wall: 'waits a' }],
  ['one opening failed: the host is cut by the other', { wall: ['a', 'b'] }, { a: failed, b: ok }, { wall: 'b' }],
  ['one opening failed and one is pending', { wall: ['a', 'b'] }, { a: failed, b: waiting }, { wall: 'waits b' }],
  ['a pending vent in a window in a wall: each host names its own opening', { wall: ['window'], window: ['vent'] }, { window: ok, vent: waiting }, { wall: 'waits window', window: 'waits vent' }],
  ['a failed vent in a window in a wall', { wall: ['window'], window: ['vent'] }, { window: ok, vent: failed }, { wall: 'window', window: '' }],
  ['a window that failed is not pending for its vent', { wall: ['window'], window: ['vent'] }, { window: failed, vent: waiting }, { wall: '' }],
  ['one pending opening in two walls, and a wall without it', { wall: ['a', 'b'], wall2: ['a'], wall3: ['c'] }, { a: waiting, b: ok, c: ok }, { wall: 'waits a', wall2: 'waits a', wall3: 'c' }],
  ['the first of two by UTF-16 code units', { wall: ['\uFF5E', '\u{1F6AA}'] }, { '\uFF5E': waiting, '\u{1F6AA}': waiting }, { wall: 'waits \u{1F6AA}' }],
  ['a wall that is not cut keeps its result, and one that is cut waits for the same opening', { wall: ['a', 'b'], wall2: ['a', 'b'] }, { a: waiting, b: ok }, { wall: 'whole', wall2: 'waits a' }, ['wall']],
  ['a wall that is not cut, around a window that waits for its vent', { wall: ['window'], window: ['vent'] }, { window: ok, vent: waiting }, { wall: 'whole', window: 'waits vent' }, ['wall']],
  ['an opening that the evaluator does not support: no result and not failed', { wall: ['a', 'b'] }, { a: ok, b: unsupported }, { wall: 'waits b' }],
  ['the first of an unsupported and a pending opening is named', { wall: ['a', 'b'] }, { a: unsupported, b: waiting }, { wall: 'waits a' }],
  ['a wall that is not cut keeps its result with an opening that is not supported', { wall: ['a'] }, { a: unsupported }, { wall: 'whole' }, ['wall']],
].map(([name, hosts, openings, worked, uncut]) => {
  const own = { ...Object.fromEntries(Object.keys(hosts).map((h) => [h, ok])), ...openings };
  return { worked, vector: { name, hosts, ...(uncut && { uncut }), own, outcome: settle(hosts, own, uncut ?? []) } };
});

// Each `breaks` names the wrong rule of `wrong` under which its last state is shown as current and is not right.
const host = (to, stale = []) => ({ do: 'host', base: to, stale });
const put = (c) => ({ do: 'opening', ...c });
const gone = (child) => ({ do: 'opening', child });
const [read, write, stop] = ['read', 'write', 'stop'].map((x) => ({ do: x }));
const protocol = [
  ['the host changes between read and write: the stamp names what was read', 'stampAtWrite', true, [], [host(thick), read, host(thin), write, read, write]],
  ['an opening gets another void at the same path', 'pathsOnly', true, [A], [put(A2), read, write]],
  ['an opening moves', 'pathsOnly', true, [A], [put(A3), read, write]],
  ['an opening is removed: the hole closes, since the base is cut and not the body', 'fromBody', true, [A], [gone('a'), read, write]],
  ['an opening is removed and there is no base: refused', 'unknownBase', false, [A], [gone('a'), read, write]],
  ['no base: an opening is added', null, false, [A], [put(B), read, write]],
  ['the cut does not finish: no stamp', 'stampOnStop', true, [A], [gone('a'), read, stop, read, write]],
  ['a thicker host with the void of another party: no cut is pending, and it is not current', 'staleOpening', true, [A], [host(thick, ['a']), read, write, put(A2), read, write]],
  ['an opening changes between read and write', 'stampAtWrite', true, [A], [host(thick), read, put(A2), write, read, write]],
].map(([name, breaks, baseKnown, openings, steps]) => {
  const first = { base: thin, baseKnown, openings };
  let s = start({ ...first, openings: openings.map((o) => ({ ...o, stale: false })) });
  const expect = steps.map((x) => {
    s = step({ ...s, refused: undefined }, x);
    return { pending: pending(s), current: current(s), ...(s.refused && { refused: s.refused }) };
  });
  return { case: { name, ...first, steps, expect, record: { base: s.record.base, cuts: s.record.cuts } }, breaks };
});

const file = {
  spec: 'spec/cuts.md',
  compare, recut: recuts, plainSource: sources, protocol: protocol.map((p) => p.case), cut: cutCases.map((c) => c.vector), pairs: pairCases, settle: settleCases.map((c) => c.vector),
  work: workCases.map((c) => c.vector), near: nearCases.map((c) => c.vector), host: hostCases.map((c) => c.vector),
};

// ---- Checks ----

let failures = 0;
const check = (ok, what) => { if (!ok) { failures += 1; console.log(`FAIL ${what}`); } };

// Every state that up to three edits reach, of a wall in two thicknesses and two openings at one of two places, with a
// known base and without. `wrong` breaks a rule, and the search gives the shortest way to a host shown as current that is not right.
export function search(wrong) {
  const voidOf = (child, place, wall) => ({ child, void: 'Void', digest: `${child}-${jcs(wall)}`, transform: at(place) });
  const walls = [thin, thick];
  const queue = []; const seen = new Map(); let edges = 0;
  const visit = (node, path) => { const id = jcs(node); if (!seen.has(id)) { seen.set(id, path); queue.push([node, path]); } };
  for (const baseKnown of [true, false]) visit({ edits: 3, s: start({ base: thin, baseKnown, openings: [{ ...voidOf('a', 1, thin), stale: false }] }) }, []);
  for (let i = 0; i < queue.length; i++) {
    const [{ edits, s }, path] = queue[i];
    if (current(s, wrong) && !right(s)) return { broken: path, states: seen.size, edges };
    const next = [];
    if (edits) {
      // A host without a base is no host that a party evaluates again.
      if (s.baseKnown) { const to = walls.find((w) => w !== s.base && jcs(w) !== jcs(s.base)); next.push([edits - 1, `host`, { do: 'host', base: to, stale: s.openings.filter((o) => o.digest !== `${o.child}-${jcs(to)}`).map((o) => o.child) }]); }
      for (const child of ['a', 'b']) for (const place of [null, 1, 2]) {
        const was = s.openings.find((o) => o.child === child);
        if ((was?.transform[3][0] ?? null) === place) continue;
        next.push([edits - 1, `${child} to ${place}`, place ? put(voidOf(child, place, s.base)) : gone(child)]);
      }
    }
    // The other party evaluates a stale opening.
    for (const o of s.openings) if (o.stale) next.push([edits, `evaluate ${o.child}`, put(voidOf(o.child, o.transform[3][0], s.base))]);
    if (!s.job && !(jcs(s.record.base) === jcs(s.base) && !pending(s, wrong))) next.push([edits, 'read', read]);
    if (s.job) next.push([edits, 'write', write], [edits, 'stop', stop]);
    for (const [left, name, x] of next) { edges += 1; const { refused, ...to } = step(s, x, wrong); visit({ edits: left, s: to }, [...path, name]); }
  }
  return { states: seen.size, edges };
}

const found = search(null);
check(!found.broken, `the rules show a host as current that is not right: ${found.broken?.join(', ')}`);
for (const wrong of ['stampAtWrite', 'pathsOnly', 'fromBody', 'unknownBase', 'stampOnStop', 'staleOpening']) {
  const broken = search(wrong);
  check(broken.broken, `the search does not find that ${wrong} is wrong`);
  console.log(`without the rule that ${wrong} breaks: ${broken.broken?.join(', ')}`);
  check(protocol.some((p) => p.breaks === wrong), `no protocol case for ${wrong}`);
}
// Each protocol case tells its wrong rule apart, and ends in a host that is right wherever it is current.
for (const { case: c, breaks } of protocol) {
  for (const wrong of [null, breaks]) {
    let s = start({ ...c, openings: c.openings.map((o) => ({ ...o, stale: false })) }); let sound = true;
    for (const x of c.steps) { s = step(s, x, wrong); sound &&= !current(s, wrong) || right(s); }
    if (wrong === null) check(sound, `"${c.name}" shows a wrong host as current`);
    else check(!sound, `"${c.name}" does not tell ${wrong} apart`);
  }
}

// Each worked volume and moment against the cut made here.
for (const { rough, vector: c } of cutCases) {
  const got = cutParts(c.parts, c.voids);
  if (c.error) { const { error, child, void: of, part } = c; check(jcs(got) === jcs(JSON.parse(JSON.stringify({ error, child, void: of, part }))), `"${c.name}": ${JSON.stringify(got)}`); continue; }
  const near = (a, b) => Math.abs(a - b) < (rough ? 5e-6 : 1e-9);
  check(!got.error && jcs(Object.keys(got.left)) === jcs(Object.keys(c.volumes).sort()) && Object.entries(c.volumes).every(([k, v]) => [v, ...c.moments[k]].every((x, i) => near(got.left[k][i], x))), `"${c.name}": ${JSON.stringify(got)}, worked ${JSON.stringify(c.volumes)} ${JSON.stringify(c.moments)}`);
}
// The border of the overshoot does not depend on which way a wall faces, how large its triangles are or how its points are rounded: a
// void that is drawn 1 mm past a face never falls short, and one that is drawn 0.99 mm past it always does.
{
  let state = 20270101; const random = () => { state = (Math.imul(state, 1103515245) + 12345) >>> 0; return state / 2 ** 32; };
  const between = (a, b) => a + (b - a) * random();
  for (let i = 0; i < 4000; i++) {
    const angle = between(0, 2 * Math.PI); const [c, s] = [Math.cos(angle), Math.sin(angle)]; const [x0, y0] = [between(-30, 30), between(-30, 30)];
    const set = ([x, y, z]) => [x0 + c * x - s * y, y0 + s * x + c * y, z]; const long = 10 ** between(-2, 1); const thick = between(0.02, 0.5);
    const [from, to] = [between(-0.5, 0.4) * long, between(0.6, 1.5) * long];
    if (Math.abs(from) < 0.002 || Math.abs(to - long) < 0.002) continue; // its sides fall short at the ends of the wall
    const host = stored(prism([[0, 0], [long, 0], [long, thick], [0, thick]], [0, between(0.1, 3)], set));
    const hole = (past) => { const turn = between(0, 6); const m = turned(Math.cos(turn), Math.sin(turn), between(-9, 9), between(-9, 9), 0); // stored in a frame of its own
      const back = ([x, y, z]) => { const d = [x - m[3][0], y - m[3][1]]; return [dot(d, m[0]), dot(d, m[1]), z]; };
      return corners(place(m, stored(prism([[from, -past], [to, -past], [to, thick + past], [from, thick + past]], [-0.5, 3.5], (p) => back(set(p)))))); };
    const falls = (past) => hole(past).some((v) => corners(host).some((h) => fallsShort(v, h)));
    check(!falls(0.001) && falls(0.00099), `a wall ${long} m long at ${angle}, turn ${i} of the seed 20270101`);
  }
}
// JSON holds no such number, so no vector can.
for (const bad of [NaN, Infinity, -Infinity]) for (const cell of [0, 1, 2]) {
  const m = at(1, 0, 1); m[3][cell] = bad;
  check(jcs(cutParts(wall, [{ ...opening('a', 1, 1, 1, 1), transform: m }])) === jcs({ error: 'voidPlacement', child: 'a' }), `a translation of ${bad}`);
}
for (const { worked, vector: { name, hosts, outcome } } of settleCases) {
  const got = Object.fromEntries(Object.keys(hosts).filter((h) => outcome[h].status !== 'failed').map((h) => [h, outcome[h].opening === undefined ? outcome[h].cuts?.join(' ') ?? 'whole' : `waits ${outcome[h].opening}`]));
  check(jcs(got) === jcs(worked), `"${name}": ${JSON.stringify(got)}`);
}
{
  // 120,000 corners are more than a call takes as arguments.
  const long = { points: [[0, 0, 0], [1, 0, 0], [0, 2, 0], [0, 0, 3]], triangles: Array.from({ length: 40000 }, (_, i) => [0, 1, 2 + (i % 2)]) };
  check(jcs(boxOf(long)) === jcs([[0, 1], [0, 2], [0, 3]]), 'the box of a mesh of 120,000 corners');
}
check(pairCases.map((c) => c.fits).join() === 'true,false,true', 'the pair cases are at the limit and one past it');
for (const { worked, vector: { name, units } } of [...workCases, ...hostCases]) {
  if (worked && !/^[\d+*^() ]+$/.test(worked)) throw new Error(worked);
  check(units === (worked ? new Function(`return ${worked.replaceAll('^', '**')}`)() : WORK + 1), `"${name}": ${units} units, worked ${worked}`);
}
check(workCases.some((c) => c.vector.units === WORK), 'no case is at limitCutWork');
for (const { worked, vector: { name, near } } of nearCases) check(jcs(near) === jcs(worked), `"${name}": ${JSON.stringify(near)}, worked ${JSON.stringify(worked)}`);

{
  // The window takes 1 m of the wall and of its hollow.
  const [volume] = left(hollow, [place(first.transform, first.mesh)]);
  check(Math.abs(volume - (4 * 0.3 * 3 - 3 * 0.1 * 2 - 1 * 0.3 * 1 + 1 * 0.1 * 1)) < 1e-9, `the volume left of a hollow wall is ${volume}`);
}
const path = new URL('../vectors/cuts.json', import.meta.url);
const line = (x) => JSON.stringify(x).replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`);
const text = `{\n${Object.entries(file).map(([k, v]) => `  ${JSON.stringify(k)}: ${Array.isArray(v) ? `[\n${v.map((x) => `    ${line(x)}`).join(',\n')}\n  ]` : line(v)}`).join(',\n')}\n}\n`;
if (process.argv.includes('--write')) writeFileSync(path, text);
check(readFileSync(path, 'utf8') === text, 'vectors/cuts.json is not what this tool generates');
const cases = compare.length + recuts.length + sources.length + protocol.length + cutCases.length + pairCases.length + workCases.length + nearCases.length + hostCases.length + settleCases.length;
console.log(`${cases} cut cases, ${found.states} states, ${found.edges} steps, ${failures} failures`);
process.exit(failures ? 1 : 0);
