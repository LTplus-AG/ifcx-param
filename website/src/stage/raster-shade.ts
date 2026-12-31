/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * The colour of each pixel in the studio light, by the same formulas as the renderer's surfaces: diffuse light from the
 * whole room, a reflection of the softboxes that gets stronger at grazing angles, and glass that is tinted, reflects
 * and shows what stands behind it.
 */

import type { Material, Mesh } from './raster-mesh.js';
import type { Reflections } from './raster-light.js';
import type { Visible } from './raster-visible.js';

/** Brighter than this looks the same on any screen. Held there with its hue, the edge of a highlight stays smooth in the mean of the passes. */
const BRIGHTEST = 1.7;
const ANGLES = 256;
/** The renderer lets translucent bodies through a little more than their opacity says. */
const BODY = 0.7;

const responses = new Map<number, Float32Array>();
/** How much a surface reflects for each angle of view: a factor for its own colour and a white part (Karis 2014). */
function responseOf(roughness: number): Float32Array {
  const known = responses.get(roughness);
  if (known) return known;
  const table = new Float32Array((ANGLES + 1) * 2);
  const r = Math.max(0.045, roughness);
  const [x, y, z, w] = [1 - r, 0.0425 - 0.0275 * r, 1.04 - 0.572 * r, 0.022 * r - 0.04];
  for (let index = 0; index <= ANGLES; index += 1) {
    const edge = Math.min(x * x, 2 ** ((-9.28 * index) / ANGLES)) * x + y;
    table[index * 2] = -1.04 * edge + z;
    table[index * 2 + 1] = 1.04 * edge + w;
  }
  responses.set(roughness, table);
  return table;
}

/** What a reflection shows, red, green and blue, from a direction of any length. */
export function reflected({ size, rgb }: Reflections, x: number, y: number, z: number, out: Float32Array): void {
  const length = (x < 0 ? -x : x) + (y < 0 ? -y : y) + (z < 0 ? -z : z);
  let u = x / length;
  let v = z / length;
  if (y < 0) {
    const across = (1 - (v < 0 ? -v : v)) * (u < 0 ? -1 : 1);
    v = (1 - (u < 0 ? -u : u)) * (v < 0 ? -1 : 1);
    u = across;
  }
  const most = size - 1.001;
  let column = ((u + 1) * size) / 2 - 0.5;
  let row = ((v + 1) * size) / 2 - 0.5;
  column = column < 0 ? 0 : column > most ? most : column;
  row = row < 0 ? 0 : row > most ? most : row;
  const left = column | 0;
  const top = row | 0;
  const fx = column - left;
  const fy = row - top;
  const at = (top * size + left) * 3;
  const below = at + size * 3;
  const a = (1 - fx) * (1 - fy);
  const b = fx * (1 - fy);
  const c = (1 - fx) * fy;
  const d = fx * fy;
  out[0] = rgb[at] * a + rgb[at + 3] * b + rgb[below] * c + rgb[below + 3] * d;
  out[1] = rgb[at + 1] * a + rgb[at + 4] * b + rgb[below + 1] * c + rgb[below + 4] * d;
  out[2] = rgb[at + 2] * a + rgb[at + 5] * b + rgb[below + 2] * c + rgb[below + 5] * d;
}

/** How far the dark of a corner reaches into a reflection: a polished surface shows the room even there. */
const reach = ({ roughness, metallic }: Material) => Math.min(1, 0.25 + roughness * 1.6) * (metallic > 0.5 ? 0.9 : 0.7);

const room = new Float32Array(3);

export function shade(mesh: Mesh, visible: Visible, light: Float32Array, picture: Float32Array): void {
  const { shown, near, planes, region: { width, height, x: left, y: top }, lens: { eye, ahead, right, down, centreX, centreY, scale } } = visible;
  const { normals, lit, material, materials } = mesh;
  const rx = right[0] / scale;
  const rz = right[2] / scale;
  const sections = new Map<number, readonly number[]>();
  let last = -1;
  let one = materials[0];
  let response = responseOf(0.5);
  let gloom = 1;
  for (let row = 0; row < height; row += 1) {
    const v = (top + row + 0.5 - centreY) / scale;
    const u = left + 0.5 - centreX;
    const startX = ahead[0] + v * down[0] + u * rx;
    const wy = ahead[1] + v * down[1];
    const startZ = ahead[2] + v * down[2] + u * rz;
    for (let column = 0; column < width; column += 1) {
      const pixel = row * width + column;
      const at = pixel * 4;
      const triangle = shown[pixel] - 1;
      if (triangle === -1) { picture[at] = 0; picture[at + 1] = 0; picture[at + 2] = 0; picture[at + 3] = 0; continue; }
      const wx = startX + column * rx;
      const wz = startZ + column * rz;
      picture[at + 3] = 1;
      if (triangle < -1) {
        const part = -2 - triangle;
        let face = sections.get(part);
        if (!face) sections.set(part, face = sectionColour(materials[part], mesh));
        const depth = 1 / near[pixel];
        const line = hatch(((eye[0] + wx * depth + eye[1] + wy * depth) * LINES) / mesh.radius, (1.4 * depth * LINES) / (scale * mesh.radius));
        picture[at] = face[0] * line;
        picture[at + 1] = face[1] * line;
        picture[at + 2] = face[2] * line;
        continue;
      }
      if (material[triangle] !== last) {
        last = material[triangle];
        one = materials[last];
        response = responseOf(one.roughness);
        gloom = reach(one);
      }
      const plane = triangle * 9;
      const cx = column + 0.5;
      const cy = row + 0.5;
      const depth = 1 / near[pixel];
      const b = (planes[plane + 3] * cx + planes[plane + 4] * cy + planes[plane + 5]) * depth;
      const c = (planes[plane + 6] * cx + planes[plane + 7] * cy + planes[plane + 8]) * depth;
      const a = 1 - b - c;
      const nx = normals[plane] * a + normals[plane + 3] * b + normals[plane + 6] * c;
      const ny = normals[plane + 1] * a + normals[plane + 4] * b + normals[plane + 7] * c;
      const nz = normals[plane + 2] * a + normals[plane + 5] * b + normals[plane + 8] * c;
      const square = nx * nx + ny * ny + nz * nz;
      const toward = -(wx * nx + wy * ny + wz * nz);
      const cosine = toward / Math.sqrt(square * (wx * wx + wy * wy + wz * wz));
      const twice = (2 * toward) / square;
      reflected(one.reflections, wx + twice * nx, wy + twice * ny, wz + twice * nz, room);
      const angle = (cosine <= 0 ? 0 : cosine >= 1 ? ANGLES : (cosine * ANGLES + 0.5) | 0) * 2;
      const own = response[angle];
      const white = response[angle + 1];
      const share = light[pixel];
      const shine = 1 + (share - 1) * gloom;
      const body = (1 - one.metallic) * share;
      const { albedo, base } = one;
      const red = base[0] * own + white;
      const green = base[1] * own + white;
      const blue = base[2] * own + white;
      const r = albedo[0] * (lit[plane] * a + lit[plane + 3] * b + lit[plane + 6] * c) * (1 - red) * body + room[0] * red * shine;
      const g = albedo[1] * (lit[plane + 1] * a + lit[plane + 4] * b + lit[plane + 7] * c) * (1 - green) * body + room[1] * green * shine;
      const h = albedo[2] * (lit[plane + 2] * a + lit[plane + 5] * b + lit[plane + 8] * c) * (1 - blue) * body + room[2] * blue * shine;
      const peak = r > g ? (r > h ? r : h) : (g > h ? g : h);
      const held = peak > BRIGHTEST ? BRIGHTEST / peak : 1;
      picture[at] = r * held;
      picture[at + 1] = g * held;
      picture[at + 2] = h * held;
    }
  }
}

/** A section is flat and matt, and paler than its material, so that it never looks like one of its surfaces. */
const sectionColour = ({ albedo }: Material, { frontLight }: Mesh): number[] => albedo.map((value, channel) => (0.035 + value * 0.8) * frontLight[channel]);

const LINES = 46;
const LINE = 0.16;
const linesUpTo = (at: number) => Math.floor(at) * LINE + Math.min(at - Math.floor(at), LINE);

/** Thin lines at 45 degrees, as a draughtsman marks cut material. In a coarse picture they fade to their mean and never break into dots. */
export function hatch(along: number, pixel: number): number {
  return 1 - (0.28 * (linesUpTo(along + pixel / 2) - linesUpTo(along - pixel / 2))) / pixel;
}

/** The light a body scatters itself, under its corners' weights. */
const scattered = new Float32Array(3);

/** Draws what light passes through over a shaded picture, the farthest first. */
export function glaze(mesh: Mesh, visible: Visible, picture: Float32Array): void {
  const { corners, spans, near, planes, region: { width, x: left, y: top }, lens: { ahead, right, down, centreX, centreY, scale } } = visible;
  const { normals, lit, material, materials, solid, count } = mesh;
  const order = Array.from({ length: count - solid }, (_, index) => solid + index);
  const depths = Float64Array.from(order, (triangle) => corners[triangle * 9 + 2] + corners[triangle * 9 + 5] + corners[triangle * 9 + 8]);
  // As on the stage, the far side of a pane adds its tint, but no reflection. All far sides come first: a thin pane has no other clear order.
  const away = order.map((triangle) => visible.away(triangle));
  order.sort((a, b) => Number(away[b - solid]) - Number(away[a - solid]) || depths[a - solid] - depths[b - solid]);
  for (const triangle of order) {
    const { albedo, base, opacity, roughness, reflections, ghost } = materials[material[triangle]];
    // A ghost is only its outside.
    if (!visible.open(triangle, !ghost)) continue;
    const response = responseOf(roughness);
    const inside = opacity * BODY;
    const back = away[triangle - solid];
    const plane = triangle * 9;
    for (let row = spans.top; row < spans.bottom; row += 1) {
      const v = (top + row + 0.5 - centreY) / scale;
      const cy = row + 0.5;
      for (let column = spans.lo[row]; column < spans.hi[row]; column += 1) {
        const pixel = row * width + column;
        const cx = column + 0.5;
        const pa = planes[plane] * cx + planes[plane + 1] * cy + planes[plane + 2];
        const pb = planes[plane + 3] * cx + planes[plane + 4] * cy + planes[plane + 5];
        const pc = planes[plane + 6] * cx + planes[plane + 7] * cy + planes[plane + 8];
        const nearness = pa + pb + pc;
        if (nearness <= near[pixel]) continue;
        const a = pa / nearness;
        const b = pb / nearness;
        const c = pc / nearness;
        const at = pixel * 4;
        scattered[0] = albedo[0] * (lit[plane] * a + lit[plane + 3] * b + lit[plane + 6] * c);
        scattered[1] = albedo[1] * (lit[plane + 1] * a + lit[plane + 4] * b + lit[plane + 7] * c);
        scattered[2] = albedo[2] * (lit[plane + 2] * a + lit[plane + 5] * b + lit[plane + 8] * c);
        if (back) {
          const through = 1 - inside;
          picture[at] = picture[at] * through + scattered[0] * inside;
          picture[at + 1] = picture[at + 1] * through + scattered[1] * inside;
          picture[at + 2] = picture[at + 2] * through + scattered[2] * inside;
          picture[at + 3] = 1 - (1 - picture[at + 3]) * through;
          continue;
        }
        const nx = normals[plane] * a + normals[plane + 3] * b + normals[plane + 6] * c;
        const ny = normals[plane + 1] * a + normals[plane + 4] * b + normals[plane + 7] * c;
        const nz = normals[plane + 2] * a + normals[plane + 5] * b + normals[plane + 8] * c;
        const u = (left + cx - centreX) / scale;
        const wx = ahead[0] + v * down[0] + u * right[0];
        const wy = ahead[1] + v * down[1];
        const wz = ahead[2] + v * down[2] + u * right[2];
        const square = nx * nx + ny * ny + nz * nz;
        const toward = -(wx * nx + wy * ny + wz * nz);
        const cosine = Math.max(0, Math.min(1, toward / Math.sqrt(square * (wx * wx + wy * wy + wz * wz))));
        const twice = (2 * toward) / square;
        reflected(reflections, wx + twice * nx, wy + twice * ny, wz + twice * nz, room);
        const angle = ((cosine * ANGLES + 0.5) | 0) * 2;
        const own = response[angle];
        const white = response[angle + 1];
        // A ghost shows its volume: its sides get denser where they turn away.
        const body = ghost ? opacity * (0.55 + 0.75 * (1 - cosine)) : inside;
        const through = (1 - body) * (1 - base[1] * own - white);
        for (let channel = 0; channel < 3; channel += 1) {
          const mirror = base[channel] * own + white;
          const added = scattered[channel] * (1 - mirror) * body + room[channel] * mirror;
          picture[at + channel] = picture[at + channel] * through + (added > BRIGHTEST ? BRIGHTEST : added);
        }
        // A bright reflection hides the page behind the glass as well.
        const peak = Math.min(1, Math.max(picture[at], picture[at + 1], picture[at + 2]));
        picture[at + 3] = Math.max(1 - (1 - picture[at + 3]) * through, peak);
      }
    }
  }
}
