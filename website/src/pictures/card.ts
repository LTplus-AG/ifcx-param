/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** The image of a shared link: the product with its real sizes, and one sentence. */

import { AXES, dimensionAt } from '../stage/dimensions.js';
import type { FrameInfo } from '../stage/viewport.js';

export const CARD = { width: 1200, height: 630 };
const INK = '#ebe9e3';
const QUIET = '#b1b2ae';
const BRASS = '#d9ab5c';
const PAPER = '#16181a';
const EDGE = 64;
const HEADLINE = ['Change one', 'number.', 'The product', 'follows.'];

/** The faces of the page, at the width and weight of its headline. */
async function loadType(): Promise<void> {
  await Promise.all([document.fonts.load('640 74px Archivo'), document.fonts.load('400 22px "Fragment Mono"')]);
}

export async function drawCard(picture: HTMLCanvasElement, frame: FrameInfo): Promise<HTMLCanvasElement> {
  await loadType();
  const canvas = document.createElement('canvas');
  Object.assign(canvas, CARD);
  // The width axis of the headline's face can only be set through the element's style.
  canvas.style.cssText = 'position:fixed;left:-9999px;font-stretch:112%';
  document.body.append(canvas);
  const context = canvas.getContext('2d');
  if (!context) throw new Error('This browser gives no canvas to draw on');
  context.fillStyle = PAPER;
  context.fillRect(0, 0, CARD.width, CARD.height);
  context.imageSmoothingQuality = 'high';
  context.drawImage(picture, 0, 0, CARD.width, CARD.height);
  // The floor fades into the page, as it does on the site.
  const fade = context.createLinearGradient(CARD.width * 0.26, 0, CARD.width * 0.5, 0);
  fade.addColorStop(0, PAPER);
  fade.addColorStop(1, `${PAPER}00`);
  context.fillStyle = fade;
  context.fillRect(0, 0, CARD.width * 0.5, CARD.height);

  for (const axis of AXES) {
    const drawn = dimensionAt(axis, frame);
    if (!drawn) continue;
    // The number that was changed is brass, here and on the page.
    const hot = axis === 'x';
    context.save();
    context.strokeStyle = hot ? BRASS : `${INK}99`;
    context.lineWidth = hot ? 2 : 1.25;
    context.stroke(new Path2D(drawn.path));
    context.translate(drawn.x, drawn.y);
    context.rotate((drawn.angle * Math.PI) / 180);
    context.fillStyle = hot ? BRASS : INK;
    context.font = '400 15px "Fragment Mono"';
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    context.fillText(drawn.label, 0, 1);
    context.restore();
  }

  context.fillStyle = INK;
  context.textBaseline = 'alphabetic';
  context.font = '700 30px Archivo';
  context.fillText('ifcx-param', EDGE, 92);
  context.font = '640 76px Archivo';
  context.fontStretch = 'semi-expanded';
  context.letterSpacing = '-1.8px';
  HEADLINE.forEach((line, index) => context.fillText(line, EDGE - 4, 236 + index * 78));
  context.fontStretch = 'normal';
  context.letterSpacing = '0px';
  context.fillStyle = QUIET;
  context.font = '400 22px Archivo';
  context.fillText('Open draft format for parametric products', EDGE, 562);
  canvas.remove();
  return canvas;
}
