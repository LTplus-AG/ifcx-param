/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds and checks spec/vectors/hashes.json and spec/vectors/records.json (spec/hashes-records.md).
//   node tools/hashes.mjs           check (CI)
//   node tools/hashes.mjs --write   regenerate
// The check has three parts. (1) Every stated preimage, from the file alone, gives its stated
// bytes under RFC 8785 and its stated digest under SHA-256; every scenario's equalities hold.
// (2) The files equal what the example tools and tools/emit.mjs build, and the stamps equal those
// in the example IFCX files. (3) Mutation cases: each edits a copy of a vector and part (1) must
// reject it. Needs `npm ci` in spec/ (the synthetic documents are validated against the schemas).

import { readFileSync, writeFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import {
  jcs, sha, digestOf, uuidv5, ID_NS, definitionKey, lower, evaluationProjection, packageEvaluationProjection,
  bakeProfilePreimage, inputsAttributes, parseInputKey, outputPreimage, portsPreimage, portRecordError, recordError, sourcePreimage, readContext, si, evaluator,
} from '../../docs/examples/tools/lib.mjs';
import { checkDrawings, curves } from './curve-cases.mjs';
import { emitInstance, emitRecords, partition, bodyKeyPreimage, suppliedMeshes } from './emit.mjs';
import { load } from './schemas.mjs';

const ROOT = new URL('../../', import.meta.url);
const DIR = new URL('../vectors/', import.meta.url);
const text = (p) => readFileSync(new URL(p, ROOT), 'utf8');
const json = (p) => JSON.parse(text(p));
const vec = (preimage) => { const bytes = jcs(preimage); return { preimage, bytes, digest: sha(bytes) }; };
const clone = structuredClone;

// ---- inputs: the example documents, the carriers and synthetic documents ----

const CATALOG = 'docs/examples/catalog-products.ifcx';
const CASEMENT = 'docs/examples/casement-in-wall.ifcx';
const catalog = json(CATALOG).data;
const casement = json(CASEMENT).data;
const node = (data, path) => data.find((n) => n.path === path);
const embedded = (data, id) => {
  for (const n of data) {
    const t = n.attributes?.['ifcxparam::definition'];
    if (t !== undefined && JSON.parse(t).id === id) return { text: t, doc: JSON.parse(t) };
  }
  throw new Error(`no embedded ${id}`);
};
const basin = embedded(catalog, 'example.org/sanitary/wall-basin').doc;
const elbow = embedded(catalog, 'example.org/pipe/copper-elbow').doc;
const handleText = text('docs/examples/lever-handle.json');
const handle = JSON.parse(handleText);
const dimsText = text('docs/examples/pipe-elbow-dims.json');
const dims = JSON.parse(dimsText);
const pin = (d) => `${d.id}@${d.version}`;
const ref = (d) => ({ definition: pin(d), digest: sha(jcs(d)) });

// The carrier nodes the vectors read.
const P = {
  b600: 'f0a59a2d-77de-54d5-8145-ee357aaf21d8', b500: 'c35e2902-bee5-5cdb-869d-b2556d3699f0', elbowType: '4422744e-7679-510e-9de0-15264a8879c0',
  basin1: '039e09fd-5c07-5fb4-887b-a3f57836d52d', basin3: '2a59e2e1-d450-51d9-900d-6e0577513701', elbow1: '49944fa3-d8dd-5288-9999-470987ca4985',
  sash1: 'c79d1f0d-8531-5a03-ac5b-b70f4e291478', window: 'aad3cf1a-bd58-4c55-825a-21ebfacaa264',
  wall: '3e303896-3c3e-4f07-85b2-92b6df02df72',
};
const attrs = (data, path) => node(data, path).attributes;
const record = (data, path) => attrs(data, path)['ifcxparam::derived'];
const bk = definitionKey(basin.id); const ek = definitionKey(elbow.id);
const storedValues = (a, key) => Object.fromEntries(Object.entries(a).flatMap(([k, v]) => {
  const p = parseInputKey(k);
  return p && p.kind !== 'bind' && p.key === key ? [[p.id, v]] : [];
}));

// Lever handle releases: 1.0.1 changes metadata only; 1.1.0 changes a default.
const handle101 = clone(handle);
Object.assign(handle101, { version: '1.0.1', uri: 'https://example.org/ifcx-param/hardware/lever-handle/1.0.1.json', label: { en: 'Lever handle, renamed' } });
handle101.inputs.leverLength.label = { en: 'Length of the lever' };
const handle110 = clone(handle);
Object.assign(handle110, { version: '1.1.0', uri: 'https://example.org/ifcx-param/hardware/lever-handle/1.1.0.json' });
handle110.inputs.projection.default = { q: '70', u: 'mm' };
// The elbow's lookup package, metadata-only release.
const dims101 = clone(dims); Object.assign(dims101, { version: '1.0.1', licence: 'CC-BY-4.0' });

// The basin's catalog package with another article number, GTIN and status for its row B600, and the
// type node of that row repinned to it.
const articles = embedded(catalog, 'example.org/sanitary/wall-basin-catalog');
const rearticled = clone(articles.doc); rearticled.version = '2026.1.1';
const NEW_ARTICLE = { articleNumber: 'WB-600-451', gtin: '9520000006013', status: 'discontinued' };
for (const [id, { role }] of Object.entries(rearticled.columns)) {
  const field = { article: 'articleNumber', gtin: 'gtin', status: 'status' }[role];
  if (field) rearticled.rows.B600[id] = NEW_ARTICLE[field];
}
const b600Repinned = clone(attrs(catalog, P.b600));
Object.assign(b600Repinned['ifcxparam::catalog'], NEW_ARTICLE, { package: pin(rearticled), digest: sha(jcs(rearticled)) });

// A definition holding every metadata location the evaluation digest removes, and entries of id-keyed
// maps named `label` and `description`, which stay (Annex C item 45).
// An unused package must still target its declaring definition. Keep its document
// distinct from the pipe elbow's package even though evaluation reads neither here.
const projectionDims = { ...dims, id: 'example.org/test/widths', for: 'example.org/test/projection',
  columns: { w: { role: 'lookup', type: 'length' } }, keys: ['w'], rows: { r1: { w: { q: '1', u: 'm' } } } };
const projectionSource = {
  form: 'source', kind: 'definition', id: 'example.org/test/projection', version: '2.1.0', language: 'ifcx-param/1.0',
  class: 'IfcBuildingElementProxy', manufacturer: 'Example Ltd', uri: 'https://example.org/ifcx-param/test/projection/2.1.0.json',
  classification: [{ system: 'ETIM MC', code: 'MC000001' }], frameConvention: 'etim-mc', licence: 'Apache-2.0',
  outputGrant: 'ifcx-param-output-1.0', disclaimer: { en: 'Planning geometry.' }, label: { en: 'Projection test' },
  description: { en: 'Every metadata location.' },
  flex: [{ values: {}, expect: { checks: { fits: 'pass' } } }],
  enums: { Finish: [{ id: 'matt', code: 'M1', label: { en: 'Matt' } }, 'gloss'] },
  inputs: {
    width: { type: 'length', default: { q: '600', u: 'mm' }, displayUnit: 'mm', label: { en: 'Width' }, description: { en: 'Overall width' }, ui: { enabled: '= true' } },
    mountHeight: { type: 'length', default: { q: '900', u: 'mm' }, scope: 'instance' },
    finish: { type: { enum: 'Finish' }, default: { enum: 'Finish', member: 'matt' } },
    bracket: { type: 'boolean', default: false },
    description: { type: 'boolean', default: false, label: { en: 'An input named description' } },
    spare: { type: { slot: { class: 'IfcDiscreteAccessory', requires: {} } }, default: { ...ref(handle), values: {} } },
  },
  tables: {
    sizes: {
      label: { en: 'Sizes' }, description: { en: 'An inline table' },
      columns: { w: { role: 'lookup', type: 'length' }, label: { role: 'lookup', type: 'length' }, art: { role: 'article' }, pw: { role: 'property', type: 'length', property: 'bsi::ifc::prop::Depth', uri: 'https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/prop/Depth', displayUnit: 'mm' } },
      keys: ['w', 'label'],
      rows: { r1: { w: { q: '1', u: 'm' }, label: { q: '2', u: 'm' }, art: 'A-1', pw: { q: '1', u: 'm' } } },
    },
    dims: { package: pin(projectionDims), digest: sha(jcs(projectionDims)) },
  },
  derived: {
    area: { type: 'area', expr: '= width * width', label: { en: 'Area' } },
    label: { type: 'length', expr: '= width', description: { en: 'A derived value named label' } },
  },
  checks: { fits: { expr: '= width > 0 m', severity: 'error', message: { en: 'Too narrow' }, label: { en: 'Fits' } } },
  representations: [{ identifier: 'Body', label: { en: 'Body' }, ops: [
    { id: 'box', op: 'block', label: { en: 'Box' }, description: { en: 'The box' }, x: ['= -width / 2', '= width / 2'], y: [{ q: '0', u: 'm' }, { q: '1', u: 'm' }], z: [{ q: '0', u: 'm' }, { q: '1', u: 'm' }] },
    { id: 'grip', op: 'use', shared: true, ref: ref(handle), values: { projection: '= 50 mm' } },
  ] }],
  properties: { 'bsi::ifc::prop::Width': { expr: '= width', displayUnit: 'mm' } },
};
const projection = lower(projectionSource).doc;

// A lookup package with columns the package evaluation digest removes.
const pkgSource = {
  form: 'canonical', kind: 'package', id: 'example.org/test/projection-dims', version: '1.0.0', for: 'example.org/test/projection',
  language: 'ifcx-param/1.0', licence: 'CC0-1.0', outputGrant: 'ifcx-param-output-1.0', label: { en: 'Sizes' },
  columns: { w: { role: 'lookup', type: 'length' }, h: { role: 'lookup', type: 'length' }, art: { role: 'article' }, gtin: { role: 'gtin' }, bracketNo: { role: 'article', accessory: 'bracket' } },
  keys: ['w'],
  rows: { r1: { w: { q: '1', u: 'm' }, h: { q: '2', u: 'm' }, art: 'A-1', gtin: '9520000000017', bracketNo: 'BR-1' }, r2: { art: 'A-2' } },
  accessories: { bracket: { input: 'bracket', label: { en: 'Bracket' } } },
};
const pkg = lower(pkgSource).doc;
const pkgArticle = clone(pkg); Object.assign(pkgArticle, { version: '1.0.1' }); pkgArticle.rows.r1.art = 'A-1b'; pkgArticle.rows.r1.gtin = '9520000000024'; pkgArticle.rows.r1.bracketNo = 'BR-1b';

// A parent with two non-shared uses of the handle and a slot use (nested versions per use site).
const pairSource = (leftDoc, rightDoc) => ({
  form: 'source', kind: 'definition', id: 'example.org/test/handle-pair', version: '1.0.0', language: 'ifcx-param/1.0',
  class: 'IfcDiscreteAccessory',
  inputs: { spare: { type: { slot: { class: 'IfcDiscreteAccessory', requires: {} } }, default: { ...ref(handle), values: {} } } },
  representations: [{ identifier: 'Body', ops: [
    { id: 'left', op: 'use', ref: ref(leftDoc), at: { origin: [{ q: '-100', u: 'mm' }, { q: '0', u: 'm' }, { q: '0', u: 'm' }] } },
    { id: 'right', op: 'use', ref: ref(rightDoc), at: { origin: [{ q: '100', u: 'mm' }, { q: '0', u: 'm' }, { q: '0', u: 'm' }] } },
    { id: 'extra', op: 'use', slot: 'spare' },
  ] }],
});
const pair = (l, r) => lower(pairSource(l, r)).doc;
const pairVersions = pair(handle, handle110);
const pairSame = pair(handle, handle);
const pairRepin = pair(handle, handle101);

// A parent that nests the elbow, so the elbow's lookup package is read at a use site.
const bendSource = {
  form: 'source', kind: 'definition', id: 'example.org/test/elbow-run', version: '1.0.0', language: 'ifcx-param/1.0',
  class: 'IfcPipeFitting', inputs: {},
  representations: [{ identifier: 'Body', ops: [{ id: 'bend', op: 'use', ref: ref(elbow), values: { angle: '= 45 deg' } }] }],
};
const bend = lower(bendSource).doc;

// Only the nested definition names handedness.
const handed = lower({ ...bendSource, id: 'example.org/test/handed',
  representations: [{ identifier: 'Body', ops: [{ id: 'side', op: 'group', when: '= handedness == "normal"', ops: [] }] }],
}).doc;
const handedParent = (id, target, inputs = {}) => lower({ ...bendSource, id: `example.org/test/${id}`, inputs,
  representations: [{ identifier: 'Body', ops: [{ id: 'inner', op: 'use', ...target }] }],
}).doc;
const handedRoot = handedParent('handed-root', { ref: ref(handed), shared: false });
const handedShared = handedParent('handed-shared', { ref: ref(handed), shared: true });

// A holder whose slot `frame` takes a frame candidate, which has its own slot `bracket`, read only
// in a branch its default does not take. Bracket 1.0.1 changes metadata only; 2.0.0 a default. A
// definition's slot default holds scalar literals only, so the nested slot value is the instance's.
const unit = [{ q: '0', u: 'm' }, { q: '1', u: 'm' }];
const bracketSource = (version, depth, extra = {}) => ({
  form: 'source', kind: 'definition', id: 'example.org/test/bracket', version, language: 'ifcx-param/1.0', class: 'IfcDiscreteAccessory', ...extra,
  inputs: { depth: { type: 'length', default: { q: depth, u: 'mm' } } },
  representations: [{ identifier: 'Body', ops: [{ id: 'plate', op: 'block', x: unit, y: unit, z: [{ q: '0', u: 'm' }, '= depth'] }] }],
});
const bracket = lower(bracketSource('1.0.0', '20')).doc;
const bracket101 = lower(bracketSource('1.0.1', '20', { label: { en: 'Bracket, renamed' } })).doc;
const bracket200 = lower(bracketSource('2.0.0', '30')).doc;
const slotType = (cls) => ({ slot: { class: cls, requires: {} } });
const handedSlot = handedParent('handed-slot', { slot: 'part' }, {
  part: { type: slotType(handed.class), default: { ...ref(handed), values: {} } },
});
// Rows that choose the bracket, in an inline table and in a catalog package.
const bracketRows = { columns: { bracket: { role: 'input' } }, rows: { a: { bracket: ref(bracket) }, b: { bracket: { ...ref(bracket101), values: { depth: { q: '25', u: 'mm' } } } } } };
const { keys: _keys, accessories: _accessories, ...bare } = pkgSource;
const slotPackage = lower({ ...bare, id: 'example.org/test/brackets', for: 'example.org/test/bracket-rows', ...bracketRows }).doc;
const slotCell = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/bracket-rows', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcFurniture',
  inputs: { bracket: { type: slotType('IfcDiscreteAccessory'), optional: true } },
  tables: { sizes: bracketRows },
  representations: [{ identifier: 'Body', ops: [{ id: 'plate', op: 'block', x: unit, y: unit, z: unit }] }],
}).doc;
const frame = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/frame', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: {
    braced: { type: 'boolean', default: false },
    bracket: { type: slotType('IfcDiscreteAccessory'), default: { ...ref(bracket), values: {} } },
  },
  representations: [{ identifier: 'Body', ops: [
    { id: 'rail', op: 'block', x: unit, y: unit, z: unit },
    { id: 'brace', op: 'use', slot: 'bracket', when: '= braced' },
  ] }],
}).doc;
// The frame slot value with its nested bracket pinned to `b`; braced, the bracket is expanded at
// the nested use site `mount/brace`.
const framed = (b, braced) => ({ ...ref(frame), values: { ...(braced && { braced: true }), bracket: { ...ref(b), values: {} } } });
const holder = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/holder', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: { frame: { type: slotType('IfcBuildingElementProxy'), default: { ...ref(frame), values: {} } } },
  representations: [{ identifier: 'Body', ops: [{ id: 'mount', op: 'use', slot: 'frame' }] }],
}).doc;
const candidates = Object.fromEntries([frame, bracket, bracket101, bracket200].map((d) => [pin(d), d]));
const BRACKETS = [['1.0.0', bracket], ['1.0.1, metadata only', bracket101], ['2.0.0, a default changed', bracket200]];

// Profiles with their own frames (Annex C item 54), one op of each kind: a turned frame, one with an
// origin only, one with axes only, one turned over. `turn` and `shift` are read only by such a frame.
const at = (...v) => v.map((q) => (typeof q === 'number' ? { q: String(q), u: 'm' } : q));
const placedProfiles = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/placed-profiles', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: {
    turn: { type: 'angle', default: { q: '30', u: 'deg' } },
    shift: { type: 'length', default: { q: '100', u: 'mm' } },
    unread: { type: 'length', default: { q: '1', u: 'm' } },
  },
  representations: [{ identifier: 'Body', ops: [
    { id: 'bar', op: 'extrude', depth: '= 1 m', at: { origin: at(1, 2, 3) },
      profile: { op: 'rectangle', x: '= 2 m', y: '= 1 m', at: { origin: at('= shift', 0, 0), axis: [0, 0, 1], refDirection: ['= cos(turn)', '= sin(turn)', 0] } } },
    { id: 'plate', op: 'extrude', depth: '= 1 m',
      profile: { op: 'polygon', points: [at(0, 0), at(0, 2), at(1, 2), at(1, 0)], at: { origin: at(1, 0, 0), axis: [0, 0, -2], refDirection: [3, 4, 0] } } },
    { id: 'frame', op: 'extrude', depth: '= 1 m',
      profile: { op: 'rectangleHollow', x: '= 2 m', y: '= 1 m', wall: '= 0.1 m', at: { axis: [0, 0, 1], refDirection: [0, 1, 0] } } },
    { id: 'rod', op: 'extrude', depth: '= 1 m', profile: { op: 'circle', radius: '= 0.5 m', at: {} } },
    { id: 'elbow', op: 'revolve', angle: '= 90 deg', profile: { op: 'circleHollow', radius: '= 20 mm', wall: '= 2 mm', at: { origin: at('= shift', 0, 0) } } },
  ] }],
}).doc;

// Profiles guarded by `when: false`: members are skipped, no record is emitted, and a difference
// whose first operand is skipped emits nothing (eval.rs, O1/O6).
const profileWhen = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/profile-when', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: {},
  representations: [{ identifier: 'Body', ops: [
    { id: 'a', op: 'extrude', depth: '= 1 m', profile: { op: 'rectangle', when: false, x: '= 1 m / 0', y: '= 1 m' } },
    { id: 'b', op: 'block', x: at(0, 1), y: at(0, 1), z: at(0, 1) },
    { id: 'd', op: 'difference', of: ['a', 'b'] },
    { id: 'c', op: 'revolve', angle: '= 90 deg', profile: { op: 'circle', when: false, radius: '= 0 m' } },
    { id: 'e', op: 'block', x: at(0, 1), y: at(0, 1), z: at(0, 1) },
  ] }],
  interface: { envelopes: { hole: { kind: 'cutOut', op: 'extrude', depth: '= 1 m', profile: { op: 'circle', when: false, radius: '= 0 m' } } } },
}).doc;

// Envelopes of kind `cutOut`: `ceiling` in no frame of its own, `wall` turned by its `at`, beside a
// block of another kind. The Body holds none of them.
const downlight = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/downlight', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: {
    hole: { type: 'length', default: { q: '68', u: 'mm' } }, depth: { type: 'length', default: { q: '100', u: 'mm' } },
  },
  representations: [{ identifier: 'Body', ops: [
    { id: 'trim', op: 'extrude', depth: '= 5 mm', profile: { op: 'circle', radius: '= hole / 2 + 6 mm' }, at: { origin: ['= 0 m', '= 0 m', '= -5 mm'] } },
  ] }],
  interface: { envelopes: {
    ceiling: { kind: 'cutOut', op: 'extrude', profile: { op: 'circle', radius: '= hole / 2' }, depth: '= depth' },
    wall: { kind: 'cutOut', op: 'extrude', profile: { op: 'circle', radius: '= hole / 2' }, depth: '= depth',
      at: { origin: ['= 50 mm', '= 0 m', '= 1.2 m'], axis: [0, 1, 0], refDirection: [1, 0, 0] } },
    works: { kind: 'installation', op: 'block', x: ['= -hole', '= hole'], y: ['= -hole', '= hole'], z: ['= 0 m', '= depth'] },
  } },
}).doc;

// Voids (cuts.md): `daylight` is one op; `sill` a list of a boolean, an op that is its operand, a repeat and an op that is
// switched off; `none` draws nothing, so it has no child. Evaluated whatever the bake profile.
const gate = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/gate', version: '1.0.0', language: 'ifcx-param/1.1', class: 'IfcDoor',
  inputs: { w: { type: 'length', default: { q: '1.2', u: 'm' } }, t: { type: 'length', default: { q: '0.3', u: 'm' } }, n: { type: 'integer', default: 2 } },
  representations: [{ identifier: 'Body', ops: [{ id: 'leaf', op: 'block', x: ['= 0 m', '= w'], y: ['= 0 m', '= 40 mm'], z: ['= 0 m', '= 2 m'] }] }],
  interface: { voids: {
    sill: [
      { id: 'tray', op: 'difference', of: ['bed', 'lip'] },
      { id: 'bed', op: 'block', x: ['= -0.1 m', '= w + 0.1 m'], y: ['= -10 mm', '= t'], z: ['= -0.1 m', '= 0 m'] },
      { id: 'lip', op: 'block', x: ['= -0.2 m', '= w + 0.2 m'], y: ['= t - 20 mm', '= t + 20 mm'], z: ['= -0.2 m', '= -50 mm'] },
      { id: 'pins', op: 'repeat', index: 'i', count: '= n', max: 4, body: { id: 'pin', op: 'extrude', depth: '= t / 2', profile: { op: 'circle', radius: '= 20 mm' }, at: { origin: ['= (i + 1) * 0.4 m', '= 0 m', '= -0.2 m'], axis: [0, 1, 0], refDirection: [1, 0, 0] } } },
      { id: 'spare', op: 'block', when: '= n > 3', x: ['= 0 m', '= w'], y: ['= 0 m', '= t'], z: ['= 2 m', '= 3 m'] },
    ],
    daylight: { id: 'hole', op: 'block', x: ['= 0 m', '= w'], y: ['= -10 mm', '= t + 10 mm'], z: ['= 0 m', '= 2 m'] },
    none: [{ id: 'never', op: 'block', when: '= n > 3', x: ['= 0 m', '= w'], y: ['= 0 m', '= t'], z: ['= 2 m', '= 3 m'] }],
  } },
}).doc;
// A definition that declares one void, whose child is `Void` whatever its id.
const slot = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/slot', version: '1.0.0', language: 'ifcx-param/1.1', class: 'IfcWindow',
  inputs: { w: { type: 'length', default: { q: '0.5', u: 'm' } } },
  interface: { voids: { through: { id: 'hole', op: 'block', x: ['= 0 m', '= w'], y: ['= -10 mm', '= 0.31 m'], z: ['= 0 m', '= 1 m'] } } },
}).doc;

// Booleans (Annex C item 4, H2, O2, O6). `cut` names ops before and after it, in `of` order rather
// than list order, one of them another boolean and one that is never drawn whatever its `emit`;
// `far` stands in a frame that encloses none of its operands; `spare` is hidden; `never` is empty,
// having no first operand. With `rest` false, `both` is empty and so is `cut`, whose first operand
// it is, and `trim` loses its last operand.
const span = (a, b) => at(a, b);
const box = (id, x, more = {}) => ({ id, op: 'block', material: '= mat', x: span(x, `= ${x} m + w`), y: span(0, 1), z: span(0, 1), ...more });
const MAT = { mat: { type: 'material', default: { uri: 'https://example.org/steel' } } };
const STEEL = { mat: { ref: 'steel' } };
const booleans = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/booleans', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: {
    ...MAT, w: { type: 'length', default: { q: '2', u: 'm' } }, bore: { type: 'length', default: { q: '100', u: 'mm' } },
    rest: { type: 'boolean', default: true }, unread: { type: 'length', default: { q: '1', u: 'm' } },
  },
  representations: [{ identifier: 'Body', ops: [
    { id: 'cut', op: 'difference', of: ['both', 'hole', 'slot'], material: '= mat', at: { origin: at(9, 0, 0) } },
    box('left', 0, { at: { origin: at(0, 1, 0) }, when: '= rest' }),
    { id: 'both', op: 'union', of: ['right', 'left'], material: '= mat' },
    { id: 'holes', op: 'group', at: { origin: at(0, 0, 2), axis: [0, 1, 0], refDirection: [1, 0, 0] }, ops: [
      { id: 'hole', op: 'extrude', emit: false, material: '= mat', depth: '= 1 m', profile: { op: 'circle', radius: '= bore' }, at: { origin: at(0.5, 0, 0) } },
      box('slot', 3),
    ] },
    box('right', 1, { when: '= rest' }),
    box('spare', 4, { emit: false }),
    { id: 'aside', op: 'group', at: { origin: at(7, 0, 0) }, ops: [{ id: 'far', op: 'union', of: ['peg'], material: '= mat' }] },
    box('peg', 5),
    { id: 'gone', op: 'group', when: false, ops: [box('base', 6)] },
    { id: 'never', op: 'difference', of: ['base', 'chip'], material: '= mat' },
    box('chip', 6),
    { id: 'trim', op: 'difference', of: ['bar', 'end'], material: '= mat' },
    box('bar', 7), box('end', 8, { when: '= rest' }),
  ] }],
}).doc;
// An `of` inside a `repeat` body and a `switch` case names the ops of that iteration or case only.
const booleanScopes = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/boolean-scopes', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  enums: { End: ['open', 'capped'] },
  inputs: { ...MAT, w: { type: 'length', default: { q: '2', u: 'm' } }, end: { type: { enum: 'End' }, default: { enum: 'End', member: 'open' } } },
  representations: [{ identifier: 'Body', ops: [
    { id: 'row', op: 'repeat', index: 'i', count: 3, max: 3, at: { origin: at(0, 1, 0) }, body: [
      { id: 'post', op: 'difference', of: ['shaft', 'notch'], material: '= mat', at: { origin: ['= i * 1 m', '= 0 m', '= 0 m'] } },
      box('shaft', 0, { at: { origin: ['= i * 10 m', '= 0 m', '= 0 m'] }, when: '= i != 1' }),
      { id: 'top', op: 'group', ops: [box('notch', 1, { when: '= i != 0' })] },
    ] },
    { id: 'ends', op: 'switch', on: '= end', cases: {
      open: [box('lip', 20), { id: 'rim', op: 'union', of: ['lip'], material: '= mat' }],
      capped: [box('cap', 30), box('vent', 31), { id: 'lid', op: 'difference', of: ['cap', 'vent'], material: '= mat' }],
    } },
  ] }],
}).doc;
// Operands that expand other ops: one record stands for itself, two or more for a `union` at the op,
// in its frames, and none for nothing. `post` is named twice, and each boolean holds its own copy.
// `kit` is hidden, an operand all the same, `store` hides all it holds but `pin`, which `far` draws,
// and `attic` draws nothing.
const booleanComposed = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/boolean-composed', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  enums: { End: ['bare', 'plain', 'double'] },
  inputs: { ...MAT, w: { type: 'length', default: { q: '2', u: 'm' } }, n: { type: 'integer', default: 3 }, end: { type: { enum: 'End' }, default: { enum: 'End', member: 'double' } } },
  representations: [{ identifier: 'Body', ops: [
    { id: 'cut', op: 'difference', of: ['legs', 'tools'], material: '= mat', at: { origin: at(9, 0, 0) } },
    { id: 'frame', op: 'group', at: { origin: at(0, 0, 5) }, ops: [
      { id: 'legs', op: 'repeat', index: 'i', count: '= n', max: 3, at: { origin: at(0, 1, 0) }, body: [box('leg', 0, { at: { origin: ['= i * 3 m', '= 0 m', '= 0 m'] } })] },
    ] },
    { id: 'tools', op: 'group', ops: [
      box('drill', 1), box('blank', 1, { emit: false }),
      { id: 'inner', op: 'group', at: { origin: at(0, 0, 1) }, ops: [{ id: 'pair', op: 'union', of: ['ends', 'post'], material: '= mat' }] },
    ] },
    { id: 'ends', op: 'switch', on: '= end', at: { origin: at(4, 0, 0) }, cases: {
      bare: [],
      plain: [box('plug', 20)],
      double: [{ id: 'lid', op: 'difference', of: ['cap', 'vent'], material: '= mat' }, box('cap', 20), box('vent', 21), box('rim', 22)],
    } },
    box('post', 5, { at: { origin: at(0, 0, 3) } }),
    { id: 'trim', op: 'union', of: ['ends', 'post', 'kit'], material: '= mat' },
    { id: 'kit', op: 'group', emit: false, ops: [box('saw', 6), box('file', 7)] },
    { id: 'store', op: 'group', emit: false, at: { origin: at(0, 8, 0) }, ops: [box('pin', 8), box('nail', 9)] },
    { id: 'far', op: 'union', of: ['pin'], material: '= mat' },
    { id: 'attic', op: 'switch', emit: false, on: '= end', cases: { bare: [box('dust', 10)], plain: [], double: [box('trunk', 11)] } },
  ] }],
}).doc;

// One input of each value type of Annex C item 65: literals as written in the definition's digest,
// SI numbers in `inputsHash` and `sourceHash`.
const valueTypes = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/value-types', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: {
    ratio: { type: 'dimensionless', default: { q: '0.35', u: '1' }, displayUnit: '1' },
    drop: { type: 'pressure', default: { q: '0.25', u: 'bar' }, displayUnit: 'kPa' },
    delay: { type: 'time', default: { q: '1.5', u: 'min' } },
    flow: { type: 'volumetricFlow', default: { q: '1.1', u: 'm3/h' }, range: [{ q: '0', u: 'l/s' }, { q: '1', u: 'm3/s' }] },
    supply: { type: 'voltage', default: { q: '230', u: 'V' } },
  },
  derived: { half: { type: 'dimensionless', expr: '= ratio / 2' }, heat: { type: 'power', expr: '= flow * drop' } },
  representations: [{ identifier: 'Body', ops: [{ id: 'body', op: 'block', x: unit, y: unit, z: unit }] }],
}).doc;

// A port member and two properties that a `when` can leave out: only the `displayUnit` is metadata.
const whens = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/whens', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: { stated: { type: 'boolean', default: true } },
  representations: [{ identifier: 'Body', ops: [{ id: 'body', op: 'block', x: unit, y: unit, z: unit }] }],
  interface: { ports: { mains: { frame: {}, domain: 'CABLE', flow: 'SINK', phases: { expr: '= 3', when: '= stated' } } } },
  properties: { 'a::P': { expr: '= 1 m', displayUnit: 'mm', when: '= stated' }, 'a::Q': { expr: '= 1 m', when: '= stated' }, 'a::R': { expr: '= 1 m', displayUnit: 'mm' } },
}).doc;

// An input and two properties that name a standard IFC property, which is metadata as `displayUnit` is.
const standard = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/standard', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcElectricDistributionBoard',
  inputs: { rated: { type: 'current', default: { q: '16', u: 'A' }, ifcProperty: { set: 'Pset_ElectricalDeviceCommon', name: 'RatedCurrent' } } },
  representations: [{ identifier: 'Body', ops: [{ id: 'body', op: 'block', x: unit, y: unit, z: unit }] }],
  properties: { 'a::P': { expr: '= 1 m', ifcProperty: { set: 'Pset_A', name: 'P' } }, 'a::Q': { expr: '= 1 m', displayUnit: 'mm', ifcProperty: { set: 'Pset_A', name: 'Q' }, when: '= rated > 0 A' } },
}).doc;

// Datums: `shift` is read by the body through two of them, `unread` by one that no op reads.
const planes = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/planes', version: '1.0.0', language: 'ifcx-param/1.1', class: 'IfcBuildingElementProxy',
  inputs: Object.fromEntries(['shift', 'width', 'unread'].map((id) => [id, { type: 'length', default: { q: '1', u: 'm' } }])),
  datums: { left: { plane: 'x', at: '= shift', label: { en: 'Left' }, description: { en: 'The left face' } }, right: { offset: 'left', by: '= width', label: { en: 'Right' } },
    mid: { midpoint: ['left', 'right'] }, flip: { mirror: 'left', about: 'mid' }, free: { offset: 'mid', by: '= unread' } },
  representations: [{ identifier: 'Body', ops: [{ id: 'body', op: 'block', x: '= [mid, flip]', y: unit, z: unit }] }],
}).doc;

// A definition with contexts: its body reads a field of the host through a derived value and whether a plan cut is known,
// a property two more, one in a branch that is not taken, and nothing the last.
const reveal = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/reveal', version: '1.0.0', language: 'ifcx-param/1.1', class: 'IfcBuildingElementProxy',
  inputs: { width: { type: 'length', default: { q: '1', u: 'm' } } },
  context: {
    host: { from: 'parent', class: ['IfcWall'], label: { en: 'Wall' }, description: { en: 'The wall it is in' }, provides: { thickness: { type: 'length', from: { output: 'thickness', attribute: 'bsi::ifc::prop::Width' } },
      rating: { type: 'integer' }, spare: { type: 'integer' }, unread: { type: 'string' } } },
    cut: { kind: 'viewCut', provides: { height: { type: 'length' } } },
  },
  derived: { depth: { type: 'length', expr: '= if(isBound(host), host.thickness, 0.1 m)' } },
  interface: { outputs: { depth: { type: 'length', expr: '= depth', label: { en: 'Depth' } }, rated: { type: 'boolean', expr: '= isBound(host) && host.rating > 30' } } },
  representations: [{ identifier: 'Body', ops: [{ id: 'body', op: 'block', x: '= [0 m, width]', y: '= [0 m, depth]', z: unit }, { id: 'mark', op: 'block', when: '= isBound(cut)', x: unit, y: unit, z: unit }] }],
  properties: { 'bsi::ifc::prop::FireRating': { expr: '= if(isBound(host), if(width > 5 m, host.spare, host.rating), 0)' } },
}).doc;
// One that passes its host on.
const lining = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/lining', version: '1.0.0', language: 'ifcx-param/1.1', class: 'IfcBuildingElementProxy',
  inputs: {}, context: reveal.context,
  representations: [{ identifier: 'Body', ops: [{ id: 'reveal', op: 'use', shared: true, ref: ref(reveal), context: ['host'] }] }],
}).doc;
const HOST = { thickness: 0.3, rating: 60, unread: 'a' };
const CUT = { representations: ['Body'], cutHeight: 1.1 };

// Inputs read only by an element's FootPrint or by a shared use do not enter the Body key.
const elementPlan = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/element-plan', version: '1.0.0', language: 'ifcx-param/1.1', class: 'IfcDoor',
  inputs: {
    width: { type: 'length', default: { q: '1', u: 'm' } },
    projection: { type: 'length', default: { q: '65', u: 'mm' } },
  },
  representations: [{ identifier: 'Body', ops: [
    { id: 'body', op: 'block', x: unit, y: unit, z: unit },
    { id: 'leaf', op: 'element', class: 'IfcMember', representations: [{ identifier: 'FootPrint', targetView: 'PLAN_VIEW', ops: [
      { id: 'edge', op: 'line', style: 'frame', class: 'cut', from: ['= 0 m', '= 0 m'], to: ['= width', '= 0 m'] },
    ] }] },
    { id: 'grip', op: 'use', shared: true, ref: ref(handle), values: { projection: '= projection' } },
  ] }],
}).doc;

// ---- hashes.json ----

const encodingCase = (name, src) => { const bytes = jcs(JSON.parse(src)); return { name, json: src, bytes, digest: sha(bytes) }; };
const encoding = [
  encodingCase('an integral number has no fraction or exponent', '{"q":1.0,"r":2.50,"s":1E2}'),
  encodingCase('negative zero is written 0', '[-0,0,-0.0]'),
  encodingCase('numbers in shortest round-trip form', '[0.1,0.30000000000000004,1e21,1e-7,123456789012345680000,4.35,5e-324]'),
  encodingCase('members sorted by UTF-16 code units, not code points', '{"b":1,"a":2,"\\u00e9":3,"Z":4,"\\u20ac":5,"\\ud83d\\ude00":6,"\\uff61":7}'),
  encodingCase('string escapes as ECMAScript writes them', '["\\u0000\\u001f","\\"\\\\","\\/","\\u00e9","\\u2028","\\t"]'),
  encodingCase('short escapes for backspace, form feed, newline and return; DEL stays literal', '["\\b\\f\\n\\r","\\u007f"]'),
  encodingCase('the last fixed-notation value below 1 and the first exponent one', '[0.000001,0.0000001]'),
  encodingCase('whitespace dropped, array order kept', '{ "a" : [ 3, 1, 2 ], "b" : { } }'),
];

const docCase = (name, t) => ({ name, text: t, canonical: jcs(JSON.parse(t)) === t, digest: sha(t) });
const documents = [
  docCase('lever handle 1.0.0 (docs/examples/lever-handle.json)', handleText),
  docCase('lever handle 1.0.1, metadata only', jcs(handle101)),
  docCase('lever handle 1.1.0, a default changed', jcs(handle110)),
  docCase('elbow dimensions package 1.0.0 (docs/examples/pipe-elbow-dims.json)', dimsText),
  docCase('elbow dimensions package 1.0.1, metadata only', jcs(dims101)),
  docCase('basin catalog package 2026.1.0 (catalog-products.ifcx)', articles.text),
  docCase('basin catalog package 2026.1.1, a new article number, GTIN and status', jcs(rearticled)),
  docCase('handle pair, 1.0.0 and 1.1.0 at two sites', jcs(pairVersions)),
  docCase('handle pair, 1.0.0 at both sites', jcs(pairSame)),
  docCase('handle pair, 1.0.0 and 1.0.1 at two sites', jcs(pairRepin)),
  docCase('nested definition that reads handedness', jcs(handed)),
  docCase('root with a non-shared reference', jcs(handedRoot)),
  docCase('root with a shared reference', jcs(handedShared)),
  docCase('root with a slot default', jcs(handedSlot)),
  { name: 'the lever handle pretty-printed is not canonical', text: JSON.stringify(handle, null, 2), canonical: false },
];

const evalCase = (name, doc) => ({ name, document: doc, ...vec(evaluationProjection(doc)) });
const evaluation = [
  evalCase('lever handle 1.0.0', handle),
  evalCase('lever handle 1.0.1, metadata only', handle101),
  evalCase('lever handle 1.1.0, a default changed', handle110),
  evalCase('every metadata location', projection),
  evalCase('handle pair, 1.0.0 at both sites', pairSame),
  evalCase('handle pair, 1.0.0 and 1.0.1 at two sites', pairRepin),
  evalCase('an input of each value type of Annex C item 65', valueTypes),
  evalCase('a slot value in an input cell, its pin reduced to the id', slotCell),
  evalCase('a port member and properties with a when (Annex C item 165)', whens),
  evalCase('an input and properties with an ifcProperty (Annex C item 177)', standard),
  evalCase('datums of each form, without their labels', planes),
  evalCase('contexts and outputs, without their labels', reveal),
  evalCase('a use that passes its host on', lining),
  evalCase('element with FootPrint and shared use', elementPlan),
];

const pkgCase = (name, doc) => ({ name, document: doc, ...vec(packageEvaluationProjection(doc)) });
const packages = [
  pkgCase('elbow dimensions 1.0.0', dims),
  pkgCase('elbow dimensions 1.0.1, metadata only', dims101),
  pkgCase('catalog columns and accessories removed, an emptied row kept', pkg),
  pkgCase('an article and a GTIN changed', pkgArticle),
  pkgCase("a slot value in a package's input cell, its pin reduced to the id", slotPackage),
];

const tetra = { points: [[0, 0, 0], [0.5, 0, 0], [0, 0.5, 0], [0, 0, 0.5]], faceVertexIndices: [0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3] };
// The path name and node path of a node addressed by a digest: <kind>/<digest>, UUIDv5.
const addressed = (kind, digest) => ({ pathName: `${kind}/${digest}`, path: uuidv5(ID_NS, `${kind}/${digest}`) });
const meshCase = (name, mesh) => {
  const v = vec(mesh);
  return { name, ...v, childName: `mesh:${v.digest.slice(7)}`, ...addressed('mesh', v.digest) };
};
const definitionNode = (name, t) => {
  const digest = sha(t);
  return { name, text: t, canonical: true, digest, childName: `definition:${digest.slice(7)}`, ...addressed('definition', digest) };
};
const meshes = [
  meshCase('a supplied tetrahedron', tetra),
  definitionNode('embedded definition node of the lever handle (casement-in-wall.ifcx)', handleText),
];

// inputsHash: A from the composed node; the composed node is the type node's attributes with the
// occurrence's own over them.
const inputsCase = (name, doc, type, occurrence) => {
  const composed = { ...type, ...occurrence };
  return { name, definition: pin(doc), type, occurrence, ...vec({ v: 'ifcx-param-inputs/1', attributes: inputsAttributes(composed, doc) }) };
};
const pk = definitionKey(projection.id);
const projRef = (d) => ({ 'ifcxparam::ref': ref(d) });
const typeNode = (d) => ({ ...projRef(d), [`ifcxparam::value::${pk}::width`]: 0.6 });
const occOwn = { 'bsi::ifc::class': { code: 'IfcBuildingElementProxy', uri: 'https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/IfcBuildingElementProxy' }, [`ifcxparam::value::${pk}::mountHeight`]: 0.85 };
const projection101 = clone(projection); Object.assign(projection101, { version: '2.1.1', label: { en: 'Renamed' } });
// 25 kPa, 90 s, 1.1 m3/h, 400 V and a ratio of 1, in SI.
const GIVEN_65 = { drop: 25000, delay: 90, flow: si({ q: '1.1', u: 'm3/h' }), supply: 400, ratio: 1 };
const VALUES_65 = Object.fromEntries(Object.entries(GIVEN_65).map(([id, v]) => [`ifcxparam::value::${definitionKey(valueTypes.id)}::${id}`, v]));
const inputs = [
  inputsCase('basin B600 occurrence (catalog-products.ifcx)', basin, attrs(catalog, P.b600), attrs(catalog, P.basin1)),
  inputsCase('basin B600 occurrence, its type node repinned to a package with a new article number', basin, b600Repinned, attrs(catalog, P.basin1)),
  inputsCase('basin B500 occurrence (catalog-products.ifcx)', basin, attrs(catalog, P.b500), attrs(catalog, P.basin3)),
  inputsCase('elbow occurrence (catalog-products.ifcx)', elbow, attrs(catalog, P.elbowType), attrs(catalog, P.elbow1)),
  inputsCase('inherited type value and an own instance value', projection, typeNode(projection), occOwn),
  inputsCase('an own instance value at its default', projection, typeNode(projection), { ...occOwn, [`ifcxparam::value::${pk}::mountHeight`]: 0.9 }),
  inputsCase('an instance value left at its default has no key', projection, typeNode(projection), { 'bsi::ifc::class': occOwn['bsi::ifc::class'] }),
  inputsCase('the same instance value inherited from the type node', projection, { ...typeNode(projection), [`ifcxparam::value::${pk}::mountHeight`]: 0.85 }, { 'bsi::ifc::class': occOwn['bsi::ifc::class'] }),
  inputsCase('the type node repinned to a metadata-only release', projection101, typeNode(projection101), occOwn),
  inputsCase('stored values of the types of Annex C item 65', valueTypes, { ...projRef(valueTypes), ...VALUES_65 }, { 'bsi::ifc::class': occOwn['bsi::ifc::class'] }),
];

// sourceHash: the preimage from the canonical definition and the values after defaults.
const B6 = storedValues(attrs(catalog, P.b600), bk);
const B5 = storedValues(attrs(catalog, P.b500), bk);
const E = storedValues(attrs(catalog, P.elbowType), ek);
const profile = { representations: ['Body', 'Clearance'] };
const dimsEval = digestOf(packageEvaluationProjection(dims));
// `useSite` names the use that produced a generated child, whose context always states handedness. Its `given`
// are the values the use site gives, never the keys the child stores, and `root` is the instance that holds the use,
// or with `a/b` the one that holds the use `a`, whose child holds the use `b`.
// `bakeProfile` is the project's, stated where the preimage, which has the effective profile of
// `doc`, does not show what a definition below it declares.
const sourceCase = (name, doc, opts) => ({
  name,
  definition: pin(doc),
  ...([pairVersions, pairSame, pairRepin].includes(doc) ? { documentDigest: sha(jcs(doc)) } : {}),
  ...(opts.useSite ? { useSite: opts.useSite } : {}),
  ...(opts.root ? { root: { definition: pin(opts.root.doc), given: opts.root.given } } : {}),
  ...(opts.context ? { context: opts.context } : {}),
  ...(opts.cuts ? { cuts: opts.cuts } : {}),
  ...(opts.base !== undefined ? { base: opts.base } : {}),
  ...(opts.stated ? { bakeProfile: opts.profile } : {}),
  given: opts.values,
  ...vec(sourcePreimage(doc, opts.context ? { ...opts, context: readContext(doc, opts.context) } : opts)),
});
const handleOpts = (values) => ({ values, profile });
const pairOpts = (d, uses, spare) => ({ values: spare ? { spare } : {}, profile, uses });
const evalOf = (d) => digestOf(evaluationProjection(d));
// The holder with its frame slot set on the instance.
const holderOpts = (b, braced) => ({ values: { frame: framed(b, braced) }, profile, uses: { mount: evalOf(frame), ...(braced && { 'mount/brace': evalOf(b) }) }, documents: candidates });
// A definition that places the handle through a slot whose default sets a length, and by `ref` with its own
// material bound: the first handle is left at its default material.
const latch = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/latch', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: { finish: { type: 'material', default: { uri: 'https://example.org/material/brass' } },
    lever: { type: slotType('IfcDiscreteAccessory'), default: { ...ref(handle), values: { leverLength: { q: '110', u: 'mm' } } } } },
  representations: [{ identifier: 'Body', ops: [{ id: 'handle', op: 'use', slot: 'lever', shared: true },
    { id: 'bound', op: 'use', shared: true, ref: ref(handle), values: { material: '= finish' } }] }],
}).doc;
const FINISH = { finish: { ref: 'material-brass' } };
const leverKey = (values) => ({ ...FINISH, lever: { ...ref(handle), values } });
const latchCase = (name, given) => sourceCase(name, latch, { values: given, profile: { representations: ['Body'] }, uses: { handle: evalOf(handle), bound: evalOf(handle) } });
const latchChild = (name, useSite, values, given = FINISH, doc = latch, handedness = 'normal') => sourceCase(name, handle,
  { values, profile: { representations: ['Body'] }, context: { handedness, ...(handedness === 'mirrored' && { $mirrorX: true }) }, useSite, root: { doc, given } });
// A definition that places the latch and sets nothing, so the latch passes its own default URI on to the handle it binds.
const rack = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/rack', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  inputs: {}, representations: [{ identifier: 'Body', ops: [{ id: 'latch', op: 'use', shared: true, ref: ref(latch) }] }],
}).doc;
// A metadata-only patch release of the elbow, its `dims` table repinned to the package release. As
// in the handle 1.0.0 and 1.0.1 cases, the root version is dropped and the package pin is reduced
// to its id.
const elbowDims101 = clone(elbow); elbowDims101.version = '1.0.1';
Object.assign(elbowDims101.tables.dims, { package: pin(dims101), digest: sha(jcs(dims101)) });
// A document whose ops name the supplied mesh of their id by its digest.
const zero = [{ q: '0', u: 'm' }, { q: '0', u: 'm' }];
const meshOp = (id, more = {}) => ({ id, op: 'mesh', ...more });
const lowerMeshes = (id, inputs, ops, supplied, clearance) => {
  const named = (list) => list.map((op) => (op.op === 'mesh' ? { ...op, digest: digestOf(supplied[op.id]) } : op));
  return lower({
    form: 'source', kind: 'definition', id: `example.org/test/${id}`, version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy', inputs,
    representations: [{ identifier: 'Body', ops: named(ops) }, ...(clearance ? [{ identifier: 'Clearance', ops: named(clearance) }] : [])],
  }).doc;
};
// A definition placing two supplied meshes, one of them twice.
const placed = [['a', tetra, '0'], ['b', { ...tetra, faceVertexIndices: [0, 1, 2, 0, 3, 1, 0, 2, 3, 1, 3, 2] }, '1'], ['c', tetra, '2']];
const meshPlacer = lowerMeshes('mesh-placer', {}, placed.map(([id, , x]) => meshOp(id, { at: { origin: [{ q: x, u: 'm' }, ...zero] } })), Object.fromEntries(placed));
// A definition that draws no supplied mesh and has three (Annex C item 131): `spare` is hidden, so
// step 6 resolves it; `extra` stands behind a `when` that is false by default, so it does not; and
// the use `fitting` is hidden, so the `plug` it merges in is resolved all the same.
// Its `cap`, behind a `when` its use site makes false, is not.
const [spareMesh, plugMesh, extraMesh] = [tetra, placed[1][1], { ...tetra, points: [[0, 0, 0], [0.25, 0, 0], [0, 0.25, 0], [0, 0, 0.25]] }];
const flag = (value) => ({ type: 'boolean', default: value });
const fitting = lowerMeshes('mesh-fitting', { capped: flag(true) }, [meshOp('plug'), meshOp('cap', { when: '= capped' })], { plug: plugMesh, cap: extraMesh });
// Placed ops (1.1). `ghost`, `pane` and what `flip` draws are hidden or named only by a `place` or
// `mirror`; `post` is drawn by two and nowhere else. `flip` brings the operands of `cut` along, and
// `twice` reflects that again. `rows` draws `rail` in each iteration in the plane of that one, and then
// `knob`, whose own index has the same name. `seal` is a supplied mesh.
const placedOps = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/placed-ops', version: '1.0.0', language: 'ifcx-param/1.1', class: 'IfcBuildingElementProxy',
  inputs: { ...MAT, w: { type: 'length', default: { q: '2', u: 'm' } }, n: { type: 'integer', default: 2 }, both: { type: 'boolean', default: true } },
  representations: [{ identifier: 'Body', ops: [
    { id: 'hand', op: 'group', at: { origin: at(0, 1, 0) }, ops: [
      { id: 'set', op: 'place', of: ['pane', 'post'], at: { origin: at(5, 0, 0) } },
      { id: 'other', op: 'mirror', of: ['post'], plane: { x: '= w / 2' }, when: '= both' },
    ] },
    box('post', 0, { at: { origin: at(0, 0, 2), axis: [0, 1, 0], refDirection: [1, 0, 0] } }),
    box('pane', 1, { emit: false }),
    { id: 'flip', op: 'mirror', of: ['cut'], plane: { y: '= 0 m' }, at: { origin: at(0, 0, 4) } },
    box('blank', 2), box('hole', 3, { at: { origin: at(0, 0.5, 0) } }),
    { id: 'cut', op: 'difference', of: ['blank', 'hole'], material: '= mat' },
    { id: 'twice', op: 'mirror', of: ['flip'], plane: { z: '= w' } },
    { id: 'rows', op: 'repeat', index: 'i', count: '= n', max: 3, body: [
      { id: 'pair', op: 'mirror', of: ['rail', 'knobs'], plane: { x: '= i * 1 m' } },
      box('end', 7, { at: { origin: ['= i * 10 m', '= 0 m', '= 0 m'] } }),
    ] },
    box('rail', 4), { id: 'knobs', op: 'repeat', index: 'i', count: 2, max: 2, body: box('knob', 5, { at: { origin: ['= i * 1 m', '= 0 m', '= 0 m'] } }) },
    { id: 'seals', op: 'mirror', of: ['seal'], plane: { x: '= 0 m' } },
    { id: 'seal', op: 'mesh', digest: digestOf(tetra), material: '= mat' },
  ] }],
}).doc;
// A leaf of a door that stands at its left, and mirrored: a shared `use` that only a `mirror` names.
const mirroredLatch = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/mirrored-latch', version: '1.0.0', language: 'ifcx-param/1.1', class: 'IfcBuildingElementProxy',
  inputs: { finish: { type: 'material', default: { uri: 'https://example.org/material/brass' } } },
  representations: [{ identifier: 'Body', ops: [{ id: 'handle', op: 'use', shared: true, ref: ref(handle), values: { material: '= finish' } },
    { id: 'other', op: 'mirror', of: ['handle'], plane: { x: '= 0.45 m' } }] }],
}).doc;
// Elements (1.1). `flight` stands in a frame of its own, in two materials, with an entry that only the profile with
// `Clearance` bakes; `rail` in it takes no material, and its boolean and its `of` are in the scope of its own
// entry, as the `panel` of each part is. `post` is drawn by a mirror only, at no frame of its own; `spare` stands
// behind a `when` that is false; `void` draws nothing.
const steps = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/steps', version: '1.0.0', language: 'ifcx-param/1.1', class: 'IfcStair',
  inputs: { ...MAT, oak: { type: 'material', default: { uri: 'https://example.org/oak' } }, n: { type: 'integer', scope: 'instance', default: 3 },
    w: { type: 'length', default: { q: '1.2', u: 'm' } }, tagged: flag(false) },
  properties: { 'bsi::ifc::prop::NumberOfRiser': '= n' },
  representations: [{ identifier: 'Body', ops: [
    box('landing', 1),
    { id: 'flight', op: 'element', class: 'IfcStairFlight', material: '= mat', at: { origin: at(0, 0, 3), axis: [0, 0, 1], refDirection: [0, 1, 0] },
      ifc: { PredefinedType: 'STRAIGHT', NumberOfRisers: '= n' }, properties: { 'bsi::ifc::prop::Width': '= w', 'bsi::ifc::prop::Mark': { expr: 'F1', when: '= tagged' } },
      representations: [
        { identifier: 'Body', ops: [
          { id: 'treads', op: 'repeat', index: 'i', count: '= n', max: 20, body: box('tread', 1, { material: '= oak', at: { origin: ['= i * 0.3 m', '= 0 m', '= i * 0.2 m'] } }) },
          box('string', 2),
          { id: 'rail', op: 'element', class: 'IfcRailing', at: { origin: at(0, 1, 0) }, representations: [{ identifier: 'Body', ops: [
            { id: 'bar', op: 'difference', of: ['tube', 'bore'] },
            ...['tube', 'bore'].map((id, i) => ({ id, op: 'block', x: span(0, 1), y: span(0, i + 1), z: span(0, 1) }))] }] },
        ] },
        { identifier: 'Clearance', ops: [{ id: 'head', op: 'block', x: span(0, 1), y: span(0, 1), z: span(0, 2) }] },
      ] },
    { id: 'post', op: 'element', class: 'IfcMember', representations: [{ identifier: 'Body', ops: [{ id: 'shaft', op: 'block', x: span(0, 1), y: span(0, 1), z: ['= 0 m', '= w'] }] }] },
    { id: 'far', op: 'mirror', of: ['post'], plane: { x: '= w' } },
    { id: 'spare', op: 'element', class: 'IfcMember', when: '= tagged', representations: [{ identifier: 'Body', ops: [box('blank', 1)] }] },
    { id: 'void', op: 'element', class: 'IfcBuildingElementProxy' },
  ] }],
}).doc;
const meshHider = lowerMeshes('mesh-hider', { extended: flag(false) }, [
  { id: 'stand', op: 'block', x: unit, y: unit, z: unit },
  meshOp('spare', { emit: false }), meshOp('extra', { when: '= extended' }),
  { id: 'fitting', op: 'use', emit: false, ref: ref(fitting), values: { capped: '= extended' } },
], { spare: spareMesh, extra: extraMesh });
// A nested enum input bound to an enum of the parent, whose ids are among the nested ones (Annex C item 150).
const handBlock = (n) => ({ op: 'block', x: unit, y: unit, z: [{ q: '0', u: 'm' }, { q: n, u: 'm' }] });
const flap = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/flap', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  enums: { Hand: ['left', 'right', 'both'] }, inputs: { hand: { type: { enum: 'Hand' }, default: { enum: 'Hand', member: 'both' } } },
  representations: [{ identifier: 'Body', ops: [{ op: 'switch', on: '= hand', cases: { left: handBlock('1'), right: handBlock('2'), both: handBlock('3') } }] }],
}).doc;
const wicket = lower({
  form: 'source', kind: 'definition', id: 'example.org/test/wicket', version: '1.0.0', language: 'ifcx-param/1.0', class: 'IfcBuildingElementProxy',
  enums: { Side: [{ id: 'right', label: { en: 'Hinged right' } }, 'left'] }, inputs: { side: { type: { enum: 'Side' }, default: { enum: 'Side', member: 'left' } } },
  representations: [{ identifier: 'Body', ops: [{ id: 'leaf', op: 'use', ref: ref(flap), values: { hand: '= side' } }] }],
}).doc;
// A definition with a mesh in each of two entries, and those that use it: `meshSharer` draws it as
// a shared child, which lists both meshes itself; `meshHolder` merges its `Body` only; `meshCover` hides
// a use of `meshHolder`; and `meshOuter` draws `meshSharer`, whose own shared child is one of a child.
const meshPair = lowerMeshes('mesh-pair', {}, [meshOp('plug')], { plug: plugMesh, reach: extraMesh }, [meshOp('reach')]);
const useOf = (id, d, more) => ({ id, op: 'use', ref: ref(d), ...more });
const meshSharer = lowerMeshes('mesh-sharer', {}, [meshOp('spare'), useOf('pair', meshPair, { shared: true })], { spare: spareMesh });
const meshHolder = lowerMeshes('mesh-holder', {}, [useOf('pair', meshPair)], {});
const meshCover = lowerMeshes('mesh-cover', {}, [useOf('holder', meshHolder, { emit: false })], {});
const meshOuter = lowerMeshes('mesh-outer', {}, [meshOp('reach'), useOf('sharer', meshSharer, { shared: true })], { reach: extraMesh });
documents.push(
  docCase('unused widths', jcs(projectionDims)),
  docCase('mesh placer', jcs(meshPlacer)),
  docCase('mesh hider', jcs(meshHider)),
  docCase('mesh fitting', jcs(fitting)),
  docCase('mesh pair', jcs(meshPair)),
  docCase('mesh sharer', jcs(meshSharer)),
  docCase('mesh holder', jcs(meshHolder)),
  docCase('mesh cover', jcs(meshCover)),
  docCase('mesh outer', jcs(meshOuter)),
  docCase('nested elbow', jcs(bend)),
  docCase('a handle through a slot and by ref', jcs(latch)),
  docCase('a use of that definition, which sets nothing', jcs(rack)),
  docCase('a handle that only a mirror draws', jcs(mirroredLatch)),
  docCase('elements', jcs(steps)),
  docCase('a nested enum input', jcs(flap)),
  docCase('a nested enum input bound to an enum of the parent', jcs(wicket)),
  docCase('repinned elbow', jcs(elbowDims101)),
  docCase('projection 1.0.1', jcs(projection101)),
  docCase('bracket', jcs(bracket)),
  docCase('bracket 1.0.1', jcs(bracket101)),
  docCase('bracket 2.0.0', jcs(bracket200)),
  docCase('frame', jcs(frame)),
  docCase('holder', jcs(holder)),
  docCase('placed profiles', jcs(placedProfiles)),
  docCase('booleans', jcs(booleans)),
  docCase('whens', jcs(whens)),
);
meshes.push(meshCase('a second supplied tetrahedron', placed[1][1]), meshCase('a third supplied tetrahedron', extraMesh));
// These fixtures put uses directly in entries. An element adds a path step, but no pin.
const localUses = (holder, prefix = '') => (holder.representations ?? []).flatMap((r) => r.ops.flatMap((op) => {
  if (op.op === 'element') return localUses(op, prefix + op.id + '/');
  return op.op === 'use' ? [[prefix + op.id, op]] : [];
}));
// A non-shared use contributes its nested pins. A shared child records its own (H3).
const useSites = (doc, docs) => Object.fromEntries(localUses(doc).flatMap(([id, op]) => {
  const child = docs.find((d) => sha(jcs(d)) === op.ref.digest);
  return [[id, child], ...(op.shared ? [] : Object.entries(useSites(child, docs)).map(([site, d]) => [`${id}/${site}`, d]))];
}));
// [name, definition, bake profile] of the cases over `meshPair`, and the definitions they use.
const PAIRED_USES = [meshPair, meshSharer, meshHolder];
const PAIRED = [
  ['supplied meshes of a drawn shared child', meshSharer, profile],
  ['supplied meshes of a non-shared use, of its entry only', meshHolder, profile],
  ['supplied meshes of a hidden use, of its entry only', meshCover, profile],
  ['supplied meshes beside a shared child with a shared child', meshOuter, { representations: ['Body'] }],
].map(([name, d, asked]) => [name, d, useSites(d, PAIRED_USES), asked]);
const mapValues = (o, f) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, f(v)]));
const source = [
  sourceCase('basin B600 (catalog-products.ifcx)', basin, { values: B6, profile }),
  sourceCase('basin B600, its type node repinned to a package with a new article number', basin, { values: storedValues(b600Repinned, bk), profile }),
  sourceCase('basin B500, tapHoleOffset unset (catalog-products.ifcx)', basin, { values: B5, profile }),
  sourceCase('elbow, a lookup package (catalog-products.ifcx)', elbow, { values: E, profile, packages: { dims: dimsEval } }),
  sourceCase('elbow, package repinned to a metadata-only release', elbowDims101, { values: E, profile, packages: { dims: digestOf(packageEvaluationProjection(dims101)) } }),
  sourceCase('basin B600, project bake profile Body only', basin, { values: B6, profile: { representations: ['Body'] } }),
  sourceCase('elbow, project bake profile Body only', elbow, { values: E, profile: { representations: ['Body'] }, packages: { dims: dimsEval } }),
  sourceCase('basin B600 with tapHoleOffset 100 mm', basin, { values: { ...B6, tapHoleOffset: 0.1 }, profile }),
  // A cut host adds `base`; the digests stand in for a BodyBase and an opening's Void.
  sourceCase('elements, whose entries are declared too', steps, { values: { ...STEEL, oak: { ref: 'oak' } }, profile }),
  sourceCase('elements, Body only', steps, { values: { ...STEEL, oak: { ref: 'oak' }, n: 3 }, profile: { representations: ['Body'] } }),
  sourceCase('basin B600 as a cut host with one opening', basin, { values: B6, profile, base: { BodyBase: sha('BodyBase') },
    cuts: [{ child: 'opening', void: 'Void', digest: sha('Void'), transform: [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0.1, 0, 0.2, 1]] }] }),
  sourceCase('lever handle 1.0.0 type node', handle, handleOpts({ material: { ref: 'material-steel' } })),
  sourceCase('lever handle 1.0.1 type node, metadata only', handle101, handleOpts({ material: { ref: 'material-steel' } })),
  sourceCase('every metadata location, defaults', projection, { values: {}, profile, uses: { grip: evalOf(handle) } }),
  sourceCase('every metadata location, an own instance value at its default', projection, { values: { mountHeight: 0.9 }, profile, uses: { grip: evalOf(handle) } }),
  sourceCase('handle pair, 1.0.0 and 1.1.0 at two sites', pairVersions, pairOpts(pairVersions, { left: evalOf(handle), right: evalOf(handle110), extra: evalOf(handle) })),
  sourceCase('handle pair, 1.0.0 at both sites', pairSame, pairOpts(pairSame, { left: evalOf(handle), right: evalOf(handle), extra: evalOf(handle) })),
  sourceCase('handle pair, 1.0.0 and 1.0.1 at two sites', pairRepin, pairOpts(pairRepin, { left: evalOf(handle), right: evalOf(handle101), extra: evalOf(handle) })),
  sourceCase('handle pair, a slot value with its own values', pairSame, pairOpts(pairSame, { left: evalOf(handle), right: evalOf(handle), extra: evalOf(handle110) }, { ...ref(handle110), values: { projection: 0.07 } })),
  sourceCase('elbow nested at a use site, its package read there', bend, { values: {}, profile, uses: { bend: evalOf(elbow) }, packages: { 'bend/dims': dimsEval } }),
  ...BRACKETS.map(([tag, b]) => sourceCase(`holder, a slot value with a nested bracket ${tag}`, holder, holderOpts(b))),
  sourceCase('only the target of a non-shared ref reads handedness', handedRoot,
    { values: {}, profile, uses: { inner: evalOf(handed) }, context: { handedness: 'normal' } }),
  sourceCase('only the target of a shared ref reads handedness', handedShared,
    { values: {}, profile, uses: { inner: evalOf(handed) }, context: { handedness: 'normal' } }),
  sourceCase('only the slot candidate reads handedness', handedSlot,
    { values: {}, profile, uses: { inner: evalOf(handed) } }),
  sourceCase('holder, a braced frame, nested bracket 1.0.0 at mount/brace', holder, holderOpts(bracket, true)),
  sourceCase('holder, a nested bracket 1.0.0 slot value with no values', holder,
    { ...holderOpts(bracket), values: { frame: { ...ref(frame), values: { bracket: ref(bracket) } } } }),
  sourceCase('defaults of the types of Annex C item 65', valueTypes, { values: {}, profile }),
  sourceCase('stored values of the types of Annex C item 65', valueTypes, { values: GIVEN_65, profile }),
  sourceCase('two supplied meshes, one placed twice', meshPlacer, { values: {}, profile: { representations: ['Body'] } }),
  sourceCase('supplied meshes hidden, not reached and in a hidden use', meshHider, { values: {}, profile: { representations: ['Body'] }, uses: { fitting: evalOf(fitting) } }),
  ...PAIRED.map(([name, d, uses, asked]) => sourceCase(name, d, { values: {}, profile: asked, stated: true, uses: mapValues(uses, evalOf) })),
  sourceCase('a nested enum input bound to an enum of the parent', wicket, { values: { side: 'right' }, profile: { representations: ['Body'] }, uses: { leaf: evalOf(flap) } }),
  sourceCase('generated child handle:sash1, handedness in context (casement-in-wall.ifcx)', handle,
    { values: { projection: 0.065 }, profile: { representations: ['Body'] }, context: { handedness: 'normal' }, useSite: 'handle:sash1' }),
  sourceCase('contexts, none bound', reveal, { values: {}, profile: CUT }),
  sourceCase('contexts, the host bound, with a field that nothing reads', reveal, { values: {}, profile: CUT, context: { host: HOST } }),
  sourceCase('contexts, the host bound, that field changed', reveal, { values: {}, profile: CUT, context: { host: { ...HOST, unread: 'b' } } }),
  sourceCase('contexts, the host bound, a field of another type counted as lacking', reveal, { values: {}, profile: CUT, context: { host: { ...HOST, spare: 'x' } } }),
  sourceCase('contexts, the host bound, with the field that only an untaken branch names', reveal, { values: {}, profile: CUT, context: { host: { ...HOST, spare: 1 } } }),
  sourceCase('contexts, a view cut that only isBound names', reveal, { values: {}, profile: CUT, context: { cut: { height: 1.1 } } }),
  sourceCase('contexts, a bake profile without a cut height', reveal, { values: {}, profile: { representations: ['Body'] } }),
  sourceCase('a use that passes the host on names every field', lining, { values: {}, profile: CUT, context: { host: HOST, cut: { height: 1.1 } }, uses: { reveal: evalOf(reveal) } }),
  sourceCase('generated child with the host passed on', reveal, { values: {}, profile: { representations: ['Body'] }, context: { handedness: 'normal', host: HOST }, useSite: 'reveal' }),
  latchCase('a slot default that sets a length', FINISH),
  latchCase('a slot key that sets the length of the slot default', leverKey({ leverLength: 0.11 })),
  latchChild('generated child at its default material, the length from a slot default', 'handle', { leverLength: 0.11 }),
  latchChild('generated child whose slot value names a material node', 'handle', { leverLength: 0.11, material: { ref: 'material-steel' } }, leverKey({ leverLength: 0.11, material: { ref: 'material-steel' } })),
  latchChild('generated child whose material the use binds', 'bound', { material: { ref: 'material-brass' } }),
  latchChild('generated child of a mirrored use', 'handle', { material: { ref: 'material-brass' } }, FINISH, mirroredLatch, 'mirrored'),
  latchChild('generated child whose use binds a material that is at its own default', 'latch/bound', { material: latch.inputs.finish.default }, {}, rack),
];

// outputDigest: the composed own attributes without the marker, and the node's own inherits.
const outputCase = (name, layers, inherits, extra = {}) => {
  const composed = Object.assign({}, ...layers);
  const own = Object.fromEntries(Object.entries(composed).filter(([k]) => k !== 'ifcxparam::baked'));
  const v = vec(outputPreimage(own, inherits));
  return { name, layers, inherits: inherits ?? null, ...v, ...addressed('baked', v.digest), ...extra };
};
// The marker a case states: the composed node's, its topmost `ifcxparam::baked`.
const composedMarker = (layers) => Object.assign({}, ...layers)['ifcxparam::baked']?.outputDigest;
// Two of the basin's baked children in catalog-products.ifcx, as worked cases against their stamps.
const BAKED = ['Body', 'Clearance.installation'];
const bakedName = (child) => `${child} of ${P.basin1} (catalog-products.ifcx)`;
const bakedNode = (child) => node(catalog, node(catalog, P.basin1).children[child]);
const fileBaked = (child) => {
  const n = bakedNode(child);
  return outputCase(bakedName(child), [n.attributes], n.inherits, { marker: composedMarker([n.attributes]), filePath: n.path });
};
const tetraMesh = { 'usd::usdgeom::mesh': tetra };
const invisible = { 'usd::usdgeom::visibility': { visibility: 'invisible' } };
const tetraDigest = digestOf(outputPreimage(tetraMesh, {}));
const normalsMesh = { 'usd::usdgeom::mesh': { ...tetra, normals: tetra.points.map(() => [0, 0, 1]) } };
const childPathLayers = [{ ...tetraMesh, 'ifcxparam::baked': { outputDigest: tetraDigest } }, invisible];
const outputs = [
  ...BAKED.map(fileBaked),
  outputCase('no inherits gives {}', [tetraMesh], undefined),
  outputCase('the baked marker is left out', [{ ...tetraMesh, 'ifcxparam::baked': { outputDigest: tetraDigest } }], undefined),
  outputCase('an inherited material edge is in the preimage, the material node\'s attributes are not', [tetraMesh], { material: 'material-steel' }),
  // Layer 1's mesh has `normals`, layer 2's does not: only whole replacement drops it.
  outputCase('a later layer replaces an attribute whole', [{ ...normalsMesh, 'ifcxparam::baked': { outputDigest: digestOf(outputPreimage(normalsMesh, {})) } }, { 'usd::usdgeom::mesh': { ...tetra, points: tetra.points.map(([x, y, z]) => [x, y, z + 1]) } }], undefined),
  outputCase('an opinion through a child path changes the digest at that use', childPathLayers, undefined, { marker: composedMarker(childPathLayers) }),
];

// bakeProfileDigest: the bake profile of a project, and the effective one of an instance of a definition, by
// which a reader without an evaluator tells an object baked under another (hashes-records.md, Bake profile digest).
const profileCase = (name, doc, representations, more = {}) => ({ name, definition: pin(doc), bakeProfile: { representations, ...more }, ...vec(bakeProfilePreimage(doc, { representations, ...more })) });
const profiles = [
  profileCase('basin, Body and Clearance (catalog-products.ifcx)', basin, profile.representations),
  profileCase('basin, Body only', basin, ['Body']),
  profileCase('basin, Body only, with a cut height: it declares no view cut', basin, ['Body'], { cutHeight: 1.1 }),
  profileCase('a definition with a view cut, without a cut height', reveal, ['Body']),
  profileCase('a definition with a view cut, with a cut height', reveal, ['Body'], { cutHeight: 1.1 }),
  profileCase('basin, no Body in the list: it is always baked', basin, ['Clearance']),
  profileCase('basin, an empty list', basin, []),
  profileCase('basin, another order and one name twice', basin, ['Clearance', 'Body', 'Clearance']),
  profileCase('basin, an identifier it does not declare', basin, ['Annotation', 'Body', 'Clearance']),
  profileCase('elbow, Body and Clearance: it declares no Clearance (catalog-products.ifcx)', elbow, profile.representations),
  profileCase('elbow, Body only', elbow, ['Body']),
  profileCase('lever handle, Body only (casement-in-wall.ifcx)', handle, ['Body']),
];

// portsDigest: a derived record's ports, their preimage and digest; and records whose ports or digest
// a reader refuses without the definition, with the code and the pointer of the first fault.
const portCase = (name, ports, stored) => {
  const v = vec(portsPreimage(ports));
  return { name, record: { ports, portsDigest: stored ?? v.digest }, ...v };
};
const portError = (name, code, pointer, ports, portsDigest = digestOf(portsPreimage(ports))) => ({ name, record: { ports, portsDigest }, expect: { code, pointer } });
const objectFrame = { origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, 0, 0] };
const pipePort = (m = {}) => ({ frame: objectFrame, domain: 'PIPE', flow: 'SINK', size: 0.032, ...m });
const cablePort = (m = {}) => ({ frame: objectFrame, domain: 'CABLE', flow: 'SINK', ...m });
const without = (o, k) => Object.fromEntries(Object.entries(o).filter(([m]) => m !== k));
const PORT_DIGEST = ['portDigest', '/portsDigest'];
const ports = [
  portCase('basin B600 (catalog-products.ifcx)', record(catalog, P.basin1).ports, record(catalog, P.basin1).portsDigest),
  portCase('elbow (catalog-products.ifcx)', record(catalog, P.elbow1).ports, record(catalog, P.elbow1).portsDigest),
  portCase('every port absent', {}),
  portCase('a port with every cable field', { mains: cablePort({ system: 'ELECTRICAL', voltage: 230, voltageType: 'ACDC', phases: 3, crossSection: 0.000016, size: 0.01 }) }),
  portCase('a rectangular port, and the smallest CABLE port', { air: pipePort({ domain: 'DUCT', size: 0.4, height: 0.2 }), earth: cablePort() }),
  portError('ports that are a list', 'portShape', '/ports', []),
  portError('a port that is null', 'portShape', '/ports/a', { a: null }),
  portError('a port without flow', 'portShape', '/ports/a/flow', { a: without(pipePort(), 'flow') }),
  portError('a port without a frame', 'portShape', '/ports/a/frame', { a: without(pipePort(), 'frame') }),
  portError('a frame without axes: the record states them', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { origin: [0, 0, 0] } }) }),
  portError('a frame with an axis of two numbers', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { ...objectFrame, axis: [0, 1] } }) }),
  portError('a domain outside its set', 'portShape', '/ports/a/domain', { a: pipePort({ domain: 'WIRELESS' }) }),
  portError('a flow outside its set', 'portShape', '/ports/a/flow', { a: pipePort({ flow: 'NOTDEFINED' }) }),
  portError('an empty system', 'portShape', '/ports/a/system', { a: pipePort({ system: '' }) }),
  portError('a voltageType outside its set', 'portShape', '/ports/a/voltageType', { a: cablePort({ voltageType: 'AC/DC' }) }),
  portError('a size of zero', 'portShape', '/ports/a/size', { a: pipePort({ size: 0 }) }),
  portError('a height below zero', 'portShape', '/ports/a/height', { a: pipePort({ height: -0.2 }) }),
  portError('a PIPE port without a size', 'portShape', '/ports/a/size', { a: without(pipePort(), 'size') }),
  portError('a CABLE port with a height and no size', 'portShape', '/ports/a/size', { a: cablePort({ height: 0.1 }) }),
  portError('a voltage on a PIPE port', 'portShape', '/ports/a/voltage', { a: pipePort({ voltage: 230 }) }),
  portError('a voltage that is a string', 'portShape', '/ports/a/voltage', { a: cablePort({ voltage: '230' }) }),
  portError('four phases', 'portShape', '/ports/a/phases', { a: cablePort({ phases: 4 }) }),
  portError('a connection type that is a number', 'portShape', '/ports/a/connectionTypes', { a: pipePort({ connectionTypes: ['https://example.org/ct', 1] }) }),
  portError('a member no port has', 'portShape', '/ports/a/when', { a: pipePort({ when: true }) }),
  portError('a crossSection on a PIPE port', 'portShape', '/ports/a/crossSection', { a: pipePort({ crossSection: 0.000016 }) }),
  portError('phases on a PIPE port', 'portShape', '/ports/a/phases', { a: pipePort({ phases: 3 }) }),
  portError('a voltageType on a PIPE port', 'portShape', '/ports/a/voltageType', { a: pipePort({ voltageType: 'AC' }) }),
  portError('a crossSection that is a string', 'portShape', '/ports/a/crossSection', { a: cablePort({ crossSection: '0.000016' }) }),
  portError('zero phases', 'portShape', '/ports/a/phases', { a: cablePort({ phases: 0 }) }),
  portError('one and a half phases', 'portShape', '/ports/a/phases', { a: cablePort({ phases: 1.5 }) }),
  portError('a code that is a number', 'portShape', '/ports/a/code', { a: pipePort({ code: 1 }) }),
  portError('a nominalSize that is a number', 'portShape', '/ports/a/nominalSize', { a: pipePort({ nominalSize: 28 }) }),
  portError('connectionTypes that are a string', 'portShape', '/ports/a/connectionTypes', { a: pipePort({ connectionTypes: 'https://example.org/ct' }) }),
  portError('a height that is a string', 'portShape', '/ports/a/height', { a: pipePort({ height: '0.2' }) }),
  portError('a port without a domain', 'portShape', '/ports/a/domain', { a: without(pipePort(), 'domain') }),
  portError('a frame with a fourth member', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { ...objectFrame, rotate: [0, 0, 0] } }) }),
  portError('a frame with a string among its numbers', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { ...objectFrame, origin: [0, '0', 0] } }) }),
  portError('a frame with an origin of two numbers', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { ...objectFrame, origin: [0, 0] } }) }),
  portError('a frame whose origin has another name', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { ...without(objectFrame, 'origin'), location: [0, 0, 0] } }) }),
  portError('a frame with one member named after two', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { 'axis,origin': [0, 0, 1], refDirection: [1, 0, 0] } }) }),
  portError('a frame whose axis has no length', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { ...objectFrame, axis: [0, 0, 0] } }) }),
  portError('a frame whose refDirection has no length', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { ...objectFrame, refDirection: [0, 0, 0] } }) }),
  portError('a frame whose directions are not at right angles', 'portShape', '/ports/a/frame', { a: pipePort({ frame: { ...objectFrame, refDirection: [1, 0, 1] } }) }),
  portError('a member name is escaped in the pointer', 'portShape', '/ports/a/b~1c~0d', { a: pipePort({ 'b/c~d': 1 }) }),
  portError('two ports with two faults each: the first port by id, its first member by name, a missing one in its place', 'portShape', '/ports/a/flow', { b: pipePort({ code: 1 }), a: { ...without(pipePort(), 'flow'), system: 'x' } }),
  portError('a port id is escaped in the pointer', 'portShape', '/ports/a~1b~0c/size', { 'a/b~c': pipePort({ size: 0 }) }),
  portError('a shape fault is reported before a digest that differs', 'portShape', '/ports/a/size', { a: pipePort({ size: 0 }) }, `sha256-${'0'.repeat(64)}`),
  portError('a port edited after the digest was written', ...PORT_DIGEST, { a: pipePort({ size: 0.04 }) }, digestOf(portsPreimage({ a: pipePort() }))),
  portError('the digest of the ports without the version tag', ...PORT_DIGEST, { a: pipePort() }, digestOf({ ports: { a: pipePort() } })),
  { name: 'ports without a digest', record: { ports: { a: pipePort() } }, expect: { code: 'portDigest', pointer: '/portsDigest' } },
  { name: 'a digest without ports', record: { portsDigest: digestOf(portsPreimage({})) }, expect: { code: 'portDigest', pointer: '/portsDigest' } },
];

// derivedRecord: records a reader takes without the definition, and those it refuses for a member, with
// the code and the pointer of the first fault. A record's ports are not looked at before its shape.
const instanceRecord = record(catalog, P.basin1);
const recordCase = (name, rec) => ({ name, record: rec });
const recordFault = (name, pointer, rec, code = 'recordShape') => ({ name, record: rec, expect: { code, pointer } });
const recordEdit = (m) => ({ ...instanceRecord, ...m });
const later = (m) => recordEdit({ language: 'ifcx-param/1.1', ...m });
const cut = { child: '5d3a0e8c-6a39-5d0e-9d0c-0f6d2a1f7c11', void: 'Void', digest: instanceRecord.sourceHash, transform: [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]] };
const portRecord = (p) => ({ ports: p, portsDigest: digestOf(portsPreimage(p)) });
const badPort = { ports: { a: pipePort({ size: 0 }) } };
const derivedRecord = [
  recordCase('basin B600 (catalog-products.ifcx)', instanceRecord),
  recordCase('generated child handle:sash1, with a context (casement-in-wall.ifcx)', record(casement, P.sash1)),
  recordCase('a generated child reflected by its parent', recordEdit({ context: { handedness: 'normal', $mirrorX: true } })),
  recordCase('a plain host of 1.1 (casement-in-wall.ifcx)', record(casement, P.wall)),
  recordCase('no output, no use and no package', recordEdit({ outputDigest: {}, dependencies: { definition: instanceRecord.dependencies.definition, uses: {}, packages: {} } })),
  recordCase('a cut host of 1.1 with outputs', later({ outputs: {}, cuts: [cut], baseKnown: true })),
  recordCase('the baked nodes of an element, and of one in it', later({ outputDigest: { Body: instanceRecord.sourceHash, 'flight/Body': instanceRecord.sourceHash, 'flight/tread/Body.wood': instanceRecord.sourceHash } })),
  recordCase('a release this version of the specification does not know, with a member it does not know', recordEdit({ language: 'ifcx-param/9.0', colour: 'white' })),
  recordCase('a port of such a release, with a member it does not know: the digest holds', recordEdit({ language: 'ifcx-param/9.0', ...portRecord({ a: pipePort({ size: 0, colour: 'white' }) }) })),
  recordFault('a port of such a release changed after the digest was written', '/portsDigest', recordEdit({ language: 'ifcx-param/9.0', ports: { a: pipePort() } }), 'portDigest'),
  ...['bakeProfileDigest', 'dependencies', 'evaluator', 'inputsHash', 'language', 'outputDigest', 'sourceHash'].map((k) => recordFault(`no ${k}`, `/${k}`, without(instanceRecord, k))),
  recordFault('an empty record: the first member that is missing', '/bakeProfileDigest', {}),
  recordFault('a record that is a list', '', []),
  recordFault('a record that is null', '', null),
  recordFault('a member no record has', '/tolerance', recordEdit({ tolerance: 0.000001 })),
  recordFault('a member name is escaped in the pointer', '/a~1b~0c', recordEdit({ 'a/b~c': 1 })),
  recordFault('cuts and baseKnown in a record of 1.0: the first by name', '/baseKnown', recordEdit({ cuts: [], baseKnown: false })),
  recordFault('outputs in a record of 1.0', '/outputs', recordEdit({ outputs: {} })),
  recordFault('cuts in a record that states no release: the member list is that of 1.0', '/cuts', { ...without(instanceRecord, 'language'), cuts: [] }),
  recordFault('cuts without baseKnown', '/baseKnown', later({ cuts: [] })),
  recordFault('baseKnown without cuts', '/cuts', later({ baseKnown: false })),
  recordCase('two cuts in the order of UTF-16 code units', later({ cuts: [{ ...cut, child: '\u{1F6AA}' }, { ...cut, child: '\uFF5E' }], baseKnown: true })),
  recordFault('two cuts out of that order', '/cuts', later({ cuts: [{ ...cut, child: '\uFF5E' }, { ...cut, child: '\u{1F6AA}' }], baseKnown: true })),
  recordFault('two voids of one opening out of order', '/cuts', later({ cuts: [{ ...cut, void: 'Void.b' }, { ...cut, void: 'Void.a' }], baseKnown: true })),
  recordFault('one void of an opening twice', '/cuts', later({ cuts: [cut, cut], baseKnown: true })),
  recordFault('a cut without its transform', '/cuts', later({ cuts: [without(cut, 'transform')], baseKnown: false })),
  recordFault('outputs that are a list', '/outputs', later({ outputs: [] })),
  recordFault('a bakeProfileDigest that is the profile itself', '/bakeProfileDigest', recordEdit({ bakeProfileDigest: { representations: ['Body'] } })),
  recordFault('a cut host of 1.1 without a bakeProfileDigest', '/bakeProfileDigest', without(later({ cuts: [cut], baseKnown: true }), 'bakeProfileDigest')),
  recordFault('an inputsHash that is null', '/inputsHash', recordEdit({ inputsHash: null })),
  recordFault('a sourceHash in upper case', '/sourceHash', recordEdit({ sourceHash: instanceRecord.sourceHash.toUpperCase() })),
  recordFault('dependencies without packages', '/dependencies', recordEdit({ dependencies: without(instanceRecord.dependencies, 'packages') })),
  recordFault('dependencies with a member they do not have', '/dependencies', recordEdit({ dependencies: { ...instanceRecord.dependencies, fonts: {} } })),
  recordFault('dependencies with a use whose digest is a number', '/dependencies', recordEdit({ dependencies: { ...instanceRecord.dependencies, uses: { tap: 1 } } })),
  recordFault('dependencies with an empty list of meshes', '/dependencies', recordEdit({ dependencies: { ...instanceRecord.dependencies, meshes: [] } })),
  recordFault('dependencies with one mesh twice', '/dependencies', recordEdit({ dependencies: { ...instanceRecord.dependencies, meshes: [cut.digest, cut.digest] } })),
  recordFault('an outputDigest of one string', '/outputDigest', recordEdit({ outputDigest: instanceRecord.sourceHash })),
  recordFault('an outputDigest for a child name with a slash', '/outputDigest', recordEdit({ outputDigest: { 'tap/Body': instanceRecord.sourceHash } })),
  recordFault('an outputDigest in 1.1 for a name with an empty step', '/outputDigest', later({ outputDigest: { 'flight//Body': instanceRecord.sourceHash } })),
  recordFault('an evaluator without a version', '/evaluator', recordEdit({ evaluator: 'ifcx-param' })),
  recordFault('an evaluator with a space in its name', '/evaluator', recordEdit({ evaluator: 'my tool@1.0.0' })),
  recordFault('a language without a minor release', '/language', recordEdit({ language: 'ifcx-param/1' })),
  recordFault('a language of a release before 1.0', '/language', recordEdit({ language: 'ifcx-param/0.9' })),
  recordFault('a reflection without handedness', '/context', recordEdit({ context: { $mirrorX: true } })),
  recordCase('an object under an unknown context key in 1.0', recordEdit({ context: { $mirrorX: {} } })),
  recordFault('an empty context', '/context', recordEdit({ context: {} })),
  recordFault('a handedness outside its set', '/context', recordEdit({ context: { handedness: 'left' } })),
  recordFault('a missing member comes before a port fault', '/sourceHash', { ...without(instanceRecord, 'sourceHash'), ...badPort }),
  recordFault('a port fault in a record of the right shape', '/ports/a/size', recordEdit(badPort), 'portShape'),
  recordFault('no portsDigest is no fault of the shape', '/portsDigest', without(instanceRecord, 'portsDigest'), 'portDigest'),
  recordFault('two members no record has: the first by UTF-16 code units', '/x\u{1f6b0}', recordEdit({ 'x\u{ff01}': 1, 'x\u{1f6b0}': 1 })),
];

const bodyCase = (name, doc, opts, rep) => ({
  name,
  definition: pin(doc),
  representation: rep,
  ...(opts.useSite ? { useSite: opts.useSite } : {}),
  ...(opts.context ? { context: opts.context } : {}),
  ...(opts.cuts ? { cuts: opts.cuts } : {}),
  given: opts.values,
  ...vec(bodyKeyPreimage(doc, opts.context ? { ...opts, context: readContext(doc, opts.context) } : opts, rep)),
});
const bodyKey = [
  bodyCase('basin B600 Body', basin, { values: B6, profile }, 'Body'),
  bodyCase('basin B600 with tapHoleOffset 100 mm, Body', basin, { values: { ...B6, tapHoleOffset: 0.1 }, profile }, 'Body'),
  bodyCase('basin B600 Clearance', basin, { values: B6, profile }, 'Clearance'),
  bodyCase('elbow Body', elbow, { values: E, profile, packages: { dims: dimsEval } }, 'Body'),
  ...BRACKETS.map(([tag, b]) => bodyCase(`holder Body, nested bracket ${tag}`, holder, holderOpts(b), 'Body')),
  bodyCase('holder Body, braced frame, nested bracket 1.0.0 at mount/brace', holder, holderOpts(bracket, true), 'Body'),
  bodyCase('placed profiles Body, values only a profile frame reads', placedProfiles, { values: {}, profile }, 'Body'),
  ...['normal', 'mirrored'].map((handedness) => bodyCase(`${handedness} generated child, whose body does not read handedness`, handle,
    { values: { material: { ref: 'material-brass' } }, profile: { representations: ['Body'] }, context: { handedness, ...(handedness === 'mirrored' && { $mirrorX: true }) }, useSite: 'handle' }, 'Body')),
  bodyCase('booleans Body, values only an operand reads', booleans, { values: STEEL, profile }, 'Body'),
  bodyCase('planes Body, values only datums read', planes, { values: {}, profile }, 'Body'),
  bodyCase('contexts Body, a field that only a property reads', reveal, { values: {}, profile: CUT, context: { host: HOST, cut: { height: 1.1 } } }, 'Body'),
  bodyCase('contexts Body, that field changed', reveal, { values: {}, profile: CUT, context: { host: { ...HOST, rating: 30 }, cut: { height: 1.2 } } }, 'Body'),
  bodyCase('element and shared use Body, inputs read only below them', elementPlan, { values: { width: 1, projection: 0.065 }, profile: { representations: ['Body', 'FootPrint'] }, uses: { grip: evalOf(handle) } }, 'Body'),
  bodyCase('element and shared use Body, those inputs changed', elementPlan, { values: { width: 2, projection: 0.08 }, profile: { representations: ['Body', 'FootPrint'] }, uses: { grip: evalOf(handle) } }, 'Body'),
];

// dependencies: not a hash; the record member, from what evaluation read.
// Each names the sourceHash case whose evaluation it records (`source`, 2026-12-11).
const dependencies = [
  { name: 'basin B600 (catalog-products.ifcx)', source: 'basin B600 (catalog-products.ifcx)', dependencies: record(catalog, P.basin1).dependencies },
  { name: 'elbow (catalog-products.ifcx)', source: 'elbow, a lookup package (catalog-products.ifcx)', dependencies: record(catalog, P.elbow1).dependencies },
  { name: 'handle pair, 1.0.0 and 1.1.0 at two sites', source: 'handle pair, 1.0.0 and 1.1.0 at two sites', dependencies: { definition: sha(jcs(pairVersions)), uses: { extra: sha(handleText), left: sha(handleText), right: sha(jcs(handle110)) }, packages: {} } },
  { name: 'handle pair, 1.0.0 and 1.0.1 at two sites', source: 'handle pair, 1.0.0 and 1.0.1 at two sites', dependencies: { definition: sha(jcs(pairRepin)), uses: { extra: sha(handleText), left: sha(handleText), right: sha(jcs(handle101)) }, packages: {} } },
  { name: 'elbow nested at a use site', source: 'elbow nested at a use site, its package read there', dependencies: { definition: sha(jcs(bend)), uses: { bend: sha(jcs(elbow)) }, packages: { 'bend/dims': sha(dimsText) } } },
  { name: 'two supplied meshes, one placed twice', source: 'two supplied meshes, one placed twice', dependencies: { definition: sha(jcs(meshPlacer)), uses: {}, packages: {}, meshes: suppliedMeshes(meshPlacer, {}, { representations: ['Body'] }) } },
  { name: 'supplied meshes hidden, not reached and in a hidden use', source: 'supplied meshes hidden, not reached and in a hidden use', dependencies: { definition: sha(jcs(meshHider)), uses: { fitting: sha(jcs(fitting)) }, packages: {}, meshes: suppliedMeshes(meshHider, {}, { representations: ['Body'] }, { [pin(fitting)]: fitting }) } },
  ...PAIRED.map(([name, d, uses, asked]) => ({ name, source: name, dependencies: {
    definition: sha(jcs(d)), uses: mapValues(uses, (u) => sha(jcs(u))), packages: {},
    meshes: suppliedMeshes(d, {}, asked, Object.fromEntries(PAIRED_USES.map((u) => [pin(u), u]))),
  } })),
];

// Scenarios: [section, case, case, 'same' | 'differ'] comparing the cases' digests.
const scenarios = [
  { name: 'metadata-only repin of the root definition', compare: [
    ['documents', 'lever handle 1.0.0 (docs/examples/lever-handle.json)', 'lever handle 1.0.1, metadata only', 'differ'],
    ['evaluation', 'lever handle 1.0.0', 'lever handle 1.0.1, metadata only', 'same'],
    ['inputsHash', 'inherited type value and an own instance value', 'the type node repinned to a metadata-only release', 'differ'],
    ['sourceHash', 'lever handle 1.0.0 type node', 'lever handle 1.0.1 type node, metadata only', 'same'],
  ] },
  { name: 'metadata-only repin of a nested definition at one use site', compare: [
    ['documents', 'handle pair, 1.0.0 at both sites', 'handle pair, 1.0.0 and 1.0.1 at two sites', 'differ'],
    ['evaluation', 'handle pair, 1.0.0 at both sites', 'handle pair, 1.0.0 and 1.0.1 at two sites', 'same'],
    ['sourceHash', 'handle pair, 1.0.0 at both sites', 'handle pair, 1.0.0 and 1.0.1 at two sites', 'same'],
  ] },
  { name: 'nested versions per use site', compare: [
    ['sourceHash', 'handle pair, 1.0.0 at both sites', 'handle pair, 1.0.0 and 1.1.0 at two sites', 'differ'],
    ['evaluation', 'lever handle 1.0.0', 'lever handle 1.1.0, a default changed', 'differ'],
  ] },
  { name: 'metadata-only release of a lookup package', compare: [
    ['documents', 'elbow dimensions package 1.0.0 (docs/examples/pipe-elbow-dims.json)', 'elbow dimensions package 1.0.1, metadata only', 'differ'],
    ['packages', 'elbow dimensions 1.0.0', 'elbow dimensions 1.0.1, metadata only', 'same'],
    ['packages', 'catalog columns and accessories removed, an emptied row kept', 'an article and a GTIN changed', 'same'],
    ['sourceHash', 'elbow, a lookup package (catalog-products.ifcx)', 'elbow, package repinned to a metadata-only release', 'same'],
  ] },
  { name: 'a new article number, GTIN and status in a catalog package', compare: [
    ['documents', 'basin catalog package 2026.1.0 (catalog-products.ifcx)', 'basin catalog package 2026.1.1, a new article number, GTIN and status', 'differ'],
    ['inputsHash', 'basin B600 occurrence (catalog-products.ifcx)', 'basin B600 occurrence, its type node repinned to a package with a new article number', 'same'],
    ['sourceHash', 'basin B600 (catalog-products.ifcx)', 'basin B600, its type node repinned to a package with a new article number', 'same'],
  ] },
  { name: 'bake profiles', compare: [
    ['sourceHash', 'basin B600 (catalog-products.ifcx)', 'basin B600, project bake profile Body only', 'differ'],
    ['sourceHash', 'elbow, a lookup package (catalog-products.ifcx)', 'elbow, project bake profile Body only', 'same'],
  ] },
  { name: 'inherited and own values', compare: [
    ['inputsHash', 'an own instance value at its default', 'an instance value left at its default has no key', 'differ'],
    ['sourceHash', 'every metadata location, defaults', 'every metadata location, an own instance value at its default', 'same'],
    ['inputsHash', 'inherited type value and an own instance value', 'the same instance value inherited from the type node', 'same'],
  ] },
  { name: 'metadata-only repin of a nested slot candidate', compare: [
    ['sourceHash', 'holder, a slot value with a nested bracket 1.0.0', 'holder, a slot value with a nested bracket 1.0.1, metadata only', 'same'],
    ['bodyKey', 'holder Body, nested bracket 1.0.0', 'holder Body, nested bracket 1.0.1, metadata only', 'same'],
  ] },
  { name: 'a nested slot value with no values', compare: [
    ['sourceHash', 'holder, a slot value with a nested bracket 1.0.0', 'holder, a nested bracket 1.0.0 slot value with no values', 'same'],
  ] },
  { name: 'a nested slot candidate in an untaken branch (H6)', compare: [
    ['sourceHash', 'holder, a slot value with a nested bracket 1.0.0', 'holder, a slot value with a nested bracket 2.0.0, a default changed', 'same'],
    ['bodyKey', 'holder Body, nested bracket 1.0.0', 'holder Body, nested bracket 2.0.0, a default changed', 'differ'],
  ] },
  { name: 'a slot default and the same slot value as a key', compare: [
    ['sourceHash', 'a slot default that sets a length', 'a slot key that sets the length of the slot default', 'same'],
  ] },
  { name: 'a default material and a material node at a use site (V5)', compare: [
    ['sourceHash', 'generated child at its default material, the length from a slot default', 'generated child whose slot value names a material node', 'differ'],
    ['sourceHash', 'generated child whose material the use binds', 'generated child whose use binds a material that is at its own default', 'differ'],
  ] },
  { name: 'a bake profile digest follows the effective profile', compare: [
    ['bakeProfileDigest', 'basin, Body and Clearance (catalog-products.ifcx)', 'basin, Body only', 'differ'],
    ['bakeProfileDigest', 'basin, Body and Clearance (catalog-products.ifcx)', 'basin, another order and one name twice', 'same'],
    ['bakeProfileDigest', 'elbow, Body and Clearance: it declares no Clearance (catalog-products.ifcx)', 'elbow, Body only', 'same'],
  ] },
  { name: 'a generated child and its mirror image (1.1)', compare: [
    ['sourceHash', 'generated child whose material the use binds', 'generated child of a mirrored use', 'differ'],
    ['bodyKey', 'normal generated child, whose body does not read handedness', 'mirrored generated child, whose body does not read handedness', 'differ'],
  ] },
  { name: 'a bake profile digest follows a cut height only for a definition with a view cut (1.1)', compare: [
    ['bakeProfileDigest', 'basin, Body only', 'basin, Body only, with a cut height: it declares no view cut', 'same'],
    ['bakeProfileDigest', 'a definition with a view cut, without a cut height', 'a definition with a view cut, with a cut height', 'differ'],
  ] },
  { name: 'a host changes what reads it (1.1)', compare: [
    ['sourceHash', 'contexts, none bound', 'contexts, the host bound, with a field that nothing reads', 'differ'],
    ['sourceHash', 'contexts, the host bound, with a field that nothing reads', 'contexts, the host bound, that field changed', 'same'],
    ['sourceHash', 'contexts, the host bound, with a field that nothing reads', 'contexts, the host bound, a field of another type counted as lacking', 'same'],
    ['sourceHash', 'contexts, the host bound, with a field that nothing reads', 'contexts, the host bound, with the field that only an untaken branch names', 'differ'],
    ['bodyKey', 'contexts Body, a field that only a property reads', 'contexts Body, that field changed', 'same'],
  ] },
  { name: 'body key skips elements and shared uses (1.1)', compare: [
    ['bodyKey', 'element and shared use Body, inputs read only below them', 'element and shared use Body, those inputs changed', 'same'],
  ] },
  { name: 'body key against sourceHash', compare: [
    ['sourceHash', 'basin B600 (catalog-products.ifcx)', 'basin B600 with tapHoleOffset 100 mm', 'differ'],
    ['sourceHash', 'basin B600 (catalog-products.ifcx)', 'basin B600 as a cut host with one opening', 'differ'],
    ['bodyKey', 'basin B600 Body', 'basin B600 with tapHoleOffset 100 mm, Body', 'same'],
  ] },
];

const hashes = {
  spec: 'spec/hashes-records.md#vectors',
  encoding, documents, evaluation, packages, meshes, inputsHash: inputs, sourceHash: source, outputDigest: outputs, bakeProfileDigest: profiles, portsDigest: ports, derivedRecord, bodyKey, dependencies, scenarios,
};

// ---- records.json ----

// The trig arguments the records read, recorded while the examples are emitted.
const trigUsed = new Map();
// The diagnostics partition() reports while the examples are built, by example name (H7).
const uriReports = {};
const recordExample = (name, doc, values, prof, pkgs, more = {}) => {
  // The records and the children of the instance, and of each element in it, as a member where there is one.
  const node = ({ set, elements }) => ({ records: set, partition: partition(set, (child, uri) => { (uriReports[name] ??= []).push([child, uri]); }),
    ...(Object.keys(elements).length && { elements: Object.fromEntries(Object.entries(elements).map(([id, e]) => [id, element(e)])) }) });
  const element = ({ class: cls, material, frames, properties, ifc, ...own }) => ({
    class: cls, ...(material && { material }), frames: [...(frames.filter((f) => f.mirror).length % 2 ? [{ mirror: { x: 0 } }] : []), ...frames],
    ...node(own), properties, ...(Object.keys(ifc).length && { ifc: { occurrence: ifc } }),
  });
  const emitted = emitInstance(doc, values, prof, pkgs, more.context);
  return { name, definition: pin(doc), digest: sha(jcs(doc)), values, bakeProfile: prof, ...node(emitted), ...(emitted.outputs && { outputs: emitted.outputs }), ...more };
};
const elbowValues = (dn, deg) => ({ dn, angle: si({ q: String(deg), u: 'deg' }), material: E.material });
// The evaluator calls Math.sin, cos, tan and atan2 directly, so the generator records through them
// while it emits. Numbers are written so that -0 stays -0.
const TRIG = ['sin', 'cos', 'tan', 'atan2'];
const realTrig = Object.fromEntries(TRIG.map((f) => [f, Math[f]]));
const num = (v) => (Object.is(v, -0) ? '-0' : String(v));
for (const f of TRIG) {
  Math[f] = (...args) => {
    const r = realTrig[f](...args);
    const e = { fn: f, ...(f === 'atan2' ? { y: num(args[0]), x: num(args[1]) } : { x: num(args[0]) }), result: num(r) };
    trigUsed.set(JSON.stringify(e), e);
    return r;
  };
}
const UNSPLIT = 'bracket, no material and no part';
// On a node an unset material is missingMaterial; a flex case reads its default URI (V5).
const URI_MATERIAL = 'lever handle as a flex case, the default URI material';
let examples;
try {
  examples = [
    recordExample('basin B600 (catalog-products.ifcx)', basin, B6, profile, {}, { carrier: { file: CATALOG, node: P.basin1 } }),
    recordExample('basin B500, no tap hole (catalog-products.ifcx)', basin, B5, profile, {}, { carrier: { file: CATALOG, node: P.basin3 } }),
    recordExample('basin B600, project bake profile Body only', basin, B6, { representations: ['Body'] }, {}),
    recordExample('elbow DN 25, 90 deg (catalog-products.ifcx)', elbow, E, profile, { dims }, { carrier: { file: CATALOG, node: P.elbow1 } }),
    recordExample('elbow DN 15, 45 deg', elbow, elbowValues('dn15', 45), profile, { dims }),
    recordExample(UNSPLIT, bracket, {}, profile),
    recordExample(URI_MATERIAL, handle, {}, profile, {}, { flex: true }),
    recordExample('profiles with their own frames', placedProfiles, {}, profile),
    recordExample('profile with when false', profileWhen, {}, profile),
    recordExample('booleans', booleans, STEEL, profile),
    recordExample('booleans, empty operands', booleans, { ...STEEL, rest: false }, profile),
    recordExample('booleans in a repeat and a switch', booleanScopes, STEEL, profile),
    recordExample('booleans in a repeat and the other case', booleanScopes, { ...STEEL, end: 'capped' }, profile),
    recordExample('composed operands, two or more records each', booleanComposed, STEEL, profile),
    recordExample('composed operands, one record each', booleanComposed, { ...STEEL, n: 1, end: 'plain' }, profile),
    recordExample('composed operands, no records', booleanComposed, { ...STEEL, n: 0, end: 'bare' }, profile),
    recordExample('placed and mirrored ops', placedOps, STEEL, profile),
    recordExample('placed and mirrored ops, one switched off and none repeated', placedOps, { ...STEEL, both: false, n: 0 }, profile),
    recordExample('elements', steps, { ...STEEL, oak: { ref: 'oak' } }, profile),
    recordExample('elements, one switched on and a property with it, Body only', steps, { ...STEEL, oak: { ref: 'oak' }, n: 1, tagged: true }, { representations: ['Body'] }),
    recordExample('contexts, none bound', reveal, {}, CUT),
    recordExample('contexts, a host and a view cut', reveal, {}, CUT, {}, { context: { host: HOST, cut: { height: 1.1 } } }),
    recordExample('cutOut envelopes', downlight, {}, profile),
    recordExample('voids, one of them empty', gate, {}, { representations: ['Body'] }),
    recordExample('one void and no Body', slot, {}, profile),
    recordExample('supplied meshes, one placed twice', meshPlacer, {}, profile),
  ];
} finally { Object.assign(Math, realTrig); }
const records = {
  spec: 'spec/hashes-records.md#worked-examples',
  // The definitions of the examples that no example carrier embeds.
  documents: [docCase('bracket', jcs(bracket)), docCase('placed profiles', jcs(placedProfiles)), docCase('profile when', jcs(profileWhen)),
    docCase('booleans', jcs(booleans)), docCase('boolean scopes', jcs(booleanScopes)),
    docCase('composed operands', jcs(booleanComposed)), docCase('downlight', jcs(downlight)),
    docCase('placed ops', jcs(placedOps)), docCase('elements', jcs(steps)), docCase('contexts', jcs(reveal)), docCase('gate', jcs(gate)), docCase('slot', jcs(slot)), docCase('mesh placer', jcs(meshPlacer))],
  // The supplied meshes the examples place, which are their pin list too.
  meshes: placed.slice(0, 2).map(([id, mesh]) => { const { bytes, digest } = vec(mesh); return { name: `mesh ${id}`, bytes, digest }; }),
  trig: [...trigUsed.values()],
  examples,
  curves,
};
checkDrawings();

// ---- part (1): the files on their own ----

const problems = [];
const ok = (cond, what) => { if (!cond) problems.push(what); };
// Each section, with the members every case of it states; a case that drops one fails.
const REQUIRED = {
  encoding: ['name', 'json', 'bytes', 'digest'], documents: ['name', 'text', 'canonical'],
  evaluation: ['name', 'document', 'preimage', 'bytes', 'digest'], packages: ['name', 'document', 'preimage', 'bytes', 'digest'],
  meshes: ['name', 'digest', 'childName', 'pathName', 'path'],
  inputsHash: ['name', 'definition', 'type', 'occurrence', 'preimage', 'bytes', 'digest'],
  sourceHash: ['name', 'definition', 'given', 'preimage', 'bytes', 'digest'],
  outputDigest: ['name', 'layers', 'inherits', 'preimage', 'bytes', 'digest', 'pathName', 'path'],
  bakeProfileDigest: ['name', 'definition', 'bakeProfile', 'preimage', 'bytes', 'digest'], portsDigest: ['name', 'record'], derivedRecord: ['name', 'record'],
  bodyKey: ['name', 'definition', 'representation', 'given', 'preimage', 'bytes', 'digest'],
  dependencies: ['name', 'source', 'dependencies'],
};
// Each document a vector reads, by document digest: its pin, and its evaluation digest (a
// definition's) or its package evaluation digest (a package's).
const READ = new Map([
  ...[basin, elbow, handle, handle101, handle110, pairVersions, pairSame, pairRepin, bend, flap, wicket, reveal, meshPlacer, meshHider, fitting,
    meshPair, meshSharer, meshHolder, meshCover, meshOuter]
    .map((d) => [sha(jcs(d)), { doc: d, pin: pin(d), digest: evalOf(d) }]),
  ...[dims, dims101].map((p) => [sha(jcs(p)), { pin: pin(p), digest: digestOf(packageEvaluationProjection(p)) }]),
]);
// The digests of the supplied meshes step 6 resolves for `doc` with the values `given`, walking its
// ops from the rule and not with an evaluator of records: an op whose `when` is false resolves
// nothing, `emit: false` changes nothing, and a non-shared `use` resolves those of its definition's
// entries with the key of its own. A shared child lists its own in its own record (Annex C
// item 131). `given` is a function, so only a document whose `when`s are read needs its values.
const resolvedMeshes = (doc, given, asked, reads = (r) => ['Body', ...asked].includes(r.identifier)) => {
  let e; const E = () => (e ??= evaluator(doc, given()));
  const walk = (op, entry) => {
    if (op.when !== undefined && !E().ev(op.when)) return [];
    if (op.op === 'element') return entries(op, (r) => ['Body', ...asked].includes(r.identifier));
    if (op.op === 'mesh') return [E().ev(op.digest)];
    if (op.op === 'group') return op.ops.flatMap((o) => walk(o, entry));
    if (op.op === 'repeat' || op.op === 'switch') throw new Error(`this check does not expand a ${op.op}`);
    if (op.op !== 'use' || op.shared) return [];
    const child = READ.get((op.ref ?? given()[op.slot] ?? doc.inputs[op.slot].default).digest).doc;
    const values = () => {
      if (!op.ref) throw new Error('this check does not read the values of a slot value');
      return Object.fromEntries(Object.entries(op.values ?? {}).map(([k, v]) => [k, E().ev(v)]));
    };
    const sameKey = (r) => r.identifier === entry.identifier && r.targetView === entry.targetView;
    return resolvedMeshes(child, values, asked, sameKey);
  };
  const entries = (holder, take) => holder.representations.filter(take).filter((r) => r.when === undefined || E().ev(r.when))
    .flatMap((r) => r.ops.flatMap((op) => walk(op, r)));
  return entries(doc, reads);
};
// Whether one of the nested use sites `path`, op ids from the root's, is a shared child.
const inShared = (root, uses, path) => {
  let holder = root;
  for (let i = 0; i < path.length; i++) {
    const op = holder?.representations.flatMap((r) => r.ops).find((o) => o.id === path[i]);
    if (op?.op === 'use' && op.shared) return true;
    holder = op?.op === 'element' ? op : READ.get(uses[path.slice(0, i + 1).join('/')])?.doc;
  }
  return false;
};
// An element keeps the owning stamp. A shared use below it starts another one.
{
  const inside = (id, child) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'element', id, representations: child.representations }] }] });
  const root = { ...meshSharer, ...inside('flight', inside('tread', meshSharer)) };
  const site = 'flight/tread/pair';
  ok(useSites(root, [meshPair])[site] === meshPair && inShared(root, {}, site.split('/')), 'shared use under two elements');
  ok(isDeepStrictEqual(resolvedMeshes(root, () => ({}), []), [digestOf(spareMesh)]), 'only the mesh outside the shared use belongs to the owner');
}
// A dependencies case against the preimage of its sourceHash case (hashes-records.md,
// dependencies): `definition` is the document whose evaluation digest the preimage states, and
// `uses` and `packages` have the preimage's keys, each a document whose digest the preimage
// states there; `meshes` holds the meshes step 6 resolves for the case's values, sorted and
// distinct, and is absent when it resolves none.
const dependenciesOk = (c, src) => {
  const d = c.dependencies; const pre = src.preimage;
  const object = (x) => x && typeof x === 'object' && !Array.isArray(x);
  if (!object(d) || !object(pre)) return false;
  const read = (doc, digest) => READ.get(doc)?.digest === digest;
  // `uses` and `packages` are members of every record, empty or not.
  const same = (k) => Object.hasOwn(d, k) && object(d[k]) && object(pre[k] ?? {}) && isDeepStrictEqual(Object.keys(d[k]).sort(), Object.keys(pre[k] ?? {}).sort())
    && Object.entries(d[k]).every(([key, doc]) => read(doc, pre[k][key]));
  // Evaluation digests ignore metadata. Check the actual pins as well. These vectors use
  // direct ops, default slots and one level of nesting (the elbow reads its own table).
  const root = READ.get(d.definition)?.doc;
  if (!root) return false;
  for (const [site, op] of localUses(root)) {
    const target = op.ref ?? src.given[op.slot] ?? root.inputs[op.slot].default;
    if (d.uses?.[site] !== target.digest) return false;
  }
  // A shared child records the use sites inside it itself (H3).
  for (const site of Object.keys(d.uses ?? {})) {
    if (inShared(root, d.uses, site.split('/').slice(0, -1))) return false;
  }
  for (const [prefix, digest] of [['', d.definition], ...Object.entries(d.uses ?? {})]) {
    const tables = READ.get(digest)?.doc?.tables ?? {};
    for (const [id, table] of Object.entries(tables)) {
      if (table.package && d.packages?.[prefix ? `${prefix}/${id}` : id] !== table.digest) return false;
    }
  }
  const meshes = [...new Set(resolvedMeshes(root, () => src.given, (src.bakeProfile ?? pre.bakeProfile).representations))].sort();
  return (src.documentDigest === undefined || src.documentDigest === d.definition)
    && Object.keys(d).every((k) => ['definition', 'uses', 'packages', 'meshes'].includes(k))
    && READ.get(d.definition)?.pin === src.definition && read(d.definition, pre.definition) && same('uses') && same('packages')
    && isDeepStrictEqual(d.meshes, meshes.length > 0 ? meshes : undefined);
};
const SLOT_PATH = /^(?:[^/]+\/)*[A-Za-z][A-Za-z0-9_]*(?:\.[A-Za-z][A-Za-z0-9_]*)*$/;
const pinsReduced = (x) => {
  if (Array.isArray(x)) return x.every(pinsReduced);
  if (!x || typeof x !== 'object') return true;
  if (typeof x.definition === 'string' && (x.definition.includes('@') || x.digest !== undefined || !x.values || typeof x.values !== 'object' || Array.isArray(x.values))) return false;
  return Object.values(x).every(pinsReduced);
};
function selfCheck(h, r) {
  const found = [];
  const byName = {};
  for (const s of Object.keys(REQUIRED)) {
    byName[s] = {};
    for (const c of h[s] ?? []) {
      ok(!Object.hasOwn(byName[s], c.name), `${s}: duplicate case ${c.name}`);
      byName[s][c.name] = c;
      const missing = REQUIRED[s].filter((k) => !Object.hasOwn(c, k));
      ok(!missing.length, `${s} "${c.name}": missing ${missing.join(', ')}`);
      if (c.filePath !== undefined) ok(c.marker !== undefined, `${s} "${c.name}": missing marker`);
      // A generated child always states handedness, and a stated one is normal or mirrored (sourceHash `context`).
      const hand = c.preimage?.context?.handedness;
      if (s === 'sourceHash' && (c.useSite !== undefined || hand !== undefined)) ok(['normal', 'mirrored'].includes(hand), `${s} "${c.name}": ${hand === undefined ? 'a useSite case with no handedness' : `handedness ${JSON.stringify(hand)} not normal or mirrored`}`);
      if (s === 'sourceHash' && c.cuts !== undefined) ok(isDeepStrictEqual(c.preimage?.cuts, c.cuts), `${s} "${c.name}": preimage cuts disagree with case cuts`);
      if (s === 'sourceHash' && c.bakeProfile !== undefined) ok(c.preimage?.bakeProfile.representations.every((r) => r === 'Body' || c.bakeProfile.representations.includes(r)), `${s} "${c.name}": preimage bake profile has more than the case's`);
      // Composed here from the rule: the identifiers of the list that the definition declares, and Body.
      if (s === 'bakeProfileDigest') {
        const doc = [...READ.values()].find((d) => d.pin === c.definition)?.doc;
        const declared = [...(doc?.representations ?? []).map((x) => x.identifier), ...(Object.keys(doc?.interface?.envelopes ?? {}).length ? ['Clearance'] : [])];
        const representations = ['Annotation', 'Axis', 'Body', 'Clearance', 'FootPrint'].filter((x) => x === 'Body' || (declared.includes(x) && c.bakeProfile.representations.includes(x)));
        const cut = Object.values(doc?.context ?? {}).some((x) => x.kind === 'viewCut') && c.bakeProfile.cutHeight !== undefined ? { cutHeight: c.bakeProfile.cutHeight } : {};
        ok(isDeepStrictEqual(c.preimage, { v: 'ifcx-param-profile/1', bakeProfile: { representations, ...cut } }), `${s} "${c.name}": the effective profile`);
      }
      if (s === 'sourceHash' && c.base !== undefined) ok(isDeepStrictEqual(c.preimage?.base, c.base), `${s} "${c.name}": preimage base disagrees with case base`);
      // Every pin in a slot value, nested ones included, is reduced to its id (ruled 2026-12-07).
      if (s === 'sourceHash' || s === 'bodyKey') ok(pinsReduced(c.preimage?.values), `${s} "${c.name}": a slot value keeps a pin or a digest, or has no values`);
      // A slot path is the input id, `.` before each nested input id, after `<use site>/` (H6).
      if (s === 'bodyKey' && c.preimage?.slots !== undefined) ok(Object.keys(c.preimage.slots).length > 0 && Object.keys(c.preimage.slots).every((k) => SLOT_PATH.test(k)), `${s} "${c.name}": slot paths`);
      if (s === 'dependencies') {
        const src = Object.hasOwn(byName.sourceHash, c.source) ? byName.sourceHash[c.source] : undefined;
        ok(Object.keys(c).every((k) => REQUIRED.dependencies.includes(k)), `${s} "${c.name}": a member besides ${REQUIRED.dependencies.join(', ')}`);
        ok(src !== undefined && dependenciesOk(c, src), `${s} "${c.name}": the documents its sourceHash case "${c.source}" read`);
      } else ok(c.source === undefined && c.dependencies === undefined, `${s} "${c.name}": source or dependencies outside dependencies`);
      if (c.json !== undefined) { ok(jcs(JSON.parse(c.json)) === c.bytes, `${s} "${c.name}": bytes`); ok(sha(c.bytes) === c.digest, `${s} "${c.name}": digest`); }
      if (c.preimage !== undefined) { ok(jcs(c.preimage) === c.bytes, `${s} "${c.name}": bytes`); ok(sha(c.bytes) === c.digest, `${s} "${c.name}": digest`); }
      if (c.text !== undefined) {
        ok((jcs(JSON.parse(c.text)) === c.text) === c.canonical, `${s} "${c.name}": canonical`);
        // A stored document's bytes are its text as it stands.
        if (c.bytes !== undefined && c.preimage === undefined && c.json === undefined) ok(c.bytes === c.text, `${s} "${c.name}": bytes are the text`);
        // A text that is not canonical has no document digest.
        if (c.canonical !== false) ok(sha(c.text) === c.digest, `${s} "${c.name}": digest`);
        else ok(c.digest === undefined, `${s} "${c.name}": no digest for a text that is not canonical`);
      }
      if (c.document !== undefined) ok(isDeepStrictEqual(c.preimage, s === 'packages' ? packageEvaluationProjection(c.document) : evaluationProjection(c.document)), `${s} "${c.name}": projection`);
      // The kind from the case's content: an outputDigest case is a baked node; a meshes case holds
      // exactly one of document text (a definition node) or a mesh preimage (a mesh).
      if (s === 'meshes') ok((c.text === undefined) !== (c.preimage === undefined), `${s} "${c.name}": text or preimage`);
      const kind = s === 'outputDigest' ? 'baked' : c.text !== undefined ? 'definition' : 'mesh';
      if (c.pathName !== undefined) ok(isDeepStrictEqual({ pathName: c.pathName, path: c.path }, addressed(kind, c.digest)), `${s} "${c.name}": path`);
      if (c.childName !== undefined) ok(c.pathName !== undefined && c.childName === `${c.pathName.split('/')[0]}:${c.digest.slice(7)}`, `${s} "${c.name}": child name`);
      if (s === 'portsDigest') {
        const { ports, portsDigest } = c.record;
        ok(isDeepStrictEqual(portRecordError(c.record), c.expect), `${s} "${c.name}": the first fault is ${JSON.stringify(c.expect ?? 'none')}`);
        if (c.expect === undefined) ok(isDeepStrictEqual(c.preimage, { v: 'ifcx-param-ports/1', ports }) && portsDigest === c.digest, `${s} "${c.name}": preimage and digest of the record's ports`);
        else ok(Object.keys(c).join() === 'name,record,expect', `${s} "${c.name}": a refused record states no digest of its own`);
      } else if (s === 'derivedRecord') {
        ok(isDeepStrictEqual(recordError(c.record), c.expect), `${s} "${c.name}": the first fault is ${JSON.stringify(c.expect ?? 'none')}`);
        ok(Object.keys(c).every((k) => ['name', 'record', 'expect'].includes(k)), `${s} "${c.name}": no member but the record and what it gives`);
      } else ok(c.record === undefined && c.expect === undefined, `${s} "${c.name}": record or expect outside portsDigest and derivedRecord`);
      if (c.layers !== undefined) {
        // Composed here from the rule, not with the generator's outputCase, so the check stands apart.
        const compose = (layers) => Object.assign({}, ...layers);
        const preimage = (layers) => ({
          attributes: Object.fromEntries(Object.entries(compose(layers)).filter(([k]) => k !== 'ifcxparam::baked')),
          inherits: c.inherits ?? {},
        });
        ok(isDeepStrictEqual(c.preimage, preimage(c.layers)), `${s} "${c.name}": composed preimage`);
        // A layer's marker is the digest of the node as composed up to that layer, with the node's
        // inherits; no vector changes inherits across layers.
        c.layers.forEach((l, i) => {
          const m = l['ifcxparam::baked']?.outputDigest;
          if (m !== undefined) ok(m === digestOf(preimage(c.layers.slice(0, i + 1))), `${s} "${c.name}": layer ${i} marker`);
        });
        // The marker of the composed node: the topmost layer's `ifcxparam::baked`, replaced whole.
        if (c.marker !== undefined) ok(c.marker === compose(c.layers)['ifcxparam::baked']?.outputDigest, `${s} "${c.name}": marker is the composed node's`);
      }
      found.push(c);
    }
  }
  for (const sc of h.scenarios) {
    for (const [s, a, b, rel] of sc.compare) {
      const x = byName[s]?.[a]; const y = byName[s]?.[b];
      ok(x && y, `scenario "${sc.name}": ${s} cases ${a} and ${b} exist`);
      if (x && y) ok((x.digest === y.digest) === (rel === 'same'), `scenario "${sc.name}": ${s} ${a} and ${b} ${rel}`);
    }
  }
  const m = byName.outputDigest['an opinion through a child path changes the digest at that use'];
  ok(m && m.marker !== undefined && m.marker !== m.digest, 'outputDigest: the child-path opinion gives a digest that differs from the marker');
  // The partition rebuilt from the rule, not with emit.mjs: a key with one part, or none, unsplit,
  // else `<key>.<part>`, each with its part's record indices in order and the material node they
  // share, if any; and `Clearance.<id>` for each envelope.
  for (const d of r.documents) ok(sha(d.text) === d.digest && r.examples.some((e) => e.digest === d.digest), `records document "${d.name}": digest, and an example reads it`);
  // An example and, at any depth, its elements.
  const everyNode = (e, name) => [[e, name], ...Object.entries(e.elements ?? {}).flatMap(([id, x]) => everyNode(x, `${name}, ${id}`))];
  const placedMeshes = r.examples.flatMap((e) => everyNode(e, e.name)).flatMap(([e]) => Object.values(e.records.representations).flat()).flatMap((rec) => (rec.record === 'mesh' ? [rec.digest] : []));
  ok(isDeepStrictEqual([...new Set(placedMeshes)].sort(), r.meshes.map((m) => m.digest).sort()) && r.meshes.every((m) => sha(m.bytes) === m.digest && jcs(JSON.parse(m.bytes)) === m.bytes),
    'records meshes: the canonical bytes of each mesh a record places, once, and no other');
  for (const [e, name] of r.examples.flatMap((x) => everyNode(x, x.name))) {
    const want = {};
    for (const [key, list] of Object.entries(e.records.representations)) {
      const parts = [...new Set(list.map((rec) => rec.part))];
      for (const part of parts) {
        const records = list.flatMap((rec, i) => (rec.part === part ? [i] : []));
        const material = list[records[0]].material;
        ok(records.every((i) => isDeepStrictEqual(list[i].material, material)), `records "${name}": part ${part} of ${key} has one material`);
        ok(part !== undefined || (parts.length === 1 && material === undefined), `records "${name}": records of ${key} without a part are all of its records and name no material`);
        want[parts.length === 1 ? key : `${key}.${part}`] = {
          representation: key, ...(part === undefined ? {} : { part }), records, inherits: material?.ref === undefined ? {} : { material: material.ref },
        };
      }
    }
    for (const id of Object.keys(e.records.envelopes ?? {})) want[`Clearance.${id}`] = { envelope: id, inherits: {} };
    ok(isDeepStrictEqual(e.partition, want), `records "${name}": the partition is the rule's`);
  }
  return found.length;
}

// ---- part (2): the files equal what the tools build, and the stamps equal the carriers' ----

function carrierCheck() {
  const pick = (s, n) => hashes[s].find((c) => c.name === n).digest;
  const stamps = [
    ['inputsHash', 'basin B600 occurrence (catalog-products.ifcx)', catalog, P.basin1],
    ['bakeProfileDigest', 'basin, Body and Clearance (catalog-products.ifcx)', catalog, P.basin1],
    ['bakeProfileDigest', 'elbow, Body and Clearance: it declares no Clearance (catalog-products.ifcx)', catalog, P.elbow1],
    ['bakeProfileDigest', 'lever handle, Body only (casement-in-wall.ifcx)', casement, P.sash1],
    ['inputsHash', 'basin B500 occurrence (catalog-products.ifcx)', catalog, P.basin3],
    ['inputsHash', 'elbow occurrence (catalog-products.ifcx)', catalog, P.elbow1],
    ['sourceHash', 'basin B600 (catalog-products.ifcx)', catalog, P.basin1],
    ['sourceHash', 'basin B500, tapHoleOffset unset (catalog-products.ifcx)', catalog, P.basin3],
    ['sourceHash', 'elbow, a lookup package (catalog-products.ifcx)', catalog, P.elbow1],
    ['sourceHash', 'generated child handle:sash1, handedness in context (casement-in-wall.ifcx)', casement, P.sash1],
  ];
  for (const [s, name, data, path] of stamps) ok(pick(s, name) === record(data, path)[s], `${s} "${name}" equals the carrier`);
  ok(record(casement, P.window).dependencies.uses['handle:sash1'] === pick('documents', 'lever handle 1.0.0 (docs/examples/lever-handle.json)'), 'the window pins the handle digest of the documents vector');
  // Named, so a case that loses `filePath` or `marker` is still compared with the carrier.
  for (const child of BAKED) {
    const c = hashes.outputDigest.find((x) => x.name === bakedName(child));
    const baked = bakedNode(child);
    const stamp = composedMarker([baked.attributes]);
    ok(c && c.digest === stamp && c.marker === stamp && c.path === baked.path, `${bakedName(child)}: digest, marker and path equal the carrier`);
  }
  const embeddedNode = casement.find((n) => n.attributes?.['ifcxparam::definition'] === handleText);
  ok(embeddedNode?.path === hashes.meshes[1].path, 'the embedded handle node path equals the vector');
  for (const e of records.examples.filter((x) => x.carrier)) {
    const n = node(catalog, e.carrier.node);
    ok(isDeepStrictEqual(Object.keys(e.partition).sort(), Object.keys(n.children).sort()), `records "${e.name}": child names equal the carrier's`);
    for (const [child, p] of Object.entries(e.partition)) {
      const baked = node(catalog, n.children[child]);
      ok(isDeepStrictEqual(p.inherits, baked?.inherits ?? {}), `records "${e.name}": ${child} inherits equal the carrier's`);
    }
  }
  // One diagnostic per child whose material is a URI, and none for any other.
  ok(isDeepStrictEqual(uriReports, { [URI_MATERIAL]: [['Body', handle.inputs.material.default.uri]] }), `the partition reports the default URI material: ${JSON.stringify(uriReports)}`);
  const { validate } = load();
  for (const d of [projection, projection101, pkg, pkgArticle, pairVersions, pairSame, pairRepin, bend, handle101, handle110, dims101, elbowDims101,
    bracket, bracket101, bracket200, frame, holder, latch, rack, steps]) {
    ok(validate(d), `synthetic document ${d.id}@${d.version} passes the wire schemas: ${JSON.stringify(validate.errors?.slice(0, 2))}`);
  }
}

// ---- part (3): mutations part (1) must reject ----

const MUTATIONS = [
  ['an encoding case with a byte changed', (h) => { h.encoding[0].bytes = h.encoding[0].bytes.replace('1', '1.0'); }],
  ['a document digest with a digit changed', (h) => { const c = h.documents[0]; c.digest = c.digest.slice(0, -1) + (c.digest.endsWith('0') ? '1' : '0'); }],
  ['a non-canonical document marked canonical', (h) => { h.documents.find((d) => !d.canonical).canonical = true; }],
  ['an evaluation preimage that keeps the version', (h) => { const c = h.evaluation[0]; c.preimage = { ...c.preimage, version: '1.0.0' }; }],
  ['a package preimage that keeps an article column', (h) => { h.packages[2].preimage.columns.art = { role: 'article' }; }],
  ['a mesh path from the wrong namespace name', (h) => { h.meshes[0].path = uuidv5(ID_NS, `definition/${h.meshes[0].digest}`); }],
  ['an inputsHash preimage with a different version tag', (h) => { h.inputsHash[0].preimage.v = 'ifcx-param-inputs/2'; }],
  ['a sourceHash preimage whose value is a decimal string', (h) => { h.sourceHash[0].preimage.values.width = '0.6'; }],
  ['a generated child whose preimage drops handedness', (h) => { const c = h.sourceHash.find((x) => x.useSite); delete c.preimage.context.handedness; Object.assign(c, vec(c.preimage)); }],
  ['a root case whose handedness is neither normal nor mirrored', (h) => { const c = h.sourceHash.find((x) => !x.useSite && x.preimage); c.preimage.context = { ...c.preimage.context, handedness: 'Mirrored' }; Object.assign(c, vec(c.preimage)); }],
  ['a generated child whose handedness is neither normal nor mirrored', (h) => { const c = h.sourceHash.find((x) => x.useSite); c.preimage.context.handedness = 'Mirrored'; Object.assign(c, vec(c.preimage)); }],
  ['an outputDigest preimage that keeps the marker', (h) => { const c = h.outputDigest[3]; c.preimage.attributes['ifcxparam::baked'] = { outputDigest: 'x' }; }],
  ['an outputDigest preimage that merges layers member by member', (h) => { const c = h.outputDigest.find((x) => x.name === 'a later layer replaces an attribute whole'); c.preimage.attributes['usd::usdgeom::mesh'] = { ...c.layers[0]['usd::usdgeom::mesh'], ...c.layers[1]['usd::usdgeom::mesh'] }; Object.assign(c, vec(c.preimage)); Object.assign(c, addressed('baked', c.digest)); }],
  ['a layer marker that is not its layer\'s digest', (h) => { h.outputDigest.find((x) => x.name === 'a later layer replaces an attribute whole').layers[0]['ifcxparam::baked'].outputDigest = h.outputDigest.find((x) => x.name === 'no inherits gives {}').digest; }],
  ['a definition node addressed as a mesh, child name included', (h) => { const c = h.meshes.find((x) => x.text !== undefined); Object.assign(c, addressed('mesh', c.digest), { childName: `mesh:${c.digest.slice(7)}` }); }],
  ['a definition node with its text dropped, addressed as a mesh', (h) => { const c = h.meshes.find((x) => x.text !== undefined); delete c.text; delete c.canonical; Object.assign(c, addressed('mesh', c.digest), { childName: `mesh:${c.digest.slice(7)}` }); }],
  ['an outputDigest case with its layers dropped', (h) => { delete h.outputDigest.find((x) => x.name === 'an opinion through a child path changes the digest at that use').layers; }],
  ['a meshes case with its address dropped', (h) => { const c = h.meshes[0]; delete c.pathName; delete c.path; delete c.childName; }],
  ['a carrier case with its marker dropped', (h) => { delete h.outputDigest.find((x) => x.filePath !== undefined).marker; }],
  ['a documents text whose bytes are not the text', (h) => { const c = h.documents[0]; c.bytes = jcs(JSON.parse(c.text)) + ' '; }],
  ['a text that is not canonical with a digest', (h) => { h.documents.find((x) => x.canonical === false).digest = h.documents[0].digest; }],
  ['a child-path case with its marker dropped', (h) => { delete h.outputDigest.find((x) => x.name === 'an opinion through a child path changes the digest at that use').marker; }],
  ['a child-path marker that is not the composed node\'s', (h) => { h.outputDigest.find((x) => x.name === 'an opinion through a child path changes the digest at that use').marker = 'sha256-' + '0'.repeat(64); }],
  ['an outputDigest case addressed as a mesh', (h) => { const c = h.outputDigest[2]; Object.assign(c, addressed('mesh', c.digest)); }],
  ['an outputDigest preimage that drops an empty inherits', (h) => { delete h.outputDigest[2].preimage.inherits; }],
  ['a scenario that claims a metadata-only repin changes the evaluation digest', (h) => { h.scenarios[0].compare[1][3] = 'differ'; }],
  ['a stored portsDigest with a digit changed', (h) => { const r = h.portsDigest[0].record; r.portsDigest = r.portsDigest.slice(0, -1) + (r.portsDigest.endsWith('0') ? '1' : '0'); }],
  ['a bakeProfileDigest case whose list has an identifier less', (h) => { h.bakeProfileDigest[0].bakeProfile.representations.pop(); }],
  ['a bakeProfileDigest preimage without its version tag', (h) => { const c = h.bakeProfileDigest[0]; delete c.preimage.v; Object.assign(c, vec(c.preimage)); }],
  ['a portsDigest preimage without its version tag', (h) => { const c = h.portsDigest[2]; delete c.preimage.v; Object.assign(c, vec(c.preimage)); c.record.portsDigest = c.digest; }],
  ['a refused port record that expects another pointer', (h) => { h.portsDigest.find((c) => c.expect).expect.pointer = '/ports/a'; }],
  ['a refused port record whose fault is repaired', (h) => { const c = h.portsDigest.find((x) => x.name === 'a size of zero'); c.record.ports.a.size = 0.1; }],
  ['a refused record that expects another pointer', (h) => { h.derivedRecord.find((c) => c.expect).expect.pointer = '/language'; }],
  ['a refused record whose missing member is back', (h) => { h.derivedRecord.find((c) => c.name === 'no sourceHash').record.sourceHash = h.derivedRecord[0].record.sourceHash; }],
  ['a body key whose bytes keep the bake profile', (h) => { const c = h.bodyKey[0]; c.bytes = c.bytes.replace('"cuts"', '"bakeProfile":{},"cuts"'); }],
  ['a sourceHash slot value that keeps a nested pin', (h) => { const c = h.sourceHash.find((x) => x.name.startsWith('holder')); c.preimage.values.frame.values.bracket.definition += '@1.0.0'; Object.assign(c, vec(c.preimage)); }],
  ['a sourceHash nested slot value with no values', (h) => { const c = h.sourceHash.find((x) => x.name.startsWith('holder')); delete c.preimage.values.frame.values.bracket.values; Object.assign(c, vec(c.preimage)); }],
  ['body keys that drop slots, so a nested candidate change goes unseen', (h) => { for (const c of h.bodyKey.filter((x) => x.preimage.slots)) { delete c.preimage.slots; Object.assign(c, vec(c.preimage)); } }],
  ['a body key slot path joined with /', (h) => { const c = h.bodyKey.find((x) => x.preimage.slots); c.preimage.slots = { 'frame/bracket': c.preimage.slots['frame.bracket'] }; Object.assign(c, vec(c.preimage)); }],
  ['a metadata-location vector that keeps an op label', (h) => { const c = h.evaluation.find((x) => x.name === 'every metadata location'); c.preimage.representations[0].ops[0].label = { en: 'Box' }; Object.assign(c, vec(c.preimage)); }],
  ['a dependencies case whose use site pins another version', (h) => { const c = h.dependencies.find((x) => x.name === 'handle pair, 1.0.0 and 1.1.0 at two sites'); c.dependencies.uses.right = c.dependencies.uses.left; }],
  ['a metadata-only repin loses the exact document digest', (h) => {
    const c = h.dependencies.find((x) => x.name === 'handle pair, 1.0.0 and 1.0.1 at two sites');
    c.dependencies.uses.right = c.dependencies.uses.left;
  }],
  ['a dependencies case that drops a package', (h) => { h.dependencies.find((x) => x.name === 'elbow (catalog-products.ifcx)').dependencies.packages = {}; }],
  ['a dependencies case naming no sourceHash case', (h) => { h.dependencies[0].source = 'nowhere'; }],
  ['a dependencies case whose meshes repeat', (h) => { const m = h.dependencies.find((x) => x.dependencies.meshes).dependencies.meshes; m.push(m[0]); }],
  ['a dependencies case that drops a mesh', (h) => { h.dependencies.find((x) => x.dependencies.meshes).dependencies.meshes.pop(); }],
  ['a dependencies case that lists a mesh behind a false when', (h) => { const m = h.dependencies.find((x) => x.name.startsWith('supplied meshes hidden')).dependencies.meshes; m.push(digestOf(extraMesh)); m.sort(); }],
  ['a dependencies case that drops the mesh of a hidden use', (h) => { const d = h.dependencies.find((x) => x.name.startsWith('supplied meshes hidden')).dependencies; d.meshes = d.meshes.filter((m) => m !== digestOf(plugMesh)); }],
  ['a dependencies case that drops a hidden mesh', (h) => { const d = h.dependencies.find((x) => x.name.startsWith('supplied meshes hidden')).dependencies; d.meshes = d.meshes.filter((m) => m !== digestOf(spareMesh)); }],
  ['a dependencies case that lists the mesh of a drawn shared child', (h) => { const m = h.dependencies.find((x) => x.name === PAIRED[0][0]).dependencies.meshes; m.push(digestOf(plugMesh)); m.sort(); }],
  ['cases that list a use site inside a shared child', (h) => {
    const [c, s] = [h.dependencies, h.sourceHash].map((l) => l.find((x) => x.name === PAIRED[3][0]));
    c.dependencies.uses['sharer/pair'] = sha(jcs(meshPair)); s.preimage.uses['sharer/pair'] = evalOf(meshPair); Object.assign(s, vec(s.preimage));
  }],
  ['a dependencies case that lists the mesh of another entry', (h) => { const m = h.dependencies.find((x) => x.name === PAIRED[1][0]).dependencies.meshes; m.push(digestOf(extraMesh)); m.sort(); }],
  ['a sourceHash case whose bake profile lacks an identifier of its preimage', (h) => { h.sourceHash.find((x) => x.preimage.bakeProfile.representations.length === 2).bakeProfile = { representations: ['Body'] }; }],
  ['a dependencies case with a member the record has not', (h) => { h.dependencies[0].dependencies.slots = {}; }],
  ['a dependencies case naming an Object.prototype member', (h) => { h.dependencies[0].source = 'constructor'; }],
  ['a dependencies case with a bytes member', (h) => { h.dependencies[0].bytes = '{}'; }],
  ['a dependencies case without uses', (h) => { delete h.dependencies[0].dependencies.uses; }],
  ['a dependencies case whose packages are null', (h) => { h.dependencies[0].dependencies.packages = null; }],
  ['a sourceHash case with a source member', (h) => { h.sourceHash[0].source = h.sourceHash[0].name; }],
  ['a partition child that names another part\'s record', (h, r) => { r.examples[0].partition.Body.part = 'other'; }],
  ['an envelope child whose envelope is missing', (h, r) => { delete r.examples[0].records.envelopes.functional; }],
  ['a partition child that lists one record twice and drops another', (h, r) => { r.examples[0].partition.Body.records = [0, 0]; }],
  ['a part whose records name two material nodes', (h, r) => { r.examples[0].records.representations.Body[1].material = { ref: 'material-other' }; }],
  ['a record without a part beside one with a part', (h, r) => { const b = r.examples[0].records.representations.Body[1]; delete b.part; delete b.material; }],
  ['an unsplit child with no part that names one', (h, r) => { r.examples.find((x) => x.name === UNSPLIT).partition.Body.part = 'material'; }],
  ['a child of a URI material that inherits the URI', (h, r) => { const e = r.examples.find((x) => x.name === URI_MATERIAL); e.partition.Body.inherits.material = e.records.representations.Body[0].material.uri; }],
  ['a partition with an envelope child dropped', (h, r) => { delete r.examples[0].partition['Clearance.functional']; }],
  ['a mesh record that names a mesh the file does not hold', (h, r) => { r.examples.at(-1).records.representations.Body[0].digest = `sha256-${'0'.repeat(64)}`; }],
  ['a mesh that a record places dropped from the file', (h, r) => { r.meshes.pop(); }],
  ['a bodyKey case with given dropped', (h) => { delete h.bodyKey[0].given; }],
  ['a cut host case whose cuts disagree with preimage', (h) => { const c = h.sourceHash.find((x) => x.cuts); c.cuts = []; }],
  ['a cut host case whose base disagrees with preimage', (h) => { const c = h.sourceHash.find((x) => x.base); c.base.BodyBase = `sha256-${'0'.repeat(64)}`; }],
];
function mutationCheck(h, r) {
  let caught = 0;
  for (const [what, edit] of MUTATIONS) {
    const h2 = clone(h); const r2 = clone(r); edit(h2, r2);
    const before = problems.length;
    let threw = false; let error;
    try { selfCheck(h2, r2); } catch (e) { threw = true; error = e; }
    const hit = problems.length > before;
    problems.length = before;
    if (threw) problems.push(`mutation "${what}" threw: ${error?.message || String(error)}`);
    else if (hit) caught++; else problems.push(`mutation "${what}" was not caught`);
  }
  return caught;
}

// ---- files ----

function fmt(v, ind = '') {
  if (!Array.isArray(v) && (v === null || typeof v !== 'object')) return JSON.stringify(v);
  if (Array.isArray(v) && v.every((x) => x === null || typeof x !== 'object' || (Array.isArray(x) && x.every((y) => typeof y !== 'object')))) {
    return '[' + v.map((x) => JSON.stringify(x)).join(', ') + ']';
  }
  const i2 = ind + '  ';
  if (Array.isArray(v)) return '[\n' + v.map((x) => i2 + fmt(x, i2)).join(',\n') + '\n' + ind + ']';
  if (!Object.keys(v).length) return '{}';
  return '{\n' + Object.entries(v).map(([k, x]) => i2 + JSON.stringify(k) + ': ' + fmt(x, i2)).join(',\n') + '\n' + ind + '}';
}

const files = { 'hashes.json': hashes, 'records.json': records };
const write = process.argv.includes('--write');
let failed = 0;
for (const [name, v] of Object.entries(files)) {
  const url = new URL(name, DIR); const t = fmt(v) + '\n';
  if (JSON.stringify(JSON.parse(t)) !== JSON.stringify(v)) throw new Error(`layout changed ${name}`);
  if (write) { writeFileSync(url, t); console.log(`wrote spec/vectors/${name}`); continue; }
  let current = null; try { current = readFileSync(url, 'utf8'); } catch { /* missing */ }
  const same = current === t;
  console.log(`${same ? 'ok  ' : 'FAIL'} spec/vectors/${name} equals what the tools build`);
  if (!same) failed++;
}
if (failed) { console.error('regenerate with: node tools/hashes.mjs --write, and review the diff'); process.exit(1); }
// Past this point each file on disk equals what the tools build, so the checks read those values.
const n = selfCheck(hashes, records);
carrierCheck();
// The reference emitter throws for what it does not read, and so writes no wrong record.
const refusesOp = (more) => { try { emitRecords({ ...wicket, inputs: {}, representations: [{ identifier: 'Body', ops: [{ ...flap.representations[0].ops[0].cases.left, ...more }] }] }, {}, profile); return false; } catch (e) { return /does not implement a frame with rotate|frame written as an expression|a part without a material/.test(e.message); } };
ok(!refusesOp({ at: {} }) && [{ at: { rotate: {} } }, { at: { op: 'ref', args: ['f'] } }, { part: 'p' }].every(refusesOp), 'the emitter refuses a rotated frame, a frame written as an expression and a part without a material');
// A `repeat` in a void binds its index for what stands there and for what a `place` draws there.
{
  const body = { op: 'group', id: 'g', ops: [{ op: 'block', id: 'b', x: ['= 0 m', '= (i + 1) * 1 m'], y: ['= 0 m', '= 1 m'], z: ['= 0 m', '= 1 m'] },
    { op: 'place', id: 'p', of: ['b'], at: { origin: ['= i * 2 m', '= 0 m', '= 0 m'] } }] };
  const { doc } = lower({ language: 'ifcx-param/1.1', inputs: {}, interface: { voids: { v: { op: 'repeat', id: 'r', index: 'i', count: 2, max: 2, body } } } });
  const got = emitRecords(doc, {}, profile).representations.Void?.map((r) => [r.block.x, r.frames[0].origin[0]]);
  ok(isDeepStrictEqual(got, [[[0, 1], 0], [[0, 2], 2]]), 'a repeat in a void binds its index for what a place draws');
}
const caught = mutationCheck(hashes, records);
for (const p of problems) console.log('FAIL ' + p);
console.log(`${n} hash cases, ${records.examples.length} record examples, ${caught}/${MUTATIONS.length} mutations caught, ${problems.length} failures`);
process.exit(problems.length ? 1 : 0);
