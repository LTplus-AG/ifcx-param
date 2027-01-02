/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { lazy, useEffect, useRef } from 'react';
import { startBench } from './state/bench.js';
import { Header } from './sections/header.js';
import { Hero } from './sections/hero.js';
import { Footer, Status } from './sections/status.js';
import { holdTarget } from './ui/hold-target.js';
import { Later } from './ui/later.js';

const Gallery = lazy(async () => ({ default: (await import('./sections/gallery.js')).Gallery }));
const Proof = lazy(async () => ({ default: (await import('./sections/proof.js')).Proof }));
const Construction = lazy(async () => ({ default: (await import('./sections/construction.js')).Construction }));
const Playground = lazy(async () => ({ default: (await import('./sections/playground.js')).Playground }));
const ProductData = lazy(async () => ({ default: (await import('./sections/data.js')).ProductData }));
const Compare = lazy(async () => ({ default: (await import('./sections/compare.js')).Compare }));
const Developers = lazy(async () => ({ default: (await import('./sections/developers.js')).Developers }));
const Addins = lazy(async () => ({ default: (await import('./sections/addins.js')).Addins }));

export function App() {
  const content = useRef<HTMLElement>(null);
  useEffect(startBench, []);
  useEffect(() => (content.current ? holdTarget(content.current) : undefined), []);
  return (
    <>
      <a className="skip" href="#main">Skip to the content</a>
      <Header />
      <main ref={content} id="main" tabIndex={-1}>
        <Hero />
        <Later id="gallery" look="paper gallery" part={Gallery} />
        <Later id="proof" look="proof" part={Proof} />
        <Later id="construction" look="construction" part={Construction} />
        <Later id="playground" look="playground" part={Playground} />
        <Later id="data" look="paper data" part={ProductData} />
        <Later id="compare" look="paper compare" part={Compare} />
        <Later id="developers" look="developers" part={Developers} />
        <Later id="addins" look="addins" part={Addins} />
        <Status />
      </main>
      <Footer />
    </>
  );
}
