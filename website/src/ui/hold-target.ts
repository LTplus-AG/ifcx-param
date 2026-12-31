/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** Milliseconds without movement after which the page rests where it is. */
const RESTS = 120;

/**
 * Sections evaluate when they come near, and grow with what they have to show. A jump to a later one would end beside
 * it, so this scrolls to it again after each change of the page's height, until the visitor moves the page.
 */
export function holdTarget(content: HTMLElement): () => void {
  /** By its name: a section that has loaded takes the place of the empty one that stood for it. */
  let target: string | undefined;
  /** The height of the page the last scroll was made for. */
  let height = 0;
  let resting: ReturnType<typeof setTimeout> | undefined;
  const settle = () => {
    if (!target) return;
    height = content.offsetHeight;
    document.getElementById(target)?.scrollIntoView();
  };
  const aim = () => {
    target = location.hash.slice(1);
    settle();
  };
  const release = () => { target = undefined; };
  // Whoever drags the scrollbar sends no other event. The page then rests beside the section, although nothing has grown.
  const rested = () => {
    const at = scrollY;
    clearTimeout(resting);
    resting = setTimeout(() => {
      const section = target && document.getElementById(target);
      if (!section || scrollY !== at || content.offsetHeight !== height) return;
      const last = at + innerHeight >= document.documentElement.scrollHeight - 2;
      if (!last && Math.abs(section.getBoundingClientRect().top) > 2) release();
    }, RESTS);
  };
  // The same link again changes no hash, so the click counts too.
  const click = (event: MouseEvent) => {
    const link = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>('a[href^="#"]') : null;
    if (link?.hash && link.hash === location.hash) aim();
  };
  const grown = new ResizeObserver(settle);
  grown.observe(content);
  const moves = ['wheel', 'touchmove', 'keydown', 'pointerdown'] as const;
  for (const move of moves) addEventListener(move, release, { passive: true });
  addEventListener('hashchange', aim);
  addEventListener('scrollend', rested);
  document.addEventListener('click', click);
  if (location.hash) aim();
  return () => {
    grown.disconnect();
    for (const move of moves) removeEventListener(move, release);
    clearTimeout(resting);
    removeEventListener('hashchange', aim);
    removeEventListener('scrollend', rested);
    document.removeEventListener('click', click);
  };
}
