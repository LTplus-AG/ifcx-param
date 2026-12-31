/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useEffect, useRef } from 'react';
import type { SealedPart } from '../engine/types.js';
import { hexOf } from './format.js';

export type Run = readonly Pick<SealedPart, 'name' | 'outputDigest'>[];

const BYTES = 32;
const ROW = 18;
const GAP = 6;
const INK: readonly [number, number, number] = [235, 233, 227];
const BRASS: readonly [number, number, number] = [217, 171, 92];

const digestOf = (run: Run | undefined, name: string) => run?.find((part) => part.name === name)?.outputDigest;

/**
 * One row for each evaluation and one bar for each byte of its digests, as light as the byte is large. Equal results
 * line up into straight bands; a part that a change reached breaks its bands and is drawn in brass.
 */
export function Fingerprint({ runs, rows, row = ROW, label }: { runs: readonly Run[]; rows: number; row?: number; label?: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const element = canvas.current;
    if (!element) return undefined;
    const draw = () => {
      const scale = Math.min(2, devicePixelRatio);
      const width = element.clientWidth;
      element.width = width * scale;
      element.height = rows * row * scale;
      const context = element.getContext('2d');
      if (!context) return;
      const names = [...new Set(runs.flatMap((run) => run.map((part) => part.name)))];
      const band = (width - GAP * (names.length - 1)) / Math.max(1, names.length);
      runs.slice(-rows).forEach((run, index, shown) => {
        const before = index ? shown[index - 1] : runs[runs.length - shown.length - 1];
        names.forEach((name, column) => {
          const digest = digestOf(run, name);
          if (!digest) return;
          const changed = before !== undefined && digestOf(before, name) !== digest;
          const color = (changed ? BRASS : INK).join(',');
          const hex = hexOf(digest);
          for (let byte = 0; byte < BYTES; byte += 1) {
            const value = Number.parseInt(hex.slice(byte * 2, byte * 2 + 2), 16) / 255;
            context.fillStyle = `rgba(${color},${(0.04 + value * value * 0.92).toFixed(3)})`;
            // Whole device pixels, so that translucent bars neither overlap nor leave gaps.
            const [left, right] = [byte, byte + 1].map((edge) => Math.round((column * (band + GAP) + (edge * band) / BYTES) * scale));
            context.fillRect(left, Math.round(index * row * scale), right - left, Math.round((index + 1) * row * scale) - Math.round(index * row * scale));
          }
        });
      });
    };
    draw();
    const sized = new ResizeObserver(draw);
    sized.observe(element);
    return () => sized.disconnect();
  }, [runs, rows, row]);
  // eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- a drawing on a canvas is no <img>
  return <canvas ref={canvas} className="fingerprint" style={{ height: rows * row }} role="img" aria-label={label ?? `The digests of ${runs.length} evaluations, one row each`} />;
}
