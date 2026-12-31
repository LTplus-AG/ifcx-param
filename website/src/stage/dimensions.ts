/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The overall dimensions as an architect draws them: extension lines, a line with slashes, and the size in millimetres. */

import type { Bounds, Vec3 } from '../engine/types.js';
import { radiusOf } from './scene.js';
import type { FrameInfo } from './viewport.js';

export type Axis = 'x' | 'y' | 'z';
export const AXES: readonly Axis[] = ['x', 'y', 'z'];

interface Line { from: Vec3; to: Vec3; out: Vec3 }

/** Each dimension on the side of the box that the camera sees, away from the product. */
export function dimensionLines({ min, max }: Bounds, camera: Vec3): Record<Axis, Line> {
  const nearX = camera[0] > (min[0] + max[0]) / 2;
  const nearZ = camera[2] > (min[2] + max[2]) / 2;
  const [x, z] = [nearX ? max[0] : min[0], nearZ ? max[2] : min[2]];
  const farX = nearX ? min[0] : max[0];
  const [outX, outZ] = [nearX ? 1 : -1, nearZ ? 1 : -1];
  return {
    x: { from: [min[0], min[1], z], to: [max[0], min[1], z], out: [0, 0, outZ] },
    z: { from: [x, min[1], min[2]], to: [x, min[1], max[2]], out: [outX, 0, 0] },
    y: { from: [farX, min[1], z], to: [farX, max[1], z], out: [-outX, 0, 0] },
  };
}

const OFFSET = 0.13;
const TICK = 5;
/** A dimension shorter than this on screen has no room for its text. */
const SHORTEST = 64;
const CHARACTER = 7.6;

const along = (point: Vec3, direction: Vec3, distance: number): Vec3 =>
  [point[0] + direction[0] * distance, point[1] + direction[1] * distance, point[2] + direction[2] * distance];

/** Millimetres, to a tenth where the size has one. */
export const millimetres = (metres: number): string => {
  const value = Math.round(metres * 10000) / 10;
  return value.toLocaleString('en-US', { maximumFractionDigits: 1, useGrouping: false });
};

export interface DrawnDimension { path: string; label: string; x: number; y: number; /** Degrees; the text is never upside down. */ angle: number }

/** One dimension in the pixels of a frame; undefined when it is too short for its text. */
export function dimensionAt(axis: Axis, { bounds, camera, project }: Pick<FrameInfo, 'bounds' | 'camera' | 'project'>): DrawnDimension | undefined {
  const { from, to, out } = dimensionLines(bounds, camera)[axis];
  const reach = radiusOf(bounds) * OFFSET;
  const points = [from, to, along(from, out, reach), along(to, out, reach), along(from, out, reach * 1.18), along(to, out, reach * 1.18)].map(project);
  const [a, b, c, d, e, f] = points;
  if (!a || !b || !c || !d || !e || !f) return undefined;
  const length = Math.hypot(d.x - c.x, d.y - c.y);
  const index = AXES.indexOf(axis);
  const label = millimetres(bounds.max[index] - bounds.min[index]);
  const textGap = label.length * CHARACTER + 14;
  if (length < SHORTEST || length < textGap) return undefined;
  const slash = ({ x, y }: { x: number; y: number }) => `M${x - TICK},${y + TICK}L${x + TICK},${y - TICK}`;
  const gap = (start: { x: number; y: number }, end: { x: number; y: number }) =>
    `M${start.x + (end.x - start.x) * 0.25},${start.y + (end.y - start.y) * 0.25}L${end.x},${end.y}`;
  // The line opens for its text, so the text needs no plate behind it.
  const [start, end] = [-0.5, 0.5].map((side) => 0.5 + (side * textGap) / length);
  const at = (share: number) => `${c.x + (d.x - c.x) * share},${c.y + (d.y - c.y) * share}`;
  let angle = (Math.atan2(d.y - c.y, d.x - c.x) * 180) / Math.PI;
  if (angle > 90 || angle <= -90) angle += angle > 0 ? -180 : 180;
  return {
    path: `M${at(0)}L${at(start)}M${at(end)}L${at(1)}${gap(a, e)}${gap(b, f)}${slash(c)}${slash(d)}`,
    label, angle, x: (c.x + d.x) / 2, y: (c.y + d.y) / 2,
  };
}

/** Moves the drawn dimensions of one frame. Each group holds a path and a text. */
export function drawDimensions(groups: Readonly<Record<Axis, SVGGElement | null>>, frame: FrameInfo): void {
  for (const axis of AXES) {
    const group = groups[axis];
    if (!group) continue;
    const drawn = dimensionAt(axis, frame);
    group.style.display = drawn ? '' : 'none';
    if (!drawn) continue;
    group.querySelector('path')?.setAttribute('d', drawn.path);
    const text = group.querySelector('text');
    text?.setAttribute('transform', `translate(${drawn.x},${drawn.y})rotate(${drawn.angle})`);
    if (text) text.textContent = drawn.label;
  }
}
