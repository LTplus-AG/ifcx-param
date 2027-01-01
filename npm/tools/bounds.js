/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Axis-aligned bounds of procedural records (spec/hashes-records.md, Procedural records), without
// a kernel. They bound the exact solid each record describes: a baked mesh, whose circles are
// polygons, lies within them.

const add3 = (a, b) => a.map((v, i) => v + b[i]);
const scale = (v, s) => v.map((x) => x * s);
const unit = (v) => scale(v, 1 / Math.hypot(...v));
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const turn = ([x, y, z], v) => add3(add3(scale(x, v[0]), scale(y, v[1])), scale(z, v[2]));

/** The frames composed, innermost first (spec/transforms-identity.md, Composed frames). One may be the plane of
 * a `mirror`, which negates a coordinate (Mirror planes there). */
function compose(frames) {
  let axes = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
  let origin = [0, 0, 0];
  for (const f of frames) {
    if (f.mirror) {
      const [[name, c]] = Object.entries(f.mirror);
      const at = 'xyz'.indexOf(name);
      const reflect = (v, by) => v.map((x, i) => (i === at ? by - x : x));
      origin = reflect(origin, 2 * c);
      axes = axes.map((a) => reflect(a, 0));
      continue;
    }
    const z = unit(f.axis ?? [0, 0, 1]);
    const x = unit(f.refDirection ?? [1, 0, 0]);
    const own = [x, cross(z, x), z];
    origin = add3(turn(own, origin), f.origin);
    axes = axes.map((a) => turn(own, a));
  }
  return { axes, origin };
}

/** The function that takes a point to where `frames`, innermost first, place it. */
export function place(frames) {
  const { axes, origin } = compose(frames);
  return (point) => add3(turn(axes, point), origin);
}

/** Least and greatest of a·u + b·v over a profile's outline, placed by the profile's own `frame`
 * when it has one (spec/transforms-identity.md, Profile frames). */
function profileRange({ frame, ...p }, a, b) {
  if (frame) {
    const { axes, origin } = compose([frame]);
    const along = ([u, v]) => a * u + b * v;
    const [lo, hi] = profileRange(p, along(axes[0]), along(axes[1]));
    return [along(origin) + lo, along(origin) + hi];
  }
  const at = ([u, v]) => a * u + b * v;
  if (p.profile === 'polygon') return range(p.points.map(at));
  const centre = at(p.origin);
  if ('radius' in p) {
    const r = p.radius * Math.hypot(a, b);
    return [centre - r, centre + r];
  }
  return range([[0, 0], [p.x, 0], [0, p.y], [p.x, p.y]].map((c) => centre + at(c)));
}

const range = (values) => values.reduce(([lo, hi], v) => [Math.min(lo, v), Math.max(hi, v)], [Infinity, -Infinity]);
const join = (a, b) => [Math.min(a[0], b[0]), Math.max(a[1], b[1])];

/** Least and greatest over a supplied mesh's points placed by `axes`, for each axis of the object.
 * A mesh may hold a hundred thousand points: each is read once, with no array for it. */
function meshRanges(points, axes) {
  const [x, y, z] = axes;
  const lo = [Infinity, Infinity, Infinity];
  const hi = [-Infinity, -Infinity, -Infinity];
  for (const [u, v, w] of points) {
    for (let i = 0; i < 3; i++) {
      const at = u * x[i] + v * y[i] + w * z[i];
      if (at < lo[i]) lo[i] = at;
      if (at > hi[i]) hi[i] = at;
    }
  }
  return lo.map((v, i) => [v, hi[i]]);
}

/** Least and greatest of c·p over the solid of `record`, no mesh, in the op's own frame. */
function solidRange(record, c) {
  if (record.block) {
    return ['x', 'y', 'z'].reduce(([lo, hi], k, i) => {
      const [a, b] = range(record.block[k].map((v) => v * c[i]));
      return [lo + a, hi + b];
    }, [0, 0]);
  }
  if (record.record === 'extrude') {
    const [lo, hi] = profileRange(record.profile, c[0], c[1]);
    const [a, b] = range([0, record.depth * c[2]]);
    return [lo + a, hi + b];
  }
  // A revolve takes (u, v) to (u cos t, v, -u sin t) with u >= 0 (spec/ops.md, Revolve
  // orientation), so over t the factor of u is r cos(t + phase), and its extremes are the solid's.
  const r = Math.hypot(c[0], c[2]);
  const phase = Math.atan2(c[2], c[0]);
  const factors = [0, record.angle].map((t) => c[0] * Math.cos(t) - c[2] * Math.sin(t));
  for (let k = Math.ceil(phase / Math.PI); k * Math.PI <= phase + record.angle; k++) factors.push(k % 2 ? -r : r);
  const [least, greatest] = range(factors);
  return [profileRange(record.profile, least, c[1])[0], profileRange(record.profile, greatest, c[1])[1]];
}

/** The bounds of one record in metres, `[[lo, hi], [lo, hi], [lo, hi]]`, and whether they may
 * be larger than the solid, as where a `difference` removes material. */
function recordBounds(record, outer, mesh) {
  if (record.record === 'boolean') {
    // Its operands place it; its own frames place nothing.
    const parts = (record.operation === 'difference' ? record.operands.slice(0, 1) : record.operands)
      .map((r) => recordBounds(r, outer, mesh));
    return {
      axes: parts.map((p) => p.axes).reduce((a, b) => a.map((v, i) => join(v, b[i]))),
      upper: record.operation === 'difference' || parts.some((p) => p.upper),
    };
  }
  const { axes, origin } = compose([...record.frames, ...outer]);
  const ranges = record.record === 'mesh'
    ? meshRanges(mesh(record.digest).points, axes)
    : origin.map((_, i) => solidRange(record, axes.map((a) => a[i])));
  return { axes: ranges.map(([lo, hi], i) => [origin[i] + lo, origin[i] + hi]), upper: false };
}

/** Millimetres to a millionth, far below the 1 µm a baked point is rounded to. */
const mm = (v) => Math.round(v * 1e9) / 1e6 + 0;

/** The bounds of `records` in millimetres, `{min, max}`, with `upperBound` where they may be
 * larger than the solid. `outer` holds the frames around the records, innermost first, and
 * `mesh` gives the supplied mesh of a digest. */
export function bounds(records, outer, mesh) {
  let axes = [0, 1, 2].map(() => [Infinity, -Infinity]);
  let upper = false;
  for (const record of records) {
    const b = recordBounds(record, outer, mesh);
    axes = axes.map((v, i) => join(v, b.axes[i]));
    upper ||= b.upper;
  }
  return { min: axes.map(([lo]) => mm(lo)), max: axes.map(([, hi]) => mm(hi)), ...(upper && { upperBound: true }) };
}
