/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { useStore } from 'zustand';
import { buildEngine } from '../engine/client.js';
import { drawElevation, extentOf } from '../stage/elevation.js';
import { millimetres } from '../stage/dimensions.js';
import { sceneBounds } from '../stage/scene.js';
import { choose, useBench } from '../state/bench.js';
import { changeOf, holds, loadSource, materialsOf, type GalleryModel, type GalleryPreset } from '../state/gallery.js';
import { createProduct, finishOfPart, type ProductStore } from '../state/product.js';
import { useSeen } from '../ui/use-seen.js';

const AZIMUTH = -0.42;
/** Pixels for a metre: as many as fit, and never so few that a bolt is lost. */
const SCALE = { phone: 56, least: 74, most: 132 };
const PHONE = 720;
const GAP = 34;
/** How many presets each product offers here. The stage at the top has all of them. */
const OFFERED = 2;

interface Entry { model: GalleryModel; product: ProductStore }

/** Every product of the gallery, evaluated once the section comes near and the hero has its own. */
function useEntries(near: boolean): { entries: readonly Entry[]; error?: string } {
  const gallery = useBench((state) => (state.evaluated ? state.gallery : undefined));
  const [error, setError] = useState<string>();
  const entries = useMemo(() => (gallery && near ? gallery.models.map((model) => ({ model, product: createProduct({ live: buildEngine() }) })) : []), [gallery, near]);
  useEffect(() => {
    let live = true;
    const open = async () => {
      for (const { model, product } of entries) {
        if (!live) return;
        await product.open(await loadSource(`gallery/${model.source}`), materialsOf(model));
      }
    };
    open().catch((reason: unknown) => { if (live) setError(reason instanceof Error ? reason.message : String(reason)); });
    return () => { live = false; };
  }, [entries]);
  return { entries, error };
}

/** The bounds each product has now, for one scale that all of them fit. */
function useBounds(entries: readonly Entry[]) {
  const [, changed] = useState(0);
  useEffect(() => {
    const stops = entries.map(({ product }) => product.subscribe((state, before) => { if (state.flexed !== before.flexed) changed((count) => count + 1); }));
    return () => stops.forEach((stop) => stop());
  }, [entries]);
  return entries.map(({ model, product }) => sceneBounds(product.getState().flexed?.bounds ?? model.stats.bounds));
}

/**
 * On a narrow screen the line-up stays at the top while the cards pass below it, so the product of the card in the
 * middle of the window comes into view. `extent` changes with the size of the products.
 */
function useFollow(sheet: RefObject<HTMLElement | null>, cards: RefObject<HTMLElement | null>, count: number, extent: number) {
  const [current, show] = useState<number>();
  useEffect(() => {
    if (!cards.current || !count) return undefined;
    const items = [...cards.current.children];
    const observer = new IntersectionObserver((changes) => {
      const entered = changes.find((change) => change.isIntersecting);
      if (entered) show(items.indexOf(entered.target));
    }, { rootMargin: '-60% 0px -39% 0px' });
    items.forEach((item) => observer.observe(item));
    return () => observer.disconnect();
  }, [cards, count]);
  useEffect(() => {
    const frame = sheet.current;
    const figure = current === undefined ? undefined : frame?.querySelectorAll('li')[current];
    if (!frame || !figure || frame.scrollWidth <= frame.clientWidth) return;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    frame.scrollTo({ left: figure.offsetLeft - (frame.clientWidth - figure.offsetWidth) / 2, behavior: still ? 'auto' : 'smooth' });
  }, [sheet, current, extent]);
  return { current, show };
}

export function Gallery() {
  const section = useRef<HTMLElement>(null);
  const sheet = useRef<HTMLDivElement>(null);
  const cards = useRef<HTMLOListElement>(null);
  const near = useSeen(section, { once: true, ahead: '500px' });
  const { entries, error } = useEntries(near);
  const bounds = useBounds(entries);
  const [width, setWidth] = useState(0);
  const [azimuth, setAzimuth] = useState(AZIMUTH);
  useEffect(() => {
    const element = sheet.current;
    if (!element) return undefined;
    const sized = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
    sized.observe(element);
    return () => sized.disconnect();
  }, []);

  const metres = bounds.reduce((sum, box) => { const { left, right } = extentOf(box, azimuth); return sum + right - left; }, 0);
  const fitting = (width - GAP * (entries.length - 1)) / Math.max(1, metres);
  const scale = Math.min(SCALE.most, Math.max(width < PHONE ? SCALE.phone : SCALE.least, fitting));
  const { current, show } = useFollow(sheet, cards, entries.length, metres * scale);
  const turn = (event: React.PointerEvent) => {
    if (event.pointerType === 'mouse' && event.buttons === 1) setAzimuth((was) => Math.min(0.9, Math.max(-0.9, was - event.movementX * 0.005)));
  };

  return (
    <section ref={section} id="gallery" className="section paper gallery">
      <div className="section-head">
        <h2>Five products, one scale</h2>
        <p>Sanitary, heating, envelope, structure, circulation: the same language describes all of them. Change one and it grows where it stands, and the others make room.</p>
      </div>
      {/* eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- it scrolls sideways on a phone, so a keyboard has to reach it */}
      <section ref={sheet} className="line-up" onPointerMove={turn} tabIndex={0} aria-label="The products side by side, at one scale">
        <ol>
          {entries.map((entry, index) => <Figure key={entry.model.slug} entry={entry} number={index + 1} current={index === current} azimuth={azimuth} scale={scale} />)}
        </ol>
      </section>
      <p className="scale-bar"><i style={{ width: scale }} /> 1 m</p>
      {error && <p className="note" role="alert">{error}</p>}
      <ol ref={cards} className="index">
        {entries.map((entry, index) => <Card key={entry.model.slug} entry={entry} number={index + 1} onChange={() => show(index)} />)}
      </ol>
    </section>
  );
}

/** Milliseconds without a change before a product gets its smooth edges. Each waits a little longer than the one before. */
const REST = 160;

interface FigureProps { entry: Entry; number: number; current: boolean; azimuth: number; scale: number }

function Figure({ entry: { model, product }, number, current, azimuth, scale }: FigureProps) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const flexed = useStore(product, (state) => state.flexed);
  const finishes = useStore(product, (state) => state.finishes);
  const { left, right, top, bottom } = extentOf(sceneBounds(flexed?.bounds ?? model.stats.bounds), azimuth);
  useEffect(() => {
    if (!canvas.current || !flexed) return;
    const subject = { parts: flexed.parts, bounds: sceneBounds(flexed.bounds), finishOf: (part: { name: string }) => finishOfPart({ finishes }, part.name) };
    const sheet = canvas.current;
    const density = Math.min(2, devicePixelRatio);
    const draw = (samples: number) => drawElevation(sheet, subject, azimuth, scale * density, samples);
    draw(1 / density);
    const rested = setTimeout(() => draw(density > 1 ? 1.5 : 2), REST + number * 30);
    return () => clearTimeout(rested);
  }, [flexed, finishes, azimuth, scale, number]);
  return (
    <li data-drawn={flexed !== undefined} data-current={current}>
      {/* eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- a drawing on a canvas is no <img> */}
      <canvas ref={canvas} role="img" aria-label={model.title} style={{ width: (right - left) * scale, height: (bottom - top) * scale }} />
      <span aria-hidden="true">{number}</span>
    </li>
  );
}

function Card({ entry: { model, product }, number, onChange }: { entry: Entry; number: number; onChange(): void }) {
  const state = useStore(product);
  const { min, max } = state.flexed?.bounds ?? model.stats.bounds;
  const toggle = (preset: GalleryPreset) => { onChange(); product.reset(holds(state, preset) ? {} : preset.values); };
  return (
    <li>
      <h3><span>{number}</span> {model.title}</h3>
      <p>{model.tagline}</p>
      <dl>
        <div><dt>Class</dt><dd><code>{model.occurrence?.class}</code></dd></div>
        <div><dt>W × D × H</dt><dd><code>{[0, 1, 2].map((axis) => millimetres(max[axis] - min[axis])).join(' × ')}</code></dd></div>
      </dl>
      <fieldset className="offers" aria-label={`Changes to ${model.title}`}>
        {model.presets.slice(0, OFFERED).map((preset) => (
          <button key={preset.id} type="button" aria-pressed={holds(state, preset)} disabled={!state.definition} onClick={() => toggle(preset)}>
            <b>{preset.label}</b><span>{changeOf(preset)}</span>
          </button>
        ))}
      </fieldset>
      <a href="#top" onClick={() => choose(model, state.values)}>Put it on the stage</a>
    </li>
  );
}
