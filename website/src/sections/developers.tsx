/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useState, type KeyboardEvent } from 'react';
import { SNIPPETS } from './snippets.js';

/** Strings and comments, which is all the colour that a snippet needs. */
const TOKENS = /('[^'\n]*'|"[^"\n]*"|(?:^|(?<=\s))(?:\/\/|#)[^\n]*)/gm;

function Code({ text }: { text: string }) {
  return text.split(TOKENS).map((part, index) => (
    index % 2 === 0 ? part : <span key={index} className={/^['"]/.test(part) ? 'string' : 'comment'}>{part}</span>
  ));
}

export function Developers() {
  const [index, setIndex] = useState(0);
  const [copied, setCopied] = useState<string>();
  const snippet = SNIPPETS[index];
  const move = (event: KeyboardEvent<HTMLButtonElement>) => {
    const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const next = (index + step + SNIPPETS.length) % SNIPPETS.length;
    setIndex(next);
    event.currentTarget.parentElement?.querySelectorAll('button')[next].focus();
  };
  const copy = () => {
    navigator.clipboard.writeText(snippet.code).then(() => setCopied(snippet.id), () => setCopied(undefined));
  };
  return (
    <section id="developers" className="section developers">
      <div className="section-head">
        <h2>One evaluator, wherever you work</h2>
        <p>The browser, the command line and an agent run the same Rust code, so they give the same digests.</p>
      </div>
      <div className="developer-grid">
        <div className="tabs" role="tablist" aria-label="Ways to use it" aria-orientation="vertical">
          {SNIPPETS.map(({ id, name, title }, position) => (
            <button key={id} id={`tab-${id}`} type="button" role="tab" aria-selected={position === index} aria-controls="snippet" tabIndex={position === index ? 0 : -1} onKeyDown={move} onClick={() => setIndex(position)}>
              <b>{name}</b><span>{title}</span>
            </button>
          ))}
        </div>
        <div id="snippet" className="snippet" role="tabpanel" aria-labelledby={`tab-${snippet.id}`}>
          <p>{snippet.text}</p>
          {/* eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- it scrolls, so a keyboard has to reach it */}
          <pre tabIndex={0}><code><Code text={snippet.notes ? `${snippet.code}\n\n${snippet.notes}` : snippet.code} /></code></pre>
          <div className="snippet-foot">
            <button type="button" className="btn small" onClick={copy}>{copied === snippet.id ? 'Copied' : 'Copy'}</button>
            {snippet.more.map(({ text, href }) => <a key={href} href={href}>{text}</a>)}
          </div>
        </div>
      </div>
    </section>
  );
}
