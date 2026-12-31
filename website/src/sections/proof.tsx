/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useCallback, useEffect, useRef, useState } from 'react';
import { benchProduct, useBench, useProduct } from '../state/bench.js';
import { finishOfPart, currentValue } from '../state/product.js';
import { sameValue } from '../state/product.js';
import { Fingerprint, type Run } from '../ui/fingerprint.js';
import { hexOf, milliseconds } from '../ui/format.js';
import { useSeen } from '../ui/use-seen.js';

const ROWS = 12;
/** Repeats until there are this many, or this much time went into them. */
const REPEATS = 9;
const BUDGET = 5000;
/** Evaluations kept to compare with. */
const KEPT = 200;

const equal = (a: Run, b: Run) => a.length === b.length && a.every((part, index) => part.outputDigest === b[index].outputDigest);

/** Every seal of the product on the bench, and more of the same on request. */
function useRuns() {
  const product = benchProduct();
  const sealed = useProduct((state) => state.sealed);
  const [runs, setRuns] = useState<readonly Run[]>(() => (sealed ? [sealed.parts] : []));
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string>();
  const stop = useRef(0);
  useEffect(() => product.subscribe((state, before) => {
    if (state.sealed === before.sealed && state.opening === before.opening) return;
    stop.current += 1;
    const added = state.sealed && state.sealed !== before.sealed ? [state.sealed.parts] : [];
    setRuns((earlier) => [...(state.opening === before.opening ? earlier : []), ...added].slice(-KEPT));
  }), [product]);
  const repeat = useCallback(async () => {
    const at = stop.current;
    const started = performance.now();
    setBusy(true);
    setProblem(undefined);
    try {
      for (let count = 0; count < REPEATS && performance.now() - started < BUDGET; count += 1) {
        const again = await product.sealAgain();
        if (!again || at !== stop.current) break;
        setRuns((before) => [...before, again.parts].slice(-KEPT));
      }
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [product]);
  return { runs, busy, repeat, sealed, problem };
}

export function Proof() {
  const section = useRef<HTMLElement>(null);
  const seen = useSeen(section, { margin: '-25% 0px' });
  const { runs, busy, repeat, sealed, problem } = useRuns();
  const finishes = useProduct((state) => state.finishes);
  const model = useBench((state) => state.model);
  const refused = useProduct((state) => state.refused !== undefined);
  const values = useProduct((state) => state);
  const shown = useRef(false);
  useEffect(() => {
    if (!seen || shown.current || !sealed) return;
    shown.current = true;
    void repeat();
  }, [seen, sealed, repeat]);

  const last = runs.at(-1);
  let same = 0;
  while (last && same < runs.length && equal(runs[runs.length - 1 - same], last)) same += 1;

  const first = model?.presets[0];
  const applied = first && Object.entries(first.values).every(([input, value]) => sameValue(currentValue(values, input), value));
  const native = nativeDigests(model, values);
  const matches = native && sealed && sealed.parts.filter((part) => native[part.name] === part.outputDigest).length;

  return (
    <section ref={section} id="proof" className="section proof">
      <div className="section-head">
        <h2>Same numbers, same bytes</h2>
        <p>
          Each row is one evaluation of the {model?.title.toLowerCase() ?? 'product'} from nothing. Each block is a part, and each bar in it one
          byte of the SHA-256 digest of its mesh. Equal results stack into straight lines. A change breaks only the parts it reaches.
        </p>
      </div>
      <div className="proof-actions">
        <button type="button" className="btn solid" disabled={busy || !sealed} onClick={() => { void repeat(); }}>{busy ? 'Evaluating…' : 'Evaluate it again'}</button>
        {first && <button type="button" className="btn" onClick={() => (applied ? benchProduct().reset() : benchProduct().morph(first.values))}>{applied ? 'Change it back' : `Change it: ${first.label.toLowerCase()}`}</button>}
        <output>{problem ? `The evaluation stopped: ${problem}` : refused ? 'The product at the top refuses its values. Reset it there, and it is evaluated here.' : last && <><b>{same}</b> {same === 1 ? 'evaluation' : 'evaluations'} in a row, {same === 1 ? 'one result' : 'all equal'}</>}</output>
      </div>
      <Fingerprint runs={runs} rows={ROWS} />
      <table className="digest-table">
        <caption className="visually-hidden">The output digest of each part</caption>
        <thead><tr><th scope="col">Part</th><th scope="col">Triangles</th><th scope="col">outputDigest, SHA-256</th></tr></thead>
        <tbody>
          {sealed?.parts.map((part) => (
            <tr key={part.name}>
              <th scope="row"><code>{part.name}</code> <span>{finishOfPart({ finishes }, part.name).name}</span></th>
              <td>{part.triangles}</td>
              <td><code>{hexOf(part.outputDigest)}</code></td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="note">
        {sealed && <>The last evaluation took {milliseconds(sealed.milliseconds)} ms in a WebAssembly worker of this page. </>}
        {matches !== undefined && native && sealed && (matches === sealed.parts.length
          ? 'The native Rust build of the kernel baked the same values for the gallery file, and all its digests equal these.'
          : `The native Rust build of the kernel baked these values too. ${matches} of ${sealed.parts.length} digests equal these.`)}
      </p>
    </section>
  );
}

/** The digests in the gallery for exactly these values, if they are the defaults or one of its presets. */
function nativeDigests(model: ReturnType<typeof useBench.getState>['model'], state: Parameters<typeof currentValue>[0]): Readonly<Record<string, string>> | undefined {
  if (!model || !state.definition) return undefined;
  const cases = [{ values: {}, stats: model.stats }, ...model.presets];
  return cases.find(({ values }) => state.definition?.inputs.every((input) => (
    input.kind === 'reference' || sameValue(currentValue(state, input.id), input.id in values ? (values as Record<string, never>)[input.id] : input.fallback)
  )))?.stats?.outputDigests;
}
