/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/**
 * A product being flexed: its definition, the values that were set, and what they evaluate to. The hero and the
 * playground each have one. Every change goes to the live engine, newest first; at rest the sealing engine evaluates
 * the whole product again and gives its digests.
 */

import { createStore, type StoreApi } from 'zustand/vanilla';
import { readDefinition, resolved, sameValue, type PanelDefinition, type PanelInput } from '../definition/definition.js';
import type { EngineClient } from '../engine/client.js';
import { latestOnly } from '../engine/client.js';
import type { Flexed, FlexResult, Opened, OpenResult, Refused, SealResult, StoredValue, Values } from '../engine/types.js';
import { finishOf, type Finish, type Looks } from '../stage/finishes.js';
import { morphFrames } from './morph.js';
import type { Opening } from './opening.js';

export { sameValue };
export type Sealed = Extract<SealResult, { ok: true }>;

/** What a definition does not say about its materials: how they look, and which material of the file each one is. */
export interface Materials { finishes: Looks; refs?: Readonly<Record<string, string>> }

export interface ProductState {
  product?: Opened;
  /** The text it was opened from. */
  source?: string;
  definition?: PanelDefinition;
  /** What was set by hand or by a preset; an input that is not here has its default. */
  values: Values;
  /** The finish of each material input, and the one it came with. */
  finishes: Looks;
  own: Looks;
  refs?: Materials['refs'];
  /** The last instance that evaluated. It stays on screen while the values are refused. */
  flexed?: Flexed;
  /** Why the current values do not evaluate. */
  refused?: Refused;
  /** The last evaluation that had solids to evaluate, for the readout. */
  worked?: { milliseconds: number; evaluated: number; total: number; first?: boolean };
  /** The digests of the current values; undefined while they are worked out. */
  sealed?: Sealed;
  /** The digests before the last change, to show which parts it reached. */
  before?: Sealed;
  /** The input that changed last. */
  touched?: string;
  /** Counts products, so that a viewport knows when to frame anew. */
  opening: number;
  error?: string;
}

export interface ProductStore extends StoreApi<ProductState> {
  /**
   * Evaluates another definition and then puts it in place of the present one, all at once. `then` runs in the same
   * tick. Undefined when a newer call took its place.
   */
  open(text: string, materials: Materials, then?: () => void): Promise<OpenResult | undefined>;
  /**
   * Puts a stored evaluation in place, without the evaluator. That opens the definition with the first change, or with
   * `evaluate`; until then nothing here is measured on this device.
   */
  preview(opening: Opening, materials: Materials): void;
  /** Evaluates the present values. */
  evaluate(): Promise<void>;
  set(input: string, value: StoredValue): void;
  /** Moves the numbers there step by step, each step evaluated, and switches the rest at once. */
  morph(values: Values): void;
  /** The defaults of the definition, except for `values`. */
  reset(values?: Values): void;
  setFinish(input: string, finish: Finish): void;
  /** The finishes the product came with. */
  resetFinishes(): void;
  /** Evaluates the resting values from nothing once more; undefined while they move. */
  sealAgain(): Promise<Sealed | undefined>;
  /** All values an evaluation gets: the set ones, and a reference for each material. */
  evaluationValues(): Values;
}

const SEAL_AFTER = 160;
const MORPH_MS = 520;

export const partInput = (name: string) => name.slice(name.indexOf('.') + 1);

export function finishOfPart({ finishes }: Pick<ProductState, 'finishes'>, name: string): Finish {
  // A product of one material has the undivided part `Body`.
  return (name === 'Body' ? Object.values(finishes)[0] : finishes[partInput(name)]) ?? finishOf(undefined);
}

export function currentValue({ definition, values }: ProductState, id: string): StoredValue | undefined {
  const input = definition?.inputs.find((entry) => entry.id === id);
  return input && resolved(input, values);
}

export const materialInputs = (definition: PanelDefinition | undefined): readonly PanelInput[] =>
  definition?.inputs.filter((input) => input.kind === 'reference') ?? [];

export const materialRef = (refs: Materials['refs'], input: string): string => refs?.[input] ?? `material-${input}`;

/** Without a sealing engine the product has no digests. */
export function createProduct({ live, seal }: { live: EngineClient; seal?: EngineClient }): ProductStore {
  const store = createStore<ProductState>(() => ({ values: {}, finishes: {}, own: {}, opening: 0 }));
  const { getState, setState } = store;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let morphing = 0;
  let opens = 0;
  let revision = 0;
  /** Opens the definition of a stored evaluation, which the evaluator does not know yet. */
  let arrive: (() => Promise<void>) | undefined;

  const withMaterials = ({ definition, values, refs }: Pick<ProductState, 'definition' | 'values' | 'refs'>): Values =>
    ({ ...values, ...Object.fromEntries(materialInputs(definition).map(({ id }) => [id, { ref: materialRef(refs, id) }])) });
  const evaluationValues = (): Values => withMaterials(getState());
  const flex = latestOnly(({ digest, values }: { digest: string; values: Values }): Promise<FlexResult> => live.call('flex', digest, values));
  const seals = seal && latestOnly(({ product, values }: { product: Opened; values: Values }): Promise<SealResult> => seal.call('seal', product.digest, product.canonical, values));

  const fail = (error: unknown): void => setState({ error: error instanceof Error ? error.message : String(error) });

  async function sealNow(at: number): Promise<void> {
    const { product, refused } = getState();
    if (!product || refused || !seals) return;
    const result = await seals({ product, values: evaluationValues() });
    if (!result || at !== revision) return;
    if (result.ok) setState({ sealed: result });
    else setState({ error: result.message });
  }

  /** `passing`: a value on the way to a preset, which may be refused without a word. */
  async function evaluate(passing = false): Promise<void> {
    const at = revision += 1;
    clearTimeout(timer);
    // Again when another stored product came meanwhile.
    while (arrive) await arrive();
    const { product, sealed } = getState();
    if (!product) return;
    if (sealed) setState({ before: sealed, sealed: undefined });
    const result = await flex({ digest: product.digest, values: evaluationValues() });
    // Undefined: a newer change took its place.
    if (!result || getState().product !== product) return;
    if (result.ok) {
      const { milliseconds, solids: { evaluated, total } } = result;
      setState((state) => ({
        flexed: result, refused: undefined, error: undefined,
        worked: evaluated > 0 || !state.worked ? { milliseconds, evaluated, total, ...(state.worked ? {} : { first: true }) } : state.worked,
      }));
    }
    else if (!passing) setState({ refused: result });
    if (at === revision) sealSoon();
  }

  function sealSoon(): void {
    const at = revision;
    clearTimeout(timer);
    timer = setTimeout(() => { sealNow(at).catch(fail); }, SEAL_AFTER);
  }

  function preview({ opened, source, flexed }: Opening, { finishes, refs }: Materials): void {
    opens += 1;
    morphing += 1;
    revision += 1;
    let started: Promise<void> | undefined;
    const mine = async () => {
      try {
        const result = await live.call('open', source);
        // Another product took its place.
        if (arrive !== once) return;
        if (!result.ok) throw new Error(result.check.messages[0]?.message ?? 'The definition does not load');
        arrive = undefined;
        if (result.product.digest !== opened.digest) setState({ product: result.product });
      } finally {
        started = undefined;
      }
    };
    const once = () => (started ??= mine());
    arrive = once;
    setState((state) => ({
      product: opened, source, definition: readDefinition(opened.canonical), values: {}, finishes, own: finishes, refs, flexed, opening: state.opening + 1,
      refused: undefined, worked: undefined, sealed: undefined, before: undefined, touched: undefined, error: undefined,
    }));
  }

  return Object.assign(store, {
    evaluationValues,
    preview,
    evaluate: () => evaluate(),
    async sealAgain() {
      const { product, sealed } = getState();
      if (!product || !sealed || !seal) return undefined;
      const again = await seal.call('seal', product.digest, product.canonical, evaluationValues());
      return again.ok && getState().sealed === sealed ? again : undefined;
    },
    async open(text: string, { finishes, refs }: Materials, then?: () => void) {
      const at = opens += 1;
      const result = await live.call('open', text);
      if (at !== opens) return undefined;
      if (!result.ok) return result;
      const definition = readDefinition(result.product.canonical);
      // An edit of the same product keeps the values that its inputs still have.
      const edited = getState().definition?.id === definition.id;
      const held = getState().values;
      const values = edited ? Object.fromEntries(Object.entries(held).filter(([id]) => definition.inputs.some((input) => input.id === id))) : {};
      // The present product stays, and can be changed, until the next one is evaluated.
      const first = await live.call('flex', result.product.digest, withMaterials({ definition, values, refs }));
      if (at !== opens) return undefined;
      const moved = edited && getState().values !== held;
      morphing += 1;
      revision += 1;
      arrive = undefined;
      then?.();
      setState((state) => ({
        product: result.product, source: text, definition, own: finishes, refs, sealed: undefined, error: undefined,
        ...(first.ok
          ? { flexed: first, refused: undefined, worked: { milliseconds: first.milliseconds, evaluated: first.solids.evaluated, total: first.solids.total, first: true } }
          : { flexed: edited ? state.flexed : undefined, refused: first }),
        ...(edited
          ? { finishes: { ...finishes, ...state.finishes }, values: moved ? state.values : values, before: state.sealed ?? state.before }
          : { finishes, values, before: undefined, touched: undefined, opening: state.opening + 1 }),
      }));
      if (moved) await evaluate();
      else sealSoon();
      return result;
    },
    set(input: string, value: StoredValue) {
      morphing += 1;
      setState(({ values }) => ({ values: { ...values, [input]: value }, touched: input }));
      evaluate().catch(fail);
    },
    morph(target: Values) {
      const at = morphing += 1;
      const { definition } = getState();
      if (!definition) return;
      const still = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
      const changed = definition.inputs.filter((input) => input.id in target && !sameValue(target[input.id], resolved(input, getState().values)));
      const frameAt = morphFrames(definition.inputs, getState().values, target);
      const started = performance.now();
      const step = async (): Promise<void> => {
        if (at !== morphing) return;
        const share = still ? 1 : Math.min(1, (performance.now() - started) / MORPH_MS);
        setState({ values: frameAt(share), touched: changed[0]?.id });
        await evaluate(share < 1);
        if (share < 1) requestAnimationFrame(() => { step().catch(fail); });
      };
      step().catch(fail);
    },
    reset(values: Values = {}) {
      const { definition } = getState();
      if (!definition) return;
      const defaults = definition.inputs.flatMap((input) => (input.kind === 'reference' || input.fallback === undefined ? [] : [[input.id, input.fallback] as const]));
      this.morph({ ...Object.fromEntries(defaults), ...values });
    },
    setFinish(input: string, finish: Finish) {
      setState(({ finishes }) => ({ finishes: { ...finishes, [input]: finish }, touched: input }));
    },
    resetFinishes() {
      setState(({ own }) => ({ finishes: own }));
    },
  });
}
