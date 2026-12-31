/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useEffect, useEffectEvent, useMemo, useRef, useState } from 'react';
import { buildEngine } from '../engine/client.js';
import type { ConstructionStep, Vec3 } from '../engine/types.js';
import { isCutFace, sizeOf, stepView, volume, type Moment } from '../stage/build-up.js';
import { millimetres } from '../stage/dimensions.js';
import { CUT_FACE, type Insets, type StageModel } from '../stage/viewport.js';
import { StageView, type Callout } from '../stage/stage-view.js';
import { benchProduct, useBench, useProduct } from '../state/bench.js';
import { finishOfPart } from '../state/product.js';
import { words } from '../ui/format.js';
import { useSeen } from '../ui/use-seen.js';
import '../styles/construction.css';

/** Room above the product for the note on its leader. */
const INSETS: Insets = { left: 0, right: 0, top: 0.19, bottom: 0.13 };

/** How long a step shows the solid it works with, and then its result. */
const BEFORE_MS = { solid: 340, cut: 760, join: 620 } as const;
const AFTER_MS = { solid: 520, cut: 900, join: 640 } as const;

interface Build { steps: readonly ConstructionStep[]; /** The product they make, and which opening of the bench it was. */ title: string; opening: number }

/** The steps of the product on the bench, once its values rest and the section is near. */
function useBuild(near: boolean) {
  const sealed = useProduct((state) => state.sealed);
  const [build, setBuild] = useState<Build>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    if (!near || !sealed) return undefined;
    let current = true;
    const product = benchProduct();
    const { product: opened, opening } = product.getState();
    const title = useBench.getState().model?.title ?? 'The product';
    if (!opened) return undefined;
    buildEngine().call('steps', opened.digest, opened.canonical, product.evaluationValues()).then(
      (steps) => { if (current) { setBuild({ steps, title, opening }); setError(undefined); } },
      (reason: unknown) => { if (current) setError(reason instanceof Error ? reason.message : String(reason)); },
    );
    return () => { current = false; };
  }, [near, sealed]);
  return { build, error };
}

const SENTENCE: Record<ConstructionStep['kind'], (id: string, op: string) => string> = {
  solid: (id, op) => (op === 'repeat' ? `Repeat ${id}` : `Add ${id}`),
  cut: (id) => `Cut away ${id}`,
  join: (id) => `Join ${id}`,
};
const sentence = ({ kind, id, op }: ConstructionStep) => SENTENCE[kind](words(id), op);

/** Which step is on the stage, and which of its two moments. Past the last step stands the finished product. */
function usePlayback(steps: readonly ConstructionStep[] | undefined) {
  const [at, setAt] = useState(Number.POSITIVE_INFINITY);
  const [moment, setMoment] = useState<Moment>('after');
  const [running, setRunning] = useState(false);
  const count = steps?.length ?? 0;
  const index = Math.min(at, count);
  const kind = steps?.[index]?.kind;
  const playing = running && index < count;
  useEffect(() => {
    if (!kind) return undefined;
    if (moment === 'before') {
      const timer = setTimeout(() => setMoment('after'), BEFORE_MS[kind]);
      return () => clearTimeout(timer);
    }
    if (!playing) return undefined;
    const timer = setTimeout(() => { setAt(index + 1); setMoment('before'); }, AFTER_MS[kind]);
    return () => clearTimeout(timer);
  }, [kind, moment, playing, index]);
  const go = (next: number, play = false) => {
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    setAt(next);
    setMoment(still ? 'after' : 'before');
    setRunning(play);
  };
  /** The finished product, at rest. */
  const rest = () => { setAt(Number.POSITIVE_INFINITY); setMoment('after'); setRunning(false); };
  return { index, moment, playing, go, rest, pause: () => setRunning(false), finished: index >= count };
}

export function Construction() {
  const section = useRef<HTMLElement>(null);
  const near = useSeen(section, { once: true, ahead: '300px' });
  const seen = useSeen(section, { margin: '-30% 0px' });
  const { build, error } = useBuild(near);
  const steps = build?.steps;
  const model = useBench((state) => state.model);
  const finishes = useProduct((state) => state.finishes);
  const bounds = useProduct((state) => state.flexed?.bounds);
  const opening = useProduct((state) => state.opening);
  const refused = useProduct((state) => state.refused !== undefined);
  /** Until the steps of a new product are there, the stage keeps the picture of the one before. */
  const ready = build !== undefined && build.opening === opening;
  const [cut, setCut] = useState(0);
  const { index, moment, playing, finished, go, pause, rest } = usePlayback(steps);
  const step = steps?.[index];
  // Another product starts whole, and not at the step or the cut of the one before.
  const [held, setHeld] = useState<number>();
  if (build && build.opening !== held) {
    setHeld(build.opening);
    setCut(0);
    rest();
  }

  const played = useRef(-1);
  const start = useEffectEvent(() => { if (played.current !== opening) { played.current = opening; go(0, true); } });
  /** Whoever chooses a step has seen how it works, so the section does not start by itself after that. */
  const choose = (next: number, play = false) => { played.current = opening; go(next, play); };
  useEffect(() => {
    if (!seen || !ready || !steps?.length || played.current === opening) return undefined;
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return undefined;
    // The finished product is seen first, for a moment.
    const timer = setTimeout(start, 500);
    return () => clearTimeout(timer);
  }, [seen, ready, steps, opening]);

  // The list follows the step inside its own box, never by scrolling the page.
  const track = useRef<HTMLOListElement>(null);
  useEffect(() => {
    const [list, row] = [track.current, track.current?.children[index]];
    if (!list || !(row instanceof HTMLElement)) return;
    const top = row.offsetTop - list.offsetTop;
    if (top < list.scrollTop + row.offsetHeight || top > list.scrollTop + list.clientHeight - 2 * row.offsetHeight) {
      list.scrollTo({ top: top - list.clientHeight / 2, behavior: 'smooth' });
    }
  }, [index]);

  const view = useMemo(() => (steps && step ? stepView(steps, index, moment) : undefined), [steps, step, index, moment]);
  const shown = useMemo<StageModel | undefined>(() => {
    if (!ready || !steps?.length || !bounds) return undefined;
    // The brass faces are a part of their own, and only whole parts can be cut open.
    const whole = cut > 0 && view?.parts.some(({ name }) => isCutFace(name)) ? step?.parts : view?.parts;
    const parts = whole ?? steps[steps.length - 1].parts;
    return {
      parts, bounds, ghost: view?.ghost, cut,
      // The camera comes close for the first solids and steps back as the product grows.
      focus: step && [...step.parts, ...(step.tool ?? [])],
      finishOf: (part) => (isCutFace(part.name) ? CUT_FACE : finishOfPart({ finishes }, part.name)),
    };
  }, [ready, steps, step, view, bounds, finishes, cut]);

  const callout = useMemo<Callout | undefined>(() => {
    if (!view || !step || !view.marked.length) return undefined;
    const size = sizeOf(view.marked);
    return {
      parts: view.marked,
      note: (
        <>
          <b>{sentence(step)}</b>
          {size && <span>{size.map(millimetres).join(' × ')} mm</span>}
          <span className="change" data-shown={moment === 'after'}>{view.change < 0 ? '−' : '+'}{volume(Math.abs(view.change))}</span>
        </>
      ),
    };
  }, [view, step, moment]);

  return (
    <section ref={section} id="construction" className="section construction">
      <div className="section-head">
        <h2>Watch it being made</h2>
        <p>
          A definition is a list of ops. The kernel evaluates every step here, cutters included, and brass marks the faces that a cut just made. Then
          cut the product open: it is solid inside.
        </p>
      </div>
      <div className="construction-stage">
        <StageView
          model={shown} opening={opening} direction={model?.camera?.direction as Vec3 | undefined} insets={INSETS} fill={1} callout={callout}
          dimensions={finished && cut === 0} label={`${model?.title ?? 'Product'} under construction`}
        />
        <p className="step-name" aria-live="polite">
          {step ? <><b>{sentence(step)}</b><code>{step.op}</code></> : steps?.length ? <b>{build?.title}</b> : error ?? 'Evaluating the steps…'}
        </p>
        {!steps && refused && <p className="stage-wait">The product at the top refuses its values. Reset it there, and it is built here.</p>}
      </div>
      <div className="construction-controls">
        <ol ref={track} className="step-track" aria-label="Steps">
          {steps?.map((entry, position) => (
            <li key={`${entry.id}-${position}`}>
              <button type="button" data-kind={entry.kind} data-done={position <= index} aria-current={position === index ? 'step' : undefined} onClick={() => choose(position)}>
                <b>{sentence(entry)}</b><code>{entry.op}</code>
              </button>
            </li>
          ))}
          {steps && steps.length > 0 && (
            <li>
              <button type="button" data-kind="product" data-done={finished} aria-current={finished ? 'step' : undefined} onClick={() => choose(steps.length)}>
                <b>{build?.title}</b><code>{steps.length} steps</code>
              </button>
            </li>
          )}
        </ol>
        <button type="button" className="btn" disabled={!steps?.length} onClick={() => (playing ? pause() : choose(finished ? 0 : index, true))}>{playing ? 'Pause' : finished ? 'Play again' : 'Play'}</button>
        <label className="cut-control">
          <span>Cut it open</span>
          <input type="range" min={0} max={0.98} step={0.01} value={cut} style={{ '--share': cut / 0.98 } as React.CSSProperties} onChange={(event) => setCut(Number(event.target.value))} />
        </label>
      </div>
    </section>
  );
}
