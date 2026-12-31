/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** Saves the document of a product as it is, or the evaluated product as a model file. */

import { useState } from 'react';
import type { FileFormat } from '../engine/types.js';
import { download, fileName, FORMATS, writeFile } from '../state/files.js';
import type { ProductStore } from '../state/product.js';

interface SaveAsProps { product: ProductStore; json: { text: string; name: string }; disabled: boolean }

export function SaveAs({ product, json, disabled }: SaveAsProps) {
  const [writing, setWriting] = useState<FileFormat>();
  const [problem, setProblem] = useState<string>();

  const save = async (format: FileFormat) => {
    setWriting(format);
    setProblem(undefined);
    try {
      const state = product.getState();
      const file = await writeFile(state, format);
      if (file) download(file.text, fileName(state, format));
    } catch (error) {
      setProblem(error instanceof Error ? error.message : String(error));
    } finally {
      setWriting(undefined);
    }
  };

  return (
    <fieldset className="save-as" aria-label="Save as">
      <span aria-hidden="true">Save</span>
      <button type="button" onClick={() => download(json.text, json.name)}>JSON</button>
      {FORMATS.map(({ id, name }) => (
        <button key={id} type="button" disabled={disabled || writing !== undefined} aria-busy={writing === id} onClick={() => { void save(id); }}>{name}</button>
      ))}
      {problem && <p role="alert">{problem}</p>}
    </fieldset>
  );
}
