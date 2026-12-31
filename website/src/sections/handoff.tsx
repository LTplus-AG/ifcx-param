/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useEffect, useRef, useState } from 'react';
import type { FileResult } from '../engine/types.js';
import { benchProduct } from '../state/bench.js';
import { download, fileName, writeFile } from '../state/files.js';

type Progress = 'writing' | 'loading' | 'open';
const SAYS: Record<Progress, string> = { writing: 'Writing the IFC file…', loading: 'Opening it in the viewer…', open: '' };

/** The product with its values, written as IFC4.3 and opened in the IFClite viewer from ifclite.com, inside a dialog. */
export function Handoff({ onClose }: { onClose(): void }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const frame = useRef<HTMLDivElement>(null);
  const closer = useRef<HTMLButtonElement>(null);
  const [progress, setProgress] = useState<Progress>('writing');
  const [error, setError] = useState<string>();
  const [file, setFile] = useState<FileResult>();
  const [name] = useState(() => fileName(benchProduct().getState(), 'IFC4X3'));

  useEffect(() => {
    dialog.current?.showModal();
    closer.current?.focus();
    let live = true;
    let close: (() => void) | undefined;
    const open = async () => {
      const sdkPromise = import('@ifc-lite/embed-sdk');
      const written = await writeFile(benchProduct().getState(), 'IFC4X3');
      if (!live || !written) return;
      setFile(written);
      const { IFCLiteEmbed } = await sdkPromise;
      if (!live || !frame.current) return;
      setProgress('loading');
      const viewer = await IFCLiteEmbed.create({ container: frame.current, theme: 'dark' });
      close = () => viewer.destroy();
      if (!live) { close(); return; }
      await viewer.loadModelBuffer(new TextEncoder().encode(written.text).buffer as ArrayBuffer);
      if (live) setProgress('open');
    };
    open().catch((reason: unknown) => { if (live) setError(reason instanceof Error ? reason.message : String(reason)); });
    return () => { live = false; close?.(); };
  }, []);

  return (
    <dialog ref={dialog} className="handoff" aria-labelledby="handoff-title" onClose={onClose}>
      <div className="handoff-bar">
        <h2 id="handoff-title">In the IFClite viewer</h2>
        <button type="button" className="btn small" disabled={!file} onClick={() => file && download(file.text, name)}>Download {name}</button>
        <a className="btn small" href="https://www.ifclite.com/" target="_blank" rel="noopener">Full viewer</a>
        <button ref={closer} type="button" className="btn small solid" onClick={() => dialog.current?.close()}>Close</button>
      </div>
      <div ref={frame} className="handoff-frame" />
      {(error || progress !== 'open') && (
        <output className="handoff-note">{error ? `The viewer did not open the file: ${error} Download it and drop it on the full viewer instead.` : SAYS[progress]}</output>
      )}
    </dialog>
  );
}
