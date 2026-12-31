/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * What each light of the studio sees: a depth map from its direction. Together the maps give soft shadows, the dark of
 * a corner and the contact with the floor. They do not depend on the camera, so a turning product keeps them.
 */

import type { Bounds, Vec3 } from '../engine/types.js';
import { isKey, LIGHTS } from './raster-light.js';
import type { Mesh } from './raster-mesh.js';
import { Spans } from './raster-spans.js';
import { centreOf, radiusOf } from './scene.js';

/** Numbers that take a point to a map: across, down and towards the light, each with its offset, and the light's strength. */
export const PLACE = 13;
/** Pixels of the floor each way, and how many radii of the product they reach from its middle. */
export const FLOOR = 320;
const FLOOR_REACH = 2.6;
const DEEPEST = 65000;
/** Pixels to each side over which a shadow is spread, close to its product and far from it. */
const CLOSE = 1;
const FAR = 6;

/** The floor shows the shadow of the key light more than the room would, as a photographer lights it. */
const onFloor = (light: number, strength: number) => Math.max(0, strength) * (isKey(light % LIGHTS) ? 5 : 1);

export interface FloorPlace { x: number; y: number; z: number; reach: number }

/** Whether a shadow map of the floor in one place still serves a product that asks for another. */
const serves = (has: FloorPlace, wants: FloorPlace) => Math.abs(has.y - wants.y) < wants.reach * 1e-5
  && Math.abs(has.reach - wants.reach) < wants.reach * 0.2 && Math.hypot(has.x - wants.x, has.z - wants.z) < wants.reach * 0.12;

/** The mean over a run of places, for every line. */
function spread(from: Float32Array, to: Float32Array, soft: number, step: number, line: number): void {
  const count = 2 * soft + 1;
  for (let start = 0, lines = 0; lines < FLOOR; lines += 1, start += line) {
    let sum = 0;
    for (let place = -soft; place < FLOOR; place += 1) {
      if (place + soft < FLOOR) sum += from[start + (place + soft) * step];
      if (place - soft - 1 >= 0) sum -= from[start + (place - soft - 1) * step];
      if (place >= 0) to[start + place * step] = sum / count;
    }
  }
}

export class ShadowMaps {
  readonly places: Float32Array;
  readonly maps: Uint16Array[] = [];
  /** 1 for each map that can be used. */
  readonly valid: Uint8Array;
  /** How much of its light each place on the floor does not get, from 0 to 1. */
  readonly floor = new Float32Array(FLOOR * FLOOR);
  floorAt: FloorPlace = { x: 0, y: 0, z: 0, reach: 1 };
  /** The middle of the product on the floor and its radius, which the light around it follows. */
  pool = { x: 0, z: 0, radius: 1 };
  /** Goes up whenever a map changed. */
  version = 0;
  private readonly spans = new Spans();
  private readonly fresh: Uint8Array;
  private readonly covered: Uint8Array[] = [];
  /** The part of the floor's light that each map stands for. */
  private readonly shares: Float32Array;
  private readonly upward: number;
  private readonly blurred = new Float32Array(FLOOR * FLOOR);
  private readonly close = new Float32Array(FLOOR * FLOOR);
  /** The part of the floor's light that is known by now. */
  private known = 0;
  private next = 0;
  private set = 0;

  constructor(private readonly lights: Float32Array, readonly size: number) {
    const count = LIGHTS;
    this.shares = new Float32Array(count);
    this.places = new Float32Array(count * PLACE);
    [this.valid, this.fresh] = [new Uint8Array(count), new Uint8Array(count)];
    let sum = 0;
    for (let at = 0; at < lights.length; at += 4) sum += onFloor(at / 4, lights[at + 1] * lights[at + 3]);
    this.upward = (sum * LIGHTS * 4) / lights.length;
    this.spans.size(size, size);
  }

  get empty(): boolean { return !this.valid.includes(1); }
  get complete(): boolean { return this.fresh.every((done) => done === 1); }

  /** The product changed. With `keep` its old shadows stay until new ones replace them, so a drag does not flicker. */
  invalidate(bounds: Bounds, keep: boolean): void {
    const [x, , z] = centreOf(bounds);
    const radius = radiusOf(bounds);
    const floor = { x, y: bounds.min[1], z, reach: radius * FLOOR_REACH };
    this.pool = { x, z, radius };
    this.fresh.fill(0);
    if (!keep) this.valid.fill(0);
    if (!keep || !serves(this.floorAt, floor)) {
      this.floorAt = floor;
      this.floor.fill(0);
      this.shares.fill(0);
      this.known = 0;
    }
    this.version += 1;
  }

  /** Draws maps that are out of date until the time is up, and at least one. */
  refresh(mesh: Mesh, milliseconds: number): void {
    const end = performance.now() + milliseconds;
    for (let tried = 0; tried < LIGHTS; tried += 1) {
      const light = this.advance();
      if (this.fresh[light]) continue;
      this.draw(light, mesh);
      [this.fresh[light], this.valid[light]] = [1, 1];
      this.cover(light);
      this.version += 1;
      if (performance.now() >= end) return;
    }
  }

  /** Moves some lights on to the next set of directions. The floor keeps the shadow it has. */
  vary(mesh: Mesh, count: number): void { for (let turn = 0; turn < count; turn += 1) this.draw(this.advance(), mesh); }

  private advance(): number {
    const light = this.next;
    this.next = (light + 1) % LIGHTS;
    if (this.next === 0) this.set = (this.set + 1) % (this.lights.length / 4 / LIGHTS);
    return light;
  }

  /** The floor's shadow with the steps between the lights spread out, except close to the product, where it is dark. */
  soften(out: Float32Array): Float32Array {
    const { floor, blurred, close } = this;
    const whole = 1 / Math.max(1e-6, this.known);
    const over = (from: Float32Array, to: Float32Array, soft: number) => {
      spread(from, blurred, soft, 1, FLOOR);
      spread(blurred, to, soft, FLOOR, 1);
    };
    over(floor, close, CLOSE);
    // Twice, so that the shadow of an edge has no corners of its own.
    over(close, out, FAR);
    over(out, out, FAR);
    for (let at = 0; at < out.length; at += 1) {
      const contact = Math.min(1, Math.max(0, (close[at] * whole - 0.5) * 2.4));
      out[at] = Math.min(1, (out[at] + (close[at] - out[at]) * contact) * whole);
    }
    return out;
  }

  private draw(light: number, { positions, solid, centre, radius }: Mesh): void {
    const { size, spans, places } = this;
    const map = this.maps[light] ??= new Uint16Array(size * size);
    map.fill(0);
    const [dx, dy, dz, strength] = this.lights.subarray((this.set * LIGHTS + light) * 4);
    const flat = Math.hypot(dx, dz) || 1;
    const [side, up]: [Vec3, Vec3] = [[dz / flat, 0, -dx / flat], [(-dx * dy) / flat, flat, (-dz * dy) / flat]];
    const [scale, deep] = [(size / 2 - 1.5) / radius, DEEPEST / (2 * radius)];
    const offset = (axis: Vec3 | number[], by: number, middle: number) => middle - (centre[0] * axis[0] + centre[1] * axis[1] + centre[2] * axis[2]) * by;
    const [ox, oy, oz] = [offset(side, scale, size / 2), offset(up, scale, size / 2), offset([dx, dy, dz], deep, DEEPEST / 2)];
    const [ax, az, bx, by, bz, cx, cy, cz] = [side[0] * scale, side[2] * scale, up[0] * scale, up[1] * scale, up[2] * scale, dx * deep, dy * deep, dz * deep];
    places.set([ax, 0, az, ox, bx, by, bz, oy, cx, cy, cz, oz, strength], light * PLACE);
    const { lo, hi } = spans;
    for (let at = 0; at < solid * 9; at += 9) {
      const x0 = positions[at];
      const y0 = positions[at + 1];
      const z0 = positions[at + 2];
      const x1 = positions[at + 3];
      const y1 = positions[at + 4];
      const z1 = positions[at + 5];
      const x2 = positions[at + 6];
      const y2 = positions[at + 7];
      const z2 = positions[at + 8];
      const ua = x0 * ax + z0 * az + ox;
      const va = x0 * bx + y0 * by + z0 * bz + oy;
      const da = x0 * cx + y0 * cy + z0 * cz + oz;
      const ub = x1 * ax + z1 * az + ox;
      const vb = x1 * bx + y1 * by + z1 * bz + oy;
      const db = x1 * cx + y1 * cy + z1 * cz + oz;
      const uc = x2 * ax + z2 * az + ox;
      const vc = x2 * bx + y2 * by + z2 * bz + oy;
      const dc = x2 * cx + y2 * cy + z2 * cz + oz;
      const area = (ub - ua) * (vc - va) - (vb - va) * (uc - ua);
      if (area < 1e-6 && area > -1e-6) continue;
      if (!spans.fill(ua, va, ub, vb, uc, vc)) continue;
      const right = ((db - da) * (vc - va) - (dc - da) * (vb - va)) / area;
      const down = ((dc - da) * (ub - ua) - (db - da) * (uc - ua)) / area;
      const most = Math.max(da, db, dc);
      for (let row = spans.top; row < spans.bottom; row += 1) {
        const end = row * size + hi[row];
        let depth = da + (row + 0.5 - va) * down + (lo[row] + 0.5 - ua) * right;
        for (let pixel = row * size + lo[row]; pixel < end; pixel += 1, depth += right) {
          const near = depth > most ? most : depth;
          if (near > map[pixel]) map[pixel] = near;
        }
      }
    }
  }

  /** Whether each place on the floor sees this light. */
  private cover(light: number): void {
    const { floor, size } = this;
    const cover = this.covered[light] ??= new Uint8Array(FLOOR * FLOOR);
    const map = this.maps[light];
    const { x, y, z, reach } = this.floorAt;
    const place = this.places.subarray(light * PLACE, (light + 1) * PLACE);
    const step = (2 * reach) / FLOOR;
    const [right, down] = [place[0] * step, place[4] * step];
    const [old, share] = [this.shares[light], onFloor(light, (place[9] / Math.hypot(place[8], place[9], place[10])) * place[12]) / this.upward];
    this.shares[light] = share;
    this.known += share - old;
    for (let row = 0; row < FLOOR; row += 1) {
      const [px, pz] = [x - reach + step / 2, z - reach + (row + 0.5) * step];
      let u = px * place[0] + pz * place[2] + place[3];
      let v = px * place[4] + y * place[5] + pz * place[6] + place[7];
      for (let at = row * FLOOR; at < (row + 1) * FLOOR; at += 1, u += right, v += down) {
        // All of the product is above the floor, so anything on the way hides the light.
        const hidden = u >= 0 && v >= 0 && u < size && v < size && map[(v | 0) * size + (u | 0)] > 0 ? 1 : 0;
        floor[at] += hidden * share - cover[at] * old;
        cover[at] = hidden;
      }
    }
  }
}
