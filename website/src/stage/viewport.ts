/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * What every live viewport does, whatever draws it: a product, a turntable camera that frames it in the free part of
 * the canvas, and frames only while something changes, so a page can hold several.
 */

import type { Bounds, PartMesh, Vec3 } from '../engine/types.js';
import type { Finish } from './finishes.js';
import { anglesOf, fitDistance, Orbit, positionOf } from './orbit.js';
import { boxOf, centreOf, radiusOf, sceneBounds } from './scene.js';

/** A cutter where it stands before it cuts. */
export const GHOST: Finish = { id: 'cutter', name: 'Cutter', color: [0.9, 0.66, 0.3], opacity: 0.34, metallic: 0, roughness: 0.6 };
/** The faces a cutter just made: brass, like everything the last change reached. */
export const CUT_FACE: Finish = { id: 'cut-face', name: 'New face', color: [0.86, 0.6, 0.24], opacity: 1, metallic: 0, roughness: 0.5 };

export interface StageModel {
  parts: readonly PartMesh[];
  finishOf(part: PartMesh): Finish;
  /** Z up, as the engine gives it. */
  bounds: Bounds;
  ghost?: readonly PartMesh[];
  /** What the camera frames, when it is not the whole product. The floor stays below the product. */
  focus?: readonly PartMesh[];
  /** Cut the product open across its depth, from 0 to 1. */
  cut?: number;
}

export type Project = (point: Vec3) => { x: number; y: number } | null;
export interface FrameInfo { project: Project; bounds: Bounds; /** What the camera frames. */ framed: Bounds; camera: Vec3; width: number; height: number }

/** What of the canvas is free: the parts that panels cover, as fractions of its width and height. */
export interface Insets { left: number; right: number; top: number; bottom: number }

/** How much of the free part of the canvas a product takes. */
export const DEFAULT_FILL = 0.8;

export abstract class Viewport {
  readonly orbit = new Orbit();
  onFrame?: (frame: FrameInfo) => void;
  /** A lost graphics device ends the stage; the page then says so. */
  onLost?: () => void;
  protected model?: StageModel;
  protected bounds: Bounds = { min: [0, 0, 0], max: [0, 0, 0] };
  protected size = { width: 0, height: 0 };
  /** Where the free part of the canvas has its centre, in clip space. */
  protected shift = { x: 0, y: 0 };
  /** Whether the meshes changed since the last frame. */
  protected stale = false;
  private framed: Bounds = this.bounds;
  private insets: Insets = { left: 0, right: 0, top: 0, bottom: 0 };
  private fill = DEFAULT_FILL;
  private frames = 0;
  private request = 0;
  private last = 0;
  private visible = true;

  /** @param settle Frames drawn after the last change. */
  protected constructor(private readonly settle: number) {}

  protected abstract paint(model: StageModel, moving: boolean): Project;
  protected abstract close(): void;
  protected resized(): void {}
  protected wantsFrame(): boolean { return false; }

  resize(width: number, height: number): void {
    if (width === this.size.width && height === this.size.height) return;
    this.size = { width, height };
    this.resized();
    this.refit();
  }

  setInsets(insets: Insets): void { this.insets = insets; this.refit(); }

  /** Without motion, the camera is where it should be at once. */
  setStill(still: boolean): void { this.orbit.still = still; }

  /** Show a product. A `view` moves the camera there; without one it keeps the visitor's angle and follows the size. */
  show(model: StageModel, view?: { direction: Vec3; now?: boolean; fill?: number }): void {
    const first = this.model === undefined;
    this.model = model;
    this.bounds = sceneBounds(model.bounds);
    this.framed = (model.focus && boxOf(model.focus)) ?? this.bounds;
    this.stale = true;
    this.orbit.floor = this.bounds.min[1];
    if (view) {
      this.fill = view.fill ?? DEFAULT_FILL;
      this.orbit.to({ ...anglesOf(view.direction), target: centreOf(this.framed), distance: this.distance() }, view.now || first);
    } else {
      this.orbit.follow(centreOf(this.framed), this.distance());
    }
    this.wake();
  }

  setVisible(visible: boolean): void {
    this.visible = visible;
    if (visible) {
      // A finished picture stays; one that was still getting better goes on.
      if (!this.request && (this.frames > 0 || this.stale || this.wantsFrame())) {
        this.last = performance.now();
        this.request = requestAnimationFrame(this.tick);
      }
    } else {
      cancelAnimationFrame(this.request);
      this.request = 0;
    }
  }

  wake(): void {
    this.frames = this.settle;
    if (!this.visible || this.request) return;
    this.last = performance.now();
    this.request = requestAnimationFrame(this.tick);
  }

  destroy(): void {
    cancelAnimationFrame(this.request);
    this.visible = false;
    this.close();
  }

  private distance(): number {
    const { left, right, top, bottom } = this.insets;
    const [width, height] = [this.size.width * (1 - left - right), this.size.height * (1 - top - bottom)];
    // A canvas without a size yet is framed once it has one.
    if (width <= 0 || height <= 0) return radiusOf(this.framed) * 5;
    // The field of view is that of the whole height, and the product has only the free part of it.
    return fitDistance(radiusOf(this.framed), width / height, this.fill * (1 - top - bottom));
  }

  private refit(): void {
    const { left, right, top, bottom } = this.insets;
    this.shift = { x: left - right, y: bottom - top };
    if (this.model) this.orbit.follow(centreOf(this.framed), this.distance());
    this.wake();
  }

  private readonly tick = (time: number): void => {
    this.request = 0;
    const moving = this.orbit.step((time - this.last) / 1000);
    this.last = time;
    if (moving) this.frames = this.settle;
    if (this.model && this.size.width > 0) {
      const project = this.paint(this.model, moving);
      this.onFrame?.({ project, bounds: this.bounds, framed: this.framed, camera: positionOf(this.orbit.current), ...this.size });
    }
    this.frames -= 1;
    // Whoever got this frame may have asked for the next one already.
    if (this.visible && !this.request && (this.frames > 0 || this.wantsFrame())) this.request = requestAnimationFrame(this.tick);
  };
}
