/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The viewport drawn by IFClite's WebGPU renderer in the studio light. */

import { Renderer, type RenderOptions } from '@ifc-lite/renderer/core';
import { capOf } from './caps.js';
import { Effort } from './effort.js';
import { FOV, positionOf } from './orbit.js';
import { CAP_ID, FLOOR_ID, floorMeshes, GHOST_ID, partMesh, radiusOf } from './scene.js';
import type { StudioLight } from './studio.js';
import { GHOST, Viewport, type Project, type StageModel } from './viewport.js';

/** Frames drawn after the last change: the last one of a movement, and the one at rest. */
const SETTLE = 2;
const BACKGROUND: [number, number, number, number] = [0.0863, 0.0941, 0.102, 1];
const SUN: [number, number, number] = [-0.42, 0.76, 0.5];

export class Stage extends Viewport {
  private readonly effort = new Effort();

  private constructor(private readonly renderer: Renderer, private readonly light: StudioLight) { super(SETTLE); }

  static async create(canvas: HTMLCanvasElement, light: StudioLight): Promise<Stage> {
    const renderer = new Renderer(canvas, { rasterHdr: true });
    try {
      await renderer.init();
    } catch (error) {
      renderer.destroy();
      throw error;
    }
    // No temporal anti-aliasing: it shifts the picture by up to a pixel from frame to frame, which shows once the camera rests.
    renderer.setRasterResolveOptions({ toneMapping: 'none', temporalAA: false, reflections: true, exposureEv: 0 });
    renderer.setMaxPixelRatio(2);
    renderer.getCamera().setFOV(FOV);
    const stage = new Stage(renderer, light);
    renderer.onDeviceLost(() => stage.onLost?.());
    return stage;
  }

  protected override resized(): void {
    // syncDrawingBuffer() inside renderer.render() resizes the drawing buffer at DPR;
    // writing 1x CSS pixels here would ping-pong the WebGPU swapchain and flash a blank frame.
    if (this.size.width > 0 && this.size.height > 0) {
      this.renderer.getCamera().setAspect(this.size.width / this.size.height);
    }
  }
  protected override wantsFrame(): boolean { return this.renderer.consumeRenderRequest(); }
  protected override close(): void { this.renderer.destroy(); }

  private upload(model: StageModel): void {
    this.renderer.getScene().clear();
    this.renderer.addMeshes([
      ...floorMeshes(this.bounds),
      ...model.parts.map((part, index) => partMesh(part, model.finishOf(part), index + 1)),
      ...(model.ghost ?? []).map((part) => partMesh(part, GHOST, GHOST_ID)),
      ...this.caps(model),
    ]);
  }

  /** The renderer cuts the surfaces only. What is solid gets its face here, in its own colour but matt, as if sawn. */
  private caps(model: StageModel): ReturnType<typeof partMesh>[] {
    const depth = this.cutDepth(model);
    if (depth === undefined) return [];
    return model.parts.flatMap((part) => {
      const cap = capOf(part, depth);
      return cap ? [partMesh(cap, { ...model.finishOf(part), metallic: 0, roughness: 0.85 }, CAP_ID)] : [];
    });
  }

  /** Where the product is cut open, along the renderer's Z. */
  private cutDepth({ cut }: StageModel): number | undefined {
    const [front, back] = [this.bounds.max[2], this.bounds.min[2]];
    return cut ? front + (back - front) * cut : undefined;
  }

  protected override paint(model: StageModel, moving: boolean): Project {
    const { renderer, size } = this;
    this.effort.frame(moving, performance.now());
    if (this.stale) {
      this.stale = false;
      this.upload(model);
    }
    const camera = renderer.getCamera();
    const pose = this.orbit.current;
    camera.setLensShift(this.shift.x, this.shift.y);
    camera.setTarget(...pose.target);
    camera.setPosition(...positionOf(pose));
    renderer.render(this.options(model));
    return ([x, y, z]) => camera.projectToScreen({ x, y, z }, size.width, size.height);
  }

  private options(model: StageModel): RenderOptions {
    const radius = radiusOf(this.bounds);
    const depth = this.cutDepth(model);
    return {
      // `isInteracting` stays out: with it late frames drop the contact shading until the camera rests. See `Effort`.
      clearColor: BACKGROUND,
      environment: {
        ...this.light, sunDirection: SUN, sunColor: [1, 0.965, 0.91], sunIntensity: 0.42, sunSoftness: 0.12,
        ambientIntensity: 0.62, fillIntensity: 0.04, rimIntensity: 0.1, exposure: 0.92, skyEnabled: false,
      },
      sunShadows: { enabled: true, resolution: 2048, sunAngleDeg: 5 },
      visualEnhancement: {
        enabled: true, contactShading: { quality: this.effort.fine ? 'high' : 'low', intensity: 0.75, radius: Math.max(0.05, radius * 0.22) },
        separationLines: { enabled: false },
      },
      ...(depth === undefined ? {} : {
        sectionPlane: {
          axis: 'front' as const, position: 50, enabled: true, showGizmo: false,
          normal: [0, 0, 1] as [number, number, number], distance: depth,
        },
        sectionExcludedIds: new Set([FLOOR_ID, CAP_ID]),
      }),
    };
  }
}
