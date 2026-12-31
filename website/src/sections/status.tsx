/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import { Mark } from '../ui/mark.js';

const STAGES = [
  ['v1.0', 'Catalogue products', 'Sizes, article tables, ports, clearance spaces, nested definitions, supplied and stored meshes.', 'Draft, in detail'],
  ['v1.1', 'Hosted openings', 'Doors and windows that cut the wall they sit in, plan symbols, mirrored copies.', 'Direction, with example files'],
  ['v1.2', 'Layered and linear systems', 'Walls and runs along a path, layer and profile sets, joins.', 'Direction'],
  ['v1.3', 'Generative assemblies', 'Railings, stairs and other products that repeat their parts.', 'Direction'],
] as const;

export function Status() {
  return (
    <section id="status" className="section status">
      <div className="section-head">
        <h2>It is a draft. Take it apart.</h2>
        <p>
          ifcx-param is a working title and not a buildingSMART name. There is one evaluator, no second implementation, no adopter and no outside
          review yet. A standard needs all of them, so the most useful thing you can do is try to break it.
        </p>
      </div>
      <ol className="stages">
        {STAGES.map(([version, name, text, state]) => (
          <li key={version}><code>{version}</code><h3>{name}</h3><p>{text}</p><span>{state}</span></li>
        ))}
      </ol>
      <div className="status-actions">
        <a className="btn solid" href="https://github.com/LTplus-AG/ifcx-param/tree/main/spec">Read the specification</a>
        <a className="btn" href="https://github.com/LTplus-AG/ifcx-param/issues">Report what breaks</a>
        <a className="btn" href="https://github.com/LTplus-AG/ifc-lite">IFClite on GitHub</a>
      </div>
    </section>
  );
}

export function Footer() {
  return (
    <footer className="foot">
      <a className="wordmark" href="https://www.ifclite.com/"><span className="ifl-mono-mark"><Mark /></span> IFClite</a>
      <p>
        <b>ifcx-param</b> is a working title. It is an open draft format by IFClite and no standard of buildingSMART.
      </p>
      <p>
        Specification text CC BY 4.0, code MPL-2.0, the coat rail Apache-2.0, the five gallery definitions CC0. The example products are invented and are no manufacturer’s.
        Class codes contain information from the ETIM classification model, under the ODC Attribution License.
        Material classes are from the Midas Heritage Dictionary of the Forum on Information Standards in Heritage, CC BY 3.0.
      </p>
      <p>Everything on this page is evaluated on your device. Nothing you type is sent anywhere.</p>
    </footer>
  );
}
