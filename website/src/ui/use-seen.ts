/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useEffect, useState, useSyncExternalStore, type RefObject } from 'react';

const onScroll = (changed: () => void) => {
  addEventListener('scroll', changed, { passive: true });
  return () => removeEventListener('scroll', changed);
};

/** Whether the visitor has scrolled. Before that, only what is on the screen counts as seen. */
const useMoved = (): boolean => useSyncExternalStore(onScroll, () => scrollY > 0, () => false);

/** An element that only touches the edge of the screen is not on it. */
const ON_SCREEN = '-1px 0px';

/**
 * Whether an element is on the screen, or was if `once` is set. `ahead` counts it earlier, by this length, once the
 * visitor has scrolled; so nothing below the first screen competes with it for the first moments.
 */
export function useSeen(ref: RefObject<Element | null>, { once = false, margin = ON_SCREEN, ahead }: { once?: boolean; margin?: string; ahead?: string } = {}): boolean {
  const [seen, setSeen] = useState(false);
  const moved = useMoved();
  const rootMargin = ahead && moved ? `${ahead} 0px` : margin;
  useEffect(() => {
    const observer = new IntersectionObserver(([entry]) => setSeen((was) => entry.isIntersecting || (once && was)), { rootMargin });
    if (ref.current) observer.observe(ref.current);
    return () => observer.disconnect();
  }, [ref, once, rootMargin]);
  return seen;
}
