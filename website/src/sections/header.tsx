/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useEffect, useRef } from 'react';

const LINKS = [['#gallery', 'Gallery'], ['#construction', 'Construction'], ['#playground', 'Playground'], ['#data', 'Data & files'], ['#compare', 'Compare'], ['#developers', 'Developers'], ['#addins', 'Add-ins']] as const;

const links = (after?: () => void) => LINKS.map(([href, text]) => <a key={href} href={href} onClick={after}>{text}</a>);

export function Header() {
  const menu = useRef<HTMLDetailsElement>(null);
  const close = () => { if (menu.current) menu.current.open = false; };
  useEffect(() => {
    // A press beside the open menu closes it, and so does Escape.
    const press = (event: PointerEvent) => { if (event.target instanceof Node && !menu.current?.contains(event.target)) close(); };
    const key = (event: KeyboardEvent) => { if (event.key === 'Escape') close(); };
    addEventListener('pointerdown', press);
    addEventListener('keydown', key);
    return () => { removeEventListener('pointerdown', press); removeEventListener('keydown', key); };
  }, []);
  return (
    <header className="top">
      <a className="wordmark" href="/" aria-label="ifcx-param, start">ifcx-param <span>open draft format</span></a>
      <nav aria-label="Sections">{links()}</nav>
      <details ref={menu} className="menu">
        <summary className="btn small">Menu</summary>
        <nav aria-label="Sections">{links(close)}</nav>
      </details>
      <a className="btn small" href="https://github.com/LTplus-AG/ifcx-param">Read the spec</a>
    </header>
  );
}
