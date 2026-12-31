/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The picture that stands where the live product will, until it does. */

import type { Insets } from './viewport.js';

/** How much of a poster's square the sphere around the product fills. */
export const POSTER_FILL = 0.7;

/**
 * The place of a poster on a stage, in units of the stage itself, so that it is right before any script measures one.
 * The stage frames a product by the sphere around it, in the free part of the canvas; so does the poster.
 */
export function posterStyle({ left, right, top, bottom }: Insets, fill: number): { left: string; top: string; width: string } {
  const percent = (share: number) => `${+(share * 100).toFixed(3)}`;
  const scale = fill / POSTER_FILL;
  return {
    left: `${percent((1 + left - right) / 2)}%`,
    top: `${percent((1 + top - bottom) / 2)}%`,
    width: `min(${percent((1 - left - right) * scale)}cqw, ${percent((1 - top - bottom) * scale)}cqh)`,
  };
}
