/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** What a drawing says about one solid on the stage: its lines, the corners of its box, and a note on a leader. */

import type { Bounds, PartMesh, Vec3 } from '../engine/types.js';
import { edgePaths, edgesOf } from './edges.js';
import { boxOf, centreOf, radiusOf } from './scene.js';
import type { FrameInfo, Project } from './viewport.js';

export interface Mark { edges: ReturnType<typeof edgesOf>; box: Bounds }

export function markOf(parts: readonly PartMesh[]): Mark | undefined {
  const box = boxOf(parts);
  return box && { edges: edgesOf(parts), box };
}

/** Each corner of the box with a short tick along its three sides. */
export function cornerTicks({ min, max }: Bounds, project: Project): string {
  const length = Math.min(radiusOf({ min, max }) * 0.12, ...max.map((value, axis) => (value - min[axis]) / 3).filter((side) => side > 0));
  let path = '';
  for (let corner = 0; corner < 8; corner += 1) {
    const at = [0, 1, 2].map((axis) => (corner & (1 << axis) ? max[axis] : min[axis]));
    const from = project([at[0], at[1], at[2]]);
    for (let axis = 0; axis < 3; axis += 1) {
      const end = at.map((value, index) => (index === axis ? value + (corner & (1 << axis) ? -length : length) : value));
      const to = project([end[0], end[1], end[2]]);
      if (from && to) path += `M${from.x.toFixed(1)},${from.y.toFixed(1)}L${to.x.toFixed(1)},${to.y.toFixed(1)}`;
    }
  }
  return path;
}

const SHELF = 26;
/** Between the product and the note above it. */
const CLEAR = 44;
/** Room for the note beside its leader, in pixels, with its edge to the canvas. */
const NOTE = { width: 240, height: 84, margin: 14, gap: 8 };

interface Point { x: number; y: number }
/** The note reaches from `end` to its `side`. Without a `shelf` it stands on top of its leader, which ends at `bend`. */
interface NotePlace { bend: Point; end: Point; side: 1 | -1; shelf: boolean }

/** Where a note stands: above its solid and clear of the product, beside its leader or, on a narrow stage, on top of it. */
export function notePlace(anchor: Point, top: number, { width }: { width: number }): NotePlace {
  const y = Math.max(NOTE.height / 2 + NOTE.margin, Math.min(anchor.y, top) - CLEAR);
  const reach = SHELF + NOTE.gap + NOTE.width + NOTE.margin;
  const side = anchor.x + reach <= width ? 1 : -1;
  if (side === 1 || anchor.x >= reach) return { bend: { x: anchor.x, y }, end: { x: anchor.x + side * SHELF, y }, side, shelf: true };
  const left = Math.max(NOTE.margin, Math.min(anchor.x, width - NOTE.margin - NOTE.width));
  return { bend: { x: anchor.x, y: y + NOTE.height / 2 }, end: { x: left - NOTE.gap, y }, side: 1, shelf: false };
}

const cornersOf = ({ min, max }: Bounds): Vec3[] =>
  [0, 1, 2, 3, 4, 5, 6, 7].map((corner) => [corner & 1 ? max[0] : min[0], corner & 2 ? max[1] : min[1], corner & 4 ? max[2] : min[2]]);

export interface MarkElements { near: SVGPathElement; far: SVGPathElement; box: SVGPathElement; leader: SVGPathElement; note: HTMLElement }

export function drawMark({ near, far, box, leader, note }: MarkElements, mark: Mark, { camera, project, framed, width }: FrameInfo): void {
  const lines = edgePaths(mark.edges, camera, project);
  near.setAttribute('d', lines.near);
  far.setAttribute('d', lines.far);
  box.setAttribute('d', cornerTicks(mark.box, project));
  const centre = centreOf(mark.box);
  const top: Vec3 = [centre[0], mark.box.max[1], centre[2]];
  const anchor = project(top);
  if (!anchor) return;
  const { bend, end, side, shelf } = notePlace(anchor, Math.min(...cornersOf(framed).map((corner) => project(corner)?.y ?? Infinity)), { width });
  leader.setAttribute('d', `M${anchor.x - 2.5},${anchor.y}a2.5,2.5 0 1,0 5,0a2.5,2.5 0 1,0 -5,0M${anchor.x},${anchor.y}L${bend.x},${bend.y}${shelf ? `L${end.x},${end.y}` : ''}`);
  note.style.transform = `translate(${end.x + side * NOTE.gap}px, ${end.y}px) translate(${side === 1 ? '0' : '-100%'}, -50%)`;
  note.dataset.side = side === 1 ? 'right' : 'left';
}
