/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Writes the catalogue of a reference definition as an ETIM xChange V2.0 file, by its importer profile read
// backwards: each feature gets the value of the input it fills. So an importer that reads the file by the same
// profile must give the rows of the catalogue again. Every product in it is invented.
// Usage: node make-xchange.mjs <reference dir> <product> [<file.json> [<row ids.json>]]
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const STATUS = { active: 'ACTIVE', discontinued: 'OBSOLETE' };
const LANGUAGES = { en: 'en-GB', de: 'de-DE' };

/** The decimal text `q` with the other sign. */
const negated = (q) => (/^-/.test(q) ? q.slice(1) : Number(q) === 0 ? q : `-${q}`);

/** The members of an xChange feature that hold the cells `row` has for it, or undefined where it states none. */
function valueOf(feature, row, axes) {
  const number = (input) => {
    const cell = row[input]; if (cell === null || cell === undefined) return undefined;
    if (typeof cell === 'number') return String(cell);
    if (cell.u !== feature.unit) throw new Error(`${input} is in ${cell.u}, ${feature.feature} in ${feature.unit}`);
    return cell.q;
  };
  if (feature.accept) return { EtimValueCode: feature.accept[0] };
  switch (feature.type) {
    case 'number': { const q = number(feature.to); return q === undefined ? undefined : { EtimValueNumeric: q }; }
    case 'logical': { const cell = row[feature.to]; return cell === null || cell === undefined ? undefined : { EtimValueLogical: cell }; }
    case 'value': {
      const cell = row[feature.to]; if (cell === null || cell === undefined) return undefined;
      const code = Object.keys(feature.values).find((c) => feature.values[c] === cell.member);
      if (!code) throw new Error(`${feature.feature} has no code for ${cell.member}`);
      return { EtimValueCode: code };
    }
    case 'range': {
      const [min, max] = [number(feature.to.min), number(feature.to.max)];
      if (min === undefined && max === undefined) return undefined;
      // Zero is "not stated" for an end of a range.
      return { EtimValueRangeLower: min ?? '0', EtimValueRangeUpper: max ?? '0' };
    }
    case 'coordinate': {
      const out = {};
      for (const [to, input] of Object.entries(feature.to)) {
        const q = number(input); if (q === undefined) return undefined;
        const { from, sign } = axes[to];
        out[`EtimValueCoordinate${from.toUpperCase()}`] = sign < 0 ? negated(q) : q;
      }
      return out;
    }
    default: throw new Error(`${feature.feature} has the type ${feature.type}`);
  }
}

/** The xChange file of `pack`, and the row id of each article number. */
export function makeXchange(definition, pack, profile) {
  const { product, modelling } = profile.classes;
  const list = (row, features) => features.flatMap((f) => { const v = valueOf(f, row, profile.axes); return v ? [{ EtimFeatureCode: f.feature, ...v }] : []; });
  const ports = [...new Set(profile.features.filter((f) => f.classOf === 'modelling').map((f) => f.portCode))].sort();
  const products = Object.entries(pack.rows).map(([id, row]) => {
    if (!STATUS[row.status]) throw new Error(`row ${id} has the status ${row.status}`);
    const next = row.successor && pack.rows[row.successor].articleNumber;
    return {
      ProductIdentification: { ManufacturerName: definition.manufacturer, ManufacturerProductNumber: row.articleNumber, ProductGtin: [row.gtin] },
      ProductDetails: {
        ProductStatus: STATUS[row.status],
        ProductDescriptions: Object.entries(row.name).map(([l, text]) => ({ DescriptionLanguage: LANGUAGES[l], MinimalProductDescription: text })),
      },
      ...(next && { ProductRelations: [{ RelationType: 'SUCCESSOR', RelatedProducts: [{ RelatedManufacturerProductNumber: next }] }] }),
      EtimClassification: [{
        EtimReleaseVersion: '10.0',
        EtimClassCode: product.code, EtimClassVersion: Number(product.version), EtimFeatures: list(row, profile.features.filter((f) => f.classOf === 'product')),
        EtimModellingClassCode: modelling.code, EtimModellingClassVersion: Number(modelling.version),
        EtimModellingPorts: ports.map((code) => ({ EtimModellingPortcode: Number(code), EtimModellingFeatures: list(row, profile.features.filter((f) => f.classOf === 'modelling' && f.portCode === code)) })),
      }],
    };
  });
  return {
    catalogue: {
      SchemaVersion: '2.0', CatalogueId: 'EXAMPLE-1', CatalogueName: [{ Language: 'en-GB', CatalogueName: 'Invented products' }], CatalogueType: 'FULL', CatalogueValidityStart: '2026-01-01',
      Language: Object.values(LANGUAGES), Supplier: [{ SupplierName: definition.manufacturer, Product: products }],
    },
    rowIds: Object.fromEntries(Object.entries(pack.rows).map(([id, row]) => [row.articleNumber, id])),
  };
}

const text = (value) => `${JSON.stringify(value, null, 1)}\n`;
/** The same from the files of `dir`, as texts. */
export function xchangeOf(dir, name) {
  const read = (file) => JSON.parse(readFileSync(`${dir}/${file}.json`, 'utf8'));
  const { catalogue, rowIds } = makeXchange(read(name), read(`${name}-catalog`), read(`profiles/${name}`));
  return { catalogue: text(catalogue), rowIds: text(rowIds) };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const [dir, name, file, ids] = process.argv.slice(2);
  if (!dir || !name) { console.error('usage: node make-xchange.mjs <reference dir> <product> [<file.json> [<row ids.json>]]'); process.exit(2); }
  const made = xchangeOf(dir, name);
  if (file) writeFileSync(file, made.catalogue); else process.stdout.write(made.catalogue);
  if (ids) writeFileSync(ids, made.rowIds);
}
