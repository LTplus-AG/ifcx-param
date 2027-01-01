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

/** What differs between the `cuts` of a host and the voids of its openings as composed. */
export function differences(stored, composed) {
  const repeated = new Set();
  const [a, b] = [stored, composed].map((cuts) => {
    const map = new Map();
    for (const c of cuts) {
      if (map.has(key(c))) repeated.add(key(c));
      map.set(key(c), c);
    }
    return map;
  });
  return sorted([...a.values(), ...[...b.values()].filter((c) => !a.has(key(c)))]).flatMap((c) => {
    const [was, is] = [a.get(key(c)), b.get(key(c))];
    const change = repeated.has(key(c)) ? 'changed' : !was ? 'added' : !is ? 'removed' : same(was, is) ? null : 'changed';
    return change ? [{ child: c.child, void: c.void, change }] : [];
  });
}

/** What a recut cuts from what, and the `cuts` it stamps; or the void it is refused at. */
export function recut(baseKnown, stored, composed) {
  const all = sorted(composed);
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
  ['a moved opening from the base', true, [A], [A3]],
  ['all voids from the base', true, [A], [B, A2]],
  ['the last opening removed', true, [A], []],
  ['no base, nothing differs', false, [A], [A]],
  ['no base, one added', false, [A], [B, A]],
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
const area = (ring) => ring.reduce((s, [x, y], i) => { const [u, v] = ring[(i + 1) % ring.length]; return s + (x * v - u * y) / 2; }, 0);
// Whether the triangle `v` of a void falls short at the triangle `h` of the host: all of it nearer than 1 mm to the plane of `h`,
// along it, and over it. The reference crate looks for a line that parts the two; here the area they share is worked out.
function fallsShort(v, h) {
  const n = unit(cross(minus(h[1], h[0]), minus(h[2], h[0]))); const m = unit(cross(minus(v[1], v[0]), minus(v[2], v[0])));
  if (v.some((p) => Math.abs(dot(n, minus(p, h[0]))) > 0.000999) || Math.abs(dot(n, m)) < 0.5) return false;
  const u = unit(minus(h[1], h[0])); const w = cross(n, u);
  const flat = (t) => t.map((p) => [dot(minus(p, h[0]), u), dot(minus(p, h[0]), w)]);
  const on = flat(h); let ring = flat(v);
  for (let i = 0; i < 3; i++) { const [a, b] = [on[i], on[(i + 1) % 3]]; ring = clip(ring, (p) => (p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])); }
  return Math.abs(area(ring)) > 1e-7;
}

// The volume of a mesh of convex solids, and that of it minus convex voids: each solid is split into tetrahedra from a point
// inside it, and from each the part behind every face of a void is taken away.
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
function solidsOf(mesh) {
  const groups = [];
  for (const t of mesh.triangles) {
    const hit = groups.filter((g) => t.some((i) => g.points.has(i)));
    const all = { points: new Set([...t, ...hit.flatMap((g) => [...g.points])]), triangles: [...hit.flatMap((g) => g.triangles), t] };
    groups.splice(0, groups.length, ...groups.filter((g) => !hit.includes(g)), all);
  }
  return groups.map((g) => ({ points: mesh.points, triangles: g.triangles, used: [...g.points].map((i) => mesh.points[i]) }));
}
export function volumeLeft(mesh, voids) {
  const planes = voids.map((v) => corners(v).map(([a, b, c]) => { const n = unit(cross(minus(b, a), minus(c, a))); return (p) => dot(n, minus(p, a)); }));
  return solidsOf(mesh).reduce((total, solid) => {
    const middle = centre(solid.used); let tets = corners(solid).map(([a, b, c]) => [middle, a, b, c]);
    for (const sides of planes) tets = tets.flatMap((tet) => {
      const kept = []; let inside = [tet];
      for (const side of sides) { const halves = inside.map((t) => split(t, side)); kept.push(...halves.flatMap((h) => h[0])); inside = halves.flatMap((h) => h[1]); }
      return kept;
    });
    return total + tets.reduce((s, t) => s + Math.abs(tetVolume(t)), 0);
  }, 0);
}
const PAIRS = Number(/`limitCutPairs` \| [^|]* \| ([\d,]+) /.exec(readFileSync(new URL('../limits.md', import.meta.url), 'utf8'))[1].replaceAll(',', ''));
const pairsFit = (parts, voids) => BigInt(parts.reduce((s, n) => s + n, 0)) * BigInt(voids.reduce((s, n) => s + n, 0)) <= BigInt(PAIRS);
const upright = (m) => [0, 1].every((i) => m[i][2] === 0 && m[2][i] === 0 && Math.abs(Math.hypot(m[i][0], m[i][1]) - 1) < 4e-7) && m[2][2] === 1
  && m.every((row, i) => row[3] === (i === 3 ? 1 : 0)) && Math.abs(m[0][0] * m[1][0] + m[0][1] * m[1][1]) < 1e-6 && m[0][0] * m[1][1] - m[0][1] * m[1][0] > 0;
/** What cutting `parts` with `voids` gives: the volume of each part that is left, or the error. */
function cutParts(parts, voids) {
  const all = sorted(voids); const names = Object.keys(parts).sort();
  const tilted = all.find((v) => !upright(v.transform));
  if (tilted) return { error: 'voidPlacement', child: tilted.child };
  if (!pairsFit(names.map((n) => parts[n].triangles.length), all.map((v) => v.mesh.triangles.length))) return { error: 'limitCutPairs' };
  const placed = all.map((v) => place(v.transform, v.mesh));
  for (const [i, v] of all.entries()) for (const part of names) {
    if (corners(placed[i]).some((t) => corners(parts[part]).some((h) => fallsShort(t, h)))) return { error: 'voidOvershoot', child: v.child, void: v.void, part };
  }
  return { volumes: Object.fromEntries(names.map((n) => [n, volumeLeft(parts[n], placed)]).filter(([, v]) => v > 1e-9)) };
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
// Each worked by hand: for each part its volume as the formula says it, a part cut away whole without one; or the error. `calls`
// is how many kernel calls the cut takes, and `same` names the parts that must come out byte for byte as they went in.
const FULL = '4 * 0.3 * 3';
const cutCases = [
  ['no opening: every part as it was', wall, [], { calls: 0, same: ['BodyBase'], worked: { BodyBase: FULL } }],
  ['no opening in a wall of layers', layers, [], { calls: 0, same: Object.keys(layers), worked: { 'BodyBase.brick': '4 * 0.2 * 3', 'BodyBase.insulation': '4 * 0.08 * 3', 'BodyBase.plaster': '4 * 0.02 * 3' } }],
  ['one opening', wall, [opening('a', 1, 1, 1, 1.2)], { calls: 1, worked: { BodyBase: `${FULL} - 1 * 0.3 * 1.2` } }],
  ['two openings apart', wall, [opening('b', 2.5, 0.5, 1, 2), opening('a', 1, 1, 1, 1.2)], { calls: 1, worked: { BodyBase: `${FULL} - 1 * 0.3 * 1.2 - 1 * 0.3 * 2` } }],
  ['two openings that overlap by half a metre', wall, [opening('a', 1, 1, 1, 1), opening('b', 1.5, 1, 1, 1)], { calls: 1, worked: { BodyBase: `${FULL} - 2 * 1 * 0.3 * 1 + 0.5 * 0.3 * 1` } }],
  ['two openings that share an edge', wall, [opening('a', 1, 0.5, 1, 1), opening('b', 2, 1.5, 1, 1)], { calls: 1, worked: { BodyBase: `${FULL} - 1 * 0.3 * 1 - 1 * 0.3 * 1` } }],
  ['two openings side by side, with one face in common', wall, [opening('a', 1, 1, 1, 1), opening('b', 2, 1, 1, 1)], { calls: 1, worked: { BodyBase: `${FULL} - 2 * 0.3 * 1` } }],
  ['two voids of one opening', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), at(1, 0, 1), 'Void.hole'), voidOf('a', block([-0.1, 1.1], [-0.01, 0.1], [-0.1, 0.1]), at(1, 0, 1), 'Void.sill')],
    { calls: 1, worked: { BodyBase: `${FULL} - 1 * 0.3 * 1 - 1.2 * 0.1 * 0.2 + 1 * 0.1 * 0.1` } }],
  ['an opening flush with a face of its host', wall, [opening('a', 1, 1, 1, 1, [0, 0.31])], { calls: 0, error: { error: 'voidOvershoot', child: 'a', void: 'Void', part: 'BodyBase' } }],
  ['a door that ends at the foot of the wall', wall, [opening('a', 1, 0, 1, 2)], { calls: 0, error: { error: 'voidOvershoot', child: 'a', void: 'Void', part: 'BodyBase' } }],
  ['an opening 0.99 mm past a face', wall, [opening('a', 1, 1, 1, 1, [-0.00099, 0.31])], { calls: 0, error: { error: 'voidOvershoot', child: 'a', void: 'Void', part: 'BodyBase' } }],
  ['an opening 1 mm past both faces', wall, [opening('a', 1, 1, 1, 1, [-0.001, 0.301])], { calls: 1, worked: { BodyBase: `${FULL} - 1 * 0.3 * 1` } }],
  ['a niche that ends 0.99 mm before the other face', wall, [opening('a', 1, 1, 1, 1, [-0.01, 0.29901])], { calls: 0, error: { error: 'voidOvershoot', child: 'a', void: 'Void', part: 'BodyBase' } }],
  ['a niche', wall, [opening('a', 1, 1, 1, 1, [-0.01, 0.1])], { calls: 1, worked: { BodyBase: `${FULL} - 1 * 0.1 * 1` } }],
  ['the first of two that fall short, in the order of cuts', wall, [opening('b', 1, 0, 1, 1), opening('a', 2.5, 0, 1, 1)], { calls: 0, error: { error: 'voidOvershoot', child: 'a', void: 'Void', part: 'BodyBase' } }],
  ['an opening half outside its host', wall, [opening('a', -0.5, 1, 1, 1)], { calls: 1, worked: { BodyBase: `${FULL} - 0.5 * 0.3 * 1` } }],
  ['an opening beside its host', wall, [opening('a', 5, 1, 1, 1)], { calls: 0, same: ['BodyBase'], worked: { BodyBase: FULL } }],
  ['an opening wider than its host: two pieces are left', wall, [opening('a', -1, 1, 6, 1)], { calls: 1, worked: { BodyBase: `${FULL} - 4 * 0.3 * 1` } }],
  ['an opening that takes everything away', wall, [opening('a', -1, -1, 6, 5)], { calls: 1, worked: {} }],
  ['a host under a roof, with an opening that stands out over the slope', { BodyBase: gable }, [sloped], { calls: 1, worked: { BodyBase: '4 * (3 + 2) / 2 * 0.3 - 0.5 * ((2.25 - 1.5) + (2.125 - 1.5)) / 2 * 0.3' } }],
  ['the same host mirrored, with its opening', { BodyBase: mirrored(gable) }, [voidOf('a', mirrored(sloped.mesh), at(-3, 0, 1.5))], { calls: 1, worked: { BodyBase: '4 * (3 + 2) / 2 * 0.3 - 0.5 * ((2.25 - 1.5) + (2.125 - 1.5)) / 2 * 0.3' } }],
  // Turned by the angle whose cosine is 0.8: a strip 0.8 wide takes 0.8 / 0.8 of the length of the wall.
  ['an opening at an angle to its host', wall, [voidOf('a', block([0, 0.8], [-1, 1.5], [0, 1]), turned(0.8, 0.6, 2, 0, 1))], { calls: 1, worked: { BodyBase: `${FULL} - 0.8 / 0.8 * 0.3 * 1` } }],
  ['an opening turned round', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), turned(-1, 0, 2, 0.3, 1))], { calls: 1, worked: { BodyBase: `${FULL} - 1 * 0.3 * 1` } }],
  ['a wall of layers with an opening through all', layers, [opening('a', 1, 1, 1, 1)], { calls: 3, worked: { 'BodyBase.brick': '4 * 0.2 * 3 - 1 * 0.2 * 1', 'BodyBase.insulation': '4 * 0.08 * 3 - 1 * 0.08 * 1', 'BodyBase.plaster': '4 * 0.02 * 3 - 1 * 0.02 * 1' } }],
  ['a niche in the two inner layers', layers, [opening('a', 1, 1, 1, 1, [0.25, 0.31])], { calls: 2, same: ['BodyBase.brick'], worked: { 'BodyBase.brick': '4 * 0.2 * 3', 'BodyBase.insulation': '4 * 0.08 * 3 - 1 * 0.03 * 1', 'BodyBase.plaster': '4 * 0.02 * 3 - 1 * 0.02 * 1' } }],
  ['an opening that takes a whole layer away', layers, [opening('a', -1, -1, 6, 5, [0.27, 0.31])], { calls: 2, same: ['BodyBase.brick'], worked: { 'BodyBase.brick': '4 * 0.2 * 3', 'BodyBase.insulation': '4 * 0.07 * 3' } }],
  ['a niche that ends where two layers meet', layers, [opening('a', 1, 1, 1, 1, [0.2, 0.31])], { calls: 0, error: { error: 'voidOvershoot', child: 'a', void: 'Void', part: 'BodyBase.brick' } }],
  // Two solids in one part, a corner of walls that overlap: each is cut by itself, and one that no void reaches is not passed on.
  ['a part of two solids, one of them cut', { BodyBase: both(block([0, 4], [0, 0.3], [0, 3]), block([3.7, 4], [0.1, 2], [0, 3])) }, [opening('a', 1, 1, 1, 1)], { calls: 1, worked: { BodyBase: `${FULL} - 1 * 0.3 * 1 + 0.3 * 1.9 * 3` } }],
  ['a host without its base, cut from its Body', { Body: wall.BodyBase }, [opening('a', 1, 1, 1, 1)], { calls: 1, worked: { Body: `${FULL} - 1 * 0.3 * 1` } }],
  ['an opening that leans', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), [[1, 0, 0, 0], [0, 0.8, 0.6, 0], [0, -0.6, 0.8, 0], [1, 0, 1, 1]])], { calls: 0, error: { error: 'voidPlacement', child: 'a' } }],
  ['an opening that is sheared', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), [[1, 0, 0, 0], [0.6, 0.8, 0, 0], [0, 0, 1, 0], [1, 0, 1, 1]])], { calls: 0, error: { error: 'voidPlacement', child: 'a' } }],
  ['an opening placed by a reflection', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), [[-1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [2, 0, 1, 1]])], { calls: 0, error: { error: 'voidPlacement', child: 'a' } }],
  ['an opening made twice as wide by its placement', wall, [voidOf('a', block([0, 1], THROUGH, [0, 1]), [[2, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [1, 0, 1, 1]])], { calls: 0, error: { error: 'voidPlacement', child: 'a' } }],
].map(([name, parts, voids, { calls, same: kept = [], worked, error }]) => {
  // A formula holds numbers and + - * / ( ) only.
  const value = (f) => { if (!/^[\d.+\-*/() ]+$/.test(f)) throw new Error(f); return Number(new Function(`return ${f}`)().toPrecision(12)); };
  const volumes = worked && Object.fromEntries(Object.entries(worked).map(([k, f]) => [k, value(f)]));
  return { name, parts, voids, calls, ...(error ?? { same: kept, worked, volumes }) };
});
// The triangles of the parts and of the voids, and whether `limitCutPairs` allows them.
const pairCases = [
  ['at the limit', [4000, 1000], [3000, 1000]],
  ['one past the limit', [1, 2], [6666667]],
  ['no opening', [1000000], []],
].map(([name, parts, voids]) => ({ name, triangles: { parts, voids }, fits: pairsFit(parts, voids) }));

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
  compare, recut: recuts, plainSource: sources, protocol: protocol.map((p) => p.case), cut: cutCases, pairs: pairCases,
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

// Each worked volume against the cut made here.
for (const c of cutCases) {
  const got = cutParts(c.parts, c.voids);
  if (c.error) { const { error, child, void: of, part } = c; check(jcs(got) === jcs(JSON.parse(JSON.stringify({ error, child, void: of, part }))), `"${c.name}": ${JSON.stringify(got)}`); continue; }
  check(!got.error && jcs(Object.keys(got.volumes)) === jcs(Object.keys(c.volumes).sort()) && Object.entries(c.volumes).every(([k, v]) => Math.abs(got.volumes[k] - v) < 1e-9), `"${c.name}": ${JSON.stringify(got)}, worked ${JSON.stringify(c.volumes)}`);
}
check(pairCases.map((c) => c.fits).join() === 'true,false,true', 'the pair cases are at the limit and one past it');

const path = new URL('../vectors/cuts.json', import.meta.url);
const line = (x) => JSON.stringify(x).replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`);
const text = `{\n${Object.entries(file).map(([k, v]) => `  ${JSON.stringify(k)}: ${Array.isArray(v) ? `[\n${v.map((x) => `    ${line(x)}`).join(',\n')}\n  ]` : line(v)}`).join(',\n')}\n}\n`;
if (process.argv.includes('--write')) writeFileSync(path, text);
check(readFileSync(path, 'utf8') === text, 'vectors/cuts.json is not what this tool generates');
const cases = compare.length + recuts.length + sources.length + protocol.length + cutCases.length + pairCases.length;
console.log(`${cases} cut cases, ${found.states} states, ${found.edges} steps, ${failures} failures`);
process.exit(failures ? 1 : 0);
