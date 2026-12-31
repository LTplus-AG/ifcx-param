/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useStore } from 'zustand';
import type { DefinitionMessage } from '../definition/check.js';
import { pageEngines } from '../engine/client.js';
import type { StageModel } from '../stage/viewport.js';
import { StageView } from '../stage/stage-view.js';
import { useBench } from '../state/bench.js';
import { applyEdit, COAT_RAIL, examplesOf, type Example, type GuidedEdit } from '../state/examples.js';
import { loadSource } from '../state/gallery.js';
import { createProduct, finishOfPart } from '../state/product.js';
import { ParameterPanel } from '../ui/parameter-panel.js';
import { SaveAs } from '../ui/save-as.js';
import { SourceEditor, type SourceMessage } from '../ui/source-editor.js';
import { Digests } from '../ui/telemetry.js';
import { useSeen } from '../ui/use-seen.js';

const CHECK_AFTER = 180;
/** Room for the dimension lines beside and below the product. */
const ROOM = { left: 0.14, right: 0.04, top: 0.05, bottom: 0.16 };

const PROBLEMS: Partial<Record<NonNullable<DefinitionMessage['problem']>, string>> = {
  end: 'The text ends before the JSON does.', member: 'A member name in double quotes belongs here.', colon: 'A colon belongs here.',
  comma: 'A comma or a closing bracket belongs here.', value: 'A value belongs here.', trailing: 'There is text after the end of the JSON.',
  duplicate: 'This name is already in the object.', number: 'This is not a JSON number.', escape: 'This is not a JSON escape.',
};
const wordsFor = ({ problem, message }: DefinitionMessage) => (problem ? PROBLEMS[problem] ?? 'This is not JSON.' : message);

type Diagnostic = SourceMessage & Pick<DefinitionMessage, 'line' | 'column' | 'code'>;

function usePlayground(near: boolean) {
  const [product] = useState(() => createProduct(pageEngines()));
  const [example, setExample] = useState<Example>(COAT_RAIL);
  const [text, setText] = useState('');
  const [select, setSelect] = useState<{ from: number; to: number }>();
  const [messages, setMessages] = useState<readonly Diagnostic[]>([]);
  const [problem, setProblem] = useState<string>();
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);

  const check = useCallback(async (source: string, materials: Example['materials']) => {
    const opened = await product.open(source, materials);
    if (!opened) return;
    setProblem(undefined);
    setMessages(opened.ok ? [] : opened.check.messages.map((message) => ({
      from: message.from, to: message.to, severity: message.severity, text: wordsFor(message), line: message.line, column: message.column, code: message.code,
    })));
  }, [product]);
  const fail = useCallback((error: unknown) => setProblem(error instanceof Error ? error.message : String(error)), []);

  const edit = useCallback((source: string) => {
    setText(source);
    setSelect(undefined);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => { check(source, example.materials).catch(fail); }, CHECK_AFTER);
  }, [check, example, fail]);
  /** The example that was asked for last: a slower one before it does not take its place. */
  const asked = useRef<Example>(undefined);
  const open = useCallback(async (next: Example) => {
    clearTimeout(timer.current);
    asked.current = next;
    setExample(next);
    setSelect(undefined);
    const source = await loadSource(next.path);
    if (asked.current !== next) return;
    setText(source);
    await check(source, next.materials);
  }, [check]);
  const choose = useCallback((next: Example) => { open(next).catch(fail); }, [open, fail]);
  /** The text, the values and the finishes as they came. */
  const undo = useCallback(() => {
    open(example).then(() => { if (asked.current === example) { product.reset(); product.resetFinishes(); } }).catch(fail);
  }, [open, example, product, fail]);
  const guided = useCallback((change: GuidedEdit) => {
    const changed = applyEdit(text, change);
    if (!changed) return;
    edit(changed.text);
    setSelect({ from: changed.from, to: changed.to });
  }, [text, edit]);

  const opened = useRef(false);
  useEffect(() => {
    if (!near || opened.current) return;
    opened.current = true;
    choose(COAT_RAIL);
  }, [near, choose]);
  return { product, example, text, select, messages, problem, edit, choose, undo, guided };
}

export function Playground() {
  const section = useRef<HTMLElement>(null);
  const near = useSeen(section, { once: true, ahead: '500px' });
  const { product, example, text, select, messages, problem, edit, choose, undo, guided } = usePlayground(near);
  const gallery = useBench((state) => state.gallery);
  const examples = examplesOf(gallery);
  const { product: loaded, flexed, refused, finishes, opening } = useStore(product);
  const [form, setForm] = useState<'source' | 'canonical'>('source');
  const shown = useMemo<StageModel | undefined>(() => flexed && ({
    parts: flexed.parts, bounds: flexed.bounds, finishOf: (part) => finishOfPart({ finishes }, part.name),
  }), [flexed, finishes]);
  const errors = messages.filter(({ severity }) => severity === 'error').length;
  const canonical = form === 'canonical';
  const body = canonical ? loaded?.canonical ?? '' : text;

  return (
    <section ref={section} id="playground" className="section playground">
      <div className="section-head">
        <h2>The product is a text file. Edit it.</h2>
        <p>
          A definition is JSON: typed inputs with units, expressions, checks and ops. No script runs. Every keystroke is loaded and checked by the
          evaluator, and a definition that loads is evaluated at once.
        </p>
      </div>
      <div className="bench">
        <div className="bench-bar">
          <label className="picker"><span className="visually-hidden">Definition</span>
            <select value={example.id} onChange={(event) => { const next = examples.find(({ id }) => id === event.target.value); if (next) choose(next); }}>
              {examples.map(({ id, title }) => <option key={id} value={id}>{title}</option>)}
            </select>
          </label>
          <fieldset className="segments" aria-label="Form">
            {(['source', 'canonical'] as const).map((id) => (
              <label key={id}><input type="radio" name="form" checked={form === id} onChange={() => setForm(id)} /><span>{id === 'source' ? 'Source' : 'Canonical'}</span></label>
            ))}
          </fieldset>
          {!canonical && example.edits.length > 0 && (
            <fieldset className="edits" aria-label="Guided edits">
              {example.edits.map((change) => (
                <button key={change.id} type="button" disabled={!applyEdit(text, change)} onClick={() => guided(change)}><b>{change.label}</b> <span>{change.note}</span></button>
              ))}
              <button type="button" className="reset" onClick={undo}>Undo all</button>
            </fieldset>
          )}
          <SaveAs product={product} disabled={!loaded || errors > 0 || refused !== undefined} json={{ text: body, name: `${example.id}.${canonical ? 'definition' : 'source'}.json` }} />
        </div>
        <SourceEditor text={body} readOnly={canonical} label={canonical ? 'Canonical form' : 'Definition source'} messages={canonical ? [] : messages} select={canonical ? undefined : select} onEdit={edit} />
        {/* eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- an <output> holds no list */}
        <div className="diagnostics" role="status" data-errors={errors > 0}>
          {problem ? <p><b>The evaluation stopped.</b> {problem}</p> : messages.length ? (
            <ol>{messages.slice(0, 4).map((message) => (
              <li key={`${message.from}-${message.text}`}><code>{message.line}:{message.column}</code> <span>{message.text}</span></li>
            ))}</ol>
          ) : <p>{loaded ? <><b>Loads.</b> Definition digest <code>{loaded.digest}</code></> : 'Loading…'}</p>}
        </div>
        <div className="bench-side">
          <StageView model={shown} opening={opening} insets={ROOM} fill={1} label={example.title} />
          <ParameterPanel product={product} />
          <Digests product={product} />
        </div>
      </div>
    </section>
  );
}
