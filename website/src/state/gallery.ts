/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The models the page opens with: `public/gallery`, baked by the native build of the same kernel. */

import type { Bounds, StoredValue, Vec3 } from '../engine/types.js';
import { fetched } from './fetched.js';
import { FINISHES, finishOf, type Finish } from '../stage/finishes.js';
import { currentValue, sameValue, type Materials, type ProductState } from './product.js';

export interface GalleryPreset {
  id: string;
  label: string;
  /** What it does, in words: `Try flexing Width 900 → 1600 mm`. */
  try: string;
  values: Readonly<Record<string, StoredValue>>;
  stats?: { outputDigests?: Readonly<Record<string, string>> };
}

export interface GalleryModel {
  slug: string;
  title: string;
  tagline: string;
  description: string;
  category: string;
  source: string;
  definitionId?: string;
  /** `ref` is the material that the baked occurrence names. A digest covers it. */
  materials: readonly { input: string; child: string; name: string; finish: string; color: Vec3; opacity: number; ref: string }[];
  /** From the product to the camera, Z up. */
  camera?: { direction: Vec3 };
  presets: readonly GalleryPreset[];
  /** Values that a check of the definition refuses. */
  breaks?: readonly (GalleryPreset & { check: string })[];
  occurrence?: { class: string };
  stats: { outputDigests?: Readonly<Record<string, string>>; bounds: Bounds };
}

export interface Gallery { schema: string; evaluator: string; models: readonly GalleryModel[] }

const SCHEMA = 'ifcx-param-gallery/1';
/** The product of an address that names none. Its poster can stand before the gallery has loaded. */
export const FIRST = 'washbasin-station';

export async function loadGallery(): Promise<Gallery> {
  const gallery = await (await fetched('gallery/gallery.json')).json() as Gallery;
  if (gallery.schema !== SCHEMA || gallery.models.length === 0) throw new Error('The gallery is not one this page reads');
  return gallery;
}

const texts = new Map<string, Promise<string>>();
export function loadSource(path: string): Promise<string> {
  let text = texts.get(path);
  if (!text) texts.set(path, text = fetched(path).then((response) => response.text()));
  return text;
}

/** Glass that lets nothing through is a mirror, and its colour is what it reflects. */
const lookOf = ({ finish, name, color, opacity }: GalleryModel['materials'][number]): Finish =>
  (finish === 'glass' && opacity === 1 ? { ...FINISHES.mirror, name } : { ...finishOf(finish), name, color, opacity });

/** The gallery names and colours each material. How it takes the light is the page's. */
export const materialsOf = (model: GalleryModel): Materials => ({
  finishes: Object.fromEntries(model.materials.map((material) => [material.input, lookOf(material)])),
  refs: Object.fromEntries(model.materials.map(({ input, ref }) => [input, ref])),
});

/** The gallery file writes `Try flexing Width 900 → 1600 mm` for its other readers. */
export const changeOf = ({ try: text }: GalleryPreset): string => text.replace(/^Try flexing /, '');

/** Whether the product has exactly the values of a preset, and the defaults for all others. */
export const holds = (state: ProductState, { values }: Pick<GalleryPreset, 'values'>): boolean => state.definition?.inputs.every((input) => (
  input.kind === 'reference' || sameValue(currentValue(state, input.id), values[input.id] ?? input.fallback))) ?? false;
