/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useMemo } from 'react';
import { useStore } from 'zustand';
import type { SealedPart } from '../engine/types.js';
import { finishOfPart, type ProductState, type ProductStore } from '../state/product.js';
import { Fingerprint } from './fingerprint.js';
import { hexOf, milliseconds, whole } from './format.js';

/** The parts whose digest the last change moved. */
function movedParts({ sealed, before }: Pick<ProductState, 'sealed' | 'before'>): readonly SealedPart[] {
  if (!sealed || !before) return [];
  return sealed.parts.filter(({ name, outputDigest }) => before.parts.find((part) => part.name === name)?.outputDigest !== outputDigest);
}

/** What the engine did for the current values: the drag, and then the seal. Every number is measured or computed here. */
export function Telemetry({ product }: { product: ProductStore }) {
  const { flexed, sealed, before, worked, refused } = useStore(product);
  const triangles = flexed?.parts.reduce((sum, part) => sum + part.triangles, 0) ?? 0;
  const moved = useMemo(() => movedParts({ sealed, before }), [sealed, before]);
  const runs = useMemo(() => [before, sealed].flatMap((set) => (set ? [set.parts] : [])), [before, sealed]);
  const shown = moved[0] ?? sealed?.parts[0] ?? before?.parts[0];
  const total = (sealed ?? before)?.parts.length ?? 0;
  return (
    <div className="readout" data-pending={sealed === undefined}>
      <Fingerprint runs={runs} rows={1} row={10} label={`The SHA-256 digests of ${total} parts, ${moved.length} changed`} />
      <dl className="telemetry" aria-live="off">
        <div>
          <dt>{worked?.first ? 'First evaluation' : 'Last change'}, on this device</dt>
          <dd>{worked ? milliseconds(worked.milliseconds) : '…'} <small>ms</small></dd>
        </div>
        <div>
          <dt>Solids evaluated for it</dt>
          <dd>{worked ? worked.evaluated : '…'} <small>of {worked?.total ?? '…'}</small></dd>
        </div>
        <div>
          <dt>Triangles</dt>
          <dd>{flexed ? whole(triangles) : '…'}</dd>
        </div>
        <div>
          <dt>All of it from nothing</dt>
          <dd>{sealed ? milliseconds(sealed.milliseconds) : refused ? '–' : '…'} <small>ms</small></dd>
        </div>
        <div className="digest-cell">
          <dt>
            <span>outputDigest of <code>{shown?.name ?? '…'}</code></span>
            <span data-moved={moved.length > 0}>{refused ? 'Refused, nothing to hash' : !sealed ? (flexed && !worked ? 'The evaluator loads…' : 'Hashing…') : before ? `${moved.length} of ${total} parts changed` : `${total} parts`}</span>
          </dt>
          <dd><code title={shown?.outputDigest}>{shown ? hexOf(shown.outputDigest) : '…'}</code></dd>
        </div>
      </dl>
    </div>
  );
}

/** One line for each material part: its finish, and the digest that its geometry has now. */
export function Digests({ product, limit }: { product: ProductStore; limit?: number }) {
  const state = useStore(product);
  const { sealed, before, flexed } = state;
  const parts = sealed?.parts ?? before?.parts ?? flexed?.parts.map(({ name }) => ({ name, outputDigest: '' })) ?? [];
  const shown = limit === undefined ? parts : [...parts].sort((a, b) => Number(changed(b.name)) - Number(changed(a.name))).slice(0, limit);
  function changed(name: string): boolean {
    const [was, is] = [before, sealed].map((set) => set?.parts.find((part) => part.name === name)?.outputDigest);
    return was !== undefined && is !== undefined && was !== is;
  }
  return (
    <ol className="digests" data-pending={sealed === undefined}>
      {shown.map(({ name, outputDigest }) => (
        <li key={name} data-changed={changed(name)}>
          <span>{finishOfPart(state, name).name}</span>
          <code>{hexOf(outputDigest)}</code>
        </li>
      ))}
    </ol>
  );
}
