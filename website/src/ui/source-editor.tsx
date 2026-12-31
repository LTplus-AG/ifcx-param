/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useEffect, useRef } from 'react';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { json } from '@codemirror/lang-json';
import { bracketMatching, foldGutter, HighlightStyle, indentUnit, syntaxHighlighting } from '@codemirror/language';
import { lintGutter, lintKeymap, setDiagnostics } from '@codemirror/lint';
import { Compartment, EditorState } from '@codemirror/state';
import { Decoration, EditorView, highlightActiveLine, keymap, lineNumbers, MatchDecorator, ViewPlugin, type DecorationSet } from '@codemirror/view';
import { tags } from '@lezer/highlight';

export interface SourceMessage { from: number; to: number; severity: 'error' | 'info'; text: string }

/** A definition's expressions are strings that start with `=`; they carry the design, so they are the brightest. */
const expressions = new MatchDecorator({ regexp: /"= [^"]*"/g, decoration: Decoration.mark({ class: 'cm-expression' }) });
const expressionMarks = ViewPlugin.fromClass(class {
  marks: DecorationSet;
  constructor(view: EditorView) { this.marks = expressions.createDeco(view); }
  update(update: Parameters<typeof expressions.updateDeco>[0]) { this.marks = expressions.updateDeco(update, this.marks); }
}, { decorations: (plugin) => plugin.marks });

const tones = HighlightStyle.define([
  { tag: tags.propertyName, color: '#8f9799' },
  { tag: [tags.string, tags.number, tags.bool, tags.null], color: '#c4c4be' },
  { tag: [tags.separator, tags.bracket, tags.punctuation], color: '#6d7376' },
]);

const look = EditorView.theme({
  '&': { height: '100%', backgroundColor: 'transparent', color: '#c4c4be', fontSize: '13px' },
  '.cm-scroller': { fontFamily: 'var(--ifl-mono)', lineHeight: '1.6', scrollbarWidth: 'thin', scrollbarColor: '#5b6164 transparent' },
  '.cm-content': { padding: '14px 0', caretColor: '#ebe9e3' },
  '.cm-gutters': { backgroundColor: 'transparent', color: '#6d7376', border: '0' },
  '.cm-activeLine, .cm-activeLineGutter': { backgroundColor: '#ffffff09' },
  '&.cm-focused': { outline: 'none' },
  '.cm-cursor': { borderLeftColor: '#ebe9e3' },
  '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground': { backgroundColor: '#d9ab5c40' },
  '.cm-expression, .cm-expression *': { color: '#f6f4ee' },
  '.cm-matchingBracket': { backgroundColor: '#ffffff1c !important', color: 'inherit !important' },
  '.cm-foldGutter span': { color: '#6d7376' },
  '.cm-lintRange': { backgroundImage: 'none', textUnderlineOffset: '3px' },
  '.cm-lintRange-error': { textDecoration: 'underline wavy #f6f4ee' },
  '.cm-lintRange-info': { textDecoration: 'underline dotted #8f9799' },
  '.cm-gutter-lint': { width: '14px' },
  '.cm-lint-marker': { content: 'none', width: '8px', height: '8px', marginTop: '6px' },
  '.cm-lint-marker-error': { backgroundColor: '#f6f4ee' },
  '.cm-tooltip': { backgroundColor: '#ebe9e3', color: '#1b1d1f', border: '0', maxWidth: '46ch' },
  '.cm-diagnostic': { border: '0', padding: '8px 12px', fontFamily: 'var(--ifl-sans)' },
}, { dark: true });

/** The text of a definition. `text` replaces what is there when it is another document; typing goes to `onEdit`. */
export function SourceEditor({ text, readOnly, label, messages, select, onEdit }: {
  text: string;
  readOnly: boolean;
  label: string;
  messages: readonly SourceMessage[];
  /** A range to show and select, after a guided edit. */
  select?: { from: number; to: number };
  onEdit(text: string): void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView>(null);
  const edit = useRef(onEdit);
  edit.current = onEdit;
  const mode = useRef(new Compartment());

  useEffect(() => {
    if (!host.current) return undefined;
    const editor = new EditorView({
      parent: host.current,
      state: EditorState.create({
        extensions: [
          lineNumbers(), foldGutter(), lintGutter(), history(), bracketMatching(), highlightActiveLine(), json(), indentUnit.of('  '),
          syntaxHighlighting(tones), expressionMarks, look, mode.current.of([]),
          keymap.of([...defaultKeymap, ...historyKeymap, ...lintKeymap, indentWithTab]),
          EditorView.updateListener.of((update) => {
            if (update.docChanged && !update.state.readOnly) edit.current(update.state.doc.toString());
          }),
        ],
      }),
    });
    view.current = editor;
    return () => { editor.destroy(); view.current = null; };
  }, []);

  useEffect(() => {
    view.current?.dispatch({ effects: mode.current.reconfigure([
      EditorState.readOnly.of(readOnly), EditorView.contentAttributes.of({ 'aria-label': label }), ...(readOnly ? [EditorView.lineWrapping] : []),
    ]) });
  }, [readOnly, label]);

  useEffect(() => {
    const editor = view.current;
    if (!editor) return;
    if (editor.state.doc.toString() !== text) editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: text }, scrollIntoView: false });
    if (select) editor.dispatch({ selection: { anchor: select.from, head: select.to }, effects: EditorView.scrollIntoView(select.from, { y: 'center' }) });
  }, [text, select]);

  useEffect(() => {
    const editor = view.current;
    if (!editor) return;
    const { length } = editor.state.doc;
    editor.dispatch(setDiagnostics(editor.state, messages.map(({ from, to, severity, text: message }) => (
      { from: Math.min(from, length), to: Math.min(to, length), severity, message }
    ))));
  }, [messages, text]);

  return <div ref={host} className="editor" />;
}
