/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The lint of `frameConvention` (docs/spec-sketch.md, Frame convention).
import { bounds } from './bounds.js';
import { own } from './document.js';

/** Metres. Catalogues give lengths in whole millimetres, so an offset of up to half of one is
 * rounding in the data and not another origin. */
const NEAR = 5e-4;
/** The sine of 0.1 deg, below which two directions are parallel: where such lines cross says
 * nothing. Catalogue angles are given in steps of 0.5 deg or more. */
const PARALLEL = 1.75e-3;

const sub = (a, b) => a.map((v, i) => v - b[i]);
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const along = ({ point, direction }, t) => point.map((v, i) => v + t * direction[i]);
const distance = (p, line) => Math.hypot(...cross(sub(p, line.point), line.direction));

/** The centreline of a port: the line through its frame's origin along its axis. */
function centreline({ frame }) {
  const axis = frame.axis ?? [0, 0, 1];
  const length = Math.hypot(...axis);
  return { point: frame.origin, direction: axis.map((v) => v / length) };
}

/** The point where all of `lines`, two or more, meet. Undefined when they do not, or are one line. */
function meeting(lines) {
  const [first, ...rest] = lines;
  const sine = (line) => Math.hypot(...cross(first.direction, line.direction));
  const other = rest.reduce((a, b) => (sine(b) > sine(a) ? b : a));
  if (sine(other) < PARALLEL) return undefined;
  // Halfway between the points of the two lines that lie nearest to each other.
  const between = sub(other.point, first.point);
  const n = cross(first.direction, other.direction);
  const [s, t] = [other, first].map((l) => dot(cross(between, l.direction), n) / dot(n, n));
  const [p, q] = [along(first, s), along(other, t)];
  const middle = p.map((v, i) => (v + q[i]) / 2);
  return lines.every((l) => distance(middle, l) <= NEAR) ? middle : undefined;
}

/** The bounds in mm of what `instance` and its shared children draw as `Body`, one for each that
 * draws any. `outer` holds the frames around the instance. */
function bodies(instance, outer, mesh) {
  const records = Object.entries(instance.records.representations).flatMap(([key, r]) => (key.split('@')[0] === 'Body' ? r : []));
  return [
    ...(records.length ? [bounds(records, outer, mesh)] : []),
    ...Object.values(instance.sharedChildren ?? {}).flatMap((c) => bodies(c, [...c.frames, ...outer], mesh)),
  ];
}

const point = (mm) => `[${mm.map((v) => Math.round(v * 1000) / 1000 + 0).join(', ')}]`;

/**
 * The warnings, at most one, for an origin that does not fit the `frameConvention` of `doc`.
 * `flex(part)` gives that part of the evaluation at the defaults, and `mesh` the supplied mesh of
 * a digest. Defaults that do not evaluate give none, nor does a result the evaluator cut.
 */
export function frameWarnings(doc, flex, mesh) {
  if (own(doc, 'frameConvention') !== 'etim-mc') return [];
  const warn = (message) => [{ path: '#/frameConvention', message }];
  const values = flex('values');
  if (values.sourceHash === undefined || own(values.truncated, '/ports') !== undefined) return [];
  const lines = Object.values(values.ports ?? {}).map(centreline);
  if (lines.length > 1) {
    // Tested on the lines and not on the point: at a shallow angle a small offset of one line moves
    // the point far along the other. Ports that share one centreline pass here too.
    if (lines.every((l) => distance([0, 0, 0], l) <= NEAR)) return [];
    const met = meeting(lines);
    if (met && Math.hypot(...met) <= NEAR) return [];
    if (met) return warn(`at the defaults the centrelines of the ${lines.length} ports meet at ${point(met.map((v) => v * 1000))} mm: etim-mc has the origin at that point`);
  }

  const geometry = flex('geometry');
  if (!geometry.records || geometry.truncated) return [];
  const parts = bodies(geometry, [], mesh);
  if (!parts.length) return [];
  const min = [0, 1, 2].map((i) => Math.min(...parts.map((p) => p.min[i])));
  const max = [0, 1, 2].map((i) => Math.max(...parts.map((p) => p.max[i])));
  const near = NEAR * 1000;
  // Within bounds that may be larger than the solid any plane may be its boundary, so only an
  // origin outside them on every axis is on none.
  const upper = parts.some((p) => p.upperBound);
  const touches = (lo, hi) => (upper ? lo <= near && hi >= -near : Math.min(Math.abs(lo), Math.abs(hi)) <= near);
  if (min.some((lo, i) => touches(lo, max[i]))) return [];
  return warn(`at the defaults the origin is on no boundary plane of the Body, whose bounds are ${point(min)} to ${point(max)} mm: etim-mc has the origin of a surface-mounted object at the mounting surface, and that of an object with several connectors where their centrelines meet`);
}
