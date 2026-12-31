/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react';
import type { Vec3 } from '../engine/types.js';
import { benchProduct, choose, evaluateBench, useBench, useComing, useProduct } from '../state/bench.js';
import { changeOf, holds, type GalleryModel, type GalleryPreset } from '../state/gallery.js';
import { finishOfPart } from '../state/product.js';
import type { Insets, StageModel } from '../stage/viewport.js';
import { StageView } from '../stage/stage-view.js';
import { ParameterPanel } from '../ui/parameter-panel.js';
import { Telemetry } from '../ui/telemetry.js';
import { unbroken } from '../ui/format.js';
import { useMedia } from '../ui/use-media.js';

/** The viewer comes with the first click on it. */
const Handoff = lazy(async () => ({ default: (await import('./handoff.js')).Handoff }));

const WIDE: Insets = { left: 0.24, right: 0.25, top: 0.075, bottom: 0.365 };
/** The changes to try keep their height in a lower window, and take a larger share of it. */
const LOW: Insets = { ...WIDE, bottom: 0.42 };
const LOWEST: Insets = { ...WIDE, bottom: 0.46 };
const NARROW: Insets = { left: 0, right: 0, top: 0.04, bottom: 0.06 };

export function Hero() {
  const { gallery, model, coming, error } = useBench();
  const flexed = useProduct((state) => state.flexed);
  const finishes = useProduct((state) => state.finishes);
  const opening = useProduct((state) => state.opening);
  const wide = useMedia('(min-width: 1080px)');
  const low = useMedia('(max-height: 879px)');
  const lowest = useMedia('(max-height: 779px)');
  const besides = lowest ? LOWEST : low ? LOW : WIDE;
  const shown = useMemo<StageModel | undefined>(() => flexed && ({
    parts: flexed.parts, bounds: flexed.bounds, finishOf: (part) => finishOfPart({ finishes }, part.name),
  }), [flexed, finishes]);
  const product = benchProduct();
  const [handing, setHanding] = useState(false);
  const [home, setHome] = useState(0);
  const refused = useProduct((state) => state.refused !== undefined);
  const reset = () => { product.reset(); product.resetFinishes(); setHome((count) => count + 1); };
  const chosen = useComing();
  const products = useRef<HTMLDivElement>(null);
  // Where the row is wider than the page, an address can open a product whose tab is out of sight.
  useEffect(() => {
    const [row, tab] = [products.current, products.current?.querySelector<HTMLElement>('[aria-selected="true"]')];
    if (row && tab) row.scrollTo({ left: tab.offsetLeft - row.offsetLeft - (row.clientWidth - tab.offsetWidth) / 2 });
  }, [chosen]);
  return (
    <section className="hero" id="top" aria-label="Live product">
      <StageView model={shown} opening={opening} home={home} direction={model?.camera?.direction as Vec3 | undefined} insets={wide ? besides : NARROW} fill={1} label={model?.title ?? 'Product'} poster={chosen && `gallery/posters/${chosen}.webp`} onLive={evaluateBench} />
      <div className="hero-copy">
        <h1>Change one number. The product follows.</h1>
        <p>An open draft format for parametric products, built on IFCX, the JSON encoding of IFC5. This one is evaluated in your browser as you move it.</p>
      </div>
      <aside className="hero-panel" aria-label="Parameters">
        <ParameterPanel product={product} title={model && <PanelTitle model={model} />}>
          <div className="panel-foot">
            <Waiting />
            <button type="button" className="btn small solid" disabled={!flexed || refused} onClick={() => setHanding(true)}>Open in the viewer</button>
            <button type="button" className="btn small" onClick={reset}>Reset</button>
          </div>
        </ParameterPanel>
      </aside>
      {model && <Tries key={model.slug} model={model} />}
      <div className="hero-foot">
        <div ref={products} className="products" role="tablist" aria-label="Products">
          {gallery?.models.map((entry) => (
            <button key={entry.slug} type="button" role="tab" aria-selected={entry.slug === chosen} data-coming={entry === coming} onClick={() => choose(entry)}>
              <b>{entry.title}</b><span>{unbroken(entry.tagline)}</span>
            </button>
          ))}
        </div>
        <Telemetry product={product} />
      </div>
      {handing && <Suspense><Handoff onClose={() => setHanding(false)} /></Suspense>}
      {error && <p className="hero-error" role="alert">{error}</p>}
    </section>
  );
}

/** On a slow connection the product can stand there, and be changed, some time before anything can evaluate it. */
function Waiting() {
  const waits = useProduct(({ flexed, worked, error, values }) => Boolean(flexed && !worked && !error && Object.keys(values).length));
  return waits && <output className="waiting">The evaluator is still loading. The product follows as soon as it is there.</output>;
}

function PanelTitle({ model }: { model: GalleryModel }) {
  return (
    <header className="panel-title">
      <h2>{model.title}</h2>
      <p>Invented product{model.occurrence && <> · <code>{model.occurrence.class}</code></>}</p>
    </header>
  );
}

/** Changes to try, each from the defaults. The last one is refused by a check of the definition. */
function Tries({ model }: { model: GalleryModel }) {
  const state = useProduct((product) => product);
  const [pointed, setPointed] = useState<GalleryPreset>();
  const broken: readonly GalleryPreset[] = model.breaks ?? [];
  const all = [...model.presets, ...broken];
  const chosen = all.find((preset) => holds(state, preset));
  const told = pointed ?? chosen ?? model.presets[0];
  return (
    <fieldset className="tries" aria-label="Changes to try">
      <p aria-hidden="true"><b>{told.label}</b> {changeOf(told)}</p>
      <div>
        {all.map((preset) => (
          <button
            key={preset.id} type="button" aria-pressed={preset === chosen} data-breaks={broken.includes(preset)}
            onPointerEnter={() => setPointed(preset)} onPointerLeave={() => setPointed(undefined)} onFocus={() => setPointed(preset)} onBlur={() => setPointed(undefined)}
            onClick={() => (preset === chosen ? benchProduct().reset() : benchProduct().reset(preset.values))}
          >
            <b>{broken.includes(preset) ? 'Break it' : preset.label}</b><span>{changeOf(preset)}</span>
          </button>
        ))}
      </div>
    </fieldset>
  );
}
