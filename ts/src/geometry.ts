// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Profiles, caps and the meshes of solids (spec/ops.md, Tessellation and Meshes). Every sum is in the
// order the text writes, in binary64, except the exact orient of the second ear search.

import { add, compare, fromDouble, multiply, rational } from "./exact.ts";
import { EvaluationFault } from "./expression.ts";
import { columns, place, type FrameValue, type Vec3 } from "./frames.ts";
import { cos, sin } from "./math.ts";

export type Point2 = readonly [number, number];
export type Triangle = readonly [number, number, number];
export interface Mesh {
  points: Vec3[];
  triangles: Triangle[];
}

export const FULL_TURN = 2 * Math.PI;
const RING = 32;
/** What one instance's outline tests may take (spec/limits.md, Watchdogs and per-file limits). */
export const KERNEL_STEPS = 10_000_000;

/** A watchdog tripped: the instance is pending, which is no error. */
export class Pending extends Error {}

export class Budget {
  left = KERNEL_STEPS;
  take(steps: number): void {
    this.left -= steps;
    if (this.left < 0) throw new Pending("kernel steps");
  }
}

type Orient = (a: Point2, b: Point2, c: Point2) => number;
const orient: Orient = (a, b, c) => (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
const exactOrient: Orient = (a, b, c) => {
  const q = [a, b, c].map((p) => p.map(fromDouble));
  const minus = (x: (typeof q)[0][0], y: (typeof q)[0][0]) => add(x, { n: -y.n, d: y.d });
  const [p, r, s] = q as [(typeof q)[0], (typeof q)[0], (typeof q)[0]];
  const left = multiply(minus(r[0]!, p[0]!), minus(s[1]!, p[1]!));
  const right = multiply(minus(r[1]!, p[1]!), minus(s[0]!, p[0]!));
  return compare(minus(left, right), rational(0n));
};

/** Ear clipping; gives nothing when a pass finds no ear. */
function clip(points: readonly Point2[], by: Orient, budget: Budget): Triangle[] | undefined {
  const left = points.map((_, i) => i);
  const found: Triangle[] = [];
  while (left.length >= 3) {
    const n = left.length;
    let ear = -1;
    for (let s = 1; s <= n && ear < 0; s++) {
      const [ia, ib, ic] = [left[s - 1]!, left[s % n]!, left[(s + 1) % n]!];
      const [a, b, c] = [points[ia]!, points[ib]!, points[ic]!];
      budget.take(3);
      if (!(by(a, b, c) > 0)) continue;
      let free = true;
      for (const i of left) {
        if (i === ia || i === ib || i === ic) continue;
        budget.take(1);
        const q = points[i]!;
        if (by(a, b, q) >= 0 && by(b, c, q) >= 0 && by(c, a, q) >= 0) {
          free = false;
          break;
        }
      }
      if (free) {
        ear = s % n;
        found.push([ia, ib, ic]);
      }
    }
    if (ear < 0) return undefined;
    left.splice(ear, 1);
  }
  return found;
}

/** Whether two edges of a closed outline touch (spec/ops.md, Self-intersection). */
function touchesItself(points: readonly Point2[], budget: Budget): boolean {
  const n = points.length;
  const within = (p: Point2, a: Point2, b: Point2) =>
    Math.min(a[0], b[0]) <= p[0] && p[0] <= Math.max(a[0], b[0]) && Math.min(a[1], b[1]) <= p[1] && p[1] <= Math.max(a[1], b[1]);
  const fold = (p: Point2, v: Point2, s: Point2) =>
    orient(p, v, s) === 0 && (p[0] - v[0]) * (s[0] - v[0]) + (p[1] - v[1]) * (s[1] - v[1]) > 0;
  for (let i = 0; i < n; i++) {
    const p = points[i]!;
    const q = points[(i + 1) % n]!;
    budget.take(n - 1 - i);
    for (let j = i + 1; j < n; j++) {
      const r = points[j]!;
      const s = points[(j + 1) % n]!;
      if (Math.max(p[0], q[0]) < Math.min(r[0], s[0]) || Math.max(r[0], s[0]) < Math.min(p[0], q[0])) continue;
      if (Math.max(p[1], q[1]) < Math.min(r[1], s[1]) || Math.max(r[1], s[1]) < Math.min(p[1], q[1])) continue;
      const next = j === i + 1;
      const last = i === 0 && j === n - 1;
      if (next || last) {
        if (next && fold(p, q, s)) return true;
        if (last && fold(r, s, q)) return true;
        continue;
      }
      const d1 = orient(r, s, p);
      const d2 = orient(r, s, q);
      const d3 = orient(p, q, r);
      const d4 = orient(p, q, s);
      const across = (x: number, y: number) => (x > 0 && y < 0) || (x < 0 && y > 0);
      if (across(d1, d2) && across(d3, d4)) return true;
      if ((d1 === 0 && within(p, r, s)) || (d2 === 0 && within(q, r, s)) || (d3 === 0 && within(r, p, q)) || (d4 === 0 && within(s, p, q))) return true;
    }
  }
  return false;
}

function extent(points: readonly Point2[]): [number, number] {
  let [u0, u1, v0, v1] = [Infinity, -Infinity, Infinity, -Infinity];
  for (const [u, v] of points) {
    u0 = Math.min(u0, u);
    u1 = Math.max(u1, u);
    v0 = Math.min(v0, v);
    v1 = Math.max(v1, v);
  }
  return [u1 - u0, v1 - v0];
}
const widest = (points: readonly Point2[]): number => {
  const [w, h] = extent(points);
  const e = Math.max(w, h);
  return 2 * (e * e);
};

/** A failed condition: its code and the member, a path below the op that holds it. */
export class GeometryFault extends EvaluationFault {
  readonly member: string;
  constructor(code: string, member: string) {
    super(code);
    this.member = member;
  }
}

export interface Outline {
  kind: string;
  /** The outlines as given and, with the profile's own frame, as placed. */
  given: readonly Point2[];
  outer: readonly Point2[];
  inner: readonly Point2[] | undefined;
  centre: Point2 | undefined;
  placed: boolean;
  flipped: boolean;
  /** The ears of a polygon, which its own conditions have found. */
  ears: readonly Triangle[] | undefined;
}

/** The outline a polygon's points give, counter-clockwise, with its ears. Faults are at `points`. */
export function polygon(given: readonly Point2[], budget: Budget): { points: readonly Point2[]; ears: Triangle[] } {
  const bad = (code = "polygon") => new GeometryFault(code, "/points");
  const first = given[0];
  const last = given[given.length - 1];
  const points = first && given.length > 1 && first[0] === last![0] && first[1] === last![1] ? given.slice(0, -1) : [...given];
  const n = points.length;
  if (n < 3) throw bad();
  if (new Set(points.map(([u, v]) => `${u + 0} ${v + 0}`)).size < n) throw bad();
  if (!points.every((p) => p.every(Number.isFinite))) throw bad("nonFinite");
  let area = 0;
  for (let i = 0; i < n; i++) {
    const [p, q] = [points[i]!, points[(i + 1) % n]!];
    area += p[0] * q[1] - q[0] * p[1];
  }
  if (!Number.isFinite(area) || !Number.isFinite(widest(points))) throw bad("nonFinite");
  if (area === 0) throw bad();
  const ordered = area > 0 ? points : reversed(points);
  if (touchesItself(ordered, budget)) throw bad();
  const ears = clip(ordered, orient, budget) ?? clip(ordered, exactOrient, budget);
  if (!ears) throw bad();
  return { points: ordered, ears };
}

/** p0, pn-1, ..., p1. */
const reversed = (points: readonly Point2[]): Point2[] => [points[0]!, ...points.slice(1).reverse()];

function ring([u, v]: Point2, r: number): Point2[] {
  return Array.from({ length: RING }, (_, k) => {
    const phi = (FULL_TURN * k) / RING;
    return [u + r * cos(phi), v + r * sin(phi)] as const;
  });
}

export interface ProfileValues {
  kind: string;
  origin: Point2;
  x: number;
  y: number;
  wall: number;
  radius: number;
  points: readonly Point2[];
}

/** The outline of a profile, tested as far as it does not depend on the solid. */
export function outline(p: ProfileValues, frame: FrameValue | undefined, budget: Budget): Outline {
  const [ou, ov] = p.origin;
  const box = (w: number): Point2[] => {
    if (w === 0) return [[ou, ov], [ou + p.x, ov], [ou + p.x, ov + p.y], [ou, ov + p.y]];
    return [[ou + w, ov + w], [ou + p.x - w, ov + w], [ou + p.x - w, ov + p.y - w], [ou + w, ov + p.y - w]];
  };
  let outer: readonly Point2[];
  let inner: Point2[] | undefined;
  let ears: readonly Triangle[] | undefined;
  let centre: Point2 | undefined;
  if (p.kind === "polygon") {
    const made = polygon(p.points, budget);
    outer = made.points;
    ears = made.ears;
  } else if (p.kind === "rectangle" || p.kind === "rectangleHollow") {
    outer = box(0);
    if (p.kind === "rectangleHollow") inner = box(p.wall);
  } else {
    outer = ring(p.origin, p.radius);
    if (p.kind === "circleHollow") inner = ring(p.origin, p.radius - p.wall);
    else centre = p.origin;
  }
  const given = outer;
  let flipped = false;
  if (frame) {
    const f = columns(frame);
    const move = ([u, v]: Point2): Point2 => {
      const at = place(f, [u, v, 0]);
      return [at[0], at[1]];
    };
    flipped = f.z[2] < 0;
    const turned = (points: readonly Point2[]) => (flipped ? reversed(points.map(move)) : points.map(move));
    outer = turned(outer);
    inner &&= turned(inner);
    centre &&= move(centre);
  }
  const all = [...outer, ...(inner ?? []), ...(centre ? [centre] : [])];
  if (!all.every((point) => point.every(Number.isFinite))) throw new GeometryFault("nonFinite", "");
  return { kind: p.kind, given, outer, inner, centre, placed: frame !== undefined, flipped, ears };
}

/** The triangles of a polygonal cap in the placed outline's indices. Faults are at the profile. */
function cap(o: Outline, budget: Budget): Triangle[] {
  const bad = (code: string) => new GeometryFault(code, "");
  let ears = o.ears;
  if (!ears && !extent(o.given).every(Number.isFinite)) throw bad("nonFinite");
  if (o.placed && !Number.isFinite(widest(o.outer))) throw bad("nonFinite");
  ears ??= clip(o.given, orient, budget);
  if (!ears) throw bad("capTriangulation");
  const n = o.given.length;
  if (!o.placed) return [...ears];
  const at = (k: number) => (o.flipped ? (n - k) % n : k);
  if (touchesItself(o.given.map((_, k) => o.outer[at(k)]!), budget)) throw bad("capTriangulation");
  const made = ears.map(([a, b, c]): Triangle => (o.flipped ? [at(a), at(c), at(b)] : [a, b, c]));
  let area = 0;
  for (const [a, b, c] of made) area += orient(o.outer[a]!, o.outer[b]!, o.outer[c]!);
  if (!(area > 0)) throw bad("capTriangulation");
  return made;
}

/** Two levels of an outline joined by sides. */
function prism(levels: readonly [Vec3[], Vec3[]], ears: readonly Triangle[]): Mesh {
  const n = levels[0].length;
  const triangles: Triangle[] = ears.map(([a, b, c]) => [a, c, b]);
  for (const [a, b, c] of ears) triangles.push([n + a, n + b, n + c]);
  for (let k = 0; k < n; k++) {
    const k1 = (k + 1) % n;
    triangles.push([k, k1, n + k1], [k, n + k1, n + k]);
  }
  return { points: [...levels[0], ...levels[1]], triangles };
}

export type Interval = readonly [number, number];

/** A block's mesh, tested at once. Faults are at the op. */
export function block(x: Interval, y: Interval, z: Interval, budget: Budget): () => Mesh {
  const corners: Point2[] = [[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]];
  if (!extent(corners).every(Number.isFinite)) throw new GeometryFault("nonFinite", "");
  const ears = clip(corners, orient, budget);
  if (!ears) throw new GeometryFault("capTriangulation", "");
  const level = (w: number) => corners.map(([u, v]): Vec3 => [u, v, w]);
  return () => prism([level(z[0]), level(z[1])], ears);
}

export function extrude(o: Outline, depth: number, budget: Budget): () => Mesh {
  const polygonal = o.kind === "rectangle" || o.kind === "polygon";
  const ears = polygonal ? cap(o, budget) : [];
  return () => {
    const level = (points: readonly Point2[], w: number) => points.map(([u, v]): Vec3 => [u, v, w]);
    if (polygonal) return prism([level(o.outer, 0), level(o.outer, depth)], ears);
    const n = o.outer.length;
    const points = [...level(o.outer, 0), ...level(o.outer, depth)];
    const triangles: Triangle[] = [];
    if (o.centre) {
      points.push(...level([o.centre], 0), ...level([o.centre], depth));
      const [c0, c1] = [2 * n, 2 * n + 1];
      for (let k = 0; k < n; k++) {
        const k1 = (k + 1) % n;
        triangles.push([k, k1, n + k1], [k, n + k1, n + k], [c0, k1, k], [c1, n + k, n + k1]);
      }
      return { points, triangles };
    }
    points.push(...level(o.inner!, 0), ...level(o.inner!, depth));
    const O = (j: number, k: number) => j * n + k;
    const I = (j: number, k: number) => 2 * n + j * n + k;
    for (let k = 0; k < n; k++) {
      const k1 = (k + 1) % n;
      triangles.push(
        [O(0, k), O(0, k1), O(1, k1)], [O(0, k), O(1, k1), O(1, k)],
        [I(0, k), I(1, k1), I(0, k1)], [I(0, k), I(1, k), I(1, k1)],
        [O(0, k), I(0, k1), O(0, k1)], [O(0, k), I(0, k), I(0, k1)],
        [O(1, k), O(1, k1), I(1, k1)], [O(1, k), I(1, k1), I(1, k)],
      );
    }
    return { points, triangles };
  };
}

export function sweepSegments(angle: number): number {
  return 8 * Math.ceil(angle / (Math.PI / 2));
}

/** A revolve's own tests: its angle at `/angle`, then the placed outline against the axis, then its caps. */
export function revolve(o: Outline | undefined, angle: number, budget: Budget): (() => Mesh) | undefined {
  if (!(angle > 0 && angle <= FULL_TURN)) throw new GeometryFault("revolveAngle", "/angle");
  if (!o) return undefined;
  const beside = [...o.outer, ...(o.inner ?? [])].some(([u]) => u < 0);
  if (beside || !o.outer.some(([u]) => u > 0)) throw new GeometryFault("revolveProfile", "/profile");
  const full = angle === FULL_TURN;
  const polygonal = o.kind === "rectangle" || o.kind === "polygon";
  const ears = polygonal && !full ? cap(o, budget) : [];
  return () => {
    const m = sweepSegments(angle);
    const r = full ? m : m + 1;
    const turned = ([u, v]: Point2, j: number): Vec3 => {
      const t = (angle * j) / m;
      return [u * cos(t), v, -(u * sin(t))];
    };
    const points: Vec3[] = [];
    const surface = (outline: readonly Point2[]): ((j: number, k: number) => number) => {
      const b = points.length;
      const n = outline.length;
      const before: number[] = [];
      let off = 0;
      for (const [u] of outline) {
        before.push(off);
        if (u !== 0) off++;
      }
      for (let j = 0; j < r; j++) for (const p of outline) if (j === 0 || p[0] !== 0) points.push(turned(p, j));
      return (j, k) => {
        const [ring, i] = [j % r, k % n];
        return ring === 0 || outline[i]![0] === 0 ? b + i : b + n + (ring - 1) * off + before[i]!;
      };
    };
    const O = surface(o.outer);
    const I = o.inner && surface(o.inner);
    const triangles: Triangle[] = [];
    const face = (a: number, b: number, c: number) => {
      if (a !== b && b !== c && c !== a) triangles.push([a, b, c]);
    };
    const n = o.outer.length;
    for (let j = 0; j < m; j++) {
      for (let k = 0; k < n; k++) {
        face(O(j, k), O(j + 1, k), O(j + 1, k + 1));
        face(O(j, k), O(j + 1, k + 1), O(j, k + 1));
        if (!I) continue;
        face(I(j, k), I(j + 1, k + 1), I(j + 1, k));
        face(I(j, k), I(j, k + 1), I(j + 1, k + 1));
      }
    }
    if (full) return { points, triangles };
    if (I) {
      for (let k = 0; k < n; k++) {
        triangles.push([O(0, k), O(0, k + 1), I(0, k + 1)], [O(0, k), I(0, k + 1), I(0, k)], [O(m, k), I(m, k + 1), O(m, k + 1)], [O(m, k), I(m, k), I(m, k + 1)]);
      }
    } else if (o.centre) {
      const cs = points.length;
      points.push(turned(o.centre, 0), turned(o.centre, m));
      for (let k = 0; k < n; k++) triangles.push([cs, O(0, k), O(0, k + 1)], [cs + 1, O(m, k + 1), O(m, k)]);
    } else {
      const kept = ears.filter((ear) => ear.some((k) => o.outer[k]![0] !== 0));
      for (const [a, b, c] of kept) triangles.push([O(0, a), O(0, b), O(0, c)]);
      for (const [a, b, c] of kept) triangles.push([O(m, a), O(m, c), O(m, b)]);
    }
    return { points, triangles };
  };
}

/** `round(v x 10^6) / 10^6`, halves towards plus infinity; nothing when it is not finite. */
export function round6(v: number): number | undefined {
  const scaled = v * 1e6;
  if (!Number.isFinite(scaled)) return undefined;
  const floor = Math.floor(scaled);
  return (scaled - floor >= 0.5 ? floor + 1 : floor) / 1e6 + 0;
}
