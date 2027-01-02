/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

interface HostAddin {
  readonly host: string;
  readonly levels: string;
  readonly summary: string;
  readonly supported: string;
  readonly inProgress: string;
  readonly licence: string;
  readonly repo: string;
  readonly href: string;
}

const ADDINS: readonly HostAddin[] = [
  {
    host: 'Revit 2026',
    levels: 'Level B · A · C',
    summary: 'Native loadable families (Level B), with a linked definition (Level A) and fixed-shape fallback (Level C).',
    supported: 'Native family generation for supported inputs, formulas and solid ops, with Level A re-evaluation and Level C fallback.',
    inProgress: 'Broader op coverage, hosted openings and deeper family parameter mapping.',
    licence: 'MPL-2.0',
    repo: 'LTplus-AG/ifcx-param-revit',
    href: 'https://github.com/LTplus-AG/ifcx-param-revit',
  },
  {
    host: 'Archicad 30',
    levels: 'Level B · A · C',
    summary: 'Native GDL library parts (Level B), with a linked definition (Level A) and fixed-shape fallback (Level C).',
    supported: 'Generated GDL library parts for supported inputs, 3D geometry and 2D plan symbols, with Level A re-evaluation and Level C fallback.',
    inProgress: 'Broader GDL geometry translation, hosted wall openings and additional host features.',
    licence: 'MPL-2.0',
    repo: 'LTplus-AG/ifcx-param-archicad',
    href: 'https://github.com/LTplus-AG/ifcx-param-archicad',
  },
  {
    host: 'Blender & Bonsai',
    levels: 'Level A',
    summary: 'Linked parametric mesh and IFC5/IFC4 types (Level A).',
    supported: 'Linked definitions evaluated into Blender meshes and Bonsai IFC5/IFC4 types through the shared core.',
    inProgress: 'Expanded editing workflows and round-trip attribute handling. Native Level B translation is not targeted here.',
    licence: 'GPL-3.0-or-later',
    repo: 'LTplus-AG/ifcx-param-blender',
    href: 'https://github.com/LTplus-AG/ifcx-param-blender',
  },
  {
    host: 'FreeCAD',
    levels: 'Level B · A',
    summary: 'Native VarSet, spreadsheet formulas and parametric sketches and solids (Level B), with a linked definition (Level A).',
    supported: 'Native VarSet properties, spreadsheet formulas and parametric sketches/solids for supported ops, alongside Level A evaluation.',
    inProgress: 'Remaining geometry ops, catalogue packaging and broader document integration.',
    licence: 'LGPL-2.1-or-later',
    repo: 'LTplus-AG/ifcx-param-freecad',
    href: 'https://github.com/LTplus-AG/ifcx-param-freecad',
  },
];

const LEVELS = [
  ['Level A', 'Linked definition', 'Parameters stay linked to the ifcx-param definition and re-evaluate through the shared core when edited.'],
  ['Level B', 'Native host object', 'Supported inputs, formulas and geometry ops build native families, GDL parts or FreeCAD features.'],
  ['Level C', 'Fixed-shape fallback', 'Where a host cannot represent an op natively, the add-in places the evaluated shape at the chosen values.'],
] as const;

const CORE = {
  repo: 'LTplus-AG/ifcx-param-host-core',
  href: 'https://github.com/LTplus-AG/ifcx-param-host-core',
  licence: 'MPL-2.0',
} as const;

export function Addins() {
  return (
    <section id="addins" className="section addins">
      <div className="section-head">
        <h2>Host add-ins</h2>
        <p>
          Open-source draft add-ins bring ifcx-param into four desktop authoring tools. All four call one shared C ABI core over the same Rust
          evaluator, and each is work in progress with its own host limits and licence.
        </p>
      </div>
      <ul className="addins-grid">
        {ADDINS.map(({ host, levels, summary, supported, inProgress, licence, repo, href }) => (
          <li key={host}>
            <div className="addin-head">
              <h3>{host}</h3>
              <code>{levels}</code>
            </div>
            <p className="addin-summary">{summary}</p>
            <dl className="addin-facts">
              <div><dt>Supported</dt><dd>{supported}</dd></div>
              <div><dt>In progress</dt><dd>{inProgress}</dd></div>
              <div><dt>Licence</dt><dd><code>{licence}</code></dd></div>
            </dl>
            <a className="addin-link" href={href}>{repo}</a>
          </li>
        ))}
      </ul>
      <div className="addins-foot">
        <div className="addin-core">
          <h3>Shared C ABI core</h3>
          <p>
            All four add-ins load <code>ifcx-param-host-core</code> ({CORE.licence}), a C ABI wrapper around the Rust evaluator and geometry kernel
            so each host runs the same evaluation rules.
          </p>
          <a className="btn small" href={CORE.href}>{CORE.repo}</a>
        </div>
        <dl className="addin-levels" aria-label="Integration levels">
          {LEVELS.map(([code, label, text]) => (
            <div key={code}>
              <dt><code>{code}</code> <span>{label}</span></dt>
              <dd>{text}</dd>
            </div>
          ))}
        </dl>
      </div>
      <p className="note">
        These repositories are open-source drafts under active development, not finished releases or vendor-endorsed products. Each repository tracks
        its current op coverage, known gaps and build instructions. Revit is a trademark of Autodesk, Archicad and GDL are trademarks of Graphisoft.
      </p>
    </section>
  );
}
