/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The viewport for a browser without WebGPU: the same live product in the same light, drawn by the processor. While
 * something moves it draws one plain picture for each frame. At rest it adds up passes until edges and shadows are
 * smooth, and then it draws nothing more.
 */

import type { Vec3 } from '../engine/types.js';
import { drawFloor } from './drawing-floor.js';
import { Layer, mixed, type Place } from './drawing-layers.js';
import { Pace, Refinement } from './drawing-refine.js';
import { sharedLight } from './light.js';
import { positionOf } from './orbit.js';
import { drawSolid, projection, type Solid, type View } from './raster.js';
import { prepareLight, type Light } from './raster-light.js';
import { buildMesh, type Mesh } from './raster-mesh.js';
import { Occlusion } from './raster-occlusion.js';
import { glaze, shade } from './raster-shade.js';
import { ShadowMaps } from './raster-shadow.js';
import { develop } from './raster-tone.js';
import { lensOf, Visible } from './raster-visible.js';
import { GHOST, Viewport, type Project, type StageModel } from './viewport.js';

/** Milliseconds in one frame for shadows that are out of date, while something moves and at rest. */
const SHADOWS = { moving: 3, still: 14 };
/** Milliseconds of a pass at rest that the page would feel. */
const SLOW = 52;
const RETRIES = 3;
/** Milliseconds without a change after which the hand is taken to rest. */
const REST = 90;
/** Lights that take a new direction with each pass. */
const VARIED = 4;
/** Sharper than this is not seen once the passes are added up. */
const SHARPEST = 2;

export class Drawing extends Viewport {
  private readonly context: CanvasRenderingContext2D;
  private readonly floor = new Layer();
  private readonly quick = new Layer();
  private readonly fine = new Layer();
  private readonly blend = new Layer();
  private readonly pixels = new Visible();
  private readonly occlusion = new Occlusion();
  private readonly refinement = new Refinement();
  private readonly movingPace = new Pace(200_000, 14, 100_000, 480_000);
  private readonly stillPace = new Pace(540_000, 38, 160_000, 1_400_000);
  private light?: Light;
  private maps?: ShadowMaps;
  private mesh?: Mesh;
  private picture = new Float32Array(0);
  private sum = new Float32Array(0);
  /** The product whose shadows the maps hold. */
  private known = { parts: '', place: '' };
  /** Camera and size of the last frame. */
  private seen = '';
  private floorOf = '';
  private fineScale = 1;
  private retries = 0;
  private changedAt = 0;
  private closed = false;

  constructor(private readonly canvas: HTMLCanvasElement) {
    super(2);
    const context = canvas.getContext('2d');
    if (!context) throw new Error('This browser gives no canvas to draw on.');
    this.context = context;
    sharedLight().then((light) => {
      if (this.closed) return;
      this.light = prepareLight(light);
      this.stale = true;
      this.wake();
    }, (error: unknown) => console.warn('The product keeps its plain light:', error));
  }

  protected override close(): void {
    this.closed = true;
    [this.mesh, this.maps, this.light] = [undefined, undefined, undefined];
    [this.picture, this.sum] = [new Float32Array(0), new Float32Array(0)];
  }

  protected override wantsFrame(): boolean { return this.light !== undefined && this.model !== undefined && !this.refinement.done; }

  protected override paint(model: StageModel, moving: boolean): Project {
    const { width, height } = this.size;
    const pose = this.orbit.current;
    const camera = positionOf(pose);
    const [min, max] = [this.bounds.min[2], this.bounds.max[2]];
    const view: View = { camera, target: pose.target, shift: this.shift, width, height, ...(model.cut ? { front: max + (min - max) * model.cut } : {}) };
    const seen = JSON.stringify([view, devicePixelRatio]);
    const changed = moving || this.stale || seen !== this.seen;
    this.seen = seen;
    if (!this.light) { if (changed) this.plain(model, view); }
    else this.studio(model, view, this.light, changed);
    this.stale = false;
    const place = projection(view);
    return ([x, y, z]: Vec3) => {
      const at = place(x, y, z);
      return at ? { x: at[0], y: at[1] } : null;
    };
  }

  private studio(model: StageModel, view: View, light: Light, changed: boolean): void {
    const now = performance.now();
    if (this.stale || !this.mesh || !this.maps) this.load(model, view, light);
    const { mesh, maps, refinement } = this;
    if (!mesh || !maps) return;
    if (changed) { this.changedAt = now; this.retries = 0; refinement.restart(); }
    const resting = now - this.changedAt > REST;
    const waiting = !maps.complete;
    // A new product has no shadow to keep, so its first frame may take longer.
    if (waiting) maps.refresh(mesh, resting || maps.empty ? SHADOWS.still : SHADOWS.moving);
    if (changed || waiting) this.once(mesh, maps, view, now);
    else if (resting && !refinement.done) this.refine(mesh, maps, view);
    else return;
    this.present(refinement.share);
  }

  private load(model: StageModel, view: View, light: Light): void {
    const shapes = [
      ...model.parts.map((part) => ({ ...part, paint: model.finishOf(part) })),
      ...(model.ghost ?? []).map((part) => ({ ...part, paint: GHOST, ghost: true })),
    ];
    this.mesh = buildMesh(shapes, light, view.front);
    this.maps ??= new ShadowMaps(light.lights, Math.min(view.width, view.height) > 600 ? 512 : 384);
    const [parts, place] = [model.parts.map(({ name }) => name).join(), JSON.stringify(this.bounds)];
    // A drag keeps the parts and a construction step the place. Another product has neither.
    this.maps.invalidate(this.bounds, parts === this.known.parts || place === this.known.place);
    this.known = { parts, place };
  }

  /** The view at another number of pixels. The sizes may have a fraction, so that both pictures lie exactly on one another. */
  private scaled(view: View, scale: number): View { return { ...view, width: view.width * scale, height: view.height * scale }; }

  /** The scale that gives the product a number of pixels, by the part of the canvas it covered last. */
  private scaleFor(pixels: number): number {
    const { place: { width, height } } = this.quick;
    const area = width * height || this.size.width * this.size.height * 0.3;
    return Math.min(SHARPEST, devicePixelRatio, Math.sqrt(pixels / area));
  }

  /** @param start When this frame began. */
  private once(mesh: Mesh, maps: ShadowMaps, view: View, start: number): void {
    const scale = this.scaleFor(this.movingPace.pixels);
    const small = this.scaled(view, scale);
    this.pixels.draw(mesh, small, lensOf(small));
    const shaded = performance.now();
    this.occlusion.measure(mesh, this.pixels, maps);
    this.expose(mesh);
    const { region } = this.pixels;
    this.quick.write(region, scale, (pixels) => develop(this.picture, 1, region.width, region.height, pixels));
    this.movingPace.took(shaded - start, performance.now() - shaded, region.width * region.height);
    this.ground(maps, view, 0.3);
  }

  private refine(mesh: Mesh, maps: ShadowMaps, view: View): void {
    const start = performance.now();
    const pass = this.refinement.next();
    if (!pass) return;
    if (pass.index === 0) this.fineScale = this.scaleFor(this.stillPace.pixels);
    const scale = this.fineScale;
    const large = this.scaled(view, scale);
    // The first pass fixes the region, with a border for the offsets of the others.
    this.pixels.draw(mesh, large, lensOf(large, pass.x, pass.y), pass.index ? this.fine.region : undefined);
    const { region } = this.pixels;
    const length = region.width * region.height * 4;
    maps.vary(mesh, VARIED);
    const shaded = performance.now();
    this.occlusion.measure(mesh, this.pixels, maps, pass.index);
    this.expose(mesh);
    if (pass.index === 0) {
      if (this.sum.length < length) this.sum = new Float32Array(length);
      this.sum.fill(0, 0, length);
      this.ground(maps, view, 0.6);
    }
    const { sum, picture } = this;
    for (let at = 0; at < length; at += 1) sum[at] += picture[at];
    this.fine.write(region, scale, (pixels) => develop(sum, pass.index + 1, region.width, region.height, pixels));
    const end = performance.now();
    this.stillPace.took(shaded - start, end - shaded, region.width * region.height);
    // The number of pixels holds for all passes of a picture. Too slow, it starts again with fewer, but not for ever.
    if (pass.index === 1 && end - start > SLOW && this.retries < RETRIES) {
      this.retries += 1;
      this.refinement.restart();
    }
  }

  private expose(mesh: Mesh): void {
    const { pixels, occlusion } = this;
    const length = pixels.region.width * pixels.region.height * 4;
    if (this.picture.length < length) this.picture = new Float32Array(length);
    shade(mesh, pixels, occlusion.light, this.picture);
    glaze(mesh, pixels, this.picture);
  }

  private ground(maps: ShadowMaps, view: View, scale: number): void {
    const key = `${this.seen} ${maps.version} ${scale}`;
    if (key === this.floorOf) return;
    this.floorOf = key;
    const part = this.scaled(view, scale);
    const [width, height] = [Math.ceil(part.width), Math.ceil(part.height)];
    this.floor.write({ x: 0, y: 0, width, height }, scale, (pixels) => drawFloor(maps, lensOf(part), width, height, pixels));
  }

  /** Before the studio light has come: the plain shading, without a floor. */
  private plain(model: StageModel, view: View): void {
    const scale = Math.min(1, Math.sqrt(900_000 / (view.width * view.height)));
    const [width, height] = [Math.ceil(view.width * scale), Math.ceil(view.height * scale)];
    const small = { ...this.scaled(view, scale), width, height };
    const solids: Solid[] = [...model.parts.map((part) => ({ ...part, paint: model.finishOf(part) })), ...(model.ghost ?? []).map((part) => ({ ...part, paint: GHOST }))];
    // What light passes through comes last.
    solids.sort((a, b) => b.paint.opacity - a.paint.opacity);
    const depth = new Float32Array(width * height);
    this.quick.write({ x: 0, y: 0, width, height }, scale, (pixels) => { for (const solid of solids) drawSolid(solid, small, { pixels, depth }); });
    this.present(0);
  }

  private present(share: number): void {
    const { canvas, context, floor, quick, fine } = this;
    const ratio = Math.min(SHARPEST, devicePixelRatio);
    const [width, height] = [Math.round(this.size.width * ratio), Math.round(this.size.height * ratio)];
    if (canvas.width !== width || canvas.height !== height) Object.assign(canvas, { width, height });
    context.clearRect(0, 0, width, height);
    context.imageSmoothingQuality = 'high';
    const across = (layer: Layer) => {
      const { x, y, width: w, height: h }: Place = layer.place;
      if (w > 0 && h > 0) context.drawImage(layer.canvas, x * ratio, y * ratio, w * ratio, h * ratio);
    };
    across(floor);
    if (share <= 0) across(quick);
    else if (share >= 1) across(fine);
    else across(mixed(this.blend, quick, fine, share, ratio));
  }
}
