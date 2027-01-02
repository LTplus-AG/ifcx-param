/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** What the page may not say: words that say nothing, and claims that nobody has verified. */

import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { App } from '../app.js';
import { Addins } from './addins.js';
import { Compare } from './compare.js';
import { Construction } from './construction.js';
import { ProductData } from './data.js';
import { Developers } from './developers.js';
import { Gallery } from './gallery.js';
import { Playground } from './playground.js';
import { Proof } from './proof.js';
import { SNIPPETS } from './snippets.js';
import { testGallery } from '../engine/test-engine.js';

const WORDS = /seamless|revolutionary|next-generation|\bunlock|empower|\bpowerful|effortless|AI-powered|game-changing|cutting-edge|black box/i;
const CLAIMS = /60 fps|real-time|certified|parametric IFC4|the IFC5 standard|buildingSMART-approved|always identical|cuts its own opening/i;

/** A worker that never answers: the page as it is before the first evaluation. */
class SilentWorker extends EventTarget {
  postMessage(): void { /* Nothing answers. */ }
  terminate(): void { /* Nothing runs. */ }
}

/** The sections that load when a visitor comes near, in the order of the page. */
const LATER = { gallery: Gallery, proof: Proof, construction: Construction, playground: Playground, data: ProductData, compare: Compare, developers: Developers, addins: Addins };

let first = '';
let page = '';
beforeAll(() => {
  vi.stubGlobal('Worker', SilentWorker);
  first = renderToStaticMarkup(createElement(App));
  page = [first, ...Object.values(LATER).map((part) => renderToStaticMarkup(createElement(part)))].join('\n');
});
afterAll(() => { vi.unstubAllGlobals(); });

describe('the copy', () => {
  it('covers every section that loads later', () => {
    const places = [...first.matchAll(/<section id="([a-z]+)" class="section later ([a-z ]+)"/g)].map(([, id, look]) => [id, look]);
    expect(places.map(([id]) => id)).toEqual(Object.keys(LATER));
    // The empty place has the ground of the section that takes it.
    for (const [id, look] of places) expect(page).toMatch(new RegExp(`<section[^>]*(?:id="${id}"[^>]*class="section ${look}"|class="section ${look}"[^>]*id="${id}")`));
  });

  it('claims no more than what is verified', () => {
    expect(page.length).toBeGreaterThan(10_000);
    for (const text of [page, JSON.stringify(SNIPPETS), JSON.stringify(testGallery())]) {
      expect(text.match(WORDS)?.[0]).toBeUndefined();
      expect(text.match(CLAIMS)?.[0]).toBeUndefined();
    }
  });

  it('says that the name is a working title and that this is no standard', () => {
    expect(page).toContain('<b>ifcx-param</b> is a working title');
    expect(page).toContain('no standard of buildingSMART');
    expect(page).not.toMatch(/IFCX-Param|Ifcx-param/);
  });

  it('has every section that the header links to', () => {
    const links = [...page.matchAll(/href="#([a-z]+)"/g)].map(([, id]) => id);
    expect(links.length).toBeGreaterThan(5);
    for (const id of links) expect(page).toContain(`id="${id}"`);
  });
});
