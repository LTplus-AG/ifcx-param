/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** How each finish of the gallery looks under the studio light. Colours are display-referred sRGB. */

import type { Vec3 } from '../engine/types.js';

export interface Finish {
  id: string;
  name: string;
  color: Vec3;
  opacity: number;
  metallic: number;
  roughness: number;
}

const finish = (id: string, name: string, color: Vec3, metallic: number, roughness: number, opacity = 1): Finish =>
  ({ id, name, color, opacity, metallic, roughness });

export const FINISHES = {
  ceramic: finish('ceramic', 'White ceramic', [0.93, 0.92, 0.895], 0, 0.16),
  chrome: finish('chrome', 'Polished chrome', [0.86, 0.87, 0.885], 1, 0.08),
  brass: finish('brass', 'Brushed brass', [0.87, 0.71, 0.42], 1, 0.26),
  bronze: finish('bronze', 'Dark bronze', [0.45, 0.34, 0.26], 1, 0.34),
  aluminium: finish('aluminium', 'Anodised aluminium', [0.76, 0.77, 0.78], 1, 0.36),
  steel: finish('steel', 'Mill steel', [0.47, 0.485, 0.51], 1, 0.42),
  galvanized: finish('galvanized', 'Galvanised steel', [0.69, 0.71, 0.73], 1, 0.46),
  weld: finish('weld', 'Weld metal', [0.52, 0.49, 0.46], 1, 0.5),
  anthracite: finish('anthracite', 'Anthracite coat', [0.215, 0.225, 0.24], 0.15, 0.42),
  paint: finish('paint', 'Powder coat', [0.66, 0.2, 0.15], 0, 0.38),
  walnut: finish('walnut', 'Oiled walnut', [0.44, 0.29, 0.19], 0, 0.48),
  oak: finish('oak', 'Natural oak', [0.74, 0.58, 0.4], 0, 0.52),
  glass: finish('glass', 'Clear glass', [0.76, 0.86, 0.86], 0, 0.04, 0.28),
  mirror: finish('mirror', 'Mirror', [0.86, 0.89, 0.9], 1, 0.03),
  water: finish('water', 'Water', [0.42, 0.62, 0.7], 0, 0.04, 0.45),
  rubber: finish('rubber', 'EPDM rubber', [0.12, 0.122, 0.13], 0, 0.72),
  concrete: finish('concrete', 'Concrete', [0.6, 0.595, 0.58], 0, 0.82),
  plaster: finish('plaster', 'Plaster', [0.86, 0.85, 0.83], 0, 0.85),
  tile: finish('tile', 'Glazed tile', [0.62, 0.7, 0.68], 0, 0.2),
} as const satisfies Record<string, Finish>;

export type FinishId = keyof typeof FINISHES;

export function finishOf(id: string | undefined): Finish {
  return id !== undefined && Object.hasOwn(FINISHES, id) ? FINISHES[id as FinishId] : FINISHES.aluminium;
}

/** The finishes that make sense in place of a product's own, which comes first: a visitor swaps metal for metal, not for glass. */
const FAMILIES: readonly (readonly FinishId[])[] = [
  ['chrome', 'brass', 'bronze', 'aluminium', 'anthracite'],
  ['steel', 'galvanized', 'anthracite', 'paint'],
  ['walnut', 'oak', 'anthracite'],
  ['ceramic', 'concrete', 'anthracite'],
];

export function alternatives(own: Finish): readonly Finish[] {
  const family = FAMILIES.find((members) => members.some((member) => member === own.id)) ?? [];
  return [own, ...family.filter((member) => member !== own.id).map((member) => FINISHES[member])];
}

/** The finish of each material input. */
export type Looks = Readonly<Record<string, Finish>>;
