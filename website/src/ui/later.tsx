/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { Component, Suspense, useEffect, useRef, type LazyExoticComponent, type ReactNode } from 'react';
import { evaluateBench, useBench } from '../state/bench.js';
import { useSeen } from './use-seen.js';

interface Place { id: string; /** The classes of the section, for its ground. */ look: string }

/**
 * A section below the first screen. Its code loads after the first product was evaluated, or when a visitor comes near.
 * Until then an empty section with the same name holds its place, so that links to it work.
 */
export function Later({ part: Part, ...place }: Place & { part: LazyExoticComponent<() => ReactNode> }) {
  const holder = useRef<HTMLElement>(null);
  const near = useSeen(holder, { once: true, ahead: '900px' });
  const evaluated = useBench((state) => state.evaluated);
  useEffect(() => { if (near) evaluateBench(); }, [near]);
  const empty = <section ref={holder} id={place.id} className={`section later ${place.look}`} aria-busy="true" />;
  if (!near && !evaluated) return empty;
  return <Kept {...place}><Suspense fallback={empty}><Part /></Suspense></Kept>;
}

/** A section whose code does not load, after a new version for example, says so and leaves the rest of the page alone. */
class Kept extends Component<Place & { children: ReactNode }, { failed: boolean }> {
  override state = { failed: false };
  static getDerivedStateFromError() { return { failed: true }; }
  override componentDidCatch(error: unknown): void { console.warn(`The section ${this.props.id} did not load:`, error); }
  override render() {
    const { id, look, children } = this.props;
    return this.state.failed ? <section id={id} className={`section ${look}`}><p role="alert">This part of the page did not load. Reload the page to try again.</p></section> : children;
  }
}
