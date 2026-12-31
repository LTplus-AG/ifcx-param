/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { useEffect, useMemo, useRef, useState } from 'react';
import { localised, record } from '../definition/definition.js';
import type { FileFacts } from '../engine/file-facts.js';
import type { FileFormat, FileResult } from '../engine/types.js';
import { benchProduct, useProduct } from '../state/bench.js';
import { readDocument, readExpressions, valueText } from '../state/document.js';
import { contents, download, fileName, FORMATS, writeFile } from '../state/files.js';
import { finishOfPart, materialInputs, partInput } from '../state/product.js';
import { measured, milliseconds, whole } from '../ui/format.js';
import { useSeen } from '../ui/use-seen.js';

const PREVIEW = 14_000;
const IFC_CLASSES = 'https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/';

/** The file of the resting values. It is written again when they change while the section is in view. */
function useFile(seen: boolean, format: FileFormat) {
  const sealed = useProduct((state) => state.sealed);
  const finishes = useProduct((state) => state.finishes);
  const [file, setFile] = useState<FileResult & { format: FileFormat; sealed: typeof sealed; finishes: typeof finishes }>();
  const [error, setError] = useState<{ message: string; format: FileFormat; sealed: typeof sealed; finishes: typeof finishes }>();
  useEffect(() => {
    if (!seen || !sealed) return undefined;
    let current = true;
    writeFile(benchProduct().getState(), format).then(
      (written) => { if (current && written) { setFile({ ...written, format, sealed, finishes }); setError(undefined); } },
      (reason: unknown) => { if (current) setError({ message: reason instanceof Error ? reason.message : String(reason), format, sealed, finishes }); },
    );
    return () => { current = false; };
  }, [seen, sealed, finishes, format]);
  return {
    file: sealed && file?.format === format && file.sealed === sealed && file.finishes === finishes ? file : undefined,
    error: sealed && error?.format === format && error.sealed === sealed && error.finishes === finishes ? error.message : undefined,
  };
}

export function ProductData() {
  const section = useRef<HTMLElement>(null);
  const seen = useSeen(section, { ahead: '200px' });
  const [format, setFormat] = useState<FileFormat>('IFC4X3');
  const { file, error } = useFile(seen, format);
  const canonical = useProduct((state) => state.product?.canonical);
  const flexed = useProduct((state) => state.flexed);
  const finishes = useProduct((state) => state.finishes);
  const refused = useProduct((state) => state.refused !== undefined);
  const definition = useProduct((state) => state.definition);
  const document = useMemo(() => (canonical ? readDocument(canonical) : undefined), [canonical]);
  const source = useProduct((state) => state.source);
  const expressions = useMemo(() => (source ? readExpressions(source) : {}), [source]);
  const counted = useMemo(() => (file ? contents(file.text, file.format).slice(0, 9) : []), [file]);
  const extension = FORMATS.find(({ id }) => id === format)?.name ?? format;

  return (
    <section ref={section} id="data" className="section paper data">
      <div className="section-head">
        <h2>The data moves with the geometry</h2>
        <p>
          Properties are expressions over the same inputs. Classes and materials point to the buildingSMART Data Dictionary. This is the{' '}
          {document?.title.toLowerCase() ?? 'product'} from the top of the page, with the values you gave it.
        </p>
      </div>
      <div className="data-grid">
        <div className="sheet">
          <h3>Classification</h3>
          <dl className="facts">
            <div><dt>IFC class</dt><dd>{document && <a href={IFC_CLASSES + document.ifcClass}><code>{document.ifcClass}</code> in bSDD</a>}</dd></div>
            {document?.classification.map(({ system, code, uri }) => (
              <div key={code}><dt>{system}</dt><dd>{uri ? <a href={uri}><code>{code}</code> in bSDD</a> : <code>{code}</code>}</dd></div>
            ))}
            <div><dt>Definition</dt><dd><code>{document?.id}@{document?.version}</code></dd></div>
          </dl>
          <h3>Properties</h3>
          <dl className="facts worked">
            {Object.entries(flexed?.properties ?? {}).map(([key, value]) => {
              const { unit, ifc } = document?.properties[key] ?? {};
              const expression = expressions[key];
              return (
                <div key={key}>
                  <dt>{key.split('::').at(-1)}{ifc && <small>{fateOf(ifc, file)} <code>{ifc}</code></small>}</dt>
                  <dd><code>{valueText(value, unit)}</code>{expression && <small title={expression}><code>{expression}</code></small>}</dd>
                </div>
              );
            })}
          </dl>
          <Ports ports={flexed?.ports} />
        </div>
        <div className="sheet">
          <h3>Quantities by material</h3>
          <table className="quantities">
            <thead><tr><th scope="col">Material</th><th scope="col">Volume</th><th scope="col">Surface</th></tr></thead>
            <tbody>
              {flexed?.parts.map((part) => (
                <tr key={part.name}>
                  <th scope="row">{finishOfPart({ finishes }, part.name).name} <Dictionary uri={document?.materialUris[part.name === 'Body' ? materialInputs(definition)[0]?.id ?? '' : partInput(part.name)]} /></th>
                  <td>{measured(part.volume * 1000)} <small>dm³</small></td>
                  <td>{measured(part.area)} <small>m²</small></td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="note">Measured by this page from the evaluated mesh. They are not written into the file as quantity sets.</p>
        </div>
        <div className="sheet file">
          <div className="file-bar">
            <h3>The file</h3>
            <fieldset className="segments" aria-label="File format">
              {FORMATS.map(({ id, name }) => (
                <label key={id}><input type="radio" name="format" checked={format === id} onChange={() => setFormat(id)} /><span>{name}</span></label>
              ))}
            </fieldset>
          </div>
          <div className="file-body" aria-busy={!file && !error && !refused}>
            <ul className="contents">
              {counted.map(([name, count]) => <li key={name}><code>{name}</code><span>{whole(count)}</span></li>)}
            </ul>
            {/* eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- it scrolls, so a keyboard has to reach it */}
            <pre tabIndex={0} aria-label={`${extension} file`}>{file ? file.text.slice(0, PREVIEW) : error ?? (refused ? 'The product at the top refuses its values. Reset it there, and its file is written here.' : 'Writing…')}</pre>
          </div>
          <div className="file-foot">
            <p>
              {file && <>{whole(file.facts.bytes / 1024)} kB, {whole(file.facts.entities)} {format === 'IFCX' ? 'nodes' : 'entities'}, written in {milliseconds(file.milliseconds)} ms. {bodies(file.facts)}</>}
              {file && file.issues.length > 0 && ` ${file.issues.length} ${file.issues.length === 1 ? 'note' : 'notes'} from the writer.`}
            </p>
            {file && <p className="file-digest">SHA-256 of the file <code>{file.facts.sha256}</code></p>}
            <button type="button" className="btn solid" disabled={!file} onClick={() => file && download(file.text, fileName(benchProduct().getState(), format))}>Download {extension}</button>
          </div>
          {file && file.issues.length > 0 && <details className="issues"><summary>What the writer notes</summary><ul>{[...new Set(file.issues.map(({ message }) => message))].map((message) => <li key={message}>{message}</li>)}</ul></details>}
        </div>
      </div>
    </section>
  );
}

/** What became of the IFC property that a definition maps a property to. IFC4 lacks some that IFC4.3 has. */
function fateOf(property: string, file: FileResult | undefined): string {
  if (!file || file.facts.format === 'IFCX') return 'mapped to';
  return file.text.includes(`'${property.split('.')[1]}'`) ? 'written as' : 'not in this schema:';
}

/** How the file carries the geometry, counted in the file. */
function bodies({ format, sweptSolids, triangulatedFaceSets: meshes }: FileFacts): string {
  if (format === 'IFCX') return 'The definition, its values and the evaluated meshes, in one file.';
  const [swept, meshed] = [`${sweptSolids} swept ${sweptSolids === 1 ? 'solid' : 'solids'}`, `${meshes} triangulated ${meshes === 1 ? 'face set' : 'face sets'}`];
  if (!meshes) return `Every solid here is a sweep, and is written as one: ${swept}.`;
  return sweptSolids ? `Sweeps stay sweeps, and cut bodies are written as their evaluated meshes: ${swept}, ${meshed}.` : `The booleans are written as their evaluated meshes: ${meshed}.`;
}

/** The dictionary class of a material, named by the end of its address. */
function Dictionary({ uri }: { uri: string | undefined }) {
  return uri ? <a href={uri}>{uri.split('/').at(-1)?.toLowerCase().replaceAll('_', ' ')}</a> : null;
}

function Ports({ ports }: { ports: Readonly<Record<string, object>> | undefined }) {
  const entries = Object.entries(ports ?? {});
  if (!entries.length) return null;
  return (
    <>
      <h3>Ports</h3>
      <dl className="facts">
        {entries.map(([id, value]) => {
          const { label, system, flow, nominalSize } = record(value) ?? {};
          const name = localised(record(label) as Record<string, string> | undefined, 'en') ?? id;
          return <div key={id}><dt>{name}</dt><dd><code>{[nominalSize, system, flow].filter((entry) => typeof entry === 'string').join(' · ')}</code></dd></div>;
        })}
      </dl>
    </>
  );
}
