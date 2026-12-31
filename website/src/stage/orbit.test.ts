/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { describe, expect, it } from 'vitest';
import { anglesOf, LOWEST, Orbit, positionOf, type Pose } from './orbit.js';

const FRAME = 1 / 60;
const POSE: Pose = { azimuth: 0.5, elevation: 0.3, distance: 4, target: [0, 1, 0] };
const rest = (orbit: Orbit): number => {
  let frames = 0;
  while (orbit.step(FRAME)) { frames += 1; if (frames > 600) throw new Error('The camera never rests'); }
  return frames;
};

describe('the camera', () => {
  it('looks from the direction it was given', () => {
    const { azimuth, elevation } = anglesOf([1, 1, 1]);
    const [x, y, z] = positionOf({ azimuth, elevation, distance: Math.sqrt(3), target: [0, 0, 0] });
    expect([x, y, z].map((value) => value.toFixed(6))).toEqual(['1.000000', '1.000000', '1.000000']);
  });

  it('arrives at a new product and rests exactly there', () => {
    const orbit = new Orbit();
    orbit.to(POSE);
    expect(orbit.current.distance).toBeGreaterThan(POSE.distance);
    const frames = rest(orbit);
    expect(orbit.current).toEqual(POSE);
    expect(frames).toBeLessThan(110);
  });

  it('never overshoots when the product grows, and never jumps in speed', () => {
    const orbit = new Orbit();
    orbit.to(POSE, true);
    let [last, pace] = [4, 0];
    for (let frame = 0; frame < 120; frame += 1) {
      if (frame % 3 === 0 && frame < 30) orbit.follow([0, 1 + frame / 30, 0], 4 + frame / 10);
      orbit.step(FRAME);
      const { distance } = orbit.current;
      expect(distance).toBeGreaterThanOrEqual(last - 1e-9);
      expect(distance).toBeLessThanOrEqual(orbit.goal.distance + 1e-9);
      expect(Math.abs(distance - last - pace)).toBeLessThan(0.03);
      [pace, last] = [distance - last, distance];
    }
  });

  it('gives an arrival to the hand from where it is', () => {
    const orbit = new Orbit();
    orbit.to(POSE);
    for (let frame = 0; frame < 6; frame += 1) orbit.step(FRAME);
    const { azimuth } = orbit.current;
    orbit.drag(0, 0);
    rest(orbit);
    expect(orbit.current.azimuth).toBeCloseTo(azimuth, 6);
    expect(orbit.current.distance).toBeCloseTo(POSE.distance, 6);
  });

  it('stops where a hand is laid on it, and not before the hand moves during an arrival', () => {
    const orbit = new Orbit();
    orbit.to(POSE, true);
    orbit.drag(200, 0);
    orbit.release(900, 0);
    for (let frame = 0; frame < 4; frame += 1) orbit.step(FRAME);
    const { azimuth, elevation } = orbit.current;
    orbit.hold();
    rest(orbit);
    expect(orbit.current.azimuth).toBeCloseTo(azimuth, 6);
    expect(orbit.current.elevation).toBeCloseTo(elevation, 6);
    orbit.hold();
    expect(orbit.step(FRAME)).toBe(false);
    orbit.to(POSE);
    orbit.step(FRAME);
    orbit.hold();
    rest(orbit);
    expect(orbit.current).toEqual(POSE);
  });

  it('goes back to its first view the short way round, at the size the product has now', () => {
    const orbit = new Orbit();
    orbit.to(POSE, true);
    // Once around and a little further.
    orbit.drag(-(2 * Math.PI + 0.4) / 0.0062, 60);
    orbit.zoom(0.5);
    rest(orbit);
    orbit.follow([0, 2, 0], 6);
    rest(orbit);
    const { azimuth } = orbit.current;
    orbit.home();
    orbit.step(FRAME);
    expect(Math.abs(orbit.current.azimuth - azimuth)).toBeLessThan(0.4);
    rest(orbit);
    expect(orbit.current.azimuth).toBeCloseTo(POSE.azimuth + 2 * Math.PI, 6);
    expect(orbit.current).toMatchObject({ elevation: POSE.elevation, target: [0, 2, 0] });
    expect(orbit.current.distance).toBeCloseTo(6, 6);
    orbit.still = true;
    orbit.drag(50, 0);
    orbit.home();
    orbit.step(FRAME);
    expect(orbit.current.azimuth).toBeCloseTo(POSE.azimuth + 2 * Math.PI, 6);
  });

  it('never goes below the floor, whatever the hand, the zoom or the product does', () => {
    // The floor is at 0, and the target is the middle of a product that stands on it.
    const above = (orbit: Orbit) => expect(positionOf(orbit.current)[1]).toBeGreaterThan(orbit.current.target[1]);
    const orbit = new Orbit();
    orbit.to(POSE, true);
    const moves = [() => orbit.drag(0, -5000), () => orbit.release(0, -9000), () => orbit.zoom(10), () => orbit.follow([0, 0.2, 0], 9), () => orbit.zoom(0.01), () => orbit.home(), () => orbit.drag(0, -5000)];
    for (const move of moves) {
      move();
      for (let frame = 0; frame < 120; frame += 1) { orbit.step(FRAME); above(orbit); }
    }
    expect(orbit.current.elevation).toBeCloseTo(LOWEST, 6);
    orbit.to({ ...POSE, elevation: -0.5 }, true);
    above(orbit);
    orbit.home();
    rest(orbit);
    above(orbit);
  });

  it('goes up at once with a floor that rises past it, and comes to rest where the product is', () => {
    const orbit = new Orbit();
    orbit.floor = 0;
    orbit.to(POSE, true);
    orbit.drag(0, -5000);
    orbit.zoom(0.01);
    rest(orbit);
    expect(positionOf(orbit.current)[1]).toBeLessThan(5);
    orbit.floor = 5;
    orbit.follow([0, 6, 0], 4);
    for (let frame = 0; frame < 120; frame += 1) {
      orbit.step(FRAME);
      expect(positionOf(orbit.current)[1]).toBeGreaterThan(5);
    }
    rest(orbit);
    expect(orbit.current).toEqual(orbit.goal);
    expect(orbit.current.target).toEqual([0, 6, 0]);
  });

  it('is where it should be at once without motion', () => {
    const orbit = new Orbit();
    orbit.still = true;
    orbit.to(POSE);
    expect(orbit.current).toEqual(POSE);
    orbit.release(800, 0);
    expect(orbit.step(FRAME)).toBe(false);
    orbit.drag(10, 0);
    orbit.step(FRAME);
    expect(orbit.current).toEqual(orbit.goal);
  });
});
