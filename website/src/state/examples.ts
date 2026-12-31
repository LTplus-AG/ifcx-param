/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** What the playground opens, and the edits it proposes for its first document. */

import { finishOf } from '../stage/finishes.js';
import { materialsOf, type Gallery } from './gallery.js';
import type { Materials } from './product.js';

export interface Example { id: string; title: string; path: string; materials: Materials; edits: readonly GuidedEdit[] }

/** Replaces `find`, which the text has once, with `put`. */
export interface GuidedEdit { id: string; label: string; note: string; find: string; put: string }

const SHELF = `{
          "id": "shelf",
          "op": "block",
          "material": "= wood",
          "x": ["= -length / 2", "= length / 2"],
          "y": ["= -140 mm", "= 0 mm"],
          "z": ["= 96 mm", "= 114 mm"]
        },
        `;
const PEGS = `{
          "id": "pegRow",`;

export const COAT_RAIL: Example = {
  id: 'coat-rail', title: 'Coat rail', path: 'examples/coat-rail.json', materials: { finishes: { wood: finishOf('oak'), metal: finishOf('brass') } },
  edits: [
    { id: 'heads', label: 'Bigger heads', note: 'radius * 1.7 → 2.6', find: '"= radius * 1.7"', put: '"= radius * 2.6"' },
    { id: 'shelf', label: 'Add a shelf', note: 'one more block op', find: PEGS, put: SHELF + PEGS },
    { id: 'typo', label: 'Make a mistake', note: 'length → lenght', find: '"= length / pegs"', put: '"= lenght / pegs"' },
  ],
};

export const examplesOf = (gallery: Gallery | undefined): readonly Example[] => [
  COAT_RAIL,
  ...(gallery?.models.map((model) => ({ id: model.slug, title: model.title, path: `gallery/${model.source}`, materials: materialsOf(model), edits: [] })) ?? []),
];

/** The text with the edit in it and where it is, or undefined when the text no longer has its place. */
export function applyEdit(text: string, { find, put }: GuidedEdit): { text: string; from: number; to: number } | undefined {
  const from = text.indexOf(find);
  if (from < 0 || text.includes(put)) return undefined;
  // Only what is new gets selected.
  const kept = put.endsWith(find) ? put.length - find.length : put.length;
  return { text: text.slice(0, from) + put + text.slice(from + find.length), from, to: from + kept };
}
