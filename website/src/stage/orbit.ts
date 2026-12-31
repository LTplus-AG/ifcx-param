/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * A turntable camera: angles and a distance around a target. The hand turns it, a product that grows moves its framing,
 * and a new product is arrived at. Each has its own pace, and none of them ever jumps in speed.
 */

import type { Vec3 } from '../engine/types.js';

export interface Pose { azimuth: number; elevation: number; distance: number; target: Vec3 }

/** How stiffly the angles follow the hand, and the framing the product. Per second. */
const HAND = 26;
const FRAME = 8.5;
const SETTLED = 1e-4;
/** An arrival starts a little to the side, higher and further away, and comes to rest at the product. */
const ARRIVAL = { seconds: 1.5, azimuth: 0.52, elevation: 0.1, distance: 1.14 };
/** The camera rests above the middle of what it frames, and so above the floor: from below, the floor is a black disc in front of the product. */
export const LOWEST = 0.1;
const HIGHEST = 1.45;
/** How far above the floor the camera stays while a product that was lifted takes the floor up with it, as a share of its distance. */
const CLEAR = 0.02;
export const FOV = (24 * Math.PI) / 180;

/** `direction` points from the target to the camera, Y up. */
export function anglesOf([x, y, z]: Vec3): Pick<Pose, 'azimuth' | 'elevation'> {
  const length = Math.hypot(x, y, z) || 1;
  return { azimuth: Math.atan2(x, z), elevation: Math.asin(y / length) };
}

export function positionOf({ azimuth, elevation, distance, target }: Pose): Vec3 {
  const flat = Math.cos(elevation) * distance;
  return [target[0] + Math.sin(azimuth) * flat, target[1] + Math.sin(elevation) * distance, target[2] + Math.cos(azimuth) * flat];
}

type Channels = [azimuth: number, elevation: number, distance: number, x: number, y: number, z: number];
const channelsOf = ({ azimuth, elevation, distance, target }: Pose): Channels => [azimuth, elevation, distance, ...target];
const poseOf = ([azimuth, elevation, distance, x, y, z]: Channels): Pose => ({ azimuth, elevation, distance, target: [x, y, z] });
const STIFFNESS: Channels = [HAND, HAND, FRAME, FRAME, FRAME, FRAME];
const each = (get: (index: number) => number): Channels => [get(0), get(1), get(2), get(3), get(4), get(5)];
const upright = (elevation: number) => Math.min(HIGHEST, Math.max(LOWEST, elevation));
const settle = (t: number) => 1 - (1 - t) ** 4;

export class Orbit {
  current: Pose = { azimuth: 0.6, elevation: 0.3, distance: 4, target: [0, 0, 0] };
  goal: Pose = this.current;
  /** Without motion the camera is always where it should be. */
  still = false;
  /** The height of the floor. The camera is never below it, not even on its way. */
  floor = -Infinity;
  private speed: Channels = [0, 0, 0, 0, 0, 0];
  private arrival?: { from: Pose; seconds: number };
  private limits = { near: 0.5, far: 20 };
  /** The angles the product was framed from. */
  private front: Pick<Pose, 'azimuth' | 'elevation'> = this.current;

  /** Go to a pose: at once, or as an arrival. */
  to(asked: Pose, now = false): void {
    const pose = { ...asked, elevation: upright(asked.elevation) };
    this.goal = pose;
    this.front = pose;
    this.limits = { near: pose.distance * 0.35, far: pose.distance * 2.4 };
    this.speed = [0, 0, 0, 0, 0, 0];
    this.arrival = undefined;
    if (now || this.still) { this.current = pose; return; }
    const from = {
      ...pose, azimuth: pose.azimuth - ARRIVAL.azimuth, elevation: upright(pose.elevation + ARRIVAL.elevation), distance: pose.distance * ARRIVAL.distance,
    };
    this.arrival = { from, seconds: 0 };
    this.current = from;
  }

  /** Follow a product that grew, without taking the view from the visitor. */
  follow(target: Vec3, distance: number): void {
    const zoom = this.goal.distance / (this.limits.near / 0.35);
    this.limits = { near: distance * 0.35, far: distance * 2.4 };
    this.goal = { ...this.goal, target, distance: distance * zoom };
  }

  drag(dx: number, dy: number): void {
    this.take();
    this.goal = { ...this.goal, azimuth: this.goal.azimuth - dx * 0.0062, elevation: upright(this.goal.elevation + dy * 0.0055) };
  }

  /** A hand on a product that still turns stops it there. An arrival goes on until the hand moves. */
  hold(): void {
    if (this.arrival || this.current === this.goal) return;
    const { azimuth, elevation } = this.current;
    this.goal = { ...this.goal, azimuth, elevation };
    this.speed = [0, 0, ...this.speed.slice(2)] as Channels;
  }

  /** Back to the view the product was framed from, the short way round. */
  home(): void {
    const turns = Math.round((this.current.azimuth - this.front.azimuth) / (2 * Math.PI));
    this.goal = { ...this.goal, azimuth: this.front.azimuth + turns * 2 * Math.PI, elevation: this.front.elevation, distance: this.limits.near / 0.35 };
    this.speed = [0, 0, 0, 0, 0, 0];
    this.arrival = this.still ? undefined : { from: this.current, seconds: 0 };
  }

  /** Let go while moving: pixels per second, which run out within the next moment. */
  release(vx: number, vy: number): void {
    const cap = (speed: number) => Math.min(900, Math.max(-900, speed)) * 0.16;
    if (!this.still) this.drag(cap(vx), cap(vy) * 0.6);
  }

  zoom(factor: number): void {
    this.take();
    const distance = Math.min(this.limits.far, Math.max(this.limits.near, this.goal.distance * factor));
    this.goal = { ...this.goal, distance };
  }

  /** The hand takes over from an arrival, from where the camera is. */
  private take(): void {
    if (!this.arrival) return;
    this.arrival = undefined;
    const { azimuth, elevation } = this.current;
    this.goal = { ...this.goal, azimuth, elevation };
  }

  /** Moves one frame on; false once at rest. */
  step(seconds: number): boolean {
    const moved = this.advance(seconds);
    const { target: [x, y, z], distance } = this.current;
    const short = this.floor + distance * CLEAR - positionOf(this.current)[1];
    if (short > 0) this.current = { ...this.current, target: [x, y + short, z] };
    return moved;
  }

  private advance(seconds: number): boolean {
    const time = Math.min(0.1, Math.max(0, seconds));
    const goal = channelsOf(this.goal);
    const from = channelsOf(this.current);
    if (this.still) {
      const moved = this.current !== this.goal;
      this.current = this.goal;
      return moved;
    }
    if (this.arrival) {
      this.arrival.seconds += time;
      const share = this.arrival.seconds / ARRIVAL.seconds;
      if (share >= 1) { this.arrival = undefined; this.current = this.goal; return true; }
      const start = channelsOf(this.arrival.from);
      // A product that changes size meanwhile moves the goal, and the arrival ends there.
      this.current = poseOf(each((index) => start[index] + (goal[index] - start[index]) * settle(share)));
      return true;
    }
    // A critically damped spring: it keeps its speed when the goal moves, and never overshoots.
    const next = each((index) => {
      const rate = STIFFNESS[index];
      const away = from[index] - goal[index];
      const pull = (this.speed[index] + rate * away) * time;
      const decay = Math.exp(-rate * time);
      this.speed[index] = (this.speed[index] - rate * pull) * decay;
      return goal[index] + (away + pull) * decay;
    });
    const left = next.reduce((sum, value, index) => sum + Math.abs(value - goal[index]) / (index < 2 ? 1 : this.goal.distance), 0);
    const pace = this.speed.reduce((sum, value, index) => sum + Math.abs(value) / (index < 2 ? 1 : this.goal.distance), 0);
    if (left < SETTLED && pace < SETTLED * 20) {
      const moved = this.current !== this.goal;
      this.current = this.goal;
      this.speed = [0, 0, 0, 0, 0, 0];
      return moved;
    }
    this.current = poseOf(next);
    return true;
  }
}

/** The distance from which a sphere fills `fill` of the shorter side of the free part of the canvas. */
export function fitDistance(radius: number, aspect: number, fill: number): number {
  const half = Math.min(1, aspect) * Math.tan(FOV / 2) * fill;
  return radius / Math.sin(Math.atan(half));
}
