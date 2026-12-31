/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

/** What a definition is next to the established ways to make a product parametric. Sources: docs/research of ifcx-param. */
const COLUMNS = ['ifcx-param', 'Revit families', 'GDL objects', 'ISO 16757'] as const;
const ROWS: readonly (readonly [string, string, string, string, string])[] = [
  ['What you author', 'A JSON document: typed inputs, expressions, checks and ops', 'Sketches, reference planes and constraints in the Family Editor', 'A script that draws as it runs, since 1983', 'CSG trees and property functions, some of them in JavaScript'],
  ['Where it lives', 'Inside the IFCX model, beside its values and its evaluated mesh', 'In a binary .rfa file, then inside the .rvt project', 'In a .gsm library part', 'In a product catalogue file; since 2025 also in IFC'],
  ['What evaluates it', 'Any implementation of the open text. Today there is one', 'Revit', 'Archicad', 'Planning software that implements the standard'],
  ['Can you check a result', 'Yes: a SHA-256 digest for each part, and a public conformance suite', 'No public test of an equal result', 'No public test of an equal result', 'We found no public conformance suite'],
  ['Who can read the text', 'Anyone. CC BY 4.0, on GitHub', 'The file format is not published', 'The language reference is public', 'Anyone who buys the parts'],
  ['Product ranges', 'Data packages of article rows, pinned by digest', 'Type catalogues, plain text beside the family', 'Parameter tables and macros', 'Its core strength: variants and article numbers'],
  ['Where it is ahead', 'Open text, readable diffs, a result to check', 'Constraints, sweeps, hosting in walls, 2D symbols, maturity', 'A full language, hosting, 2D symbols, maturity', 'Large ranges with technical data and functions'],
  ['Where it stands', 'A draft with no adopters yet', 'Decades of use and the largest libraries', 'Four decades of use', 'A published international standard'],
];

export function Compare() {
  return (
    <section id="compare" className="section paper compare">
      <div className="section-head">
        <h2>Next to what you use today</h2>
        <p>Parametric products are not a new idea. What is new is one that lives in the open model itself, with a digest to check its result by.</p>
      </div>
      {/* eslint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- it scrolls on a phone, so a keyboard has to reach it */}
      <section className="compare-scroll" tabIndex={0} aria-label="Comparison">
        <table>
          <thead><tr><th scope="col"><span className="visually-hidden">Question</span></th>{COLUMNS.map((name) => <th key={name} scope="col">{name}</th>)}</tr></thead>
          <tbody>
            {ROWS.map(([question, ...answers]) => (
              <tr key={question}><th scope="row">{question}</th>{answers.map((answer, index) => <td key={COLUMNS[index]}>{answer}</td>)}</tr>
            ))}
          </tbody>
        </table>
      </section>
      <p className="note">
        From public documentation, read in December 2026; the text of ISO 16757 is sold, so its column rests on previews.{' '}
        <a href="https://github.com/LTplus-AG/ifcx-param/tree/main/docs/research">The research notes with sources</a>. Revit is a trademark of Autodesk, Archicad and GDL are trademarks of Graphisoft.
      </p>
    </section>
  );
}
