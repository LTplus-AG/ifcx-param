/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// How far from orthogonal rounding alone leaves the axes of a frame built with sin and cos: a
// deterministic search behind the bound of transforms-identity.md (Frames, Validity). It measures
// |a · r| / (|a| × |r|) as the validity test computes it, in ulps of 1 (2^-52).
//   node tools/frame-axes.mjs           the whole search, about 25 s
// vectors.mjs runs a tenth of it on every check and fails if a family passes its ceiling.
//
// docs/research/12-frame-axis-bound.md derives the ceilings by hand and states what they assume.

import { pathToFileURL } from 'node:url';
import { sin, cos } from './trig.mjs';
import { AXIS_BOUND, compose, dot, frame, length } from './geometry.mjs';

const ULP = 2 ** -52;
const DEG = 0.017453292519943295; // a `deg` literal is its number times this
const TURN = 2 * Math.PI; // trig.mjs covers one turn
export const skew = (a, r) => Math.abs(dot(a, r)) / (length(a) * length(r)) / ULP;

// The z and x axes of a turn by a about z, b about y and c about x, as an author multiplies it out.
export function turned(a, b, c) {
  const [ca, sa, cb, sb, cc, sc] = [cos(a), sin(a), cos(b), sin(b), cos(c), sin(c)];
  return { axis: [ca * sb * cc + sa * sc, sa * sb * cc - ca * sc, cb * cc], refDirection: [ca * cb, sa * cb, -sb] };
}
// The axes of n frames composed, each the same turn: rounding then adds up in one direction.
export function repeated(n, angles) {
  const F = frame(turned(...angles)); let C = F;
  for (let i = 1; i < n; i++) C = compose([C, F]);
  return { axis: C.z, refDirection: C.x };
}

// The turns that skew repeated frames most, found by an independent search that climbs from random
// angles; the fixed sequence below reaches 7.75 and 45 ulps.
export const WORST_REPEATED = [
  [10, [4.119800016767862, 5.8340854548114915, 3.791342841330309]],
  [64, [1.6910462644281197, 0.9920010243418799, 5.562509220106956]],
];

// Each family's ceiling in ulps, as the note derives it. It derives none within the bound for 64 frames,
// so those are held to the bound alone.
const CEILINGS = { 'one angle': 0, 'two angles': 10.5, 'three angles': 10.5, 't and t + 90 deg': 7.5, 'd deg and (d + 90) deg': 17,
  '10 frames composed': 234, '10 frames, one turn repeated': 234, '64 frames composed': null, '64 frames, one turn repeated': null };

// The worst of each family over a fixed sequence of angles; `scale` 1 is the whole search.
export function search(scale = 1) {
  const worst = Object.fromEntries(Object.keys(CEILINGS).map((k) => [k, { ulps: -1 }]));
  const see = (family, axis, refDirection, angles) => {
    const ulps = skew(axis, refDirection);
    if (!(ulps <= worst[family].ulps)) worst[family] = { ulps, angles };
  };
  // Every angle of one turn on a grid of 0.0001 deg.
  const step = Math.round(1 / scale);
  for (let i = 0; i < 3_600_000; i += step) {
    const d = i / 10000; const t = d * DEG; const later = t + 90 * DEG; const literal = (d + 90) * DEG;
    see('one angle', [sin(t), 0, cos(t)], [cos(t), 0, -sin(t)], [d]);
    if (later <= TURN) see('t and t + 90 deg', [cos(t), sin(t), 0], [cos(later), sin(later), 0], [d]);
    if (literal <= TURN) see('d deg and (d + 90) deg', [cos(t), sin(t), 0], [cos(literal), sin(literal), 0], [d]);
  }
  // A Lehmer generator, so every run tests the same angles.
  let state = 1;
  const angle = () => { state = (state * 48271) % 2147483647; return (state / 2147483647) * TURN; };
  for (let i = 0; i < 3_000_000 * scale; i++) {
    const [a, b, c] = [angle(), angle(), angle()];
    see('two angles', [sin(a) * cos(b), sin(a) * sin(b), cos(a)], [cos(a) * cos(b), cos(a) * sin(b), -sin(a)], [a, b]);
    const f = turned(a, b, c);
    see('three angles', f.axis, f.refDirection, [a, b, c]);
  }
  for (let i = 0; i < 50_000 * scale; i++) {
    let C = frame(turned(angle(), angle(), angle()));
    const angles = [angle(), angle(), angle()]; const F = frame(turned(...angles)); let R = F;
    for (let n = 2; n <= 64; n++) {
      C = compose([C, frame(turned(angle(), angle(), angle()))]); R = compose([R, F]);
      if (n !== 10 && n !== 64) continue;
      see(`${n} frames composed`, C.z, C.x);
      see(`${n} frames, one turn repeated`, R.z, R.x, angles);
    }
  }
  for (const [n, angles] of WORST_REPEATED) {
    const f = repeated(n, angles);
    see(`${n} frames, one turn repeated`, f.axis, f.refDirection, angles);
  }
  for (const [family, { ulps }] of Object.entries(worst)) {
    const ceiling = CEILINGS[family] ?? AXIS_BOUND / ULP;
    if (!(ulps >= 0 && ulps <= ceiling)) throw new Error(`${family}: ${ulps} ulps, past ${ceiling}`);
  }
  return worst;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  for (const [family, { ulps, angles }] of Object.entries(search())) {
    console.log(`${family.padEnd(30)} ${ulps.toFixed(3).padStart(8)} ulps, ${CEILINGS[family] === null ? 'no ceiling derived' : `derived at most ${CEILINGS[family]}`}${angles ? `, at ${angles.join(', ')}` : ''}`);
  }
}
