/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Mutation tests for verify.mjs and the small evaluator. Each case edits a copy of
// catalog-products.ifcx (or a definition) and states whether the change must be caught
// (verification fails) or correctly ignored (verification passes). Exits 1 if any case
// disagrees. Usage: node selftest.mjs <examples dir>
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { jcs, sha, digestOf, uuidv5, ID_NS, evaluator, evalIfc, evalPort, evalPorts, envelopeMeshes, normValues, slotDefaultErrors, readContext, sourcePreimage, portsPreimage, lower as lowerChecked, parseExpression, runFlex, bakedNode, si, evaluationDigest, checkValues, expandRow, own, RELEASES, EvaluationError } from './lib.mjs';
import { ifcErrors } from './types.mjs';
import { exportIfc } from './export-ifc.mjs';
import { exportFacts } from './export-facts.mjs';
import { globalId } from './canon.mjs';
import { verify, duplicateKey } from './verify.mjs';
import { inlineTableErrors, packageErrors } from './packages.mjs';
import { valueTest } from './units.mjs';

import { booleanDepth, drawnCount, generatedSites, held, hiddenSharedUses, ofErrors, placements } from './booleans.mjs';
import { drawCurves } from './curves.mjs';
import { bodyKeyPreimage, suppliedMeshes } from '../../../spec/tools/emit.mjs';
import assert from 'node:assert/strict';

// suppliedMeshes carries mirror parity to nested non-shared uses (one mirror flips, two restore).
{
  const normalMesh = `sha256-${'1'.repeat(64)}`;
  const mirroredMesh = `sha256-${'2'.repeat(64)}`;
  const def = (id, ops, inputs = {}) => lowerChecked({
    form: 'source', kind: 'definition', id: `example.org/test/${id}`, version: '1.0.0', language: 'ifcx-param/1.1',
    class: 'IfcBuildingElementProxy', inputs, representations: [{ identifier: 'Body', ops }],
  }).doc;
  const leaf = def('mirrored-mesh-leaf', [
    { id: 'n', op: 'mesh', digest: normalMesh, when: '= handedness == "normal"' },
    { id: 'm', op: 'mesh', digest: mirroredMesh, when: '= handedness == "mirrored"' },
  ]);
  const pin = `${leaf.id}@${leaf.version}`;
  const leafRef = { definition: pin, digest: digestOf(leaf) };
  const body = { representations: ['Body'] };
  const one = def('mirrored-mesh-one', [
    { id: 'u', op: 'use', ref: leafRef },
    { id: 'm1', op: 'mirror', of: ['u'], plane: { x: '= 0 m' } },
  ]);
  const two = def('mirrored-mesh-two', [
    { id: 'u', op: 'use', ref: leafRef },
    { id: 'm1', op: 'mirror', of: ['u'], plane: { x: '= 0 m' } },
    { id: 'm2', op: 'mirror', of: ['m1'], plane: { y: '= 0 m' } },
  ]);
  const mid = def('mirrored-mesh-mid', [
    { id: 'u', op: 'use', ref: leafRef },
    { id: 'm1', op: 'mirror', of: ['u'], plane: { y: '= 0 m' } },
  ]);
  const nestedTwo = def('mirrored-mesh-nested', [
    { id: 'u', op: 'use', ref: { definition: `${mid.id}@${mid.version}`, digest: digestOf(mid) } },
    { id: 'm1', op: 'mirror', of: ['u'], plane: { x: '= 0 m' } },
  ]);
  const docs = { [pin]: leaf, [`${mid.id}@${mid.version}`]: mid };
  assert.deepEqual(suppliedMeshes(one, {}, body, docs), [mirroredMesh]);
  assert.deepEqual(suppliedMeshes(two, {}, body, docs), [normalMesh]);
  assert.deepEqual(suppliedMeshes(nestedTwo, {}, body, docs), [normalMesh]);

  // bodyKeyPreimage keeps handedness when a slot candidate reads it and sourceHash already holds it.
  const plain = def('handed-plain', [{ id: 'b', op: 'block', x: ['= 0 m', '= 1 m'], y: ['= 0 m', '= 1 m'], z: ['= 0 m', '= 1 m'] }]);
  const holder = def('handed-slot-holder', [{ id: 'mount', op: 'use', slot: 'part' }], {
    part: { type: { slot: { class: 'IfcBuildingElementProxy', requires: {} } }, default: { ...leafRef, values: {} } },
  });
  const slotDocs = { [pin]: leaf, [`${plain.id}@${plain.version}`]: plain };
  const plainVal = { definition: `${plain.id}@${plain.version}`, digest: digestOf(plain), values: {} };
  assert.deepEqual(
    bodyKeyPreimage(holder, { values: {}, profile: body, context: { handedness: 'normal' }, useSite: 'h', documents: slotDocs }, 'Body').context,
    { handedness: 'normal' },
  );
  assert.deepEqual(
    bodyKeyPreimage(holder, { values: { part: plainVal }, profile: body, context: { handedness: 'normal' }, useSite: 'h', documents: slotDocs }, 'Body').context,
    {},
  );
  assert.deepEqual(
    bodyKeyPreimage(holder, { values: {}, profile: body, context: {}, documents: slotDocs }, 'Body').context,
    {},
  );
}

// Repeated placements reuse the target and the shared-use check.
{
  let reads = 0;
  const contents = [{ op: 'use', shared: true }];
  const target = { op: 'group', id: 'g', get ops() { reads++; return contents; } };
  const copies = Array.from({ length: 16 }, () => ({ op: 'group', emit: false, ops: [{ op: 'place', of: ['g'] }] }));
  const doc = { representations: [{ identifier: 'Body', ops: [target, ...copies] }] };
  assert.equal(hiddenSharedUses(doc).length, copies.length);
  assert.deepEqual(ofErrors(doc), []);
  assert.ok(reads < copies.length, reads);
}

import { contextDeclaration } from './lower.mjs';

// Read each class a bounded number of times during validation.
{
  const names = Array.from({ length: 64 }, (_, i) => 'IfcClass' + i);
  let reads = 0;
  const classes = new Proxy(names, { get(target, key) {
    if (typeof key === 'string' && /^\d+$/.test(key)) reads++;
    return target[key];
  } });
  const source = { language: 'ifcx-param/1.1', inputs: {}, context: { host: { from: 'parent', class: classes } } };
  contextDeclaration(source.context.host, 'host', {});
  assert.ok(reads <= names.length * 2, reads);
  names.push(names[0]);
  assert.throws(() => lowerChecked(source), /distinct classes/);
}

// The two roots share operands. Each root counts them once, even when
// the same root is named again, and each written boolean name counts.
{
  const group = { op: 'group', id: 'g', ops: [] };
  const a = { op: 'union', id: 'a', of: ['g'] };
  const b = { op: 'union', id: 'b', of: ['g', 'a'] };
  const place = { op: 'place', of: ['a', 'b'] };
  const mirror = { op: 'mirror', of: ['b'] };
  const ops = [group, a, b, place, mirror];
  assert.equal(drawnCount({ representations: [{ ops }] }), 3 + 6);
  const lists = placements(ops.map((op) => [op, op.id]));
  assert.equal(lists.get(place)[1].with, lists.get(mirror)[0].with);
}

// #170. A placement is itself a release error in 1.0. Its targets
// do not count, even when they would be over the limit in 1.1.
{
  const limits = new URL('../../../spec/vectors/limits.json', import.meta.url);
  const { document } = JSON.parse(readFileSync(limits, 'utf8')).cases.find((c) => c.id === 'drawn-1000001');
  const older = { ...document, language: 'ifcx-param/1.0' };
  assert.throws(() => lowerChecked(older), /op place needs ifcx-param\/1\.1/);
  assert.equal(drawnCount(older), 0);
  assert.deepEqual(hiddenSharedUses(older), []);
  // Both the place and the mirror are unavailable. Only the three
  // levels of unions and their group operands contribute to depth.
  assert.equal(booleanDepth(older), 4);
  const cycle = { identifier: 'Body', ops: [{ op: 'place', id: 'p', of: ['p'] }] };
  assert.throws(() => lowerChecked({ ...older, representations: [cycle] }), /op place needs ifcx-param\/1\.1/);
  assert.throws(() => lowerChecked({ ...document, representations: [cycle] }), /op cycle/);
}

// A malformed list does not supply operands or children. An operand
// in an array counts as written, but only string ids can resolve.
{
  const count = (target, of = ['g']) => drawnCount({ representations: [{ ops: [target, { op: 'place', of }] }] });
  const group = { op: 'group', id: 'g', ops: [] };
  assert.equal(count(group, 'g'), 0);
  assert.equal(count({ op: 'union', id: 'g', of: 'x' }), 1);
  assert.equal(count({ ...group, id: 7 }, [7]), 0);
  assert.equal(count({ ...group, ops: { op: 'group', ops: [] } }), 1);
  assert.equal(count({ op: 'union', id: 'g', of: [7] }), 2);
  // Non-object switch cases (array or string) count as no cases, matching Rust Value::Object.
  assert.equal(count({ op: 'switch', id: 'g', cases: [{ op: 'group', ops: [] }] }), 1);
  assert.equal(count({ op: 'switch', id: 'g', cases: 'ab' }), 1);
  assert.deepEqual(held({ op: 'switch', cases: [{ op: 'group', ops: [] }] }, ''), []);
  assert.deepEqual(held({ op: 'switch', cases: 'ab' }, ''), []);
}

// A repeat body and a switch case accept one op or a list. In both
// forms, count the holder and its child, even in a zero repeat.
for (const body of [(op) => op, (op) => [op]]) {
  const leaf = () => body({ op: 'group', ops: [] });
  const ops = [
    { op: 'repeat', id: 'r', index: 'i', count: 0, max: 0, body: leaf() },
    { op: 'switch', id: 's', on: '= E.a', cases: { a: leaf() } },
    { op: 'place', of: ['r', 's'] },
  ];
  const doc = { representations: [{ identifier: 'Body', ops }] };
  assert.equal(drawnCount(doc), 4);
  assert.deepEqual(ofErrors(doc), []);
}

// A void that is one op and no list counts like the list of it.
for (const wrap of [(op) => op, (op) => [op]]) {
  const body = [{ op: 'group', id: 'g', ops: [] }, { op: 'place', id: 'p', of: ['g'] }];
  const hole = { op: 'group', id: 'h', ops: [{ op: 'group', id: 'i', ops: [] }, { op: 'group', id: 'j', ops: [] }, { op: 'place', id: 'q', of: ['i', 'j'] }] };
  const doc = { interface: { voids: { hole: wrap(hole) } }, representations: [{ identifier: 'Body', ops: body }] };
  assert.equal(drawnCount(doc), 3);
}

// Reading singleton draws need not scan unrelated siblings.
for (const size of [16, 32]) {
  let reads = 0;
  const names = Array.from({ length: size }, (_, i) => 'g' + i);
  const place = { op: 'place', of: names };
  const pairs = [...names.map((id) => [{ op: 'group', id, ops: [] }, id]), [place, 'p']];
  const list = new Proxy(pairs, { get(target, key) {
    if (typeof key === 'string' && /^\d+$/.test(key)) reads++;
    return target[key];
  } });
  for (const d of placements(list).get(place)) assert.deepEqual(d.with, [[d.op, d.id]]);
  assert.ok(reads <= 4 * pairs.length, reads);
}

const EX = process.argv[2] || '.';
// The fixtures name undeclared inputs freely, so the cases here lower without the declared-name
// check; the lowering vectors (check-lowering.mjs) cover that check.
const lower = (d) => lowerChecked(d, { checkNames: false });
// The source examples by declared release: v1.0, and later.
const V10_SOURCES = ['wall-basin.json', 'pipe-elbow.json', 'lever-handle.json', 'splitter-silencer.json'];
const LATER_SOURCES = ['casement-window.json', 'interior-door.json', 'wall.json', 'railing.json', 'stair.json'];
const original = JSON.parse(readFileSync(`${EX}/catalog-products.ifcx`, 'utf8'));
const P = 'ifcxparam::';
const docNode = (f, id) => f.data.find((n) => n.attributes?.[P + 'definition'] && JSON.parse(n.attributes[P + 'definition']).id === id);
const getDoc = (n) => JSON.parse(n.attributes[P + 'definition']);
const typeRow = (f, row) => f.data.find((n) => n.attributes?.[P + 'row'] === row);
const occurrence = (f, name) => f.data.find((n) => n.attributes?.['bsi::ifc::class']?.code === 'IfcBuildingStorey').children[name];
const node = (f, path) => f.data.find((n) => n.path === path);
const casement = JSON.parse(readFileSync(`${EX}/casement-in-wall.ifcx`, 'utf8'));
const windowOcc = (f) => f.data.find((n) => n.inherits?.windowType);
// Remove generated handle children of the window occurrence: edge, dependency pin and node.
const dropHandles = (f, ...names) => {
  const w = windowOcc(f); const gone = names.map((k) => w.children[k]);
  for (const k of names) { delete w.children[k]; delete w.attributes[P + 'derived'].dependencies.uses[k]; }
  f.data = f.data.filter((n) => !gone.includes(n.path));
};
const plainHost = (f) => f.data.find((n) => n.attributes?.[P + 'derived']?.baseKnown);

// Makes `wall` an occurrence without a record, of a definition of `release` that is `width` m thick.
function unfinishedWall(f, wall, release, width, edit) {
  const doc = {
    form: 'canonical', kind: 'definition', id: 'example.org/test/wall', version: '1.0.0', language: `ifcx-param/${release}`, class: 'IfcWall',
    inputs: { w: { type: 'length', default: { q: String(width), u: 'm' }, scope: 'instance' } },
    representations: [{ identifier: 'Body', ops: [] }],
    ...(release === '1.0' ? { properties: { 'bsi::ifc::prop::Width': { op: 'ref', args: ['w'] } } }
      : { interface: { outputs: { thickness: { type: 'length', expr: { op: 'ref', args: ['w'] } } } } }),
  };
  edit(doc); const text = jcs(doc); const digest = sha(text); const path = uuidv5(ID_NS, 'definition/' + digest);
  f.data.push({ path, attributes: { [P + 'definition']: text } });
  f.data.find((n) => n.attributes?.[P + 'bakeProfile']).children['definition:' + digest.slice(7)] = path;
  const gone = [wall.children.Body, wall.children.BodyBase]; delete wall.children.Body; delete wall.children.BodyBase;
  const kept = new Set(f.data.flatMap((n) => Object.values(n.children ?? {})));
  f.data = f.data.filter((n) => !gone.includes(n.path) || kept.has(n.path));
  delete wall.attributes['bsi::ifc::prop::Width']; delete wall.attributes[P + 'derived'];
  wall.attributes[P + 'ref'] = { definition: `${doc.id}@${doc.version}`, digest };
}

// Composing a shared host reads its attributes once, regardless of how
// many child records need checking. Only count reads of the extra fields.
for (const size of [16, 32]) {
  const f = structuredClone(casement); const host = plainHost(f); const child = windowOcc(f);
  let reads = 0;
  for (let i = 0; i < size; i++) {
    Object.defineProperty(host.attributes, 'extra' + i, { enumerable: true, get() { reads++; return i; } });
    const path = 'copy' + i;
    host.children[path] = path;
    f.data.push({ ...child, path });
  }
  verify(f);
  // The ordinary node checks read each field three times. Resolving
  // context must not add a fourth read of any unrelated field.
  assert.ok(reads >= size && reads <= 3 * size, reads);
}
// Replace a baked node's attributes and rewrite its digest and path wherever they appear.
function rebake(f, n, attributes) {
  const { node: next, outputDigest } = bakedNode(attributes, n.inherits);
  const before = n.attributes[P + 'baked'].outputDigest; n.attributes = next.attributes;
  const text = JSON.stringify(f).split(before).join(outputDigest).split(n.path).join(next.path);
  Object.assign(f, JSON.parse(text));
}
// Give both handles of the casement the key `values` by input id, and their shared Body the material node `body`.
const handleKeys = (f, values, body) => {
  const handles = Object.entries(windowOcc(f).children).filter(([name]) => name.startsWith('handle:')).map(([, p]) => node(f, p));
  for (const h of handles) for (const [id, v] of Object.entries(values)) h.attributes[`${P}value::org.example::hardware.lever-handle::${id}`] = v;
  const n = node(f, handles[0].children.Body); if (body) n.inherits = { material: body };
  const { [P + 'baked']: _, ...own } = n.attributes; rebake(f, n, own);
};
const materialNode = (f, code) => f.data.find((n) => n.attributes?.['bsi::ifc::material']?.code === code).path;
const CASEMENT_SLOT = P + 'slot::org.example::windows.casement::handleModel';
// Edit a copy of the shared B600 Body mesh and rebake it.
function editMesh(f, fn) {
  const n = f.data.find((x) => x.attributes?.[P + 'baked'] && x.inherits?.material); const mesh = structuredClone(n.attributes['usd::usdgeom::mesh']);
  fn(mesh); rebake(f, n, { 'usd::usdgeom::mesh': mesh });
}
const elbowType = (f) => f.data.find((n) => n.attributes?.[P + 'ref']?.definition?.startsWith('example.org/pipe/copper-elbow@') && !n.attributes[P + 'derived']);

// Replace an embedded document and repin every reference to it: type and use pins, catalog pins,
// lookup package pins inside other embedded definitions (which repins those in turn) and stamps.
function repin(f, node, next) {
  const before = sha(node.attributes[P + 'definition']);
  const bytes = jcs(next); const after = sha(bytes); const oldPath = node.path;
  node.attributes[P + 'definition'] = bytes; node.path = uuidv5(ID_NS, 'definition/' + after);
  const pinned = `${next.id}@${next.version}`;
  for (const n of f.data) {
    const name = 'definition:' + before.slice(7);
    if (n.children?.[name] === oldPath) { delete n.children[name]; n.children['definition:' + after.slice(7)] = node.path; }
    const ref = n.attributes?.[P + 'ref']; if (ref?.digest === before) Object.assign(ref, { definition: pinned, digest: after });
    const cat = n.attributes?.[P + 'catalog']; if (cat?.digest === before) Object.assign(cat, { package: pinned, digest: after });
    const deps = n.attributes?.[P + 'derived']?.dependencies;
    if (deps?.definition === before) deps.definition = after;
    for (const k of Object.keys(deps?.packages || {})) if (deps.packages[k] === before) deps.packages[k] = after;
  }
  for (const n of [...f.data]) {
    const s = n.attributes?.[P + 'definition']; if (!s || n === node) continue;
    const d = JSON.parse(s); let changed = false;
    for (const t of Object.values(d.tables || {})) if (t.digest === before) { t.package = pinned; t.digest = after; changed = true; }
    if (changed) repin(f, n, d);
  }
}
// Rewrite one embedded document in place and repin it.
const editDoc = (f, id, fn) => { const n = docNode(f, id); const d = getDoc(n); fn(d); repin(f, n, d); };
// Edit the wall-basin definition, repin it and restamp both hashes.
const narrowExpr = { op: '<', args: [{ op: 'ref', args: ['width'] }, { op: 'lit', args: [0.6, { m: 1 }] }] };
const editBasin = (f, fn) => { editDoc(f, 'example.org/sanitary/wall-basin', fn); restamp(f, { source: true }); };
// Give the basin a boolean `wasteSet` input with the given scope, and the catalog an accessory it selects;
// `given` with the input's default true, the accessory in the catalog fields of B600, whose row offers `article`.
const wasteSet = (scope, { default: on = false, article, given } = {}) => (f) => {
  editBasin(f, (d) => { d.inputs.wasteSet = { type: 'boolean', default: on, scope }; d.version = '1.0.1'; });
  accessory('wasteSet', article)(f);
  if (!on) return;
  typeRow(f, 'B500').attributes[P + 'catalog'].accessories = { waste: { articleNumber: 'WS-500' } };
  if (given) typeRow(f, 'B600').attributes[P + 'catalog'].accessories = { waste: { articleNumber: given } };
};
// Give the basin the property `Side`, whose expression reads `handedness` through a derived value, or the
// instance-scoped input `left`, or that one through the datum `edge` as well, which makes the basin a definition
// of 1.1. `on` says which nodes hold it: 'type', 'occurrence', 'both' or 'none'.
const sided = (on, reads = 'handedness') => (f) => {
  const key = 'org.example::prop::Side';
  const lit = (v) => ({ op: 'lit', args: [v] }); const name = (n) => ({ op: 'ref', args: [n] });
  const types = f.data.filter((n) => n.attributes?.[P + 'row']);
  const instances = f.data.filter((n) => types.some((t) => Object.values(n.inherits ?? {}).includes(t.path)));
  for (const n of [...(['type', 'both'].includes(on) ? types : []), ...(['occurrence', 'both'].includes(on) ? instances : [])]) n.attributes[key] = false;
  if (reads === 'handedness') for (const n of instances) n.attributes[P + 'derived'].context = { handedness: 'normal' };
  editBasin(f, (d) => {
    if (reads === 'left') d.inputs.left = { type: 'boolean', default: false, scope: 'instance' };
    if (reads === 'edge') {
      d.language = 'ifcx-param/1.1'; for (const n of instances) n.attributes[P + 'derived'].language = d.language;
      d.inputs.left = { type: 'length', default: { q: '0', u: 'm' }, scope: 'instance' };
      d.datums = { edge: { plane: 'x', at: name('left') } };
    }
    const expr = { left: name('left'), edge: { op: '>', args: [name('edge'), { op: 'lit', args: [0, { m: 1 }] }] },
      handedness: { op: '==', args: [name('handedness'), lit('mirrored')] } }[reads];
    d.derived = { ...d.derived, side: { type: 'boolean', expr } };
    d.properties[key] = name('side'); d.version = '1.0.1';
  });
};
// Release the basin catalog with one accessory selected by `input`.
const accessory = (input, article = 'WS-600') => (f) => editDoc(f, 'example.org/sanitary/wall-basin-catalog', (d) => {
  d.accessories = { waste: { input } }; d.columns.wasteNo = { role: 'article', accessory: 'waste' }; d.version = '2026.1.1';
  for (const [row, no] of [['B500', 'WS-500'], ['B600', article]]) d.rows[row].wasteNo = no;
});
// Write the recomputed inputsHash (and, when asked, sourceHash) into every record.
function restamp(f, { source = false } = {}) {
  const { expected } = verify(f);
  for (const n of f.data) {
    const rec = n.attributes?.[P + 'derived']; const e = expected.get(n.path);
    if (!rec || !e) continue;
    rec.inputsHash = e.inputsHash; if (source) rec.sourceHash = e.sourceHash;
    if (source) rec.bakeProfileDigest = e.bakeProfileDigest;
  }
}
const throws = (fn) => { try { fn(); return false; } catch { return true; } };
const raises = (code, fn) => { try { fn(); return false; } catch (e) { return e.code === code; } };
// A load error whose message matches re, so a case tests the rule it names.
const rejects = (d, re) => { try { lower(d); return false; } catch (e) { return re.test(e.message); } };
// Remove the occurrences of one type row and the baked nodes only they listed.
function dropRowOccurrences(f, row) {
  const t = typeRow(f, row).path;
  const gone = new Set(f.data.filter((n) => Object.entries(n.inherits || {}).some(([k, p]) => k.endsWith('Type') && p === t)).map((n) => n.path));
  f.data = f.data.filter((n) => !gone.has(n.path));
  for (const n of f.data) for (const [k, p] of Object.entries(n.children || {})) if (gone.has(p)) delete n.children[k];
  const kept = new Set(f.data.flatMap((n) => (n.attributes?.[P + 'derived'] ? Object.values(n.children || {}) : [])));
  f.data = f.data.filter((n) => !n.attributes?.[P + 'baked'] || kept.has(n.path));
  return f;
}

// Give the basin a second entry for Body, with this `when`, that is a block in a second material.
const secondBody = (f, when) => {
  const trim = materialNode(f, 'COPPER');
  for (const row of ['B500', 'B600']) typeRow(f, row).attributes[`${P}value::org.example::sanitary.wall-basin::trim`] = { ref: trim };
  editBasin(f, (d) => {
    d.inputs.trim = { ...d.inputs.material, default: { uri: node(f, trim).attributes['bsi::ifc::material'].uri } };
    d.representations.push({ identifier: 'Body', when, ops: [{ ...d.representations[0].ops[0], id: 'strip', material: { op: 'ref', args: ['trim'] } }] });
    d.version = '1.0.1';
  });
};
// A baked Body with a material.
const bodyOf = (f) => f.data.find((x) => x.attributes?.[P + 'baked'] && x.inherits?.material);
const basin1 = (f) => node(f, occurrence(f, 'Basin_1'));
const IDENTITY = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]];
// Unbind roseDiameter and leverLength on the window's handle use when testing unbound slot defaults.
const unbindHandle = (d) => {
  const h = d.representations[0].ops.find((o) => o.id === 'sash').body.ops.find((o) => o.id === 'handle');
  delete h.values.roseDiameter; delete h.values.leverLength;
};
// A window owns the flight and tread. A shared bracket below the tread owns its own cap.
function nestedFlight(f, fault) {
  const w = windowOcc(f); const stamp = w.attributes[P + 'derived'];
  const child = (parent, name, code) => {
    const path = uuidv5(ID_NS, parent.path + '/' + name);
    const n = { path, attributes: { 'bsi::ifc::class': { code, uri: 'x' }, 'usd::xformop': { transform: IDENTITY } }, children: {} };
    parent.children[name] = path; f.data.push(n); return n;
  };
  const body = (...ops) => [{ identifier: 'Body', ops }];
  const lit = (x) => ({ op: 'lit', args: [x] });
  const element = (id, extra) => ({ id, op: 'element', class: 'IfcMember', ...extra });
  editDoc(f, 'example.org/hardware/lever-handle', (d) => {
    d.language = 'ifcx-param/1.1';
    d.representations[0].ops.push(element('cap', { ifc: { Tag: lit('C') } }));
  });
  for (const h of Object.keys(w.children).filter((k) => k.startsWith('handle:')).map((k) => node(f, w.children[k]))) {
    h.attributes[P + 'derived'].language = 'ifcx-param/1.1';
    child(h, 'cap', 'IfcMember').attributes[P + 'ifc'] = { occurrence: { Tag: 'C' } };
  }
  const handle = node(f, w.children['handle:sash1']);
  const pin = handle.attributes[P + 'ref'];
  typeRow(f, 'W15H12').attributes[CASEMENT_SLOT].digest = pin.digest;
  for (const name of ['handle:sash1', 'handle:sash2']) stamp.dependencies.uses[name] = pin.digest;
  editDoc(f, 'example.org/windows/casement', (d) => {
    const ops = d.representations[0].ops;
    const step = { ...ops.find((o) => o.op === 'block'), id: 'step' };
    const bracket = { op: 'use', id: 'bracket', shared: true, slot: 'handleModel',
      values: { projection: { op: 'lit', args: [0.065, { m: 1 }] } } };
    const tread = element('tread', { ifc: { Tag: lit('T') }, representations: body(step, bracket) });
    const hidden = element('absent', { when: lit(false), representations: body(element('below')) });
    ops.push(element('flight', { class: 'IfcStairFlight', representations: body(tread, hidden) }));
  });
  const flight = child(w, 'flight', 'IfcStairFlight');
  const tread = child(flight, 'tread', 'IfcMember');
  tread.attributes[P + 'ifc'] = { occurrence: { Tag: fault === 'tag' ? 'wrong' : 'T' } };
  tread.children.Body = w.children[fault === 'material' ? 'Body.glazingMaterial' : 'Body.frameMaterial'];
  stamp.outputDigest['flight/tread/Body'] = stamp.outputDigest[['digest', 'material'].includes(fault) ? 'Body.glazingMaterial' : 'Body.frameMaterial'];
  const bracket = child(tread, 'bracket', 'IfcDiscreteAccessory');
  bracket.attributes = structuredClone(handle.attributes);
  bracket.attributes['usd::xformop'] = { transform: [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]] };
  bracket.children.Body = handle.children.Body;
  child(bracket, 'cap', 'IfcMember').attributes[P + 'ifc'] = { occurrence: { Tag: 'C' } };
  stamp.dependencies.uses[fault === 'site' ? 'bracket' : 'flight/tread/bracket'] = pin.digest;
  if (fault === 'reserved') child(tread, 'Body.extra', 'IfcMember');
  if (fault === 'hidden') child(flight, 'absent', 'IfcMember');
  if (fault === 'missing') delete bracket.children.cap;
  restamp(f, { source: true });
}

// A second window failed its first evaluation. Its type still declares the same
// geometry, but this occurrence has no record to account for any generated edge.
function failedWindow(f, kind) {
  const w = windowOcc(f); const second = structuredClone(w);
  second.path = uuidv5(ID_NS, 'failed-window'); second.children = {};
  delete second.attributes[P + 'derived']; delete second.attributes[P + 'ifc'];
  f.data.find((n) => n.children?.Wall).children.Failed = second.path;
  f.data.push(second);
  if (kind === 'shared') {
    const h = structuredClone(node(f, w.children['handle:sash1']));
    h.path = uuidv5(ID_NS, second.path + '/handle/sash1');
    second.children['handle:sash1'] = h.path; f.data.push(h);
    return [second, h];
  }
  const chain = [second];
  const ids = kind === 'deep' ? ['flight', 'ghost'] : ['ghost'];
  const ops = ids.reduceRight((children, id) => [{
    op: 'element', id, class: 'IfcMember', ...(children.length && { representations: [{ identifier: 'Body', ops: children }] }),
  }], []);
  editDoc(f, 'example.org/windows/casement', (doc) => {
    const group = { id: 'hg', op: 'group', ops };
    if (kind !== 'drawn') group.when = { op: 'lit', args: [false] };
    doc.representations[0].ops.push(group);
  });
  const member = (parent, id) => {
    const path = uuidv5(ID_NS, parent.path + '/' + id);
    const child = { path, attributes: { 'bsi::ifc::class': { code: 'IfcMember' } }, children: {} };
    parent.children[id] = path; f.data.push(child); return child;
  };
  if (kind !== 'empty') {
    for (const id of ids) chain.push(member(chain.at(-1), id));
    if (kind === 'drawn') member(w, 'ghost'); // Only the recorded window may have this child.
    else {
      chain.at(-1).attributes[P + 'ifc'] = { occurrence: { Tag: 'BOGUS' } };
      chain.at(-1).children.Body = w.children['Body.frameMaterial'];
    }
  }
  restamp(f, { source: true });
  return chain;
}

const cases = [
  ['a child named as a representation that is no baked node', 'caught', (f) => { basin1(f).children['Body.extra'] = f.data[0].path; }, /child Body\.extra .* is none/],
  ['a child named after an op of the definition that generates none', 'caught', (f) => { basin1(f).children['bowl:one'] = f.data[0].path; }, /child bowl:one .* is none/],
  ['a child named with `~` after an op of the definition', 'caught', (f) => { basin1(f).children['bowl~one'] = f.data[0].path; }, /cannot resolve nested child name bowl~one/],
  ['children of the writer\'s own under an occurrence, with `:` and `~` in their names', 'ignored', (f) => {
    const path = uuidv5(ID_NS, 'test/towel-rail'); f.data.push({ path, attributes: { 'bsi::ifc::class': { code: 'IfcDiscreteAccessory' } } });
    Object.assign(basin1(f).children, { Towel_rail: path, 'tap:one': path, 'Towel~rail': path }); }],
  ['a Clearance representation split by material, in a definition without envelopes', 'ignored', (f) => {
    editDoc(f, 'example.org/sanitary/wall-basin', (d) => { d.representations.push({ identifier: 'Clearance', ops: [{ ...d.representations[0].ops[0], id: 'space' }] }); delete d.interface.envelopes; d.version = '1.0.1'; });
    for (const n of f.data) {
      const digests = n.attributes?.[P + 'derived']?.outputDigest;
      for (const [i, name] of Object.keys(digests ?? {}).filter((k) => k.startsWith('Clearance.')).entries()) for (const m of [n.children, digests]) { if (!i) m['Clearance.material'] = m.Body; delete m[name]; }
    }
    restamp(f, { source: true }); }],
  ['two entries for Body, the one in another material not drawn', 'ignored', (f) => { secondBody(f, { op: 'lit', args: [false] }); }],
  ['two entries for Body, the one in another material drawn too and its parts not baked', 'caught', (f) => { secondBody(f, { op: 'lit', args: [true] }); }, /inherits the material node of its part/],
  ['an occurrence whose Body is neither baked nor in its record', 'caught', (f) => {
    const n = basin1(f); delete n.children.Body; delete n.attributes[P + 'derived'].outputDigest.Body; }, /representation Body of .* is baked/],
  ['a mesh coordinate past the largest finite double, which has no canonical form', 'caught', (f) => { bodyOf(f).attributes['usd::usdgeom::mesh'].points[0][0] = JSON.parse('1e999'); }, /mesh points are finite 3D points/],
  ['a lone surrogate in an embedded document, which has no canonical form', 'caught', (f) => {
    const n = docNode(f, 'example.org/sanitary/wall-basin'); n.attributes[P + 'definition'] = n.attributes[P + 'definition'].replace('{', '{"a":"\\ud800",'); }, /canonical form of embedded document .*lone surrogate/],
  ['the pin of a type node no occurrence uses names another version', 'caught', (f) => {
    dropRowOccurrences(f, 'B500'); typeRow(f, 'B500').attributes[P + 'ref'].definition = 'example.org/sanitary/wall-basin@9.9.9'; }, /pinned id and version match the document of type node/],
  ['parameter: B600 width 0.60 to 0.61 m on the type node', 'caught', (f) => { typeRow(f, 'B600').attributes[P + 'value::org.example::sanitary.wall-basin::width'] = 0.61; }],
  ['vertex: shared B600 Body moved 1 mm', 'caught', (f) => {
    const n = f.data.find((x) => x.attributes?.[P + 'baked'] && x.inherits?.material); n.attributes['usd::usdgeom::mesh'].points[0][0] += 0.001; }],
  ['article cell edited in the embedded package, no repin', 'caught', (f) => {
    const n = docNode(f, 'example.org/sanitary/wall-basin-catalog'); const d = getDoc(n); d.rows.B600.articleNumber = 'WB-600-451';
    n.attributes[P + 'definition'] = jcs(d); }],
  ['article change released as a new package version, repinned, field copied', 'ignored', (f) => {
    editDoc(f, 'example.org/sanitary/wall-basin-catalog', (d) => { d.rows.B600.articleNumber = 'WB-600-451'; d.version = '2026.1.1'; });
    typeRow(f, 'B600').attributes[P + 'catalog'].articleNumber = 'WB-600-451'; }],
  ['catalog input cell past the largest finite double', 'caught', (f) => editDoc(f, 'example.org/sanitary/wall-basin-catalog', (d) => {
    d.rows.B600.width = { q: `2${'0'.repeat(320)}`, u: 'mm' }; d.version = '2026.1.1'; }), /is a catalog package of .*: load #\/rows\/B600\/width/],
  ['catalog accessory selected by a length input', 'caught', accessory('width')],
  ['catalog accessory selected by an input the definition lacks', 'caught', accessory('wasteSet')],
  ['catalog accessory selected by a boolean, type-scoped input', 'ignored', wasteSet('type')],
  ['catalog accessory selected by a boolean, instance-scoped input', 'caught', wasteSet('instance')],
  ['an accessory selected by default, with the article number of its row', 'ignored', wasteSet('type', { default: true, given: 'WS-600' })],
  ['an accessory selected and not in the catalog fields', 'caught', wasteSet('type', { default: true }), /catalog accessories/],
  ['an accessory with the article number of another row', 'caught', wasteSet('type', { default: true, given: 'WS-500' }), /catalog accessories/],
  ['an accessory selected that the row does not offer', 'caught', wasteSet('type', { default: true, article: null }), /the row offers each accessory selected/],
  ['article change repinned but the copied field left stale', 'caught', (f) => {
    editDoc(f, 'example.org/sanitary/wall-basin-catalog', (d) => { d.rows.B600.articleNumber = 'WB-600-451'; d.version = '2026.1.1'; }); }],
  ['label edited in the embedded definition, no repin', 'caught', (f) => {
    const n = docNode(f, 'example.org/sanitary/wall-basin'); const d = getDoc(n); d.inputs.width.label.en = 'Overall width';
    n.attributes[P + 'definition'] = jcs(d); }],
  ['label change repinned, inputsHash refreshed, sourceHash untouched', 'ignored', (f) => {
    editDoc(f, 'example.org/sanitary/wall-basin', (d) => { d.inputs.width.label.en = 'Overall width'; }); restamp(f); }],
  ['lookup cell edited in the embedded package, no repin', 'caught', (f) => {
    const n = docNode(f, 'example.org/pipe/copper-elbow-dims'); const d = getDoc(n); d.rows.dn25.od.q = '29';
    n.attributes[P + 'definition'] = jcs(d); }],
  ['lookup cell change repinned through the definition, sourceHash untouched', 'caught', (f) => {
    editDoc(f, 'example.org/pipe/copper-elbow-dims', (d) => { d.rows.dn25.od.q = '29'; d.version = '1.0.1'; }); restamp(f); }],
  ['bogus digest in dependencies.packages', 'caught', (f) => {
    for (const n of f.data) { const r = n.attributes?.[P + 'derived']; if (r?.dependencies) r.dependencies.packages.dims = 'sha256-' + '0'.repeat(64); } }],
  ['lookup package removed from the file', 'caught', (f) => {
    const n = docNode(f, 'example.org/pipe/copper-elbow-dims'); f.data.splice(f.data.indexOf(n), 1); }],
  ['every outputDigest.Body entry removed, Body edges kept', 'caught', (f) => {
    for (const n of f.data) delete n.attributes?.[P + 'derived']?.outputDigest?.Body; }],
  ['project child definition:<digest> renamed to zeros', 'caught', (f) => {
    const p = f.data.find((n) => n.attributes?.['bsi::ifc::class']?.code === 'IfcProject');
    const k = Object.keys(p.children).find((x) => x.startsWith('definition:'));
    p.children['definition:' + '0'.repeat(64)] = p.children[k]; delete p.children[k]; }],
  ['classification invented on the unclassified elbow type', 'caught', (f) => {
    elbowType(f).attributes[P + 'classification'] = typeRow(f, 'B600').attributes[P + 'classification']; }],
  ['manufacturer set to null in the basin definition and on its type nodes, repinned', 'caught', (f) => {
    editBasin(f, (d) => { d.manufacturer = null; });
    for (const n of f.data) if (n.attributes?.[P + 'catalog']?.manufacturer === 'Example Sanitary Ltd') n.attributes[P + 'catalog'].manufacturer = null; }],
  ['classification removed from the B600 type', 'caught', (f) => { delete typeRow(f, 'B600').attributes[P + 'classification']; }],
  ...[['handedness', 'handedness'], ['left', 'left'], ['edge', 'left', ' through a datum']].flatMap(([by, reads, how = '']) => [
    [`a property that reads ${reads}${how} on each occurrence`, 'ignored', sided('occurrence', by)],
    [`a property that reads ${reads}${how} on the type nodes`, 'caught', sided('type', by), new RegExp(`Side of type node \\S+ reads ${reads}, so it belongs on the occurrence`)],
    [`a property that reads ${reads}${how} on the type nodes and on each occurrence`, 'caught', sided('both', by), new RegExp(`Side of type node \\S+ reads ${reads}`)],
    [`a property that reads ${reads}${how} on no node`, 'caught', sided('none', by), /property org\.example::prop::Side/],
  ]),
  ['property column value changed on the B600 type', 'caught', (f) => { typeRow(f, 'B600').attributes['bsi::ifc::prop::Description'] = 'other'; }],
  ['package width cell differs from the type value, mustMatchRow true', 'caught', (f) => {
    editDoc(f, 'example.org/sanitary/wall-basin-catalog', (d) => { d.rows.B600.width.q = '610'; d.version = '2026.1.1'; }); }],
  ['package width cell differs from the type value, mustMatchRow false, and another row has it', 'caught', (f) => {
    editBasin(f, (d) => { d.tables.sizes.mustMatchRow = false; });
    editDoc(f, 'example.org/sanitary/wall-basin-catalog', (d) => { d.rows.B601 = structuredClone(d.rows.B600); d.rows.B600.width.q = '610'; d.version = '2026.1.1'; }); }, /are not those of another row than B600: width/],
  ['package width cell differs from the type value, mustMatchRow false, and no row has it', 'caught', (f) => {
    editBasin(f, (d) => { d.tables.sizes.mustMatchRow = false; });
    editDoc(f, 'example.org/sanitary/wall-basin-catalog', (d) => { d.rows.B600.width.q = '610'; d.version = '2026.1.1'; }); }],
  ['bake profile without Clearance while envelopes stay baked', 'caught', (f) => {
    f.data.find((n) => n.attributes?.[P + 'bakeProfile']).attributes[P + 'bakeProfile'] = { representations: ['Body'] }; }, /bakeProfileDigest \S+: baked under/],
  ['a record without its bakeProfileDigest', 'caught', (f) => {
    delete node(f, occurrence(f, 'Basin_1')).attributes[P + 'derived'].bakeProfileDigest; }, /recordShape at \/bakeProfileDigest/],
  ['a port size changed in a record, its digest left as it was', 'caught', (f) => {
    node(f, occurrence(f, 'Basin_1')).attributes[P + 'derived'].ports.waste.size = 0.04; }, /portDigest at \/portsDigest/],
  ['a port system outside its set in a record, its digest refreshed', 'caught', (f) => {
    const r = node(f, occurrence(f, 'Basin_1')).attributes[P + 'derived']; r.ports.waste.system = ''; r.portsDigest = digestOf(portsPreimage(r.ports)); }, /portShape at \/ports\/waste\/system/],
  ['a record with ports and no portsDigest, as 0.4.0 wrote it', 'caught', (f) => {
    delete node(f, occurrence(f, 'Basin_1')).attributes[P + 'derived'].portsDigest; }, /portDigest at \/portsDigest/],
  ['a record without its sourceHash', 'caught', (f) => {
    delete node(f, occurrence(f, 'Basin_1')).attributes[P + 'derived'].sourceHash; }, /recordShape at \/sourceHash/],
  ['a record whose dependencies lack the packages, with a port fault beside it', 'caught', (f) => {
    const r = node(f, occurrence(f, 'Basin_1')).attributes[P + 'derived']; delete r.dependencies.packages; r.ports.waste.size = 0.04; }, /recordShape at \/dependencies/],
  ['derived record removed from Basin_2, baked children kept', 'caught', (f) => { delete node(f, occurrence(f, 'Basin_2')).attributes[P + 'derived']; }],
  ['every derived record removed', 'caught', (f) => { for (const n of f.data) delete n.attributes?.[P + 'derived']; }],
  ['baked node that no record lists added to the file: a note, not a failure', 'ignored', (f) => {
    const mesh = structuredClone(f.data.find((n) => n.attributes?.[P + 'baked']).attributes['usd::usdgeom::mesh']); mesh.points[0][0] += 1;
    f.data.push(bakedNode({ 'usd::usdgeom::mesh': mesh }, {}).node); }, /^note: baked node .* is listed by no derived record$/],
  ['Basin_3 as a failed first evaluation: no record, no baked children', 'ignored', (f) => {
    const b3 = node(f, occurrence(f, 'Basin_3')); delete b3.attributes[P + 'derived']; delete b3.children;
    const kept = new Set(f.data.flatMap((n) => (n.attributes?.[P + 'derived'] ? Object.values(n.children || {}) : [])));
    f.data = f.data.filter((n) => !n.attributes?.[P + 'baked'] || kept.has(n.path)); }],
  ['bake profile removed from the project node', 'caught', (f) => {
    for (const n of f.data) delete n.attributes?.[P + 'bakeProfile']; }],
  ['project node removed', 'caught', (f) => { f.data = f.data.filter((n) => n.attributes?.['bsi::ifc::class']?.code !== 'IfcProject'); }],
  ['embedded definition replaced by text that is not JSON', 'caught', (f) => {
    docNode(f, 'example.org/sanitary/wall-basin').attributes[P + 'definition'] = '{not json'; }],
  ['data list missing', 'caught', (f) => { delete f.data; }],
  ['an occurrence carrying its own row is not exempt: record removed', 'caught', (f) => {
    const n = node(f, occurrence(f, 'Basin_2')); n.attributes[P + 'row'] = 'B600'; delete n.attributes[P + 'derived']; }],
  ['B500 occurrences removed: the type node is still a type node', 'ignored', (f) => { dropRowOccurrences(f, 'B500'); }],
  ['B500 occurrences removed and its classification removed', 'caught', (f) => {
    dropRowOccurrences(f, 'B500'); delete typeRow(f, 'B500').attributes[P + 'classification']; }],
  ['TypeName B700 on the B600 type node', 'caught', (f) => { typeRow(f, 'B600').attributes['bsi::ifc::prop::TypeName'] = 'B700'; }],
  ['a catalog field outside the list (certifiedBy)', 'caught', (f) => { typeRow(f, 'B600').attributes[P + 'catalog'].certifiedBy = 'x'; }],
  ['an unknown ifcx-param key (ifcxparam::verified)', 'caught', (f) => { typeRow(f, 'B600').attributes[P + 'verified'] = true; }],
  ['an unknown member in a derived record (signedBy)', 'caught', (f) => { node(f, occurrence(f, 'Basin_1')).attributes[P + 'derived'].signedBy = 'x'; }],
  ['an unpinned node whose record has inputsHash and no cuts passes as no plain host', 'caught', (f) => {
    const occ = node(f, occurrence(f, 'Basin_1')); const p = '11111111-2222-4333-8444-555555555555';
    f.data.push({ path: p, children: { Body: occ.children.Body }, attributes: { 'bsi::ifc::class': { code: 'IfcSanitaryTerminal', uri: 'x' },
      [P + 'derived']: { inputsHash: 'sha256-00', sourceHash: 'sha256-' + sha(jcs({ v: 'ifcx-param-source/1' })).slice(7),
        outputDigest: { Body: occ.attributes[P + 'derived'].outputDigest.Body }, evaluator: 'x' } } }); }],
  ['a definition uri that is not https, repinned', 'caught', (f) => {
    editBasin(f, (d) => { d.uri = 'javascript:alert(1)'; });
    for (const r of ['B500', 'B600']) typeRow(f, r).attributes[P + 'catalog'].uri = 'javascript:alert(1)'; }],
  ['a version that is not semantic versioning, repinned', 'caught', (f) => {
    editBasin(f, (d) => { d.version = '../x'; }); }],
  ['ifc.occurrence sets GlobalId and an enumeration value carries STEP syntax, repinned', 'caught', (f) => {
    editBasin(f, (d) => { d.ifc.occurrence = { GlobalId: { op: 'lit', args: ['37dHyDXJ5Q0wnRjmzEAHHu'] } }; }); }],
  ['an enumeration value with STEP syntax in ifc.type, repinned', 'caught', (f) => {
    editBasin(f, (d) => { d.ifc.type.PredefinedType = { op: 'lit', args: ['WASHHANDBASIN.,#999,.X'] }; }); }],
  ['transform and visibility on the material node a baked Body inherits', 'caught', (f) => {
    const m = node(f, f.data.find((n) => n.attributes?.[P + 'baked'] && n.inherits?.material).inherits.material);
    m.attributes['usd::xformop'] = { transform: [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [100, 0, 0, 1]] }; }],
  ['a baked mesh with out-of-range, negative and fractional indices, rebaked', 'caught', (f) => {
    editMesh(f, (mesh) => { mesh.faceVertexIndices.splice(-3, 3, 4294967295, -1, 0.5); }); }],
  ['a baked mesh with a two-coordinate point, rebaked', 'caught', (f) => { editMesh(f, (mesh) => { mesh.points[0] = [1, 2]; }); }],
  ['a value key for an undeclared input and one for a foreign definition, restamped', 'caught', (f) => {
    const a = typeRow(f, 'B600').attributes; a[P + 'value::org.example::sanitary.wall-basin::notDeclared'] = 'x'; a[P + 'value::com.evil::x::y'] = 1;
    restamp(f); }],
  ['a pinned record with baseKnown and no cuts', 'caught', (f) => { node(f, occurrence(f, 'Basin_1')).attributes[P + 'derived'].baseKnown = true; }],
  ['B600 width 600 mm outside a width range narrowed to 550 mm, default kept inside at 500 mm, repinned and restamped', 'caught', (f) => {
    editBasin(f, (d) => { d.inputs.width.range[1].q = '550'; d.inputs.width.default.q = '500'; }); }, /pass the range check/],
  ['ifc PredefinedType on the B600 type differs from the evaluated ifc.type', 'caught', (f) => {
    typeRow(f, 'B600').attributes[P + 'ifc'].type.PredefinedType = 'PEDESTAL'; }],
  ['a null ifc key on Basin_1, which declares no ifc.occurrence, is not absence', 'caught', (f) => { node(f, occurrence(f, 'Basin_1')).attributes[P + 'ifc'] = null; }],
  ['an error check width < 600 mm that the B600 occurrence fails, repinned and restamped', 'caught', (f) => {
    editBasin(f, (d) => { d.checks = { ...d.checks, narrow: { expr: narrowExpr, severity: 'error', message: { en: 'too wide' } } }; }); }, /error checks of .* allow geometry/],
  ['a warning check width < 600 mm that the B600 occurrence fails, repinned and restamped', 'ignored', (f) => {
    editBasin(f, (d) => { d.checks = { ...d.checks, narrow: { expr: narrowExpr, severity: 'warning', message: { en: 'wide' } } }; }); }],
  ['manufacturer and uri removed from the basin definition and from both type nodes, repinned', 'caught', (f) => {
    editBasin(f, (d) => { delete d.manufacturer; delete d.uri; });
    for (const r of ['B500', 'B600']) { const c = typeRow(f, r).attributes[P + 'catalog']; delete c.manufacturer; delete c.uri; } }, /catalog manufacturer and uri/],
  ['ifc key removed from the elbow type', 'caught', (f) => { delete elbowType(f).attributes[P + 'ifc']; }],
  ['the B600 type ifc key copied onto Basin_1, which declares no ifc.occurrence', 'caught', (f) => {
    node(f, occurrence(f, 'Basin_1')).attributes[P + 'ifc'] = structuredClone(typeRow(f, 'B600').attributes[P + 'ifc']); }],
].map(([name, want, edit, note]) => [name, want, edit, note, original]).concat([
  ...['hidden', 'deep', 'drawn', 'shared'].map((kind) => [
    `casement: unrecorded window with a generated child, ${kind}`, 'caught', (f) => failedWindow(f, kind), /generated child .* without a derived record/,
  ]),
  ['casement: unrecorded window with no generated children', 'ignored', (f) => failedWindow(f, 'empty')],
  ['casement: a refused definition whose placements form a cycle', 'caught', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => d.representations[0].ops.push(
      { id: 'pa', op: 'place', of: ['pb'] }, { id: 'pb', op: 'place', of: ['pa'] }, { id: 'pc', op: 'place', of: ['pa'] }));
  }, /^FAIL load rules of example\.org\/windows\/casement/],
  ['casement: unrecorded shared use with a cap', 'caught', (f) => {
    nestedFlight(f, 'valid');
    const h = node(f, windowOcc(f).children['handle:sash1']);
    const cap = node(f, h.children.cap);
    cap.attributes[P + 'ifc'].occurrence.Tag = 'BOGUS';
    cap.children.Body = h.children.Body;
    delete h.attributes[P + 'derived']; delete h.children.Body;
  }, /generated child cap .* without a derived record/],
  ['casement: generated child key with / and .., restamped', 'caught', (f) => {
    const w = windowOcc(f); const key = 'sash1/../x'; const old = w.children['handle:sash1']; const p = uuidv5(ID_NS, [w.path, 'handle', key].join('/'));
    delete w.children['handle:sash1']; w.children['handle:' + key] = p; node(f, old).path = p;
    const u = w.attributes[P + 'derived'].dependencies.uses; u['handle:' + key] = u['handle:sash1']; delete u['handle:sash1']; restamp(f, { source: true }); }],
  ['casement: a third handle the two-sash window does not produce, restamped', 'caught', (f) => {
    const w = windowOcc(f); const src = node(f, w.children['handle:sash1']); const p = uuidv5(ID_NS, [w.path, 'handle', 'sash3'].join('/'));
    f.data.push({ ...structuredClone(src), path: p }); w.children['handle:sash3'] = p;
    w.attributes[P + 'derived'].dependencies.uses['handle:sash3'] = src.attributes[P + 'ref'].digest; restamp(f, { source: true }); }],
  ['casement: a handle pinned to the window definition, restamped', 'caught', (f) => {
    const w = windowOcc(f); const t = node(f, w.inherits.windowType); const h = node(f, w.children['handle:sash1']);
    h.attributes[P + 'ref'] = { ...t.attributes[P + 'ref'] }; h.attributes[P + 'derived'].dependencies.definition = t.attributes[P + 'ref'].digest;
    w.attributes[P + 'derived'].dependencies.uses['handle:sash1'] = t.attributes[P + 'ref'].digest; restamp(f, { source: true }); }],
  ['casement: changed wall width leaves the window context stale', 'caught', (f) => {
    plainHost(f).attributes['bsi::ifc::prop::Width'] = 0.45;
  }, /stale context/],
  ['casement: an added opening is absent from the stamp', 'caught', (f) => {
    plainHost(f).children.Second = 'another';
    f.data.push({ path: 'another', children: { Void: windowOcc(f).children.Void }, attributes: {} });
  }, /cut pending/],
  ['casement: an opening without a result or a failed marker', 'ignored', (f) => {
    plainHost(f).children.Second = 'another';
    f.data.push({ path: 'another', inherits: { ...windowOcc(f).inherits }, attributes: {} });
  }, /^warning: .* may lack an opening: another has/],
  ['casement: first opening on an unstamped wall', 'caught', (f) => {
    delete plainHost(f).attributes[P + 'derived'];
  }, /cut pending/],
  // The generated handle gets a stored void, so it is an opening, and two other nodes name it.
  ...[['a', 'b'], ['b', 'a']].map((order) => [`casement: outside hosts ${order} of a generated opening, the first by path named`, 'caught', (f) => {
    const path = windowOcc(f).children['handle:sash1'];
    node(f, path).children.Void = f.data.find((n) => n.attributes?.[P + 'baked']).path;
    f.data.push(...order.map((host) => ({ path: `${host}-host`, children: { Vent: path } })));
  }, /outside host a-host of generated opening/]),
  ['casement: an opening without a placement uses identity', 'ignored', (f) => {
    const r = plainHost(f).attributes[P + 'derived'];
    delete windowOcc(f).attributes['usd::xformop'];
    r.cuts[0].transform = [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]];
    r.sourceHash = digestOf({ v: 'ifcx-param-source/1', base: { BodyBase: r.outputDigest.BodyBase }, cuts: r.cuts });
  }],
  ['casement: a plain host cut that names no opening, sourceHash refreshed', 'caught', (f) => {
    const r = plainHost(f).attributes[P + 'derived']; r.cuts.push({ child: 'missing', void: 'Void' });
    r.sourceHash = digestOf({ v: 'ifcx-param-source/1', base: { BodyBase: r.outputDigest.BodyBase }, cuts: r.cuts }); }, /resolves to an opening/],
  ['casement: a window occurrence with baseKnown and a cut that names no opening, restamped', 'caught', (f) => {
    const r = windowOcc(f).attributes[P + 'derived']; r.baseKnown = false; r.cuts = [{ child: 'missing', void: 'Void', digest: 'sha256-' + '0'.repeat(64), transform: [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]] }];
    restamp(f, { source: true }); }, /resolves to an opening/],
  ['casement: the element of a cut host with more vertices than an instance may have', 'caught', (f) => {
    nestedFlight(f, 'valid');
    const r = windowOcc(f).attributes[P + 'derived']; r.baseKnown = true; r.cuts = [];
    const tread = node(f, node(f, windowOcc(f).children.flight).children.tread);
    const [, body] = Object.entries(tread.children).find(([k]) => k.startsWith('Body'));
    node(f, body).attributes['usd::usdgeom::mesh'].points = Array(1000001).fill([0, 0, 0]);
  }, /^FAIL limitOutput vertices on /],
  ['casement: a window occurrence with baseKnown true and no BodyBase edge, restamped', 'caught', (f) => {
    const r = windowOcc(f).attributes[P + 'derived']; r.baseKnown = true; r.cuts = []; restamp(f, { source: true }); }, /BodyBase/],
  ...[['valid'], ['tag', /ifc attributes of element tread/], ['digest', /outputDigest.flight.*tread/],
    ['reserved', /name of a derived child/], ['material', /inherits the material/], ['site', /dependencies.uses/], ['hidden', /generated children of/], ['missing', /generated children of/]]
    .map(([fault, note]) => [`casement: nested flight ${fault}`, note ? 'caught' : 'ignored', (f) => nestedFlight(f, fault), note]),
  ...[false, true].map((wrong) => [`casement: flight tag and baked child, wrong digest: ${wrong}`, wrong ? 'caught' : 'ignored', (f) => {
    const w = windowOcc(f); const path = uuidv5(ID_NS, w.path + '/flight');
    editDoc(f, 'example.org/windows/casement', (d) => {
      const ops = d.representations[0].ops;
      const block = ops.find((o) => o.op === 'block');
      ops.push({ id: 'flight', op: 'element', class: 'IfcStairFlight', ifc: { Tag: { op: 'lit', args: ['F'] } },
        representations: [{ identifier: 'Body', ops: [{ ...block, id: 'step' }] }] });
    });
    const body = w.children['Body.frameMaterial'];
    f.data.push({ path, children: { Body: body }, attributes: { 'bsi::ifc::class': { code: 'IfcStairFlight', uri: 'x' },
      'usd::xformop': { transform: IDENTITY }, [P + 'ifc']: { occurrence: { Tag: 'F' } } } });
    w.children.flight = path;
    w.attributes[P + 'derived'].outputDigest['flight/Body'] = wrong ? 'sha256-' + '0'.repeat(64) : node(f, body).attributes[P + 'baked'].outputDigest;
    restamp(f, { source: true }); }, wrong ? /outputDigest.flight/ : undefined]),
  ['casement: an unconditional element child, which has no pin, repinned and restamped', 'ignored', (f) => {
    const w = windowOcc(f); const p = uuidv5(ID_NS, [w.path, 'e'].join('/'));
    editDoc(f, 'example.org/windows/casement', (d) => { d.representations[0].ops.push({ id: 'e', op: 'element', class: 'IfcMember' }); });
    f.data.push({ path: p, attributes: { 'bsi::ifc::class': { code: 'IfcMember', uri: 'x' }, 'usd::xformop': { transform: IDENTITY } } }); w.children.e = p; restamp(f, { source: true }); }],
  ['casement: nested flight with origin [1, 2, 3] and no stored usd::xformop', 'caught', (f) => {
    nestedFlight(f, 'valid');
    editDoc(f, 'example.org/windows/casement', (d) => {
      const fl = d.representations[0].ops.find((o) => o.id === 'flight');
      fl.at = { origin: { op: 'list', args: [{ op: 'lit', args: [1, { m: 1 }] }, { op: 'lit', args: [2, { m: 1 }] }, { op: 'lit', args: [3, { m: 1 }] }] } };
    });
    delete node(f, windowOcc(f).children.flight).attributes['usd::xformop'];
    restamp(f, { source: true }); }, /element flight of .* placement matches its op/],
  ...[62, 63].map((n) => [`casement: ${n} identity frames around sash group (handles at ${n + 2} frames)`, n === 63 ? 'caught' : 'ignored', (f) => {
    const zero = { op: 'list', args: [{ op: 'lit', args: [0, { m: 1 }] }, { op: 'lit', args: [0, { m: 1 }] }, { op: 'lit', args: [0, { m: 1 }] }] };
    editDoc(f, 'example.org/windows/casement', (d) => {
      const ops = d.representations[0].ops; const idx = ops.findIndex((o) => o.id === 'sash');
      let wrapped = ops[idx];
      for (let k = 0; k < n; k++) wrapped = { id: `pad${k}`, op: 'group', at: { origin: zero }, ops: [wrapped] };
      ops[idx] = wrapped;
    });
    restamp(f, { source: true }); }, n === 63 ? /limitFrames/ : undefined]),
  ...[
    ['1900 lines in 63 frames per handle (239400 total)', 1900, false, 'ignored'],
    ['2000 lines in 63 frames per handle (252000 total)', 2000, false, 'caught', /limitFrames/],
    ['2000 lines in 63 frames per handle, handles before window', 2000, true, 'caught', /limitFrames/],
  ].map(([label, count, handlesFirst, want, note]) => [`casement: shared handle FootPrint budget (${label})`, want, (f) => {
    const zero2 = { op: 'list', args: [{ op: 'lit', args: [0, { m: 1 }] }, { op: 'lit', args: [0, { m: 1 }] }] };
    const line = {
      id: 'seg', op: 'line', class: 'cut', style: 'mark',
      from: zero2, to: { op: 'list', args: [{ op: 'lit', args: [0.01, { m: 1 }] }, { op: 'lit', args: [0, { m: 1 }] }] },
    };
    let wrapped = { id: 'rep', op: 'repeat', index: 'k', count: { op: 'lit', args: [count] }, max: count, body: line };
    for (let k = 0; k < 63; k++) wrapped = { id: `f${k}`, op: 'group', at: { origin: zero2 }, ops: [wrapped] };
    editDoc(f, 'example.org/hardware/lever-handle', (d) => {
      d.language = 'ifcx-param/1.1';
      d.representations.push({ identifier: 'FootPrint', targetView: 'PLAN_VIEW', ops: [wrapped] });
    });
    const hnode = docNode(f, 'example.org/hardware/lever-handle');
    const hdigest = sha(hnode.attributes[P + 'definition']);
    const hdoc = getDoc(hnode);
    typeRow(f, 'W15H12').attributes[CASEMENT_SLOT].digest = hdigest;
    const bakedCurves = drawCurves(hdoc.representations, { evWith: evaluator(hdoc, {}, {}, {}).evWith, allow: ['Body', 'FootPrint'] });
    const curveKey = 'FootPrint@PLAN_VIEW.mark.cut';
    const { node: cnode, outputDigest } = bakedNode({ 'usd::usdgeom::basiscurves': bakedCurves[curveKey] }, {});
    f.data.push(cnode);
    f.schemas['usd::usdgeom::basiscurves'] = {
      value: {
        dataType: 'Object',
        objectRestrictions: {
          values: {
            curveVertexCounts: { dataType: 'Array', arrayRestrictions: { value: { dataType: 'Integer' } } },
            points: { dataType: 'Array', arrayRestrictions: { value: { dataType: 'Array', arrayRestrictions: { value: { dataType: 'Real' } } } } },
            type: { dataType: 'String' },
            wrap: { dataType: 'String' },
          },
        },
      },
    };
    f.data.find((n) => n.attributes?.[P + 'bakeProfile']).attributes[P + 'bakeProfile'] = { representations: ['Body', 'FootPrint'] };
    const w = windowOcc(f);
    w.attributes[P + 'derived'].dependencies.uses = { 'handle:sash1': hdigest, 'handle:sash2': hdigest };
    for (const hname of ['handle:sash1', 'handle:sash2']) {
      const h = node(f, w.children[hname]);
      h.children[curveKey] = cnode.path;
      h.attributes[P + 'derived'].language = 'ifcx-param/1.1';
      h.attributes[P + 'derived'].outputDigest[curveKey] = outputDigest;
    }
    if (handlesFirst) {
      const hpaths = new Set([w.children['handle:sash1'], w.children['handle:sash2']]);
      f.data = [...f.data.filter((n) => hpaths.has(n.path)), ...f.data.filter((n) => !hpaths.has(n.path))];
    }
    restamp(f, { source: true });
  }, note]),
  ...['= "x"', undefined].map((key) => [`casement: handles placed from ${key ? 'a second' : 'a keyless'} repeat, repinned and restamped`, 'ignored', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => {
      const sash = d.representations[0].ops.find((o) => o.id === 'sash'); const i = sash.body.ops.findIndex((o) => o.id === 'hardware');
      sash.body.ops[i] = { id: 'again', op: 'repeat', index: 'z', count: { op: 'lit', args: [1] }, max: 1, ...(key && { key: { op: 'lit', args: ['x'] } }), body: sash.body.ops[i] };
    });
    restamp(f, { source: true });
  }]),
  ['casement: handles from an unselected switch case, repinned and restamped', 'caught', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => {
      const sash = d.representations[0].ops.find((o) => o.id === 'sash');
      delete sash.body.ops.find((o) => o.id === 'hardware').cases.left;
    });
    restamp(f, { source: true });
  }, /generated children of .* are the ones the definition produces/],
  ['casement: a repeat whose key repeats, with one stored child, repinned and restamped', 'caught', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => { d.representations[0].ops.find((o) => o.id === 'sash').key = { op: 'lit', args: ['sash1'] }; });
    dropHandles(f, 'handle:sash2'); restamp(f, { source: true }); }, /duplicateKey: repeat key sash1/],
  ['casement: a repeat whose key repeats without clashing children, repinned and restamped', 'caught', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => {
      const sash = d.representations[0].ops.find((o) => o.id === 'sash');
      sash.key = { op: 'lit', args: ['sash1'] };
      sash.body.ops.find((o) => o.id === 'hardware').when = { op: '<', args: [{ op: 'ref', args: ['i'] }, { op: 'lit', args: [1] }] };
    });
    dropHandles(f, 'handle:sash2'); restamp(f, { source: true }); }, /duplicateKey: repeat key sash1/],
  ['casement: left hardware placement replaced by its right-hand mirror, repinned and restamped', 'caught', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => {
      const hardware = d.representations[0].ops.find((o) => o.id === 'sash').body.ops.find((o) => o.id === 'hardware');
      hardware.cases.left = structuredClone(hardware.cases.right);
    });
    restamp(f, { source: true }); }, /placement matches its use site/],
  ['casement: first stored handle moved by 1 m', 'caught', (f) => {
    node(f, windowOcc(f).children['handle:sash1']).attributes['usd::xformop'].transform[3][0] += 1; }, /placement matches its use site/],
  ['casement: a repeat whose when is false has no children, repinned and restamped', 'ignored', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => { d.representations[0].ops.find((o) => o.id === 'sash').when = { op: 'lit', args: [false] }; });
    dropHandles(f, 'handle:sash1', 'handle:sash2'); restamp(f, { source: true }); }],
  ['casement: the sash repeat inside a second repeat is reported as unchecked, not checked against the inner repeat', 'caught', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => { const ops = d.representations[0].ops; const i = ops.findIndex((o) => o.id === 'sash');
      ops[i] = { id: 'outer', op: 'repeat', index: 'j', count: { op: 'lit', args: [1] }, max: 1, key: { op: 'lit', args: ['o'] }, when: { op: 'lit', args: [false] }, body: ops[i] }; });
    dropHandles(f, 'handle:sash1', 'handle:sash2'); restamp(f, { source: true }); }, /under a nested repeat or a conditional ancestor/],
  ['casement: an unconditional element child whose node is missing, repinned and restamped', 'caught', (f) => {
    const w = windowOcc(f);
    editDoc(f, 'example.org/windows/casement', (d) => { d.representations[0].ops.push({ id: 'e', op: 'element', class: 'IfcMember' }); });
    w.children.e = uuidv5(ID_NS, [w.path, 'e'].join('/')); restamp(f, { source: true }); }, /generated child e of .* resolves to a node/],
  ['casement: a type node edge named after an element under a conditional group, repinned and restamped', 'caught', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => {
      d.representations[0].ops.push({ id: 'g', op: 'group', when: { op: 'lit', args: [true] }, ops: [{ id: 'e', op: 'element', class: 'IfcMember' }] }); });
    const t = typeRow(f, 'W15H12'); t.children = { ...t.children, e: 'missing' }; restamp(f, { source: true }); }, /cannot check generated child e of .* under a nested repeat/],
  ['casement: a null classification on a type node whose definition has none is not absence', 'caught', (f) => { typeRow(f, 'W15H12').attributes[P + 'classification'] = null; }, /classification present exactly/],
  ['casement: the plain host record without cuts', 'caught', (f) => { delete plainHost(f).attributes[P + 'derived'].cuts; }],
  ['casement: a child named through a nested non-shared use (frame~handle:sash1)', 'caught', (f) => {
    const w = windowOcc(f); w.children['frame~handle:sash1'] = uuidv5(ID_NS, [w.path, 'frame', 'handle', 'sash1'].join('/')); }],
  ['casement: a non-shared use of a definition the file does not embed, repinned and restamped', 'caught', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => { d.representations[0].ops.push({ id: 'kit', op: 'use',
      ref: { definition: 'example.org/windows/kit@1.0.0', digest: 'sha256-' + '0'.repeat(64) } }); });
    restamp(f, { source: true }); }],
  ['casement: a non-shared use of a definition whose element sits under a conditional group, repinned and restamped', 'caught', (f) => {
    editDoc(f, 'example.org/hardware/lever-handle', (d) => { d.language = 'ifcx-param/1.1';
      d.representations[0].ops.push({ id: 'g', op: 'group', when: { op: 'lit', args: [true] }, ops: [{ id: 'e', op: 'element', class: 'IfcMember' }] }); });
    const h = docNode(f, 'example.org/hardware/lever-handle');
    editDoc(f, 'example.org/windows/casement', (d) => { d.representations[0].ops.push({ id: 'kit', op: 'use',
      ref: { definition: 'example.org/hardware/lever-handle@1.0.0', digest: sha(h.attributes[P + 'definition']) } }); });
    restamp(f, { source: true }); }, /under the non-shared use kit/],
  ['casement: OverallWidth in the occurrence ifc key differs from the evaluated width', 'caught', (f) => {
    windowOcc(f).attributes[P + 'ifc'].occurrence.OverallWidth = 1.6; }],
  ['casement: an ifc key on the plain host wall', 'caught', (f) => {
    plainHost(f).attributes[P + 'ifc'] = { occurrence: { PredefinedType: 'BOGUS' } }; }],
  ['casement: the window repinned as ifcx-param/1.0, restamped', 'caught', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => { d.language = 'ifcx-param/1.0'; }); restamp(f, { source: true }); }],
  ['casement: a handle record whose language differs from its definition', 'caught', (f) => {
    node(f, windowOcc(f).children['handle:sash1']).attributes[P + 'derived'].language = 'ifcx-param/1.1'; }],
  ['casement: empty ports in a handle record, whose definition declares none', 'caught', (f) => {
    node(f, windowOcc(f).children['handle:sash1']).attributes[P + 'derived'].ports = {}; }],
  ['casement: a portsDigest in a handle record, whose definition declares no ports', 'caught', (f) => {
    node(f, windowOcc(f).children['handle:sash1']).attributes[P + 'derived'].portsDigest = digestOf(portsPreimage({})); }, /portDigest at \/portsDigest/],
  ['casement: outputs in the record of the v1.0 handle', 'caught', (f) => {
    node(f, windowOcc(f).children['handle:sash1']).attributes[P + 'derived'].outputs = {}; }],
  ['casement: cuts and baseKnown in the record of the v1.0 handle', 'caught', (f) => {
    Object.assign(node(f, windowOcc(f).children['handle:sash1']).attributes[P + 'derived'], { cuts: [], baseKnown: false }); }],
  ...[
    ['literals of the candidate\'s inputs', 'ignored', { leverLength: { q: '130', u: 'mm' }, roseDiameter: { q: '5.2', u: 'cm' } }],
    ['a bare number for a length', 'caught', { leverLength: 0.13 }, /\/values\/leverLength valueType/],
    ['a mass for a length', 'caught', { leverLength: { q: '1', u: 'kg' } }, /\/values\/leverLength valueType/],
    ['a length past the largest finite double', 'caught', { leverLength: { q: `2${'0'.repeat(308)}`, u: 'm' } }, /\/values\/leverLength valueType/],
    ['an input the candidate lacks', 'caught', { lever: { q: '130', u: 'mm' } }, /\/values\/lever undeclaredKey/],
    ['a material', 'caught', { material: 'https://example.org/m' }, /\/values\/material valueType/],
  ].map(([what, want, values, note]) => [`casement: a slot default whose values hold ${what}`, want, (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => { unbindHandle(d); d.inputs.handleModel.default.values = values; }); restamp(f, { source: true }); }, note]),
  ...[
    ['sets an input a use of the slot binds', (d) => { d.inputs.handleModel.default.values = { projection: { q: '65', u: 'mm' } }; }, /: \/values\/projection slotBound$/],
    ['sets an input a use in an untaken branch binds, and to a value of another type', (d) => { unbindHandle(d); d.inputs.handleModel.default.values = { leverLength: 1 };
      d.representations[0].ops.push({ id: 'g', op: 'group', when: { op: 'lit', args: [false] }, ops: [{ id: 'spare', op: 'use', slot: 'handleModel', values: { leverLength: { op: 'lit', args: [0.1, { m: 1 }] } } }] }); }, /: \/values\/leverLength slotBound$/],
    ['breaks several rules, reported in the order of the input ids', (d) => { unbindHandle(d); d.inputs.handleModel.default.values = { zeta: 1, projection: { q: '65', u: 'mm' }, leverLength: 1, alpha: 1 }; },
      /: \/values\/alpha undeclaredKey, \/values\/leverLength valueType, \/values\/projection slotBound, \/values\/zeta undeclaredKey$/],
    ['names a candidate of another class, which lacks an input too', (d) => { Object.assign(d.inputs.handleModel.type.slot, { class: 'IfcMember', requires: { inputs: { depth: 'length' } } }); }, /: slotClass$/],
    ['names a candidate without a required input', (d) => { d.inputs.handleModel.type.slot.requires.inputs.depth = 'length'; }, /: slotRequires$/],
    ['names a candidate whose input has another type than required', (d) => { d.inputs.handleModel.type.slot.requires.inputs.projection = 'angle'; }, /: slotRequires$/],
    ['names a candidate without a required port', (d) => { d.inputs.handleModel.type.slot.requires.ports = ['supply']; }, /: slotRequires$/],
  ].map(([what, edit, note]) => [`casement: a slot default that ${what}`, 'caught', (f) => { editDoc(f, 'example.org/windows/casement', edit); restamp(f, { source: true }); }, note]),
  ['casement: the sourceHash of a handle over the node of its default material, not the URI', 'caught', (f) => {
    const h = node(f, windowOcc(f).children['handle:sash1']);
    const values = { projection: 0.065, material: { ref: materialNode(f, 'STEEL') } };
    h.attributes[P + 'derived'].sourceHash = digestOf(sourcePreimage(getDoc(docNode(f, 'example.org/hardware/lever-handle')), { values, context: { handedness: 'normal' }, profile: { representations: ['Body'] } })); }, /^FAIL sourceHash/],
  ['casement: the Body of the handles inherits the node of their default material', 'caught', (f) => { handleKeys(f, {}, materialNode(f, 'STEEL')); }, /or none at a default URI/],
  ['casement: the handles name a material node of another URI than their default, restamped', 'caught', (f) => {
    handleKeys(f, { material: { ref: materialNode(f, 'GLASS') } }); restamp(f, { source: true }); }, /childValue: material/],
  ['casement: the handles hold another length than their use site gives, restamped', 'caught', (f) => { handleKeys(f, { leverLength: 0.13 }); restamp(f, { source: true }); }, /childValue: leverLength/],
  ['casement: a slot default with a length and no slot key gives the handles that length in SI, restamped', 'ignored', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => { unbindHandle(d); d.inputs.handleModel.default.values = { leverLength: { q: '130', u: 'mm' } }; });
    delete typeRow(f, 'W15H12').attributes[CASEMENT_SLOT]; handleKeys(f, { leverLength: 0.13 }); restamp(f, { source: true }); }],
  ['casement: the use binds the material of the handles to the frame\'s, restamped', 'ignored', (f) => {
    editDoc(f, 'example.org/windows/casement', (d) => { JSON.stringify(d, (k, x) => { if (x?.op === 'use') x.values.material = { op: 'ref', args: ['frameMaterial'] }; return x; }); });
    const wood = materialNode(f, 'WOOD'); handleKeys(f, { material: { ref: wood } }, wood); restamp(f, { source: true }); }],
  ['casement: the slot value sets the material of the handles, restamped', 'ignored', (f) => {
    const glass = materialNode(f, 'GLASS'); typeRow(f, 'W15H12').attributes[CASEMENT_SLOT].values = { material: { ref: glass } };
    handleKeys(f, { material: { ref: glass } }, glass); restamp(f, { source: true }); }],
  ...['leverLength', 'roseDiameter'].flatMap((drop) => [
    [`casement: stored slot key on type selects handle 1.0.1 lacking ${drop}`, 'caught', (f) => {
      const h = structuredClone(getDoc(docNode(f, 'example.org/hardware/lever-handle')));
      h.version = '1.0.1'; delete h.inputs[drop];
      h.representations[0].ops = h.representations[0].ops.filter((o) => o.id === 'neck');
      const bytes = jcs(h); const d = sha(bytes); const p = uuidv5(ID_NS, 'definition/' + d);
      f.data.push({ path: p, attributes: { [P + 'definition']: bytes } });
      f.data.find((n) => n.attributes?.['bsi::ifc::class']?.code === 'IfcProject').children['definition:' + d.slice(7)] = p;
      const pin = { definition: `${h.id}@${h.version}`, digest: d };
      typeRow(f, 'W15H12').attributes[CASEMENT_SLOT] = { ...pin, values: {} };
      for (const hname of ['handle:sash1', 'handle:sash2']) {
        const hn = node(f, windowOcc(f).children[hname]);
        hn.attributes[P + 'ref'] = pin;
        hn.attributes[P + 'derived'].dependencies.definition = d;
        delete hn.attributes[`${P}value::org.example::hardware.lever-handle::${drop}`];
      }
      windowOcc(f).attributes[P + 'derived'].dependencies.uses = { 'handle:sash1': d, 'handle:sash2': d };
      restamp(f, { source: true });
    }, /: slotRequires$/],
    [`casement: overridden type slot key selects handle 1.0.1 lacking ${drop}`, 'caught', (f) => {
      const orig = structuredClone(typeRow(f, 'W15H12').attributes[CASEMENT_SLOT]);
      const h = structuredClone(getDoc(docNode(f, 'example.org/hardware/lever-handle')));
      h.version = '1.0.1'; delete h.inputs[drop];
      h.representations[0].ops = h.representations[0].ops.filter((o) => o.id === 'neck');
      const bytes = jcs(h); const d = sha(bytes); const p = uuidv5(ID_NS, 'definition/' + d);
      f.data.push({ path: p, attributes: { [P + 'definition']: bytes } });
      f.data.find((n) => n.attributes?.['bsi::ifc::class']?.code === 'IfcProject').children['definition:' + d.slice(7)] = p;
      typeRow(f, 'W15H12').attributes[CASEMENT_SLOT] = { definition: `${h.id}@${h.version}`, digest: d, values: {} };
      windowOcc(f).attributes[CASEMENT_SLOT] = orig;
      restamp(f, { source: true });
    }, /: slotRequires$/],
  ]),
  ['casement: occurrence slot key overrides to handle 1.0.1 lacking leverLength', 'caught', (f) => {
    const h = structuredClone(getDoc(docNode(f, 'example.org/hardware/lever-handle')));
    h.version = '1.0.1'; delete h.inputs.leverLength;
    h.representations[0].ops = h.representations[0].ops.filter((o) => o.id === 'neck');
    const bytes = jcs(h); const d = sha(bytes); const p = uuidv5(ID_NS, 'definition/' + d);
    f.data.push({ path: p, attributes: { [P + 'definition']: bytes } });
    f.data.find((n) => n.attributes?.['bsi::ifc::class']?.code === 'IfcProject').children['definition:' + d.slice(7)] = p;
    const pin = { definition: `${h.id}@${h.version}`, digest: d };
    windowOcc(f).attributes[CASEMENT_SLOT] = { ...pin, values: {} };
    for (const hname of ['handle:sash1', 'handle:sash2']) {
      const hn = node(f, windowOcc(f).children[hname]);
      hn.attributes[P + 'ref'] = pin;
      hn.attributes[P + 'derived'].dependencies.definition = d;
      delete hn.attributes[`${P}value::org.example::hardware.lever-handle::leverLength`];
    }
    windowOcc(f).attributes[P + 'derived'].dependencies.uses = { 'handle:sash1': d, 'handle:sash2': d };
    restamp(f, { source: true });
  }, /: slotRequires$/],
  ['casement: stored slot key on type sets bound leverLength (300 mm)', 'caught', (f) => {
    typeRow(f, 'W15H12').attributes[CASEMENT_SLOT].values = { leverLength: 0.3 };
    restamp(f, { source: true });
  }, /: \/values\/leverLength slotBound$/],
  ['casement: stored slot key on occurrence sets bound roseDiameter (90 mm)', 'caught', (f) => {
    const slot = structuredClone(typeRow(f, 'W15H12').attributes[CASEMENT_SLOT]);
    slot.values = { roseDiameter: 0.09 };
    windowOcc(f).attributes[CASEMENT_SLOT] = slot;
    restamp(f, { source: true });
  }, /: \/values\/roseDiameter slotBound$/],
  ['casement: unrecorded window whose own slot key sets bound roseDiameter', 'caught', (f) => {
    const [second] = failedWindow(f, 'empty');
    second.attributes[CASEMENT_SLOT] = { ...typeRow(f, 'W15H12').attributes[CASEMENT_SLOT], values: { roseDiameter: 0.09 } };
  }, /: \/values\/roseDiameter slotBound$/],
  ['casement: stored slot key holds a nested slot value that is no pin', 'caught', (f) => {
    editDoc(f, 'example.org/hardware/lever-handle', (d) => { d.inputs.other = { type: { slot: { class: 'IfcMember' } }, optional: true }; });
    typeRow(f, 'W15H12').attributes[CASEMENT_SLOT].digest = sha(docNode(f, 'example.org/hardware/lever-handle').attributes[P + 'definition']);
    typeRow(f, 'W15H12').attributes[CASEMENT_SLOT].values = { other: { definition: 'bad', digest: 'bad' } };
    restamp(f, { source: true });
  }, /: \/values\/other valueType$/],
  ...[['of another class', 'IfcDoor', undefined, /: \/values\/other slotClass$/], ['not embedded', 'IfcDiscreteAccessory', 'sha256-' + '0'.repeat(64), /: \/values\/other is not embedded$/],
    ['that fits', 'IfcDiscreteAccessory', undefined, undefined]].map(([what, cls, digest, note]) => [`casement: unrecorded window with a nested slot value ${what}`, note ? 'caught' : 'ignored', (f) => {
    const [second] = failedWindow(f, 'empty'); const plain = docNode(f, 'example.org/hardware/lever-handle');
    const h = { ...structuredClone(getDoc(plain)), version: '1.1.0' }; h.inputs.other = { type: { slot: { class: cls } }, optional: true };
    const bytes = jcs(h); const d = sha(bytes); const path = uuidv5(ID_NS, 'definition/' + d);
    f.data.push({ path, attributes: { [P + 'definition']: bytes } });
    f.data.find((n) => n.attributes?.['bsi::ifc::class']?.code === 'IfcProject').children['definition:' + d.slice(7)] = path;
    const inner = typeRow(f, 'W15H12').attributes[CASEMENT_SLOT];
    second.attributes[CASEMENT_SLOT] = { definition: `${h.id}@${h.version}`, digest: d, values: { other: { definition: inner.definition, digest: digest ?? inner.digest } } };
  }, note]),
  ...['width', 'noSuchSlot'].map((id) => [`casement: unrecorded window with the slot key ${id}`, 'caught', (f) => {
    const [second] = failedWindow(f, 'empty');
    second.attributes[CASEMENT_SLOT.replace(/::[^:]*$/, '::' + id)] = typeRow(f, 'W15H12').attributes[CASEMENT_SLOT];
  }, /names a declared input of example\.org\/windows\/casement/]),
  ['casement: a handle whose record states no handedness, rehashed', 'caught', (f) => {
    const h = node(f, windowOcc(f).children['handle:sash1']).attributes[P + 'derived']; delete h.context; restamp(f, { source: true });
  }, /^FAIL generated child handle:sash1 handedness matches its use site$/],
  ['casement: stored slot key holds null for an unbound input', 'caught', (f) => {
    typeRow(f, 'W15H12').attributes[CASEMENT_SLOT].values = { material: null };
    restamp(f, { source: true });
  }, /: \/values\/material valueType$/],
  ['casement: the slot value sets the material of the handles, whose Body inherits none, restamped', 'caught', (f) => {
    const glass = materialNode(f, 'GLASS'); typeRow(f, 'W15H12').attributes[CASEMENT_SLOT].values = { material: { ref: glass } };
    handleKeys(f, { material: { ref: glass } }); restamp(f, { source: true }); }, /inherits the material node of its part/],
  ['casement: unchanged', 'ignored', () => {}],
].map(([name, want, edit, note]) => [name, want, edit, note, casement]));

let bad = 0;
for (const [name, want, edit, note, base] of cases) {
  const f = structuredClone(base); edit(f);
  let r;
  try { r = verify(f); } catch (e) { bad++; console.log(`FAIL ${name}: verify crashed: ${e.message}`); continue; }
  const got = r.fails ? 'caught' : 'ignored';
  // A pinned node reported as a failed first evaluation must be one: never a type node.
  const typeReadAsFailed = name.startsWith('B500') && r.lines.some((l) => l.includes('failed first evaluation'));
  const noteMissing = note && !r.lines.some((l) => note.test(l));
  const pass = got === want && !typeReadAsFailed && !noteMissing;
  if (!pass) bad++;
  console.log(`${pass ? 'ok  ' : 'FAIL'} ${name}: expected ${want}, ${r.checks} checks, ${r.fails} failures`);
}

// Evaluator rules, checked directly.
const basin = getDoc(docNode(original, 'example.org/sanitary/wall-basin'));
const handle = JSON.parse(readFileSync(`${EX}/lever-handle.json`, 'utf8'));
const ref = (name) => ({ op: 'ref', args: [name] });
// A host that provides its thickness, and the read of it.
const HOST = { from: 'parent', provides: { thickness: { type: 'length' } } };
const THICKNESS = { op: 'ref', args: ['host', 'thickness'] };
const rose = handle.representations[0].ops.find((o) => o.id === 'rose');
const supply = structuredClone(basin.interface.ports.supply); delete supply.nominalSize;
const source = (f) => lower(JSON.parse(readFileSync(`${EX}/${f}`, 'utf8'))).doc;
const lowered = (doc) => lower({ inputs: {}, ...doc }).doc;
// Whether a document that declares release r loads.
const loads = (r, d) => !throws(() => lowered({ language: `ifcx-param/${r}`, ...d }));
const lit = (v) => ({ op: 'lit', args: [v] });
// The lowered AST of one expression, given as text (or any expression value), with optional enums.
const exprOf = (t, enums) => lowered({ ...(enums && { enums }), derived: { a: { type: 'string', expr: t } } }).derived.a.expr;
const window = JSON.parse(readFileSync(`${EX}/casement-in-wall.ifcx`, 'utf8'));
const isLit = (n, dim) => n.op === 'lit' && (dim ? n.args.length === 2 : n.args.length === 1);
const len = (q) => ({ q, u: 'm' });
const direct = [
  ['both IFC exports omit a failed window and every generated descendant', () =>
    ['deep', 'shared'].every((kind) => {
      const f = structuredClone(casement); const chain = failedWindow(f, kind);
      const left = []; const facts = exportFacts(f, 'IFC4', left); const out = exportIfc(f, 'IFC4');
      return chain.every(({ path }) => out.errors.some((e) => e.at === path) && !out.text.includes(globalId(path))
        && left.some((m) => m.includes(path)) && !facts.has(globalId(path)));
    })],
  ['an element is the host of the opening it generates, and no outside host', () => {
    const f = structuredClone(casement); nestedFlight(f, 'valid');
    const w = windowOcc(f); const tread = node(f, node(f, w.children.flight).children.tread);
    node(f, tread.children.bracket).children.Void = w.children.Void;
    const inside = verify(f).lines;
    f.data.push({ path: 'another-host', children: { Vent: tread.children.bracket } });
    const outside = verify(f).lines;
    return !inside.some((l) => l.includes('outside host')) && outside.some((l) => l.includes('outside host another-host of'));
  }],
  ['a host is warned of an opening that may be pending, and of none that failed', () => [undefined, 'failed'].every((status) => {
    const f = structuredClone(casement); plainHost(f).children.Second = 'another';
    f.data.push({ path: 'another', inherits: { ...windowOcc(f).inherits }, attributes: { ...(status && { [P + 'stale']: { status, reason: 'kernelBoolean' } }) } });
    const r = verify(f); return r.fails === 0 && r.lines.some((l) => l.includes('may lack an opening: another')) === !status; })],
  ['a plain host is warned too, and a failed marker of the type node hides nothing', () => {
    const f = structuredClone(casement); const w = windowOcc(f);
    f.data.push({ path: 'another', inherits: { ...w.inherits }, attributes: {} }, { path: 'plain-host', children: { Vent: 'another' } });
    const warned = () => verify(f).lines.filter((l) => l.startsWith('warning: plain-host may lack an opening: another')).length;
    const before = warned(); node(f, w.inherits.windowType).attributes[P + 'stale'] = { status: 'failed', reason: 'kernelBoolean' };
    return before === 1 && warned() === 1; }],
  // The wall of the window becomes an occurrence without a record, as after a cut that failed or is pending: one of 1.0, which is
  // never cut, gives its thickness in a property, and one of 1.1 in an output.
  ...['1.0', '1.1'].map((release) => [`an opening keeps its result in a wall of ${release} whose cut has none, and what it read is compared`, () => {
    const check = ({ width = 0.3, second = false, marker = false, edit = () => {} }) => {
      const f = structuredClone(casement); const wall = plainHost(f);
      if (second) f.data.push({ ...structuredClone(wall), path: 'second-wall' });
      unfinishedWall(f, wall, release, width, edit);
      if (marker) wall.attributes[P + 'stale'] = { status: 'failed', reason: 'kernelBoolean' };
      return verify(f);
    };
    const waits = (r) => r.lines.filter((l) => l.startsWith('warning: ') && l.endsWith(' has no result, 1 opening is not cut from it')).length === 1;
    const stale = (r) => r.fails > 0 && r.lines.some((l) => l.startsWith('FAIL stale context of'));
    const passes = (o) => { const r = check(o); return r.fails === 0 && waits(r); };
    const wrong = check({ width: 0.45 }); const both = check({ width: 0.45, second: true });
    const unread = check({ edit: (d) => { d.derived = { broken: { type: 'length', expr: { op: 'notRead', args: [] } } }; d[release === '1.0' ? 'properties' : 'interface'] = JSON.parse(JSON.stringify(d[release === '1.0' ? 'properties' : 'interface']).replace('"w"', '"broken"')); } });
    const failed = check({ edit: (d) => { d.checks = { no: { expr: { op: 'lit', args: [false] }, severity: 'error', message: { en: 'no' } } }; } });
    return passes({}) && passes({ marker: true }) && passes({ second: true }) && stale(wrong) && waits(wrong)
      && both.lines.some((l) => l.startsWith('FAIL ambiguous host of')) && stale(failed)
      && !stale(unread) && unread.lines.filter((l) => l.includes('cannot be worked out here')).length === 1;
  }]),
  // Each wall has the thickness that the window recorded stored on it, but gives nothing since its own evaluation fails.
  ...Object.entries({
    'a check that fails': (d) => { d.checks = { no: { expr: lit(false), severity: 'error', message: { en: 'no' } } }; },
    'a property that divides by zero': (d) => { d.properties = { ...d.properties, 'org.example::prop::Bad': { op: '/', args: [lit(1), lit(0)] } }; },
    'a check that fails, whose definition computes nothing': (d) => { delete d.properties; delete d.interface; d.checks = { no: { expr: lit(false), severity: 'error', message: { en: 'no' } } }; },
  }).flatMap(([what, edit]) => ['1.0', '1.1'].map((release) => [`a wall of ${release} with ${what} gives an opening nothing`, () => {
    const check = (fails, edited = () => {}) => {
      const f = structuredClone(casement); const wall = plainHost(f);
      unfinishedWall(f, wall, release, 0.3, (d) => { edit(d); if (!fails) { delete d.checks; delete d.properties?.['org.example::prop::Bad']; } });
      wall.attributes['bsi::ifc::prop::Width'] = 0.3; edited(f);
      return verify(f);
    };
    // The window of a host that fails is wrong whether or not it recorded the host.
    const unbound = check(true, (f) => { delete windowOcc(f).attributes[P + 'derived'].context; });
    return check(false).fails === 0 && check(true).lines.some((l) => l.startsWith('FAIL stale context of')) && unbound.lines.some((l) => l.startsWith('FAIL stale context: '));
  }])),
  // `verify` reads files that hold everything, so the missing definition is a failure, whatever the window recorded.
  ['a host without a result whose definition is missing or whose ref is malformed fails once, with the reason', () => {
    const failures = (edit, { width = 0.3, second = false } = {}) => {
      const f = structuredClone(casement); const wall = plainHost(f);
      if (second) f.data.unshift({ ...structuredClone(wall), path: 'second-wall' });
      unfinishedWall(f, wall, '1.1', width, () => {}); edit(f, wall);
      return verify(f).lines.filter((l) => l.startsWith('FAIL '));
    };
    const once = (reason, lines) => lines.length === 1 && lines[0].startsWith('FAIL host ') && lines[0].endsWith(` has no result and its ${reason}`);
    const gone = (f, wall) => {
      const project = f.data.find((n) => n.attributes?.[P + 'bakeProfile']); const key = 'definition:' + wall.attributes[P + 'ref'].digest.slice(7);
      const path = project.children[key]; delete project.children[key]; f.data = f.data.filter((n) => n.path !== path);
    };
    const missing = 'definition example.org/test/wall@1.0.0 is not in the file';
    const madeUp = { definition: 'example.org/test/gone@1.0.0', digest: 'sha256-' + '0'.repeat(64) };
    // The window reads nothing of the wall here, which is still the host it is not cut from.
    const unread = (f, wall) => { wall.attributes['bsi::ifc::class'] = { ...wall.attributes['bsi::ifc::class'], code: 'IfcSlab' }; delete windowOcc(f).attributes[P + 'derived'].context; gone(f, wall); };
    return [0.3, 0.45].every((width) => once(missing, failures(gone, { width }))) && once(missing, failures(gone, { second: true }))
      && once('definition example.org/test/other@1.0.0 is not in the file', failures((f, wall) => { wall.attributes[P + 'ref'].definition = 'example.org/test/other@1.0.0'; }))
      && [{}, 'bad', { definition: 'example.org/test/wall@1.0.0' }].every((ref) => once('ifcxparam::ref is malformed', failures((f, wall) => { wall.attributes[P + 'ref'] = ref; })))
      && failures(unread).some((l) => l.endsWith(missing))
      && [madeUp, {}, 'bad'].every((ref) => { const f = structuredClone(casement); const wall = plainHost(f); delete wall.attributes[P + 'derived']; wall.attributes[P + 'ref'] = ref;
        return verify(f).lines.some((l) => l.startsWith(`FAIL host ${wall.path} has no result and its `)); });
  }],
  // An embedded definition with an operator that this tool does not read.
  ...[false, true].map((second) => [`a wall that cannot be worked out${second ? ', the further one of two,' : ''} is a warning with the reason, and the type of its output is compared`, () => {
    const check = (type) => {
      const f = structuredClone(casement); const wall = plainHost(f);
      if (second) f.data.unshift({ ...structuredClone(wall), path: 'second-wall' });
      unfinishedWall(f, wall, '1.1', 0.3, (d) => { d.interface.outputs.thickness = { type, expr: { op: 'notRead', args: [] } }; });
      return verify(f);
    };
    const right = check('length'); const wrong = check('number');
    // The operator breaks a load rule as well, which is the only failure.
    return right.lines.filter((l) => l.startsWith('FAIL ')).every((l) => l.startsWith('FAIL load rules of example.org/test/wall')) && right.lines.filter((l) => l.startsWith('warning: what is read of')).length === 1
      && wrong.lines.some((l) => l.startsWith(second ? 'FAIL ambiguous host of' : 'FAIL stale context of'));
  }]),
  // The wall reads the zone it is in, here two of them, of which the second cannot be worked out.
  ['a wall that reads a host which cannot be worked out is not worked out either', () => {
    const f = structuredClone(casement); const wall = plainHost(f); const zone = { path: 'zone-b', children: {}, attributes: {} };
    unfinishedWall(f, zone, '1.1', 0.3, (d) => { d.id = 'example.org/test/zone'; d.interface.outputs = { depth: { type: 'length', expr: { op: 'notRead', args: [] } } }; });
    unfinishedWall(f, wall, '1.1', 0.3, (d) => { d.context = { zone: { from: 'parent', provides: { depth: { type: 'length', from: { output: 'depth', attribute: 'org.example::prop::Depth' } } } } }; d.derived = { deep: { type: 'length', expr: { op: 'ref', args: ['zone', 'depth'] } } }; d.interface.voids = { v: { id: 'v', op: 'block', x: [lit(0), lit(1)], y: [lit(0), lit(1)], z: [lit(0), lit(1)] } }; });
    zone.children = { Wall: wall.path };
    f.data.push({ path: 'zone-a', children: { Wall: wall.path }, attributes: { 'org.example::prop::Depth': 1 } }, zone);
    const project = f.data.find((n) => n.attributes?.[P + 'bakeProfile']); for (const [k, p] of Object.entries(project.children)) if (p === wall.path) delete project.children[k];
    const { lines } = verify(f);
    return !lines.some((l) => /stale context|ambiguous host/.test(l)) && lines.some((l) => l.startsWith(`warning: what is read of ${wall.path} is not checked`));
  }],
  ['each opening under a node that has two heights is reported', () => {
    const f = structuredClone(casement); const w = windowOcc(f);
    f.data.find((n) => n.attributes?.[P + 'bakeProfile']).attributes[P + 'bakeProfile'].cutHeight = 1;
    const wall = f.data.find((n) => Object.values(n.children ?? {}).includes(w.path));
    f.data.push({ ...structuredClone(w), path: 'second-window' }); wall.children.Second = 'second-window';
    const ambiguous = () => verify(f).lines.filter((l) => l.startsWith('FAIL ambiguous view cut of ')).map((l) => l.slice(27));
    const level = (path, z) => ({ path, children: { Wall: wall.path }, attributes: { 'usd::xformop': { transform: [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, z, 1]] } } });
    const upper = level('upper', 0);
    f.data.push({ path: 'storey', children: { Lower: 'lower', Upper: 'upper' }, attributes: { 'bsi::ifc::class': { code: 'IfcBuildingStorey' } } }, level('lower', 0), upper);
    for (const n of f.data) if (n.attributes?.[P + 'bakeProfile'] && n.children) delete n.children.Wall;
    if (ambiguous().length) return false;
    upper.attributes['usd::xformop'].transform[3][2] = 3;
    return ambiguous().sort().join() === [w.path, 'second-window'].sort().join(); }],
  ['a bracket under two elements is aggregated and its parent mesh is checked against the owning record', () => {
    const f = structuredClone(casement); nestedFlight(f, 'valid');
    const w = windowOcc(f); const tread = node(f, node(f, w.children.flight).children.tread);
    const id = globalId(uuidv5(ID_NS, tread.path + '/#aggregates'));
    const result = exportIfc(f, 'IFC4');
    if (result.errors.length || !result.text.includes(id) || !exportFacts(f, 'IFC4').has(id)) return false;
    const rec = w.attributes[P + 'derived'];
    delete rec.outputDigest['flight/tread/Body'];
    if (!exportIfc(f, 'IFC4').errors.some((e) => e.at === tread.children.Body && e.message.includes('digest'))) return false;
    rec.outputDigest['flight/tread/Body'] = rec.outputDigest['Body.glazingMaterial'];
    const left = []; exportFacts(f, 'IFC4', left);
    return exportIfc(f, 'IFC4').errors.some((e) => e.at === tread.children.Body && e.message.includes('digest'))
      && left.some((why) => why.includes(tread.children.Body) && why.includes('digest')); }],
  ['the handle rose extent evaluates from its canonical references', () => evaluator(handle, {}).ev(rose.x.args[1]) === 0.026],
  ['an unset optional input without a default cannot be read', () => throws(() => evaluator(basin, {}).ev(ref('tapHoleOffset')))],
  ['arithmetic on an unset input is an error', () => throws(() => evaluator(basin, {}).ev({ op: '+', args: [ref('tapHoleOffset'), { op: 'lit', args: [1] }] }))],
  ['isSet is false for an unset input', () => evaluator(basin, {}).ev({ op: 'isSet', args: [ref('tapHoleOffset')] }) === false],
  ['a null value reads the declared default', () => evaluator(basin, { width: null }).ev(ref('width')) === 0.6],
  ['a port without nominalSize evaluates and omits the field', () => !('nominalSize' in evalPort(supply, evaluator(basin, {}).ev))],
  ['a rectangular port loads with a height and writes it in metres', () => {
    const p = lowered({ interface: { ports: { p: { domain: 'DUCT', flow: 'SINK', frame: {}, size: '= 400 mm', height: '= 200 mm' } } } }).interface.ports.p;
    return evalPort({ ...supply, size: p.size, height: p.height }, evaluator(basin, {}).ev).height === 0.2; }],
  ['a port whose frame is empty or has only an origin takes the axes of the object frame', () => {
    const frame = (f) => evalPort(lowered({ interface: { ports: { p: { domain: 'DUCT', flow: 'SINK', frame: f, size: '= 1 m' } } } }).interface.ports.p, evaluator(basin, {}).ev).frame;
    const at = (origin) => jcs({ origin, axis: [0, 0, 1], refDirection: [1, 0, 0] });
    return jcs(frame({})) === at([0, 0, 0]) && jcs(frame({ origin: ['= 1 m', '= 0 m', '= 0 m'] })) === at([1, 0, 0]); }],
  ['a port frame with a rotate, or one that is an expression, is a tool error, so its flex case fails', () => {
    const problems = (frame) => runFlex(lowered({ language: 'ifcx-param/1.3', interface: { ports: { p: { domain: 'DUCT', flow: 'SINK', frame, size: '= 1 m' } } }, flex: [{ values: {}, expect: {} }] }))[0].problems.join();
    const rotate = { axis: [0, 0, 1], angle: '= 90 deg' };
    return problems({}) === '' && [{ rotate }, { origin: ['= 1 m', '= 0 m', '= 0 m'], rotate }, { op: 'lit', args: [1] }].every((f) => /^port p: evaluator does not implement a port frame with (rotate|op)$/.test(problems(f))); }],
  ['a port with a height and no size does not load, on a CABLE port too; a CABLE port may omit both', () => {
    const d = (p) => ({ inputs: {}, interface: { ports: { p: { frame: { origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, 0, 0] }, domain: 'CABLE', flow: 'SINK', ...p } } } });
    return rejects(d({ height: '= 1 m' }), /has a height and no size/) && rejects(d({ domain: 'DUCT', height: '= 1 m' }), /needs size/)
      && !throws(() => lower(d({}))) && !throws(() => lower(d({ height: '= 1 m', size: '= 2 m' }))); }],
  ['a cable port writes its phases, and phases outside 1 to 3 is portPhases', () => {
    const cable = (n) => evalPort({ ...supply, domain: 'CABLE', phases: { op: 'lit', args: [n] } }, evaluator(basin, {}).ev);
    const code = (f) => { try { f(); } catch (e) { return e.code; } };
    return cable(3).phases === 3 && code(() => cable(4)) === 'portPhases' && code(() => cable(0)) === 'portPhases';
  }],
  ['a voltageType is AC, DC or ACDC: a literal outside is a load error, a computed one portVoltageType', () => {
    const p = (voltageType) => ({ interface: { ports: { p: { domain: 'CABLE', flow: 'SINK', frame: {}, voltageType } } } });
    const evaluated = (v) => { try { return evalPort(lowered(p(v)).interface.ports.p, evaluator(basin, {}).ev).voltageType; } catch (e) { return e.code; } };
    return ['AC', 'DC', 'ACDC', '= if(true, "AC", "DC")'].map(evaluated).join() === 'AC,DC,ACDC,AC'
      && ['AC/DC', 'ac', ''].every((v) => rejects(p(v), /is not AC, DC or ACDC/) && evaluated(`= if(true, "${v}", "AC")`) === 'portVoltageType'); }],
  ['an optional port member and a property may be {expr, when}, left out where when is false; a required size may not (item 165)', () => {
    const p = (m, more) => ({ interface: { ports: { p: { domain: 'CABLE', flow: 'SINK', frame: {}, ...m } } }, ...more });
    const given = (when) => evalPort(lowered(p({ phases: { expr: '= 3', when } })).interface.ports.p, evaluator(basin, {}).ev);
    const flexed = (when, properties) => runFlex(lowered(p({}, { properties: { 'x::P': { expr: '= 1 / 0', when } }, flex: [{ values: {}, expect: { properties } }] })))[0].problems.join();
    return given('= true').phases === 3 && !Object.hasOwn(given('= false'), 'phases') && flexed('= false', {}) === ''
      && flexed('= false', { 'x::P': 1 }) === 'property x::P: not written' && flexed('= true', {}).startsWith('expected error none')
      && !throws(() => lowered(p({ size: { expr: '= 1 m', when: '= true' } })))
      && [{ domain: 'PIPE' }, { height: '= 1 m' }].every((m) => rejects(p({ size: { expr: '= 1 m', when: '= true' }, ...m }), /is required, so it has no when/))
      && rejects(p({ phases: { expr: '= 3' } }), /needs when/) && rejects(p({ phases: { when: '= true' } }), /needs expr/)
      && rejects(p({ phases: { expr: '= 3', when: '= true', displayUnit: '1' } }), /displayUnit/) && rejects(p({ frame: { expr: '= 3', when: '= true' } }), /expr/); }],
  ['a port size or height of zero or below is portSize, a literal one when the port is lowered', () => {
    const p = (m) => ({ interface: { ports: { p: { domain: 'DUCT', flow: 'SINK', frame: {}, size: '= 400 mm', height: '= 200 mm', ...m } } } });
    const code = (f) => { try { f(); } catch (e) { return e.code; } };
    const evaluated = (m) => code(() => evalPort(lowered(p(m)).interface.ports.p, evaluator(basin, {}).ev));
    return ['size', 'height'].every((k) => ['= 0 mm', { q: '-1', u: 'mm' }].every((v) => code(() => lowered(p({ [k]: v }))) === 'portSize')
      && evaluated({ [k]: '= 1 mm - 1 mm' }) === 'portSize' && evaluated({ [k]: '= -(1 mm)' }) === 'portSize' && evaluated({ [k]: '= 1 mm' }) === undefined); }],
  ['a port domain, flow or system and a keyKind outside the closed set do not load, and one that only IFC4.3 has does', () => {
    const p = (m) => ({ interface: { ports: { p: { domain: 'DUCT', flow: 'SINK', frame: {}, size: '= 1 m', ...m } } } });
    const repeat = (keyKind) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'repeat', index: 'i', count: 1, max: 1, keyKind, body: { op: 'block', x: ['= 0 m', '= 1 m'], y: ['= 0 m', '= 1 m'], z: ['= 0 m', '= 1 m'] } }] }] });
    return [{ domain: 'WIRELESS' }, { domain: 'duct' }, { flow: 'NOTDEFINED' }, { system: 'USERDEFINED' }, { system: '' }].every((m) => rejects(p(m), /is not in the set of a port's/))
      && !throws(() => lowered(p({ system: 'RETURN_CIRCUIT' }))) && rejects(repeat('index'), /is not a keyKind/) && !throws(() => lowered(repeat('ordinal'))); }],
  ['lowering rejects a ref whose argument is not a name', () => throws(() => lowered({ derived: { a: { type: 'length', expr: { op: 'ref', args: [{ op: 'lit', args: ['x'] }] } } } }))],
  ['derived values and checks named step, max, label lower by position, not by name', () => {
    const d = lowered({ derived: { step: { type: 'length', expr: '= 1 m' }, max: { type: 'length', expr: 2 } }, checks: { label: { severity: 'error', expr: '= 1 < 2' } } });
    return isLit(d.derived.step.expr, true) && isLit(d.derived.max.expr) && d.checks.label.expr.op === '<'; }],
  ['use bindings named offset and code, a datum named index and a switch case named default lower by position', () => {
    const d = lowered({ datums: { left: { plane: 'x', at: '= 0 m' }, index: { offset: 'left', by: '= 1 m' } }, representations: [{ identifier: 'Body', ops: [
      { op: 'use', id: 'h', slot: 's', values: { offset: 2, code: [1, '= 2 mm'] } },
      { op: 'switch', id: 'w', on: '= x', cases: { default: { op: 'place', of: ['h'], at: '= y' } } }] }] });
    const [use, sw] = d.representations[0].ops;
    return d.datums.index.offset === 'left' && isLit(d.datums.index.by, true) && isLit(use.values.offset) && isLit(use.values.code.args[1], true)
      && sw.cases.default.of[0] === 'h' && sw.cases.default.at.op === 'ref'; }],
  ['an AST node in an input default, range or step, a repeat max or a table cell is rejected', () => [
    { inputs: { w: { type: 'length', default: ref('x') } } }, { inputs: { w: { type: 'length', range: [len('1'), ref('x')] } } },
    { inputs: { w: { type: 'length', step: ref('x') } } },
    { inputs: {}, representations: [{ identifier: 'Body', ops: [{ op: 'repeat', id: 'r', count: 2, max: ref('x'), index: 'i', body: [] }] }] },
    { inputs: {}, tables: { t: { columns: { a: { role: 'lookup', type: 'length' } }, rows: { r: { a: ref('x') } } } } },
  ].every((d) => throws(() => lower(d)))],
  ['a use binding or property named op does not turn its map into an op', () => {
    const d = lowered({ properties: { op: '= 2' }, representations: [{ identifier: 'Body', ops: [
      { op: 'use', id: 'u', slot: 's', values: { op: 'left', name: 'x', max: '= 3' } }] }] });
    const v = d.representations[0].ops[0].values;
    return isLit(v.op) && isLit(v.name) && isLit(v.max) && isLit(d.properties.op); }],
  ['use values and properties keyed q and u, or enum and member, are id maps', () => {
    const d = lowered({ properties: { q: '= 1', u: '= 2' }, representations: [{ identifier: 'Body', ops: [
      { op: 'use', id: 'u', slot: 's', values: { q: '= 1', u: 'x' } }, { op: 'use', id: 'v', slot: 's', values: { enum: 'a', member: 'b' }, properties: { enum: '= 3', member: '= 4' } }] }] });
    const [u, v] = d.representations[0].ops;
    const is = (n, x) => isLit(n) && n.args[0] === x;
    return is(u.values.q, 1) && is(u.values.u, 'x') && is(v.values.enum, 'a') && is(v.properties.member, 4) && is(d.properties.u, 2); }],
  ['a string beginning with = in an input default or a table cell stays a string', () => {
    const d = lower({ inputs: { n: { type: 'string', default: '=x' } }, tables: { t: { rows: { r: { a: '=y' } } } } }).doc;
    return d.inputs.n.default === '=x' && d.tables.t.rows.r.a === '=y'; }],
  ['label, description and message stay as written on a representation, the interface, an anchor, ifc and an op', () => {
    const d = lowered({ class: 'IfcBuildingElementProxy', checks: { c: { severity: 'error', expr: '= 1 < 2', message: 'm' } },
      representations: [{ identifier: 'Body', label: 'r', ops: [{ op: 'block', id: 'b', description: 'o' }] }],
      interface: { label: 'i', anchors: { a: { label: 'a', point: '= p' } } }, ifc: { type: { label: 't', PredefinedType: 'ELEMENT' } } });
    return d.checks.c.message === 'm' && d.representations[0].label === 'r' && d.representations[0].ops[0].description === 'o'
      && d.interface.label === 'i' && d.interface.anchors.a.label === 'a' && d.interface.anchors.a.point.op === 'ref'
      && d.ifc.type.label === 't' && isLit(d.ifc.type.PredefinedType); }],
  ['a nested op and a port keep their structural members; type, name, function, domain, severity and message on an op are expressions', () => {
    const d = lowered({ representations: [{ identifier: 'Body', ops: [{ op: 'repeat', id: 's', body: { op: 'block', id: 't', kind: 'k',
      targetView: 'v', identifier: 'i', x: '= 1 m', type: '= 1 m', name: 'n', function: 'f', domain: 'd', severity: 's', message: '= 2' } }] }],
    interface: { ports: { p: { code: '1', domain: 'PIPE', flow: 'SINK', frame: '= f', size: '= 1 m' } } } });
    const t = d.representations[0].ops[0].body; const port = d.interface.ports.p;
    return ['op', 'id', 'kind', 'targetView', 'identifier'].every((k) => typeof t[k] === 'string')
      && ['name', 'function', 'domain', 'severity', 'message'].every((k) => isLit(t[k])) && isLit(t.type, true)
      && isLit(t.x, true) && isLit(port.code) && port.domain === 'PIPE' && isLit(port.size, true); }],
  ['a switch case and a void may be one op or a list of ops; an envelope is one op', () => {
    const ops = (id) => [{ op: 'block', id, x: '= 1 m' }];
    const d = lowered({ representations: [{ identifier: 'Body', ops: [{ op: 'switch', id: 'w', on: '= x', cases: { a: ops('a'), b: ops('b')[0] } }] }],
      interface: { voids: { v: ops('v') }, envelopes: { e: { ...ops('e')[0], kind: 'installation' } } } });
    const sw = d.representations[0].ops[0];
    return isLit(sw.cases.a[0].x, true) && isLit(sw.cases.b.x, true) && isLit(d.interface.voids.v[0].x, true) && isLit(d.interface.envelopes.e.x, true)
      && throws(() => lowered({ interface: { envelopes: { e: ops('e') } } })); }],
  ['a JSON array and the text [a, b] in an expression position lower to the same list node', () => {
    const d = lowered({ derived: { a: { type: 'length', expr: [0, { q: '1', u: 'm' }] }, b: { type: 'length', expr: '= [0, 1 m]' } } }).derived;
    return d.a.expr.op === 'list' && jcs(d.a.expr) === jcs(d.b.expr) && jcs(lowered({ derived: { a: d.a } }).derived.a.expr) === jcs(d.a.expr); }],
  ['expression text or an AST node in a structural member is rejected', () => [
    { representations: [{ identifier: 'Body', ops: [{ op: 'block', id: '= x' }] }] },
    { representations: [{ identifier: '= x', ops: [] }] },
    { interface: { ports: { p: { domain: ref('x'), size: '= 1 m' } } } },
    { derived: { a: { type: '= x', expr: 1 } } },
  ].every((d) => throws(() => lowered(d)))],
  ['expression text or an AST node nested in a structural member is rejected', () => [
    { representations: [{ identifier: 'Body', ops: [{ op: 'place', of: ['= x'] }] }] },
    { representations: [{ identifier: 'Body', ops: [{ op: 'place', of: [ref('x')] }] }] },
    { representations: [{ identifier: 'Body', ops: [{ op: 'use', id: 'u', ref: { definition: 'a/b', digest: '= x' } }] }] },
    { interface: { ports: { p: { domain: 'PIPE', size: '= 1 m', connectionTypes: ['= x'] } } } },
    { datums: { m: { mirror: 'a', about: ['= x'] } } },
  ].every((d) => throws(() => lowered(d)))],
  ['a default, range or step literal of another type than its input, or deg mixed with rad, is a load error', () => [
    { type: 'length', step: 0.1 }, { type: 'length', default: 0.6 }, { type: 'length', step: { q: '1', u: 'mm', x: 1 } }, { type: 'length', step: { q: '5', u: 'deg' } }, { type: 'integer', step: { q: '1', u: 'mm' } },
    { type: 'length', range: [0, { q: '1', u: 'm' }] }, { type: 'length', range: { q: '1', u: 'm' } }, { type: 'length', range: [{ q: '1', u: 'm' }] },
    { type: 'boolean', default: 5 }, { type: 'string', default: 3 }, { type: 'boolean', default: true, range: [1, 2] }, { type: 'boolean', default: true, step: 1 },
    { type: { enum: 'A' }, default: { enum: 'B', member: 'x' } }, { type: { enum: 'A' }, default: { enum: 'A', member: 'z' } },
    { type: 'angle', range: [{ q: '0', u: 'rad' }, { q: '2', u: 'rad' }], step: { q: '15', u: 'deg' } },
  ].every((w) => throws(() => lower({ enums: { A: ['x'], B: ['x'] }, inputs: { w: { optional: true, ...w } } })))
    && !throws(() => lower({ enums: { A: ['x'] }, inputs: { e: { type: { enum: 'A' }, default: { enum: 'A', member: 'x' } }, b: { type: 'boolean', default: false }, w: { type: 'length', optional: true, range: [{ q: '0.4', u: 'm' }, { q: '900', u: 'mm' }], step: { q: '10', u: 'mm' } }, n: { type: 'integer', optional: true, range: [1, 8], step: 1 } } }))],
  ['a displayUnit stands on a quantity and has its dimension, on an input, a property and a property column', () => {
    const input = (type, displayUnit) => ({ enums: { A: ['x'] }, inputs: { w: { type, optional: true, displayUnit } } });
    const prop = (expr, displayUnit) => ({ properties: { 'x::P': { expr, displayUnit } } });
    const column = (type, displayUnit) => ({ tables: { t: { columns: { a: { role: 'property', type, property: 'x::P', uri: 'https://example.org/p', displayUnit } }, rows: {} } } });
    const good = [input('length', 'mm.m/m'), input('dimensionless', '1'), input('dimensionless', 'mm/m'), input('volumetricFlow', 'l/min'),
      prop('= 1 m', 'mm'), prop('= 1.0', '1'), prop('= 2 * 1 m2', 'cm2'), column('pressure', 'N/mm2'), column('dimensionless', '1')];
    const wrong = [['length', 'm2'], ['length', '1'], ['dimensionless', 'mm'], ['integer', '1'], ['boolean', '1'], ['string', 'mm'], [{ enum: 'A' }, '1']];
    const bad = [...wrong.flatMap((w) => [input(...w), column(...w)].map((d) => ({ enums: { A: ['x'] }, ...d }))), input('material', 'mm'), input({ slot: 'IfcDoor' }, 'mm'),
      prop('= 1 m', 'm2'), prop('= 1.0', 'mm'), prop('= 1', '1'), prop('= true', '1'), prop('= "a"', 'mm')];
    return good.every((d) => !throws(() => lowered(d))) && bad.every((d) => throws(() => lowered(d), /displayUnit/));
  }],
  ['structural members of inputs and tables are checked; structural plain values pass', () => [
    { type: '= x' }, { type: 'length', optional: ref('b') }, { type: 'length', scope: '= s' }, { type: 'length', schedulable: ref('b') },
    { type: 'length', uri: '= u' }, { type: 'length', portCode: '= c' }, { type: 'length', part: '= x' }, { type: 'length', part: 'w' }, { type: 'length', displayUnit: ref('mm') },
    { type: 'length', ifcProperty: { set: '= x', name: 'A' } }, { type: 'length', ifcProperty: { set: 'Pset_A', name: ref('b') } },
    { type: 'length', ui: { group: ref('g') } },
  ].every((w) => throws(() => lower({ inputs: { w } })))
    && ['catalog', 'package', 'digest', 'mustMatchRow', 'keys', 'columns'].every((k) => throws(() => lower({ inputs: {}, tables: { t: { [k]: ['= x'] } } })))
    && lower({ inputs: { w: { type: { slot: 'IfcDoor' }, optional: true, ui: { group: 'g', visible: '= true' } } },
      tables: { t: { keys: ['a'], columns: { a: { role: 'lookup', type: 'length' } }, mustMatchRow: true, rows: {} } } }).doc.inputs.w.ui.visible.op === 'lit'],
  ['an object in an expression position is rejected except a frame, a frame rotation and a mirror plane', () => {
    const block = (extra) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'block', id: 'b', ...extra }] }] });
    const d = lowered({ ...block({ at: { origin: [0, 0, '= 1 m'], rotate: { axis: [1, 0, 0], angle: '= 1 rad' } } }),
      datums: { f: { frame: { origin: [0, 0, 0], rotate: { axis: [1, 0, 0], angle: '= 1 rad' } } } },
      interface: { ports: { p: { domain: 'PIPE', flow: 'SINK', size: '= 1 m', frame: { origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, 0, 0] } } } } });
    const m = lowered({ representations: [{ identifier: 'Body', ops: [{ op: 'mirror', id: 'm', of: ['b'], plane: { x: '= 1 m' } }, { op: 'block', id: 'b' }] }] });
    const b = d.representations[0].ops[0];
    return b.at.origin.op === 'list' && isLit(b.at.rotate.angle, true) && d.datums.f.frame.rotate.axis.op === 'list'
      && d.interface.ports.p.frame.axis.op === 'list' && isLit(m.representations[0].ops[0].plane.x, true)
      && [block({ x: { op: 'block', id: 'c' } }), block({ x: { foo: '= 1 m' } }), block({ material: { uri: 'https://example.org/m' } }),
        block({ at: { origin: { foo: 1 } } }), { properties: { P: { a: '= 1' } } }, { derived: { a: { type: 'length', expr: [{ op: 'block' }] } } },
      ].every((x) => throws(() => lowered(x))); }],
  ['a profile is one op, not a list', () => {
    const extrude = (profile) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'extrude', id: 'e', depth: '= 1 m', profile }] }] });
    const p = { op: 'circle', radius: '= 1 m' };
    return isLit(lowered(extrude(p)).representations[0].ops[0].profile.radius, true) && throws(() => lowered(extrude([p]))); }],
  ['names, fields and lambda variables are identifiers; => is right-associative', () => {
    const l = exprOf('= map(b, x => y => x)').args[1];
    return ['= ;', '= a + *', '= a.1', '= a.true', '= 1 => 2', '= a + b => c', '= a.'].every((t) => throws(() => exprOf(t)))
      && l.op === 'lambda' && l.args[0] === 'x' && l.args[1].op === 'lambda' && l.args[1].args[0] === 'y' && l.args[1].args[1].args[0] === 'x'
      && jcs(exprOf('= host.thickness')) === jcs({ op: 'ref', args: ['host', 'thickness'] }); }],
  ['an unknown function name is a load error, in text and in canonical form', () =>
    throws(() => exprOf('= frobnicate(1, 2)'))
    && throws(() => exprOf({ op: 'frobnicate', args: [] }))
    && exprOf('= max(1, 2)').op === 'max'],
  ['a derived value is evaluated on demand: an error nothing reads does not fail a flex case', () => {
    const bad = { type: 'integer', expr: { op: '/', args: [lit(1), lit(0)] } };
    const flex = [{ values: {}, expect: { checks: { c: 'pass' } } }];
    const quiet = { inputs: {}, derived: { bad }, checks: { c: { expr: lit(true), severity: 'error' } }, flex };
    const read = { ...quiet, checks: { c: { expr: { op: '==', args: [ref('bad'), lit(1)] }, severity: 'error' } } };
    const r = evaluator(read, {}).run();
    return !runFlex(quiet)[0].problems.length && runFlex(read)[0].problems.length > 0
      && r.checks.c === 'fail' && /division by zero/.test(r.errors.c) && r.geometry === false; }],
  ['max and min take two or more arguments', () => {
    const ev = evaluator({ inputs: {} }, {}).ev;
    return ev({ op: 'max', args: [lit(1), lit(3), lit(2)] }) === 3 && ev({ op: 'min', args: [lit(2), lit(1), lit(3)] }) === 1
      && throws(() => ev({ op: 'max', args: [lit(1)] })) && throws(() => ev({ op: 'min', args: [] })); }],
  ['a context bound to null is unbound, and one bound to no field is bound', () => {
    const doc = { inputs: {}, context: { host: HOST } };
    const ev = (ctx, n) => evaluator(doc, {}, {}, ctx).ev(n);
    return ev({ host: null }, { op: 'isBound', args: [ref('host')] }) === false && ev({ host: {} }, { op: 'isBound', args: [ref('host')] }) === true
      && raises('contextUnbound', () => ev({ host: null }, THICKNESS)) && raises('contextField', () => ev({ host: {} }, THICKNESS)) && throws(() => ev({ host: {} }, ref('host'))); }],
  ['a generated child edge that is not a path fails verification without a crash', () => [42, 'zz'].every((p) => {
    const f = structuredClone(window); f.data.find((n) => n.children?.['handle:sash1']).children['handle:sash1'] = p; return verify(f).fails > 0; })],
  ['a second entry for a node path fails verification, even when the later entry is valid', () => {
    const f = structuredClone(original); const t = typeRow(f, 'B600'); const bad = structuredClone(t);
    bad.attributes[P + 'ifc'] = { wrong: true }; f.data.splice(f.data.indexOf(t), 0, bad);
    return verify(f).lines.includes('FAIL each node path appears once'); }],
  ['a material whose node is not in the file is a warning, not a failure', () => {
    const f = structuredClone(original); const key = Object.keys(typeRow(f, 'B600').attributes).find((k) => typeof typeRow(f, 'B600').attributes[k]?.ref === 'string');
    const warnings = () => verify(f).lines.filter((l) => l.startsWith('warning: no node '));
    if (!key || warnings().length) return false;
    const { fails } = verify(f); typeRow(f, 'B600').attributes[key].ref = 'gone';
    return warnings().length === 1 && warnings()[0].endsWith(`${key} of ${typeRow(f, 'B600').path}`) && !verify(f).lines.some((l) => l.startsWith('FAIL') && l.includes('no node')) && fails === 0; }],
  ['a type node property the definition computes is checked on the type node itself', () => {
    const f = structuredClone(original); const t = typeRow(f, 'B600'); t.attributes['bsi::ifc::prop::Width'] += 1;
    return verify(f).lines.includes(`FAIL property bsi::ifc::prop::Width of type node ${t.path}`); }],
  ['mod is exact for safe integers whose product with the quotient passes 2^53', () => {
    const v = (t) => evaluator({ inputs: {} }, {}).ev(exprOf(t));
    return v('= mod(-9007199254740991, 3)') === 2 && v('= mod(9007199254740991, -3)') === -2 && v('= div(-9007199254740991, 3)') === -3002399751580331; }],
  ['importing verify.mjs from stdin (node -) does not run or crash it', () => spawnSync(process.execPath, ['-'],
    { input: `import(${JSON.stringify(new URL('./verify.mjs', import.meta.url).href)}).then(() => console.log('imported'))`, encoding: 'utf8' }).stdout.trim() === 'imported'],
  ['quantity literals take only exact decimals and known units', () =>
    ['0x10', '', ' 5', '1.2.3', '+1', '1e3', '.5', 5].every((q) => throws(() => si({ q, u: 'm' })))
    && ['constructor', 'toString', '__proto__'].every((u) => throws(() => si({ q: '1', u }))) && si({ q: '-0.5', u: 'mm' }) === -0.0005],
  ['a JSON number is an integer literal only when it is a safe integer; in text the lexeme decides', () => {
    const d = lowered({ derived: { a: { type: 'integer', expr: 1.0 }, b: { type: 'integer', expr: 2 ** 60 }, c: { type: 'integer', expr: 0.5 }, t: { type: 'integer', expr: '= 1.0' }, u: { type: 'integer', expr: '= 1' } } }).derived;
    return isLit(d.a.expr) && isLit(d.b.expr, true) && isLit(d.c.expr, true) && isLit(d.t.expr, true) && isLit(d.u.expr)
      && throws(() => lowered({ derived: { x: { type: 'integer', expr: '= 9007199254740993' } } })); }],
  ['a field path reads bound context, with any -0 in it as +0; an unbound or undeclared path is an error', () => {
    const doc = { inputs: {}, context: { host: HOST } };
    const host = (ctx, path) => evaluator(doc, {}, {}, ctx).ev({ op: 'ref', args: path });
    return host({ host: { thickness: 0.3 } }, ['host', 'thickness']) === 0.3 && raises('contextUnbound', () => host({}, ['host', 'thickness']))
      && throws(() => host({ host: { thickness: 0.3 } }, ['host', 'width'])) && throws(() => host({}, ['other', 'thickness'])) && throws(() => host({ host: { thickness: 0.3 } }, ['host', 'thickness', 'x']))
      // A value of another type is one the binding lacks.
      && raises('contextField', () => host({ host: { thickness: '0.3' } }, ['host', 'thickness']))
      // A -0 in a context reads as +0 (types-numerics.md T3).
      && Object.is(host({ host: { thickness: -0 } }, ['host', 'thickness']), 0); }],
  ['passing a host through several uses collects its fields once', () => {
    let scans = 0;
    const provides = new Proxy({ width: { type: 'length' }, count: { type: 'integer' } },
      { ownKeys(o) { scans++; return Reflect.ownKeys(o); } });
    const d = { context: { host: { from: 'parent', provides } }, ops: Array.from({ length: 8 }, () => ({ op: 'use', context: ['host'] })) };
    const result = readContext(d, { host: { width: 1, count: 3 } });
    // The AST check and traversal each enumerate the declaration, then one scan collects the fields.
    return scans <= 3 && jcs(result) === jcs({ host: { width: 1, count: 3 } });
  }],
  ['the context of the sourceHash preimage has each bound context that is named, with the fields named', () => {
    const d = (expr, more = {}) => ({ inputs: {}, context: { host: { from: 'parent', provides: { a: { type: 'length' }, b: { type: 'integer' } } }, cut: { kind: 'viewCut' } }, derived: { x: { expr } }, ...more });
    const bound = { host: { a: 1, b: 2, c: 3 }, cut: {} }; const same = (doc, ctx, want) => jcs(readContext(doc, ctx)) === jcs(want);
    const field = { op: 'ref', args: ['host', 'a'] }; const is = (n) => ({ op: 'isBound', args: [ref(n)] });
    return same(d(field), bound, { host: { a: 1 } }) && same(d(is('host')), bound, { host: {} }) && same(d(is('host')), {}, {}) && same(d(field), { host: { b: 2 } }, { host: {} })
      && same(d(field), { ...bound, handedness: 'mirrored' }, { host: { a: 1 }, handedness: 'mirrored' }) && same(d(is('cut'), { representations: [{ ops: [{ op: 'use', context: ['host'] }] }] }), bound, { host: { a: 1, b: 2 }, cut: {} }); }],
  ['a flex case expecting geometry while an error check fails disagrees', () => {
    const b = structuredClone(basin); delete b.flex[1].expect.geometry; return runFlex(b)[1].problems.length === 1; }],
  ['numerals have no leading zero, exponent, bare fraction or trailing point; unary minus folds with or without whitespace', () => {
    return ['= 01', '= 00.5', '= 1e3', '= .5', '= 1.', '= 0x10', '= [1, 2,]', '= min(1, 2,)'].every((t) => throws(() => exprOf(t)))
      && jcs(exprOf('= - 2 m')) === jcs(exprOf('= -2 m')) && jcs(exprOf('= - -2')) === jcs({ op: 'neg', args: [{ op: 'lit', args: [-2] }] })
      && jcs(exprOf('= 0.5')) === jcs({ op: 'lit', args: [0.5, {}] }); }],
  ['a unit name is a unit only after a numeral and builtin names are names outside a call', () => {
    return jcs(exprOf('= mm')) === jcs(ref('mm')) && jcs(exprOf('= host.mm')) === jcs({ op: 'ref', args: ['host', 'mm'] })
      && exprOf('= floor - 1 m').args[0].op === 'ref' && exprOf('= len / 2').args[0].op === 'ref' && isLit(exprOf('= 2 mm'), true); }],
  ['arity, literal-only arguments and list keys are checked at load, in untaken branches too', () => {
    return ['= if(true, 1)', '= if(false, sqrt(1, 2), 1)', '= min(1 m)', '= pow(x, -1)', '= pow(x, 2.0)', '= pow(x, a)',
      '= lookup(T, 1 m, "v", "exact")', '= lookup(T, [1 m], "v", "closest")', '= lookup(T, [k], v, "exact")', '= format(1.5, "#")',
      '= isSet(1)'].every((t) => throws(() => exprOf(t)))
      && throws(() => exprOf({ op: 'if', args: [lit(true), lit(1)] }))
      && exprOf('= pow(x, 2)').op === 'pow' && exprOf('= format(1.5, "0.0")').op === 'format'
      && lowered({ tables: { T: { keys: ['k'], columns: { k: { role: 'lookup', type: 'length' }, v: { role: 'lookup', type: 'length' } }, rows: {} } },
        derived: { a: { type: 'length', expr: '= lookup(T, [k], "v", "nearest")' } } }).derived.a.expr.op === 'lookup'; }],
  ['enum members are unordered and a bare or unknown enum name is an error; ordering takes numbers', () => {
    const e = (t) => exprOf(t, { DN: ['dn25', 'dn32'] });
    return ['= DN.dn25 < DN.dn32', '= DN.dn25 >= d', '= DN', '= DN.dn99'].every((t) => throws(() => e(t)))
      && e('= d != DN.dn25').op === '!=' && throws(() => evaluator({ inputs: {} }, {}).ev({ op: '<', args: [lit('a'), lit('b')] })); }],
  ['integer overflow is an error; a dimensionless quantity is not range-checked', () => {
    const v = (t) => evaluator({ inputs: {} }, {}).ev(exprOf(t));
    return throws(() => v('= 9007199254740991 + 1')) && throws(() => v('= 4294967296 * 4294967296')) && throws(() => v('= -9007199254740991 - 1'))
      && v('= 9007199254740991.0 + 1') === 9007199254740992 && v('= 2 * 3') === 6; }],
  ['an error in a check fails it with severity error and the other checks still run; severity is error or warning', () => {
    const doc = lowered({ inputs: { u: { type: 'length', optional: true } },
      checks: { w: { expr: '= u > 0 m', severity: 'warning' }, c: { expr: '= 1 < 2', severity: 'error' } } });
    const r = evaluator(doc, {}).run();
    return r.checks.w === 'fail' && r.checks.c === 'pass' && r.geometry === false
      && throws(() => lowered({ checks: { c: { expr: '= 1 < 2', severity: 'info' } } })); }],
  ['strings lower to NFC, a lone surrogate and a non-finite JSON number are errors, a field after parentheses is get', () => {
    return exprOf('= "e\u0301"').args[0] === '\u00e9' && lowered({ properties: { P: 'e\u0301' } }).properties.P.args[0] === '\u00e9'
      && throws(() => exprOf('= "\\ud800"')) && throws(() => exprOf(Infinity))
      && jcs(exprOf('= (x).y')) === jcs({ op: 'get', args: [ref('x'), 'y'] }) && jcs(exprOf('= x.y')) === jcs({ op: 'ref', args: ['x', 'y'] }); }],
  ['names of Object.prototype members are ordinary names, inputs, tables, context keys and rows', () => {
    const e = (t) => exprOf(t, { DN: ['dn25'] });
    const ev = (doc, n, ctx) => evaluator({ inputs: {}, ...doc }, {}, {}, ctx).ev(n);
    const f = structuredClone(original); typeRow(f, 'B600').attributes[P + 'row'] = 'constructor';
    return ['constructor', 'toString', 'valueOf', '__proto__'].every((x) => jcs(e(`= ${x}`)) === jcs(ref(x)))
      && jcs(e('= valueOf.x')) === jcs({ op: 'ref', args: ['valueOf', 'x'] }) && throws(() => e('= a constructor b'))
      && ev({ inputs: { toString: { type: 'length', optional: true } } }, { op: 'isSet', args: [ref('toString')] }) === false
      && ev({ context: { constructor: {} } }, { op: 'isBound', args: [ref('constructor')] }, {}) === false
      && throws(() => ev({ tables: {} }, { op: 'lookup', args: [ref('constructor'), { op: 'list', args: [] }, lit('v'), lit('exact')] }))
      && verify(f).lines.includes(`FAIL row constructor exists ${typeRow(f, 'constructor').path}`); }],
  ['a type node that leaves a width open is checked against no row; each of its occurrences is', () => {
    const f = structuredClone(original);
    editBasin(f, (d) => { d.inputs.width.scope = 'instance'; d.tables.sizes.mustMatchRow = false; d.version = '1.0.1'; });
    delete typeRow(f, 'B500').attributes[P + 'value::org.example::sanitary.wall-basin::width'];
    const misses = () => verify(f).lines.filter((l) => /^FAIL the values of .* are a row of table sizes$/.test(l));
    const placed = misses(); dropRowOccurrences(f, 'B500');
    return placed.length > 0 && !placed.some((l) => l.includes('type node')) && !misses().length; }],
  ['only a spec evaluation error fails a check; a tool limitation propagates; a check failed by an error compares as failed in a flex case', () => {
    const check = (expr) => ({ inputs: { u: { type: 'length', optional: true } }, checks: { c: { severity: 'warning', expr } } });
    const unset = check({ op: '>', args: [ref('u'), { op: 'lit', args: [0, { m: 1 }] }] });
    return throws(() => evaluator(check({ op: 'len', args: [lit(1)] }), {}).run())
      && throws(() => evaluator(check({ op: 'lookup', args: [ref('t'), { op: 'list', args: [] }, lit('v'), lit('nearest')] }), {}).run())
      && evaluator(unset, {}).run().errors.c === 'unset input u'
      && runFlex({ ...unset, flex: [{ values: {}, expect: { checks: { c: 'fail' }, geometry: 'none' } }] })[0].problems.join() === ''
      && runFlex({ ...unset, flex: [{ values: {}, expect: { checks: { c: 'pass' }, geometry: 'none' } }] })[0].problems.join() === 'check c: expected pass, computed fail (unset input u)'
      && runFlex({ ...unset, flex: [{ values: {}, expect: {} }] })[0].problems.join() === 'evaluation ended in an error, but geometry is expected (check c: unset input u)'; }],
  ['a flex values key that names no input fails the case', () => {
    const doc = { inputs: { w: { type: 'length', default: len('1') } }, flex: [{ values: { v: len('2') }, expect: {} }, { values: { w: len('2') }, expect: {} }] };
    const [bad, good] = runFlex(lowered(doc));
    return bad.problems.join() === 'value v: not an input' && !good.problems.length; }],
  ['min, max, abs, if of integers and floor, ceil, round of a dimensionless value are range-checked integers', () => {
    const doc = { inputs: { n: { type: 'integer', default: 9007199254740991 }, w: { type: 'length', default: len('1') } } };
    const v = (t) => evaluator(lowered(doc), {}).ev(exprOf(t));
    return ['= max(n, 1) + 1', '= min(n, n) + 1', '= abs(n) + 1', '= if(true, n, 1) + 1', '= floor(n * 2.0)', '= ceil(9007199254740993.0)',
      '= round(n / 0.5)'].every((t) => throws(() => v(t)))
      && v('= floor(n * 2.0 * 1 m)') === 18014398509481982 && v('= if(true, 1.5, 1) + n') === 9007199254740992
      && v('= round(2.5)') === 2 && v('= round(3.5)') === 4 && v('= round(-2.5)') === -2 && v('= ceil(w / 0.3 m)') === 4; }],
  ['literal-only, structural and canonical string members lower to NFC; a lone surrogate there is an error', () => {
    const e = 'é';
    const d = lower({ inputs: { n: { type: 'string', default: e, label: { en: e } } }, tables: { t: { rows: { r: { a: e } } } }, label: { en: e },
      checks: { c: { expr: true, severity: 'error', message: { en: e } } }, context: { host: { from: 'parent', class: [e] } },
      representations: [{ identifier: 'Body', label: e, ops: [{ op: 'block', id: 'b', label: e }] }], derived: { x: { type: 'string', expr: lit(e) } } }).doc;
    return !jcs(d).includes('́') && jcs(d).includes('é')
      && [{ inputs: { n: { type: 'string', label: { en: '\ud800' } } } }, { inputs: {}, tables: { t: { rows: { r: { a: '\ud800' } } } } },
        { inputs: {}, derived: { x: { type: 'string', expr: lit('\ud800') } } }, { inputs: {}, label: '\ud800' }].every((x) => throws(() => lower(x))); }],
  ['a name holds at most 256 code points, wherever it stands; other strings take any length', () => {
    const long = (n) => '\u{1f600}' + 'n'.repeat(n - 1);
    const past = (d) => { try { lower(d); return false; } catch (e) { return e.code === 'limitName'; } };
    const at = [(n) => ({ properties: { [n]: '= 1' } }), (n) => ({ enums: { E: [n] } }), (n) => ({ enums: { E: [{ id: n }] } }), (n) => ({ version: n }),
      (n) => ({ representations: [{ identifier: 'Body', targetView: n, ops: [] }] }),
      (n) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'block', id: n }] }] }),
      (n) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'switch', on: '= e', cases: { values: { op: 'block', id: n } } }] }] })];
    const part = (n) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'block', part: n }] }] });
    return at.every((d) => !past(d(long(256)))) && at.every((d) => past(d(long(257))))
      && past(part('\u0958'.repeat(129))) && !past(part('e\u0301'.repeat(200)))
      && past({ ['\u0958'.repeat(129)]: 1, 'e\u0301': 1 }) && throws(() => lower({ 'e\u0301': 1 }))
      && !past({ label: { en: long(300) }, enums: { E: [{ id: 'a', code: long(300) }] }, inputs: { id: { type: 'string', default: long(300) } } }); }],
  ['a context declaration is structural', () =>
    [{ host: { from: '= x' } }, { host: { from: 'parent', provides: { t: { type: ref('x') } } } }].every((context) => throws(() => lowered({ context })))
    && lowered({ context: { cut: { kind: 'viewCut', required: false } } }).context.cut.kind === 'viewCut'],
  ['a canonical lit holds a safe integer or a finite double with a dimension, never {q, u}', () =>
    [{ op: 'lit', args: [{ q: '1', u: 'm' }, { m: 1 }] }, lit({ q: '1', u: 'm' }), lit(0.5), lit(2 ** 60), { op: 'lit', args: [1, 'm'] }]
      .every((n) => throws(() => exprOf(n)))
    && isLit(exprOf(lit(-3))) && isLit(exprOf({ op: 'lit', args: [0.5, {}] }), true) && isLit(exprOf({ q: '1', u: 'm' }), true)],
  ['only builtins are callable in text; operators and AST-only names in call position are load errors', () =>
    ['= +(1, 2)', '= neg(3)', '= lit(5)', '= lambda(x, y)', '= ref(x)', '= list(1)', '= get(x, "y")', '= ==(1, 1)', '= !(true)(1)']
      .every((t) => throws(() => exprOf(t)))
    && exprOf('= floor(1.5)').op === 'floor' && exprOf('= !(true)').op === '!' && exprOf('= -(1)').op === 'neg'],
  ['whitespace is space, tab, LF and CR; any other character is a load error', () =>
    ['= 1 + 2', '= 1 + 2', '= 1\f+ 2', '= 1\v+ 2', '= 1 % 2', '= "a', '= 1 + 2 '].every((t) => throws(() => exprOf(t)))
    && jcs(exprOf('= 1\t+\r\n2 ')) === jcs(exprOf('= 1 + 2'))],
  ['mod and div floor with the sign of the divisor; roundTo, approx, sqrt, pow, atan2, concat and format evaluate', () => {
    const v = (t) => evaluator({ inputs: {} }, {}).ev(exprOf(t));
    return v('= mod(-7, 2)') === 1 && v('= mod(7, -2)') === -1 && v('= div(-7, 2)') === -4 && throws(() => v('= mod(1, 0)'))
      && v('= roundTo(1.37 m, 200 mm)') === 1.4000000000000001 && v('= approx(1 m, 1.0005 m, 1 mm)') === true && v('= sqrt(4 m2)') === 2
      && throws(() => v('= sqrt(-1 m2)')) && v('= pow(2 m, 3)') === 8 && v('= atan2(1 m, 1 m)') === Math.atan2(1, 1)
      && v('= concat("a", "b", "c")') === 'abc' && v('= format(2.5, "0")') === '2' && v('= format(0.125, "0.00")') === '0.12'
      && v('= format(7, "000")') === '007' && v('= format(-0.004, "0.00")') === '0.00' && v('= format(1234.5, "00.0")') === '1234.5'; }],
  ['an integer roundTo is exact; an integer operand out of range or not integral is a tool error, whatever its sign', () => {
    const doc = lowered({ inputs: { n: { type: 'integer', default: 1 } } });
    const v = (t, n) => evaluator(doc, { n }).ev(exprOf(t));
    const error = (fn) => { try { fn(); return null; } catch (e) { return e; } };
    const toolError = (fn) => { const e = error(fn); return !!e && !(e instanceof EvaluationError) && e.message === 'roundTo takes two integers'; };
    return v('= roundTo(n, 3)', 6755399441055748) === 6755399441055747
      && error(() => v('= roundTo(n, 0)', 1)) instanceof EvaluationError && error(() => v('= roundTo(7, n)', -2)) instanceof EvaluationError
      && [[2.5, '= roundTo(n, 2)'], [1e20, '= roundTo(n, 2)'], [-2.5, '= roundTo(7, n)'], [2.5, '= roundTo(7, n)']]
        .every(([n, t]) => toolError(() => v(t, n))); }],
  ['limitString caps a string read from an input or a lookup, inline or in a package, in code points; a derived string is not one', () => {
    const long = (n) => '\u{1f600}' + 'a'.repeat(n - 1);
    const t = (n) => ({ keys: ['k'], columns: { k: { role: 'lookup', type: 'string' }, v: { role: 'lookup', type: 'string' } }, rows: { a: { k: 'a', v: long(n) }, b: { k: long(n), v: 'b' } } });
    const caps = (f) => { try { f(); return false; } catch (e) { return e instanceof EvaluationError && e.code === 'limitString'; } };
    const input = (n) => evaluator(lowered({ inputs: { s: { type: 'string', default: '' } } }), { s: long(n) }).ev(ref('s'));
    const look = (k) => ({ op: 'lookup', args: [ref('t'), { op: 'list', args: [lit(k)] }, lit('v'), lit('exact')] });
    const inline = (n, k = 'a') => evaluator({ inputs: {}, tables: { t: t(n) } }, {}).ev(look(k));
    const pinned = (n) => evaluator({ inputs: {}, tables: { t: { package: 'p', digest: 'sha256-' + '0'.repeat(64) } } }, {}, { t: t(n) }).ev(look('a'));
    const derived = lowered({ derived: { d: { type: 'string', expr: `= "${long(4097)}"` } } });
    return [input, inline, pinned].every((f) => f(4096) === long(4096) && caps(() => f(4097)))
      && inline(4097, long(4097)) === 'b' && evaluator(derived, {}).ev(ref('d')) === long(4097); }],
  ['a lookup of an integer column is range-checked whether the table is inline or in a package; an unresolved package is a tool error', () => {
    const table = { keys: ['n'], columns: { n: { role: 'lookup', type: 'integer' }, k: { role: 'lookup', type: 'integer' } }, rows: { a: { n: 1, k: 9007199254740991 } } };
    const plusOne = { op: '+', args: [{ op: 'lookup', args: [ref('t'), { op: 'list', args: [lit(1)] }, lit('k'), lit('exact')] }, lit(1)] };
    const pinned = { tables: { t: { package: 'p', digest: 'sha256-' + '0'.repeat(64) } } };
    const caught = (fn) => { try { fn(); return null; } catch (e) { return e; } };
    const overflows = (doc, packages, n) => {
      const e = caught(() => evaluator({ inputs: {}, ...doc }, {}, packages).ev(n));
      return e instanceof EvaluationError && e.message === 'integer overflow';
    };
    // Typing reads a package's columns, so an unresolved package is a tool error before any expression runs.
    const unresolved = caught(() => evaluator({ inputs: {}, ...pinned }, {}, {}));
    return overflows({ tables: { t: table } }, {}, plusOne) && overflows(pinned, { t: table }, plusOne)
      && overflows(pinned, { t: table }, { op: 'if', args: [lit(true), plusOne, lit(1)] })
      && !!unresolved && !(unresolved instanceof EvaluationError) && /package for table t is not resolved/.test(unresolved.message); }],
  ['a step is tested exactly through integers: mod(round(length / 1 mm), 200) == 0 holds at 1400 mm', () => {
    const doc = lowered({ inputs: { length: { type: 'length', default: { q: '1400', u: 'mm' } } } });
    const v = (t) => evaluator(doc, {}).ev(exprOf(t));
    return v('= round(length / 200 mm) * 200 mm == length') === false && v('= mod(round(length / 1 mm), 200) == 0') === true; }],
  ['nearest and range lookups; a lookup on a catalog table or an unknown table is a load error', () => {
    const t = { keys: ['k'], columns: { k: { role: 'lookup', type: 'length' }, v: { role: 'lookup', type: 'integer' } }, rows: { a: { k: len('1'), v: 10 }, b: { k: len('2'), v: 20 }, c: { k: len('3'), v: 30 } } };
    const doc = (mode) => lowered({ tables: { t }, derived: { x: { type: 'integer', expr: `= lookup(t, [k], "v", "${mode}")` } }, inputs: { k: { type: 'length', default: len('2.5') } } });
    const at = (mode, k) => evaluator(doc(mode), { k }).ev(ref('x'));
    return at('nearest', 2.5) === 20 && at('nearest', 2.6) === 30 && at('range', 2.9) === 20 && at('range', 3) === 30 && throws(() => at('range', 0.5))
      && throws(() => at('exact', 2.5)) && throws(() => lowered({ tables: { t: { catalog: 'example.org/x' } }, derived: { x: { type: 'length', expr: '= lookup(t, [1], "v", "exact")' } } }))
      && throws(() => lowered({ derived: { x: { type: 'length', expr: '= lookup(u, [1], "v", "exact")' } } })); }],
  ['a cutOut envelope is an extrude of a circle, lowered like any op', () => {
    const { e } = lowered({ interface: { envelopes: { e: { kind: 'cutOut', op: 'extrude', profile: { op: 'circle', radius: '= 1 m' }, depth: '= 1 m' } } } }).interface.envelopes;
    return isLit(e.depth, true) && isLit(e.profile.radius, true); }],
  ['load errors: an extrude envelope of another kind and a cutOut of another op, profile or member, an unknown input type or member, a field of an input, a schedulable input without uri, an enum id "11", pow beyond 16', () => [
    { interface: { envelopes: { e: { kind: 'installation', op: 'extrude', profile: { op: 'circle', radius: '= 1 m' }, depth: '= 1 m' } } } },
    { interface: { envelopes: { e: { kind: 'clearance', op: 'block', x: '= [0 m, 1 m]' } } } },
    { interface: { envelopes: { e: { kind: 'cutOut', op: 'block', x: '= [0 m, 1 m]' } } } },
    { interface: { envelopes: { e: { kind: 'cutOut', op: 'extrude', profile: { op: 'rectangle', x: '= 1 m', y: '= 1 m' }, depth: '= 1 m' } } } },
    { interface: { envelopes: { e: { kind: 'cutOut', op: 'extrude', profile: { op: 'circle', radius: '= 1 m' }, depth: '= 1 m', emit: false } } } },
    { inputs: {}, enums: { T: ['11'] } }, { inputs: {}, derived: { x: { type: 'integer', expr: '= pow(2, 17)' } } },
  ].every((d) => throws(() => lower(d))) && [
    [{ inputs: { w: { type: 'colour', optional: true } } }, /unknown input type/],
    [{ inputs: { w: { type: 'length', optional: true, allowed: [] } } }, /unknown member allowed/],
    [{ inputs: { t: { type: { enum: 'T' }, optional: true } }, enums: { T: ['a'] }, derived: { x: { type: 'string', expr: '= t.code' } } }, /t has no field code/],
    [{ inputs: { w: { type: 'length', optional: true, schedulable: true } } }, /schedulable input needs a uri/],
    [{ inputs: { w: { type: 'length', optional: true, uri: 'http://example.org/p' } } }, /not an absolute https URI/],
  ].every(([d, re]) => rejects(d, re)) && lowered({ inputs: { p: { type: 'power', default: { q: '1.2', u: 'kW' } } } }).inputs.p.type === 'power'],
  ['a document nested beyond the depth cap is a load error, not a crash', () => {
    let op = { op: 'block', id: 'b' }; for (let i = 0; i < 5000; i++) op = { op: 'group', id: `g${i}`, ops: [op] };
    let x = 1; for (let i = 0; i < 20000; i++) x = [x];
    return throws(() => lowered({ representations: [{ identifier: 'Body', ops: [op] }] })) && throws(() => lowered({ flex: x })); }],
  ['units kW, K, bar and l/s convert to SI', () => {
    const q = (u, v) => evaluator({ inputs: {} }, {}).ev(exprOf({ q: v, u }));
    return q('kW', '1.5') === 1500 && q('K', '20') === 20 && q('bar', '3') === 300000 && q('l/s', '0.25') === 0.00025
      && jcs(exprOf({ q: '1', u: 'l/s' }).args[1]) === jcs({ m: 3, s: -1 }); }],
  ['a port with when is absent when it is false; code and connectionTypes are expressions; a cable port may omit size', () => {
    const d = lowered({ inputs: { hood: { type: 'length', optional: true } }, interface: { ports: {
      a: { when: '= isSet(hood)', frame: '= f', domain: 'PIPE', flow: 'SINK', size: '= 1 m' },
      b: { frame: { origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, 0, 0] }, domain: 'CABLE', flow: 'SINK', code: '= if(isSet(hood), "2", "1")',
        connectionTypes: ['https://example.org/ct'] } } } });
    const ports = evalPorts(d, evaluator(d, {}).ev);
    return jcs(Object.keys(ports)) === '["b"]' && ports.b.code === '1' && jcs(ports.b.connectionTypes) === '["https://example.org/ct"]' && !('size' in ports.b)
      && throws(() => lowered({ interface: { ports: { c: { frame: '= f', domain: 'PIPE', flow: 'SINK' } } } }))
      && throws(() => lowered({ interface: { ports: { c: { frame: '= f', domain: 'PIPE', flow: 'SINK', size: '= 1 m', bogus: 'x' } } } })); }],
  ['a place in a repeat without a key draws an element from outside once, and the keys of two repeats name no child', () => {
    const n = (x) => ({ op: 'lit', args: [x] });
    const leg = { op: 'element', id: 'leg', class: 'IfcMember' }; const put = { op: 'place', id: 'p', of: ['leg'] };
    const rep = (id, body, count, key) => ({ op: 'repeat', id, index: 'j', count: n(count), max: 5, ...(key && { key: n(key) }), body });
    const names = (...ops) => { try { return [...generatedSites([{ identifier: 'Body', ops }], (l, x) => x.args[0]).keys()].join(); } catch (e) { return e.message; } };
    return names(leg, rep('r', put, 1)) === 'leg' && /twice$/.test(names(leg, rep('r', put, 2))) && names(rep('r', leg, 1, 'a')) === 'leg:a'
      && names(leg, rep('r', rep('s', put, 1, 'a'), 1, 'b')) === 'leg'&& ['a', undefined].every((k) => names(rep('r', { op: 'group', id: 'g', ops: [leg, rep('s', put, 1, k)] }, 1, 'b')) === 'leg:b') && /under a nested repeat/.test(names(rep('r', rep('s', leg, 1, 'a'), 1, 'b'))); }],
  ['handedness reads as a bare name, normal by default', () => {
    const d = lowered({ derived: { m: { type: 'boolean', expr: '= handedness == "mirrored"' } } });
    return evaluator(d, {}).ev(ref('m')) === false && evaluator(d, {}, {}, { handedness: 'mirrored' }).ev(ref('m')) === true; }],
  ['a property may state a display unit; bare, mm and cm forms share one evaluation digest, at the top level and on an element op', () => {
    const d = lowered({ properties: { 'x::P': { expr: '= 1 m', displayUnit: 'mm' } } });
    const forms = ['= 1 m', { expr: '= 1 m', displayUnit: 'mm' }, { expr: '= 1 m', displayUnit: 'cm' }];
    const one = (make) => new Set(forms.map((p) => evaluationDigest(lowered(make({ 'x::P': p }))))).size === 1;
    return isLit(d.properties['x::P'].expr, true) && d.properties['x::P'].displayUnit === 'mm'
      && one((properties) => ({ properties }))
      && one((properties) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'element', id: 'e', class: 'IfcMember', properties }] }] }))
      && throws(() => lowered({ properties: { 'x::P': { expr: '= 1 m', unit: 'mm' } } })); }],
  ['an ifcProperty names a Pset_ property, once per node, and is metadata: with and without it one evaluation digest', () => {
    const P = { set: 'Pset_A', name: 'X' }; const doc = (inp, prop) => lowered({ inputs: { w: { type: 'length', default: len('1'), ...inp } }, properties: { 'x::P': prop } });
    const plain = doc({}, '= w'); const named = doc({ ifcProperty: P }, { expr: '= w', ifcProperty: { ...P, name: 'Y' } });
    const child = (properties) => lowered({ properties: { 'x::P': { expr: '= 1 m', ifcProperty: P } }, representations: [{ identifier: 'Body', ops: [{ op: 'element', id: 'e', class: 'IfcMember', properties }] }] });
    return named.inputs.w.ifcProperty.name === 'X' && evaluationDigest(plain) === evaluationDigest(named) && digestOf(plain) !== digestOf(named)
      && throws(() => doc({ ifcProperty: P }, { expr: '= w', ifcProperty: P }))
      && ['Qto_A', 'Pset_', 'pset_A', '', 5].every((set) => throws(() => doc({ ifcProperty: { ...P, set } }, '= w')) && throws(() => doc({}, { expr: '= w', ifcProperty: { ...P, set } })))
      && [{ set: 'Pset_A' }, { name: 'X' }, { ...P, name: '' }, { ...P, type: 'single' }, 'Pset_A.X', [P], null].every((ifcProperty) => throws(() => doc({ ifcProperty }, '= w')))
      && !throws(() => child({ 'x::P': { expr: '= 1 m', ifcProperty: P } }))
      && throws(() => child({ 'x::P': { expr: '= 1 m', ifcProperty: P }, 'x::Q': { expr: '= 1 m', ifcProperty: P } })); }],
  ['a flex case takes typed literals only: a stored number, 0 included, or member id fails it, and a material is {uri} or the bare URI', () => {
    const doc = { enums: { E: ['x', 'y'] }, inputs: { w: { type: 'length', default: len('1') }, n: { type: 'integer', default: 1 },
      e: { type: { enum: 'E' }, default: { enum: 'E', member: 'x' } }, m: { type: 'material', optional: true }, s: { type: { slot: { class: 'IfcDoor', requires: {} } }, optional: true } } };
    const problems = (values) => runFlex(lowered({ ...doc, flex: [{ values, expect: {} }] }))[0].problems.join('; ');
    const uri = 'https://example.org/m';
    return problems({ w: 2 }) === 'value w: valueType' && problems({ w: 0, e: 'y' }) === 'value w: valueType; value e: valueType'
      && problems({ w: { q: '1', u: 's' } }) === 'value w: valueType' && problems({ n: '1' }) === 'value n: valueType' && problems({ s: uri }) === 'value s: valueType'
      && problems({ m: { ref: 'a' } }) === 'value m: valueType'
      && [{ w: len('2'), n: 2, e: { enum: 'E', member: 'y' } }, { m: uri }, { m: { uri } }].every((v) => problems(v) === ''); }],
  ['a flex value that does not convert to a finite double is no typed literal of its input', () => {
    const doc = { inputs: { p: { type: 'pressure', default: { q: '1', u: 'bar' } } } };
    const problems = (q, u = 'bar') => runFlex(lowered({ ...doc, flex: [{ values: { p: { q, u } }, expect: {} }] }))[0].problems.join('; ');
    const past = `2${'0'.repeat(303)}`;
    return problems(past) === 'value p: valueType' && problems('1e3') === 'value p: valueType' && problems(past, 'Pa') === '' && problems('2') === ''; }],
  ['an expected value is a literal of the value\'s type: a bare number is an integer, never a quantity', () => {
    const t = { keys: ['k'], columns: { k: { role: 'lookup', type: 'integer' }, v: { role: 'lookup', type: 'dimensionless' } }, rows: { a: { k: 1, v: { q: '0.35', u: '1' } } } };
    const doc = { enums: { E: ['x', 'y'] }, tables: { t: { package: 'example.org/a@1.0.0', digest: `sha256-${'0'.repeat(64)}` } },
      derived: { r: { type: 'dimensionless', expr: '= 0.35' }, w: { type: 'length', expr: '= 2 m' }, n: { type: 'integer', expr: '= 1' }, e: { type: { enum: 'E' }, expr: '= E.x' } },
      properties: { 'x::R': '= r', 'x::One': '= 1.0', 'x::W': '= w', 'x::N': '= n', 'x::T': '= lookup(t, [1], "v", "exact")' } };
    const wrong = (member, id, want) => runFlex(lowered({ ...doc, flex: [{ values: {}, expect: { [member]: { [id]: want } } }] }), { t })[0].problems.join('; ');
    const q = (v, u = '1') => ({ q: v, u });
    const good = [['derived', 'r', q('0.35')], ['derived', 'r', q('0.35', 'm/m')], ['derived', 'w', q('2000', 'mm')], ['derived', 'n', 1], ['derived', 'e', { enum: 'E', member: 'x' }],
      ['properties', 'x::R', q('0.35')], ['properties', 'x::One', q('1')], ['properties', 'x::W', q('2', 'm')], ['properties', 'x::N', 1], ['properties', 'x::T', q('0.35')]];
    const bare = [['derived', 'r', 0.35], ['derived', 'w', 2], ['properties', 'x::R', 0.35], ['properties', 'x::One', 1], ['properties', 'x::W', 2], ['properties', 'x::T', 0.35]];
    const other = [['derived', 'n', q('1')], ['derived', 'w', q('2', 's')], ['derived', 'e', 'x'], ['properties', 'x::N', q('1')],
      ['derived', 'w', { ...q('2', 'm'), note: 'x' }], ['properties', 'x::W', { ...q('2', 'm'), note: 'x' }], ['derived', 'e', { enum: 'E', member: 'x', z: 1 }]];
    return good.every((c) => wrong(...c) === '') && bare.every((c) => /is not a literal of the value's type; a quantity has a unit, as \{"q": "0\.35", "u": "1"\}/.test(wrong(...c)))
      && other.every((c) => /is not a literal of the value's type$/.test(wrong(...c))) && wrong('derived', 'r', 0.5) === 'r: expected 0.5, computed 0.35'; }],
  ['an expected property whose type is pending is not judged, and the case does not pass', () => {
    const doc = { language: 'ifcx-param/1.2', properties: { 'x::P': '= if(true, 2 m, length(1))' } };
    return [2, { q: '2', u: 's' }, { q: '2', u: 'm' }].every((want) => runFlex(lowered({ ...doc, flex: [{ values: {}, expect: { properties: { 'x::P': want } } }] }))[0].problems.join() === "property x::P: not judged, the tools cannot work out the value's type"); }],
  ['flex cases check ranges, steps, ports, properties and expected errors', () => {
    const base = { inputs: { w: { type: 'length', default: len('1'), range: [len('0.4'), len('3')], step: { q: '100', u: 'mm' } } },
      properties: { 'x::W': '= w' }, interface: { ports: { p: { frame: { origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, 0, 0] }, domain: 'PIPE', flow: 'SINK', size: '= w' } } } };
    const run = (c) => runFlex(lowered({ ...base, flex: [c] }))[0].problems.length === 0;
    return run({ values: { w: len('3.25') }, expect: { error: 'range', geometry: 'none' } }) && run({ values: { w: len('1.45') }, expect: { error: 'step', geometry: 'none' } })
      && run({ values: { w: len('1.4') }, expect: { properties: { 'x::W': len('1.4') } } }) && !run({ values: { w: len('3.25') }, expect: {} })
      && !run({ values: { w: len('1.4') }, expect: { properties: { 'x::W': len('1.5') } } }) && !run({ values: { w: len('1.4') }, expect: { properties: { 'x::Q': len('1.4') } } })
      && run({ values: { w: len('1') }, expect: { ports: { p: { frame: { origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, 0, 0] }, domain: 'PIPE', flow: 'SINK', size: 1 } } } })
      && !run({ values: { w: len('1') }, expect: { ports: {} } }); }],
  ['a rejected value or an error reaching a port or property means no geometry, whatever the case expects', () => {
    const base = { inputs: { w: { type: 'length', default: len('1'), range: [len('0.4'), len('3')] } },
      properties: { 'x::W': '= 1 / (w - 1 m)' }, interface: { ports: { p: { frame: { origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, 0, 0] }, domain: 'PIPE', flow: 'SINK', size: '= abs(1 / (w - 2 m))' } } } };
    const run = (c) => runFlex(lowered({ ...base, flex: [c] }))[0].problems.length === 0;
    return run({ values: { w: len('3.25') }, expect: { error: 'range', geometry: 'none' } }) && !run({ values: { w: len('3.25') }, expect: { error: 'range' } })
      && run({ values: { w: len('1') }, expect: { error: 'evaluation', geometry: 'none' } }) && !run({ values: { w: len('1') }, expect: { error: 'evaluation' } })
      && run({ values: { w: len('2') }, expect: { error: 'evaluation', geometry: 'none' } }) && !run({ values: { w: len('2') }, expect: { error: 'evaluation' } })
      && run({ values: { w: len('1.5') }, expect: {} }) && !run({ values: { w: len('1.5') }, expect: { geometry: 'none' } }); }],
  ['a flex case evaluates ifc.occurrence: a value outside its bound, or one that fails, is the evaluation error it expects; ifc.type is not evaluated', () => {
    const base = { class: 'IfcMechanicalFastener', inputs: { w: { type: 'length', default: len('1') } }, ifc: { occurrence: { NominalLength: '= w', Tag: '= format(1 / (w / 1 m - 2), "0.0")' }, type: { NominalDiameter: '= 0 m * 1' } } };
    const problems = (w, expect) => runFlex(lowered({ ...base, flex: [{ values: { w: len(w) }, expect }] }))[0].problems.join('; ');
    const code = (w) => { const d = lowered(base); try { evalIfc(d, 'occurrence', evaluator(d, { w }).ev); } catch (e) { return e.code; } };
    return problems('1', {}) === '' && ['0', '-1', '2'].every((w) => problems(w, { error: 'evaluation', geometry: 'none' }) === '' && problems(w, {}) !== '')
      && code(0) === 'ifcBound' && code(1) === undefined; }],
  ['a computed ifc enumeration value that is no member is ifcEnumeration, on either node, and the evaluation error a flex case expects', () => {
    const base = { class: 'IfcSlab', inputs: { k: { type: 'string', default: 'BASE' } }, ifc: { occurrence: { PredefinedType: '= concat(k, "SLAB")' }, type: { PredefinedType: '= concat(k, "SLAB")' } } };
    const problems = (k, expect) => runFlex(lowered({ ...base, flex: [{ values: { k }, expect }] }))[0].problems.join('; ');
    const code = (node, k) => { const d = lowered(base); try { evalIfc(d, node, evaluator(d, { k }).ev); } catch (e) { return e.code; } };
    return problems('BASE', {}) === '' && problems('BAN', { error: 'evaluation', geometry: 'none' }) === '' && problems('BAN', {}) !== ''
      && ['occurrence', 'type'].every((n) => code(n, 'BAN') === 'ifcEnumeration' && code(n, 'BASE') === undefined); }],
  ['after any evaluation error no port or property is written or compared; a case with a tool error reports only its tool errors, in any order', () => {
    const w = { w: { type: 'length', default: len('1'), range: [len('0'), len('3')] } };
    const n = { n: { type: 'string', default: 'ab' } };
    const problems = (d) => runFlex(lowered(d))[0].problems.sort().join('; ');
    const written = 'evaluation ended in an error, so no ports or properties are written, but the case expects some';
    const nonZero = { checks: { nonZero: { expr: '= w > 0 m', severity: 'error' } }, properties: { 'x::R': '= 1 m / w' } };
    const port = (size) => ({ frame: { origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, 0, 0] }, domain: 'PIPE', flow: 'SINK', size });
    const ports = (order) => problems({ inputs: { ...w, ...n }, interface: { ports: Object.fromEntries(order.map((k) => [k, port({ u: '= length(n)', v: '= 1 m / (w - 1 m)' }[k])])) },
      flex: [{ values: {}, expect: { error: 'evaluation', geometry: 'none' } }] });
    return problems({ inputs: w, ...nonZero, flex: [{ values: { w: len('0') }, expect: { checks: { nonZero: 'fail' }, geometry: 'none' } }] }) === ''
      && problems({ inputs: w, ...nonZero, flex: [{ values: { w: len('0') }, expect: { checks: { nonZero: 'fail' }, geometry: 'none', properties: { 'x::R': len('1') } } }] }) === written
      && problems({ inputs: w, ...nonZero, flex: [{ values: { w: len('5') }, expect: { error: 'range', geometry: 'none', properties: { 'x::R': len('1') } } }] }) === written
      && problems({ inputs: { ...w, ...n }, derived: { d: { type: 'length', expr: '= w' } }, properties: { 'x::L': '= length(n)' },
        flex: [{ values: {}, expect: { derived: { d: len('1') } } }] }) === 'property x::L: evaluator does not implement length'
      && problems({ inputs: w, properties: { 'x::A': '= 1 m / (w - 1 m)', 'x::B': '= w' },
        flex: [{ values: { w: len('1') }, expect: { error: 'evaluation', geometry: 'none', properties: { 'x::B': len('7') } } }] }) === written
      && ports(['u', 'v']) === 'port u: evaluator does not implement length' && ports(['v', 'u']) === ports(['u', 'v'])
      && problems({ inputs: { ...w, ...n }, derived: { d: { type: 'length', expr: '= w' } }, checks: { c: { expr: '= length(n) > 0', severity: 'error' }, k: { expr: '= w > 0 m', severity: 'warning' } },
        flex: [{ values: {}, expect: { derived: { d: len('2') }, checks: { k: 'fail' } } }] }) === 'check c: evaluator does not implement length'
      && problems({ inputs: { ...w, ...n }, checks: { c: { expr: '= length(n) > 0', severity: 'error' } }, flex: [{ values: {}, expect: { checks: { c: 'pass' } } }] }) === 'check c: evaluator does not implement length'
      && problems({ inputs: { ...w, ...n }, checks: { c: { expr: '= length(n) > 0', severity: 'error' } }, flex: [{ values: {}, expect: { geometry: 'none' } }] }) === 'check c: evaluator does not implement length'
      && [true, 5, []].every((m) => problems({ inputs: w, ...nonZero, flex: [{ values: { w: len('0') }, expect: { checks: { nonZero: 'fail' }, geometry: 'none', ports: m } }] }) === written); }],
  ['a fault in one flex case stays in that case', () => {
    const [bad, good] = runFlex({ inputs: {}, flex: [{ values: null, expect: {} }, { values: {}, expect: {} }] });
    return runFlex({ inputs: {}, checks: { c: null }, flex: [{ values: {}, expect: {} }] })[0].problems.join().startsWith('case: ')
      && bad.problems.length === 1 && bad.problems[0].startsWith('case: ') && good.problems.length === 0; }],
  ['a malformed expected literal, a __proto__ key, an unevaluable port and empty expectations are each reported once or not at all', () => {
    const w = { w: { type: 'length', default: len('1') } };
    const port = (size) => ({ frame: { origin: [0, 0, 0], axis: [0, 0, 1], refDirection: [1, 0, 0] }, domain: 'PIPE', flow: 'SINK', size });
    const proto = (v) => JSON.parse(`{"__proto__": ${JSON.stringify(v)}}`);
    const flex = (d, ...cases) => runFlex(lowered({ inputs: w, ...d, flex: cases })).map((r) => r.problems.join('; '));
    const [furlong, next] = flex({ properties: { 'x::W': '= w' } }, { values: {}, expect: { properties: { 'x::W': { q: '1', u: 'furlong' } } } }, { values: {}, expect: { properties: { 'x::W': len('2') } } });
    return furlong === 'property x::W: unknown unit furlong' && next === 'property x::W: expected 2, computed 1'
      && flex({ properties: proto('= w') }, { values: {}, expect: { properties: proto(len('2')) } })[0] === 'property __proto__: expected 2, computed 1'
      && flex({ interface: { ports: proto(port('= w')) } }, { values: {}, expect: { ports: proto({ ...port(1), size: 1 }) } })[0] === ''
      && flex({ inputs: { ...w, n: { type: 'string', default: 'ab' } }, interface: { ports: { u: port('= length(n)') } } }, { values: {}, expect: { ports: { u: {} } } })[0] === 'port u: evaluator does not implement length'
      && flex({ checks: { c: { expr: '= w > 1 m', severity: 'error' } } }, { values: {}, expect: { checks: { c: 'fail' }, geometry: 'none', ports: {}, properties: {} } })[0] === ''
      && [[], null, 5, true, [{ 'x::W': len('1') }], 'ab'].every((m) => flex({ properties: { 'x::W': '= w' } }, { values: {}, expect: { properties: m } })[0] === 'properties: expected a map')
      // Also once when the case ends in an error.
      && [[], null, 5].every((m) => flex({ checks: { c: { expr: '= w > 1 m', severity: 'error' } } }, { values: {}, expect: { checks: { c: 'fail' }, geometry: 'none', properties: m } })[0] === 'properties: expected a map')
      && flex({ properties: { q: '= w', u: '= w' } }, { values: {}, expect: { properties: { q: len('1'), u: len('1') } } })[0] === ''
      && flex({ derived: { d: { type: 'length', expr: '= w' } } }, { values: {}, expect: { derived: { q: len('1'), d: len('2') } } })[0] === 'd: expected 2, computed 1; derived q: not declared'
      && flex({ inputs: { w: { ...w.w, range: [len('0'), len('3')] } } }, { values: { w: len('5') }, expect: { error: 'range', geometry: 'none', derived: { q: len('1') } } })[0]
        === 'value rejected (range), so no derived values or checks are computed, but the case expects some; derived q: not declared'
      && flex({ inputs: { w: { ...w.w, range: [len('0'), len('3')] } }, properties: { 'x::W': '= w' }, interface: { ports: { p: port('= w') } } },
        { values: { w: len('1') }, expect: { error: 'range', ports: { p: {} }, properties: { 'x::W': len('7') } } })[0] === 'expected error range, got none'; }],
  ['identity load rules: id grammar, https classification uri, classification needs system and code', () => [
    { inputs: {}, id: 'Example.org/x' }, { inputs: {}, classification: [{ system: 'ETIM', code: 'EC1', uri: 'file:///etc/passwd' }] },
    { inputs: {}, classification: [{ system: 'ETIM' }] }, { inputs: {}, uri: 'https://user@example.org/x' },
  ].every((d) => throws(() => lower(d))) && lower({ inputs: {}, id: 'example.org/a/b', version: '1.0.0-rc.1' }).doc.version === '1.0.0-rc.1'],
  ['package accessories load rules: a map of {input id, label?}, each with one article column; an id is a string', () => {
    const pkg = JSON.parse(readFileSync(`${EX}/pipe-elbow-dims.json`, 'utf8'));
    const no = { role: 'article', accessory: 'a' };
    const load = (accessories, columns = { no }) => lower({ ...pkg, accessories, columns: { ...pkg.columns, ...columns } });
    const bad = ['junk', { a: 5 }, { a: {} }, { a: { input: null } }, { a: { input: ['finish'] } }, { a: { input: 'Finish-1' } },
      ...[5, {}, null, { en: 5 }, { 'en_US!': 'x' }].map((label) => ({ a: { input: 'finish', label } })),
      { a: { input: 'finish', article: 'A' } }, { a: { input: 'finish', extra: 1 } }, { a: { input: 'finish' }, 'b-1': { input: 'finish' } }];
    const columns = [{}, { no, second: no }, { no: { role: 'gtin', accessory: 'a' } }, { no, other: { role: 'text', accessory: 'b' } }];
    const opId = (id) => ({ inputs: {}, representations: [{ identifier: 'Body', ops: [{ id, op: 'block', x: [0, 1], y: [0, 1], z: [0, 1] }] }] });
    return bad.every((x) => throws(() => load(x))) && columns.every((x) => throws(() => load({ a: { input: 'finish' } }, x))) && [null, ['box']].every((id) => throws(() => lower(opId(id))))
      && lower(opId('box')).doc.representations[0].ops[0].id === 'box'
      && load({ a: { input: 'finish', label: { en: 'Bracket' } } }, { no, code: { ...no, role: 'gtin' }, own: { role: 'article' } }).doc.accessories.a.input === 'finish'; }],
  ['a JSON text with a duplicate member name is found; the example files have none', () =>
    duplicateKey('{"a": {"b": 1, "c": [{"d": 1}, {"d": 2}], "b": 2}}') === 'b' && duplicateKey('{"a": [{"x": 1}, {"x": 1}]}') === null
    && ['catalog-products.ifcx', 'casement-in-wall.ifcx'].every((f) => duplicateKey(readFileSync(`${EX}/${f}`, 'utf8')) === null)],
  ['truncated JSON is a parse error, not a hang: duplicateKey throws and verify.mjs exits 1 within its timeout', () => {
    const text = readFileSync(`${EX}/catalog-products.ifcx`, 'utf8').slice(0, 5000);
    const dir = mkdtempSync(join(tmpdir(), 'ifcx-param-')); const file = join(dir, 'truncated.ifcx'); writeFileSync(file, text);
    try {
      const r = spawnSync(process.execPath, [fileURLToPath(new URL('./verify.mjs', import.meta.url)), file], { timeout: 5000 });
      return throws(() => duplicateKey(text)) && throws(() => duplicateKey('{"a": "abc')) && r.status === 1 && /^FAIL cannot read .*truncated\.ifcx: /.test(r.stderr);
    } finally { rmSync(dir, { recursive: true, force: true }); } }],
  ['verify.mjs reads no file that is not UTF-8 or starts with a byte order mark', () => {
    const text = readFileSync(`${EX}/catalog-products.ifcx`);
    const dir = mkdtempSync(join(tmpdir(), 'ifcx-param-')); const file = join(dir, 'encoding.ifcx');
    const refused = (...parts) => { writeFileSync(file, Buffer.concat(parts.map((p) => Buffer.from(p))));
      const r = spawnSync(process.execPath, [fileURLToPath(new URL('./verify.mjs', import.meta.url)), file], { timeout: 5000 }); return r.status === 1 && /fileEncoding/.test(r.stderr); };
    try { return refused([0xef, 0xbb, 0xbf], text) && refused('{"data": [], "a": "', [0xe9], '"}') && !refused(text); } finally { rmSync(dir, { recursive: true, force: true }); } }],
  ['the step check covers every stepped type: angle, length with a base in another unit, integer', () => {
    const at = (inp, v) => checkValues(lowered({ inputs: { x: inp } }), { x: v });
    const deg = (q) => ({ q, u: 'deg' }); const elbow = { type: 'angle', default: deg('90'), range: [deg('15'), deg('90')], step: deg('15') };
    const mm = { type: 'length', default: len('1'), range: [len('0.4'), len('3')], step: { q: '5', u: 'mm' } };
    const n = { type: 'integer', default: 3, range: [1, 9], step: 2 };
    return at(elbow, si(deg('45'))) === null && at(elbow, si(deg('90'))) === null && at(elbow, si(deg('50'))) === 'step'
      && at(mm, 1.405) === null && at(mm, 1.4049) === 'step' && at(n, 5) === null && at(n, 4) === 'step'; }],
  ['a step of zero or below is a load error', () =>
    [{ q: '0', u: 'mm' }, { q: '-10', u: 'mm' }, 0].every((step) => throws(() => lowered({ inputs: { w: { type: 'length', default: len('1'), step } } })))
    && lowered({ inputs: { w: { type: 'length', default: len('1'), step: { q: '10', u: 'mm' } } } }).inputs.w.step.q === '10'],
  ['a default, range bound or step past the largest finite double in SI is a load error', () => {
    const bar = (zeros) => ({ q: `2${'0'.repeat(zeros)}`, u: 'bar' });
    const doc = (members) => ({ inputs: { p: { type: 'pressure', optional: true, ...members } } });
    return [{ default: bar(303) }, { range: [bar(0), bar(303)] }, { step: bar(303) }].every((m) => rejects(doc(m), /is not a literal of the input's type/))
      && lowered(doc({ default: bar(302) })).inputs.p.default.u === 'bar'; }],
  ['a cell of an input column takes the units of its input\'s own literals; a lookup cell takes every unit', () => {
    const inputs = { p: { type: 'pressure', default: { q: '1', u: 'bar' } }, f: { type: 'volumetricFlow', default: { q: '1', u: 'l/s' } },
      r: { type: 'dimensionless', default: { q: '0.35', u: '1' } }, w: { type: 'length', default: len('1') } };
    const doc = (id, cell) => ({ inputs, tables: { t: { columns: { [id]: { role: 'input' } }, rows: { a: { [id]: cell } } } } });
    const cellOf = (q, u) => ({ q, u });
    const good = [['p', cellOf('250', 'mbar')], ['f', cellOf('36', 'm3/h')], ['r', cellOf('1', '1')], ['w', cellOf('600', 'mm')]];
    const bad = [['p', cellOf('1200', 'N/mm2')], ['f', cellOf('600', 'l/min')], ['r', cellOf('1', 'm/m')], ['r', 1], ['w', cellOf('600', 'mm.m/m')], ['w', cellOf('1', 'kg')], ['p', cellOf(`2${'0'.repeat(303)}`, 'bar')]];
    const lookup = { tables: { t: { keys: ['k'], columns: { k: { role: 'lookup', type: 'volumetricFlow' } }, rows: { a: { k: cellOf('600', 'l/min') } } } } };
    return good.every(([id, c]) => lowered(doc(id, c))) && bad.every(([id, c]) => rejects(doc(id, c), /\/rows\/a\/\w: not a literal/)) && !!lowered({ inputs: {}, ...lookup }); }],
  ['a cell that is null or left out is a load error where the input has a default, and unset where it has none', () => {
    const inputs = { w: { type: 'length', default: len('1') }, m: { type: 'material', default: { uri: 'https://example.org/oak' } }, n: { type: 'integer', optional: true } };
    const columns = { w: { role: 'input' }, m: { role: 'input' }, n: { role: 'input' } };
    const at = (rows, more = {}) => inlineTableErrors({ inputs, tables: { t: { columns: { ...columns, ...more }, rows } } }).map((e) => e.path.replace('#/tables/t', '')).join();
    const full = { w: len('2'), m: { uri: 'https://example.org/ash' } };
    const wide = Object.fromEntries(Array.from({ length: 1000 }, (_, i) => [`a${i}`, { role: 'lookup', type: 'integer' }]));
    const thousand = Object.fromEntries(Array.from({ length: 1000 }, (_, i) => [`r${i}`, {}]));
    return at({ a: full, b: { ...full, n: null } }) === '' && at({ a: { ...full, w: null }, b: {} }) === '/rows/a/w,/rows/b/m,/rows/b/w'
      && at(thousand, wide) === '' && at({ ...thousand, r7: { w: null } }, wide) === ',/rows/r7/w'; }],
  ['a placed repeat shadows only its own index and restores it even on failure', () => {
    const e = evaluator({ inputs: {} }, {});
    return e.withIndex('i', 4, () => e.withIndex('j', 3, () =>
      e.withIndex('i', 7, () => e.ev(ref('i')) === 7 && e.ev(ref('j')) === 3)
      && throws(() => e.withIndex('i', 8, () => e.ev(ref('missing'))))
      && e.ev(ref('i')) === 4)) && throws(() => e.ev(ref('i'))); }],
  ['a derived value read inside a repeat does not see the repeat index', () => {
    const e = evaluator(lowered({ derived: { d: { type: 'length', expr: '= i * 1 m' } } }), {});
    return throws(() => e.evWith({ i: 2 }, ref('d'))) && throws(() => e.ev(ref('d'))); }],
  ['a row with a null key cell is skipped by nearest, range and exact lookups', () => {
    const t = { keys: ['k'], columns: { k: { role: 'lookup', type: 'length' }, v: { role: 'lookup', type: 'integer' } },
      rows: { z: { k: null, v: 0 }, a: { k: len('1'), v: 10 }, b: { k: len('2'), v: 20 } } };
    const at = (mode, k) => evaluator(lowered({ tables: { t }, inputs: { k: { type: 'length', default: len('1') } },
      derived: { x: { type: 'integer', expr: `= lookup(t, [k], "v", "${mode}")` } } }), { k }).ev(ref('x'));
    return at('nearest', 0.1) === 10 && throws(() => at('range', 0.5)) && at('exact', 2) === 20; }],
  ['a derived value, an interface output and a lookup or property column need a value type', () => [
    { derived: { a: { type: 'colour', expr: 1 } } }, { derived: { a: { expr: 1 } } }, { derived: { a: { type: { enum: 'Nope' }, expr: 1 } } },
    { interface: { outputs: { o: { type: 'colour', expr: 1 } } } },
    { tables: { t: { keys: ['k'], columns: { k: { role: 'lookup', type: 'colour' } }, rows: {} } } },
    { tables: { t: { columns: { p: { role: 'property', property: 'x::P' } }, rows: {} } } },
    { kind: 'package', for: 'example.org/a', columns: { k: { role: 'lookup', type: 'colour' } }, rows: {} },
  ].every((d) => rejects({ inputs: {}, ...d }, /is not a value type/))
    && lowered({ kind: 'package', for: 'example.org/a', columns: { k: { role: 'lookup', type: { enum: 'DN' } } }, rows: {} }).columns.k.type.enum === 'DN'],
  ['a property column needs a property and an https uri, in a table and in a package', () => {
    const column = { role: 'property', type: 'mass', property: 'org.example::prop::Mass', uri: 'https://example.org/mass' };
    const documents = (c) => [{ inputs: {}, tables: { t: { columns: { c }, rows: {} } } }, { kind: 'package', for: 'example.org/a', columns: { c }, rows: {} }];
    const without = (member) => { const { [member]: _, ...rest } = column; return rest; };
    return documents(column).every((d) => !throws(() => lowered(d)))
      && documents(without('property')).every((d) => rejects(d, /needs a property/))
      && [without('uri'), { ...column, uri: 'http://example.org/mass' }].every((c) => documents(c).every((d) => rejects(d, /c\.uri is not an absolute https URI/))); }],
  ['the silencer flex cases, which no IFCX file bakes, pass bit-exact', () => runFlex(source('splitter-silencer.json')).every((r) => !r.problems.length)],
  ['the window, door and stair flex cases, which read host context, pass bit-exact', () =>
    ['casement-window.json', 'interior-door.json', 'stair.json'].every((f) => runFlex(source(f)).every((r) => !r.problems.length))],
  ['a language other than the four release strings is a load error; each release string loads', () =>
    ['ifcx-param/1.4', 'ifcx-param/2.0', 'ifcx-param/1', 1].every((language) => throws(() => lowered({ language })))
    && RELEASES.every((r) => lowered({ language: `ifcx-param/${r}` }).language === `ifcx-param/${r}`)],
  ['in a v1.0 document a context member, on the definition or on a use op, and a field path are load errors; in v1.1 they load', () => {
    const v10 = { language: 'ifcx-param/1.0' }; const v11 = { language: 'ifcx-param/1.1' };
    const ctx = { context: { host: HOST } };
    const use = { ...ctx, representations: [{ identifier: 'Body', ops: [{ op: 'use', id: 'u', slot: 's', context: ['host'] }] }] };
    const field = { ...ctx, derived: { t: { type: 'length', expr: '= host.thickness' } } };
    return [ctx, use, field].every((d) => throws(() => lowered({ ...v10, ...d })) && !throws(() => lowered({ ...v11, ...d })))
      && lowered({ ...v10, derived: { m: { type: 'boolean', expr: '= handedness == "mirrored"' } } }).derived.m.expr.op === '=='; }],
  ['a shared use in a repeat body, at any depth, needs v1.1; an element there, nested or not, needs v1.3', () => {
    const rep = (body) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'repeat', id: 'r', count: 2, max: 2, index: 'i', key: '= "k"', body }] }] });
    const shared = [{ op: 'use', id: 'u', slot: 's', shared: true }, { op: 'group', id: 'g', ops: [{ op: 'use', id: 'u', slot: 's', shared: true }] }];
    const element = [{ op: 'element', id: 'e', class: 'IfcMember' }, { op: 'group', id: 'g', ops: [{ op: 'element', id: 'e', class: 'IfcMember' }] },
      { op: 'repeat', id: 'q', count: 2, max: 2, index: 'j', key: '= "k"', body: { op: 'element', id: 'e', class: 'IfcMember' } }];
    return shared.every((b) => !loads('1.0', rep(b)) && loads('1.1', rep(b)))
      && element.every((b) => ['1.1', '1.2'].every((r) => rejects({ language: `ifcx-param/${r}`, inputs: {}, ...rep(b) }, /form elementInRepeat needs ifcx-param\/1\.3/)) && loads('1.3', rep(b)))
      && loads('1.0', rep({ op: 'use', id: 'u', slot: 's' })); }],
  ['emit false on a shared use, or on an op that holds one, is a load error in every release, unless a place or mirror draws it', () => {
    const use = (more = {}) => ({ op: 'use', id: 'u', slot: 's', shared: true, ...more });
    const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
    const group = (...ops) => ({ op: 'group', id: 'g', emit: false, ops });
    const hidden = [use({ emit: false }), use({ emit: false, when: false }), group(use()), group({ op: 'group', id: 'h', ops: [use()] })];
    const drawn = (o) => [{ op: 'place', id: 'p', of: [o.id] }, { op: 'mirror', id: 'p', of: [o.id], plane: { x: '= 0 m' } }];
    return hidden.every((o) => ['1.0', '1.1'].every((r) => rejects({ language: `ifcx-param/${r}`, inputs: {}, ...body(o) }, /emit false hides a shared use, which no place or mirror draws/))
        && drawn(o).every((p) => loads('1.1', body(o, p))))
      && [use({ emit: true }), use({ when: false }), use({ emit: false, shared: false }), group(use({ shared: false }))].every((o) => loads('1.0', body(o)))
      && rejects({ language: 'ifcx-param/1.0', inputs: {}, ...body({ op: 'union', id: 'j', of: ['g'] }, group(use())) }, /a shared use or an element in an operand/); }],
  ['each construct loads from its release and is a load error one release earlier', () => {
    const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
    const b = { op: 'block', id: 'b', x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' };
    const o = '= [0 m, 0 m, 0 m]';
    const cases = [
      ['1.1', { context: { cut: { kind: 'viewCut', provides: { height: { type: 'length' } } } } }],
      ['1.1', { datums: { a: { plane: 'x', at: '= 0 m' } } }],
      ['1.1', { interface: { outputs: { t: { type: 'length', expr: '= 1 m' } } } }],
      ['1.1', { interface: { voids: { v: b } } }],
      ['1.1', { representations: [{ identifier: 'FootPrint', targetView: 'PLAN_VIEW', ops: [
        { op: 'line', id: 'l', from: '= [0 m, 0 m]', to: '= [1 m, 0 m]', class: 'cut', style: 'frame' },
      ] }] }],
      ['1.1', { context: { host: HOST }, ...body({ op: 'use', id: 'u', slot: 's', context: ['host'] }) }],
      ['1.1', { derived: { n: { type: 'boolean', expr: { op: 'isBound', args: [ref('cut')] } } } }],
      ['1.2', { inputs: { p: { type: 'path', optional: true } } }],
      ['1.2', { derived: { n: { type: 'length', expr: '= length(1)' } } }],
      ['1.2', body({ ...b, clips: '= []' })],
      ['1.2', body({ op: 'polyline3', id: 'a', path: '= 1' })],
      ['1.2', { context: { base: { kind: 'level', provides: { elevation: { type: 'length' } } } } }],
      ['1.2', { context: { cut: { kind: 'viewCut', max: 8 } } }],
      ['1.2', { context: { j: { kind: 'joins' } } }],
      ['1.3', body({ ...b, at: { origin: o, rotate: { axis: '= [0, 0, 1]', angle: '= 10 deg' } } })],
      ['1.3', { datums: { f: { frame: { origin: o, axis: '= [0, 0, 1]', refDirection: '= [1, 0, 0]' } }, a: { plane: 'x', at: '= 0 m', in: 'f' } } }],
    ];
    return cases.every(([r, d]) => loads(r, d) && !loads(RELEASES[RELEASES.indexOf(r) - 1], d));
  }],
  ['member lists are closed in every release; a document with no language gets no release check', () => {
    const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
    const docs = [{ bogus: 1 }, body({ op: 'block', id: 'b', bogus: '= 1' }), body({ op: 'fill', id: 'f' }), { interface: { bogus: {} } },
      { datums: { a: { plane: 'x', at: '= 0 m', bogus: 'x' } } }, { context: { c: { kind: 'viewCut', bogus: true } } },
      { context: { c: { kind: 'storey' } } }, { context: { c: { from: 'level' } } }, { context: { c: { kind: 'parent' } } },
      { flex: [{ values: {}, context: { host: {} }, expect: {} }] }, { flex: [{ values: {}, context: { declared: {} }, expect: {} }] }];
    const ast = { op: 'ref', args: ['x'] };
    // Shape rules that hold with or without a declared release.
    if (![{ context: { c: {} } }, { context: { c: null } }, { context: { c: 'parent' } }, { context: { c: { from: null } } }, { context: { c: { kind: 5 } } },
      { context: { c: { kind: ['viewCut'] } } }, { context: { c: { from: 'parent', kind: 'viewCut' } } }, { context: { handedness: { kind: 'viewCut' } } },
      { context: [{ kind: 'viewCut' }] }, { context: 5 }, { flex: { a: {} } }, { flex: [5] }, { flex: [{}] }, { flex: [null] },
      { flex: [{ values: {}, expect: {}, context: [] }] }, { tables: [] }, { tables: { t: [] } }, { tables: { t: { label: ast } } },
      { tables: { t: { description: ast } } }, { kind: 'package', keys: [ast] }, { kind: 'package', for: ast }, { label: ast }, { description: { en: ast } },
      { enums: { E: [{ id: 'a', label: ast }] } }, { enums: { E: [{ id: 'a', code: ast }] } }, { kind: ast }, { kind: '= package' }, { class: '= x' }, { licence: '= x' },
      { classification: [{ system: 's', code: 'c', version: ast }] }, { classification: '= s' }, { classification: [null] }, { frameConvention: '= x' }, { manufacturer: ast }, { kind: 'package', for: '= x' }, { kind: 'package', keys: ['= x'] }, { flex: [{ values: { a: ast }, expect: {} }] }, { migrations: [{ from: '1.0.0', steps: [ast] }] },
      { tables: { t: { note: 1 } } }, { kind: 'package', rows: { r: { a: ast } } }, { kind: 'package', columns: { c: { note: ast } } },
    ].every((d) => throws(() => lowered(d)) && !loads('1.3', d))) return false;
    // Free text may begin with `=`; a path names a list item with brackets.
    const text = { classification: [{ system: 'IEC 81346-12', code: '=J1' }], disclaimer: { en: '= approx.' }, label: { en: '= x' }, manufacturer: '= Co' };
    const kept = lowered({ language: 'ifcx-param/1.0', ...text });
    if (!Object.keys(text).every((k) => jcs(kept[k]) === jcs(text[k]))) return false;
    try { lowered({ language: 'ifcx-param/1.0', ...body({ op: 'block', id: 'b', x: '= a.b' }) }); return false; } catch (e) { if (!e.message.startsWith('representations[0].ops[0].x: ')) return false; }
    try { lowered({ language: 'ifcx-param/1.3', ...body({ op: ['block'], id: 'b' }) }); return false; } catch (e) { if (!e.message.includes('representations[0].ops[0]: op ["block"] is in no release')) return false; }
    return docs.every((d) => RELEASES.every((r) => !loads(r, d)))
      && docs.slice(1, 3).every((d) => !throws(() => lowered(d)))
      && !throws(() => lowered({ language: 'ifcx-param/1.0', flex: [{ values: {}, context: { handedness: 'mirrored' }, expect: {} }] })); }],
  ['a document that declares a later release than its constructs need gets a lint warning and loads', () => {
    const w = (d) => lower({ inputs: {}, ...d }).warnings;
    return w({ language: 'ifcx-param/1.2', datums: { a: { plane: 'x', at: '= 0 m' } } }).length === 1
      && w({ language: 'ifcx-param/1.1', datums: { a: { plane: 'x', at: '= 0 m' } } }).length === 0 && w({}).length === 0
      && [...V10_SOURCES, ...LATER_SOURCES]
        .every((f) => lower(JSON.parse(readFileSync(`${EX}/${f}`, 'utf8'))).warnings.length === 0); }],
  ['a material is a bare reference to a material input: an if over two of them, a string and another input are load errors, with a part or without', () => {
    const mat = { type: 'material', default: { uri: 'https://example.org/a' } };
    const d = (material, more = {}) => ({ language: 'ifcx-param/1.0', inputs: { a: mat, b: mat, c: { type: 'boolean', default: true } },
      derived: { q: { type: 'length', expr: '= 1 m' } }, representations: [{ identifier: 'Body', ops: [{ op: 'repeat', index: 'i', count: '= 1', max: 1, body: { op: 'block', x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]', ...(material && { material }), ...more } }] }] });
    return !throws(() => lower(d())) && rejects(d(undefined, { part: 'p' }), /has a part and no material/) && ['= if(c, a, b)', '= c', '= q', '= i', 'a'].every((m) => [{}, { part: 'p' }].every((more) => rejects(d(m, more), /is not a bare reference to a material input/)))
      && !throws(() => lower(d('= a'))) && !throws(() => lower(d('= a', { part: 'p' }))); }],
  ['a profile takes no emit, true or false, in an extrude and in a cutOut envelope', () => {
    const d = (p, e = {}) => ({ language: 'ifcx-param/1.0', inputs: {}, representations: [{ identifier: 'Body', ops: [{ op: 'extrude', depth: '= 1 m', emit: false, profile: { op: 'circle', radius: '= 1 m', ...p } }] }],
      interface: { envelopes: { hole: { kind: 'cutOut', op: 'extrude', depth: '= 1 m', profile: { op: 'circle', radius: '= 1 m', ...e } } } } });
    return !throws(() => lower(d({}))) && [[{ emit: true }], [{ emit: false }], [{}, { emit: false }]].every((x) => rejects(d(...x), /circle member emit is in no release/)); }],
  ['a frame written as one expression is a load error before v1.2: the at of an op, a profile and an envelope, and the frame of a port', () => {
    const iv = '= [0 m, 1 m]'; const d = (language, at) => [
      { representations: [{ identifier: 'Body', ops: [{ op: 'block', x: iv, y: iv, z: iv, at }] }] },
      { representations: [{ identifier: 'Body', ops: [{ op: 'extrude', depth: '= 1 m', profile: { op: 'circle', radius: '= 1 m', at } }] }] },
      { representations: [{ identifier: 'Body', ops: [{ op: 'group', at, ops: [] }] }] },
      { interface: { envelopes: { e: { kind: 'installation', op: 'block', x: iv, y: iv, z: iv, at } } } },
      { interface: { ports: { p: { frame: at, domain: 'PIPE', flow: 'SINK', size: '= 1 m' } } } }].map((m) => ({ language, inputs: { c: { type: 'boolean', default: true } }, ...m }));
    return ['= c', ['= 0 m', '= 0 m', '= 0 m'], '= if(c, [0 m, 0 m, 0 m], [1 m, 0 m, 0 m])'].every((at) => ['1.0', '1.1'].every((r) => d(`ifcx-param/${r}`, at).every((x) => rejects(x, /form frameExpression needs ifcx-param\/1\.2/))) && d('ifcx-param/1.2', at).every((x) => !throws(() => lower(x))))
      && d('ifcx-param/1.0', {}).every((x) => !throws(() => lower(x))); }],
  ['a baked child name holds no / and is the name of one child: a view with a /, and one that is another entry\'s view, a dot and an id, are load errors', () => {
    const d = (...views) => ({ inputs: {}, representations: views.map((v) => ({ identifier: 'Body', ...(v && { targetView: v }), ops: [] })) });
    return [['PLAN/VIEW'], ['a', 'a.b'], ['a.b', 'a'], ['a.b', 'a.b.c']].every((v) => rejects(d(...v), /gives a baked child name/))
      && [['a', 'a.b.c', '', 'a.1', 'a.b-c', 'a.', 'b.a'], ['a.b', 'a.c', 'a.b']].every((v) => !throws(() => lower(d(...v)))); }],
  ['a frame or mirror plane of the wrong shape is a load error in every release, `rotate` before v1.3, and an enum member needs an id', () => {
    const b = { op: 'block', id: 'b', x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' };
    const o = '= [0 m, 0 m, 0 m]'; const rot = { origin: o, rotate: { axis: '= [0, 0, 1]', angle: '= 10 deg' } };
    const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
    const port = (frame) => ({ interface: { ports: { p: { frame, domain: 'PIPE', flow: 'SINK', size: '= 1 m' } } } });
    return [body({ ...b, at: { origin: o, bogus: '= 1' } }), body(b, { op: 'mirror', id: 'm', of: ['b'], plane: { x: '= 0 m', q: '= 0 m' } }),
      body(b, { op: 'mirror', id: 'm', of: ['b'], plane: {} }), port({ origin: o, bogus: '= 1' })]
      .every((d) => ['ifcx-param/1.0', 'ifcx-param/1.3'].every((language) => throws(() => lower({ language, ...d }))))
      && ['ifcx-param/1.0', 'ifcx-param/1.1', 'ifcx-param/1.2'].every((language) => throws(() => lower({ language, ...body({ ...b, at: rot }) })) && throws(() => lower({ language, ...port(rot) })))
      && !throws(() => lower({ language: 'ifcx-param/1.3', ...body({ ...b, at: rot }) })) && !throws(() => lower({ language: 'ifcx-param/1.3', ...port(rot) }))
      && throws(() => lower({ language: 'ifcx-param/1.3', ...body({ ...b, at: { origin: o, rotate: { axis: '= [0, 0, 1]', angle: '= 10 deg', bogus: '= 1' } } }) }))
      && ['ifcx-param/1.1', 'ifcx-param/1.3'].every((language) => throws(() => lower({ language, interface: { voids: { v: { ...b, at: { origin: o, bogus: '= 1' } } } } }))
        && throws(() => lower({ language, datums: { f: { frame: { origin: o, bogus: '= 1' } } } })))
      && throws(() => lower({ language: 'ifcx-param/1.0', interface: { envelopes: { e: { ...b, kind: 'installation', at: rot } } } }))
      && [[{ label: { en: 'x' } }], [1], [{ id: 5 }], { a: 1 }].every((E) => throws(() => lower({ enums: { E } }))) && throws(() => lower({ enums: null }));
  }],
  ['in a v1.0 document a member, op, op member, input type or builtin outside the v1.0 lists is a load error', () => [
    { datums: { a: { plane: 'x', at: '= 0 m' } } }, { interface: { voids: { v: { op: 'block', id: 'b' } } } },
    { interface: { outputs: { t: { type: 'length', expr: '= 1 m' } } } },
    { representations: [{ identifier: 'Body', ops: [{ op: 'line', id: 'l', from: '= [0 m, 0 m]', to: '= [1 m, 0 m]' }] }] },
    { representations: [{ identifier: 'Body', ops: [{ op: 'block', id: 'b', x: '= [0 m, 1 m]', clips: '= []' }] }] },
    { inputs: { p: { type: 'path', optional: true } } }, { derived: { n: { type: 'length', expr: '= length(1)' } } },
  ].every((d) => throws(() => lowered({ language: 'ifcx-param/1.0', ...d })))],
  ['the v1.0 examples load as v1.0; each later-release example fails to load when it declares ifcx-param/1.0', () =>
    V10_SOURCES.every((f) => source(f).language === 'ifcx-param/1.0')
    && LATER_SOURCES.every((f) => {
      const d = JSON.parse(readFileSync(`${EX}/${f}`, 'utf8')); return d.language !== 'ifcx-param/1.0' && throws(() => lower({ ...d, language: 'ifcx-param/1.0' })); })],
  ['a reversed range, or a default outside its range or off its step, is a load error; bounds are inclusive', () => {
    const w = (extra) => ({ inputs: { w: { type: 'length', ...extra } } });
    const deg = (q) => ({ q, u: 'deg' });
    return [w({ default: len('1'), range: [len('2'), len('0.5')] }), w({ default: len('3'), range: [len('0.5'), len('2')] }),
      w({ default: len('1.05'), range: [len('0.5'), len('2')], step: { q: '100', u: 'mm' } }), w({ default: len('1.05'), step: { q: '100', u: 'mm' } }),
      { inputs: { a: { type: 'angle', default: deg('50'), range: [deg('15'), deg('90')], step: deg('15') } } },
      { inputs: { n: { type: 'integer', default: 4, range: [1, 9], step: 2 } } }].every((d) => throws(() => lowered(d)))
      && !throws(() => lowered(w({ default: len('2'), range: [len('0.5'), len('2')], step: { q: '100', u: 'mm' } })))
      && !throws(() => lowered(w({ default: len('0.5'), range: [len('0.5'), len('0.5')] }))); }],
  ['an ifc value is settable on its class, of its attribute\'s value kind and within its bound, on the definition and an element op', () => {
    const d = (cls, node, ifc) => ({ class: cls, inputs: { w: { type: 'length', default: len('1') } }, enums: { DOOR: ['DOOR'] }, ifc: { [node]: ifc } });
    const loadsAs = (...a) => !throws(() => lowered(d(...a)));
    const kind = (value, of) => (a) => rejects(d(...a), new RegExp(`of type ${of}, not of value kind ${value} \\(load\\)`));
    const element = (NumberOfRisers) => ({ language: 'ifcx-param/1.3', inputs: {}, representations: [{ identifier: 'Body', ops: [{ op: 'repeat', index: 'i', count: 2, max: 2, key: '= format(i, "0")',
      body: [{ op: 'element', id: 'e', class: 'IfcStairFlight', ifc: { NumberOfRisers }, representations: [] }] }] }] });
    return [['IfcDoor', 'occurrence', { OverallWidth: '= w', Description: '= if(w > 1 m, "a", "b")' }], ['IfcDoor', 'type', { PredefinedType: 'DOOR', ParameterTakesPrecedence: '= w > 1 m' }],
      ['IfcStairFlight', 'occurrence', { NumberOfRisers: 12 }], ['IfcReinforcingBar', 'type', { CrossSectionArea: '= w * w' }]].every((a) => loadsAs(...a))
      && [0, '"x"', 2.5, '= w * w'].every((v) => !loadsAs('IfcDoor', 'occurrence', { OverallWidth: v }))
      && kind('length', '"integer"')(['IfcDoor', 'occurrence', { OverallWidth: 0 }]) && kind('length', '{"m":2}')(['IfcDoor', 'occurrence', { OverallWidth: '= 1 m * 1 m' }])
      && kind('string', '"integer"')(['IfcDoor', 'occurrence', { Tag: 7 }]) && kind('enum', '{"enum":"DOOR"}')(['IfcDoor', 'type', { PredefinedType: '= DOOR.DOOR' }])
      && kind('boolean', '"string"')(['IfcDoor', 'type', { ParameterTakesPrecedence: 'no' }]) && kind('integer', '{}')(['IfcStairFlight', 'occurrence', { NumberOfRisers: 12.5 }])
      && kind('area', '{"m":1}')(['IfcReinforcingBar', 'type', { CrossSectionArea: '= w' }])
      && rejects(d('IfcDoor', 'occurrence', { OverallWidth: len('0') }), /outside the bound of IfcPositiveLengthMeasure \(ifcBound\)/)
      && rejects(d('IfcDoor', 'type', { PredefinedType: 'BANANA' }), /not an enumeration value of IfcDoorTypeEnum/)
      && rejects(d('IfcWall', 'occurrence', { OverallWidth: '= w' }), /not settable on IfcWall/) && rejects(d(undefined, 'occurrence', { Tag: 'x' }), /not settable on undefined/)
      && rejects({ ...d('IfcDoor', 'occurrence', { OverallWidth: '= e * e' }), datums: { e: { plane: 'x', at: '= w' } } }, /of type \{"m":2\}/) && rejects(element('= i * 1.5'), /of type \{\}, not/)
      && !throws(() => lower(element('= i + 1'))) && rejects(element('12'), /not of value kind integer/); }],
  ['a window type takes PartitioningType but not Sizeable, ConstructionType or OperationType, which IfcWindowType lacks', () =>
    ['Sizeable', 'ConstructionType', 'OperationType'].every((k) => throws(() => lowered({ class: 'IfcWindow', ifc: { type: { [k]: '= "X"' } } })))
    && !throws(() => lowered({ class: 'IfcWindow', ifc: { type: { PartitioningType: '= "SINGLE_PANEL"' } } }))],
  ['lowering writes every enum member as an object; a string member and {id} give one canonical document', () => {
    const a = lowered({ enums: { E: ['x', { id: 'y', label: { en: 'Y' } }] } }); const b = lowered({ enums: { E: [{ id: 'x' }, { id: 'y', label: { en: 'Y' } }] } });
    return jcs(a) === jcs(b) && jcs(a.enums.E[0]) === '{"id":"x"}' && jcs(lowered(a)) === jcs(a); }],
  ['a representation identifier loads from its release; any other identifier is in no release', () => {
    const rep = (identifier) => ({ representations: [{ identifier, targetView: 'PLAN_VIEW', ops: [] }] });
    return ['Body', 'Clearance'].every((i) => loads('1.0', rep(i)))
      && ['FootPrint', 'Annotation'].every((i) => !loads('1.0', rep(i)) && loads('1.1', rep(i)))
      && !loads('1.1', rep('Axis')) && loads('1.2', rep('Axis'))
      && ['Plan', 'body', 5].every((i) => RELEASES.every((r) => !loads(r, rep(i))))
      && rejects({ language: 'ifcx-param/1.1', inputs: {}, representations: [{ identifier: 'Body', ops: [{ op: 'element', id: 'e', class: 'IfcMember', representations: [{ identifier: 'Axis', ops: [] }] }] }] },
        /identifier Axis needs ifcx-param\/1\.2/); }],
  ['the members of an anchor and of an interface output are closed lists', () =>
    [{ interface: { anchors: { a: { point: '= [0 m, 0 m, 0 m]', foo: 1 } } } }, { interface: { anchors: { a: { point: '= [0 m, 0 m, 0 m]', expr: '= 1' } } } },
      { interface: { outputs: { t: { type: 'length', expr: '= 1 m', foo: 1 } } } }, { interface: { outputs: { t: { type: 'length', expr: '= 1 m', point: '= 1' } } } }]
      .every((d) => throws(() => lowered({ language: 'ifcx-param/1.1', ...d })) && throws(() => lowered(d)))],
  ['label and description are literal-only members of every part that lists members, a datum, a context, a port, an enum member, an anchor and an output included', () => {
    const t = { label: { en: '= x' }, description: '= y' };
    const f = '= [0 m, 0 m, 0 m]';
    const d = lowered({ language: 'ifcx-param/1.1', enums: { E: [{ id: 'a', ...t }] },
      context: { host: { from: 'parent', ...t } }, datums: { a: { plane: 'x', at: '= 0 m', ...t } },
      interface: { anchors: { p: { point: f, ...t } }, outputs: { o: { type: 'length', expr: '= 1 m', ...t } },
        ports: { w: { frame: { origin: f }, domain: 'PIPE', flow: 'SINK', size: '= 1 m', ...t } } } });
    const parts = [d.enums.E[0], d.context.host, d.datums.a, d.interface.anchors.p, d.interface.outputs.o, d.interface.ports.w];
    return parts.every((x) => jcs({ label: x.label, description: x.description }) === jcs(t))
      && throws(() => lowered({ language: 'ifcx-param/1.1', context: { host: { from: 'parent', label: { op: 'ref', args: ['x'] } } } })); }],
  ['a use op\'s values and properties are id maps; one expression for the whole map is a load error', () => {
    const use = (values) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'use', id: 'u', slot: 's', values }] }] });
    const el = (properties) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'element', id: 'e', class: 'IfcMember', properties }] }] });
    return [use('= w'), use(['= w']), { properties: '= w' }, { properties: ['= w'] }, el('= w'), { properties: { op: 'ref', args: ['w'] } }]
      .every((d) => throws(() => lowered(d)))
      && !throws(() => lowered({ ...use({ a: '= 1' }), properties: { 'x::P': '= 1' } })); }],
  ['inputs, each input and an input\'s ui that are not objects are load errors, not rewritten into maps', () =>
    [{ inputs: [{ type: 'length', default: len('1') }] }, { inputs: null }, { inputs: 'ab' }, { inputs: { w: 5 } }, { inputs: { w: null } },
      { inputs: { w: { type: 'length', default: len('1'), ui: '= ab' } } }, { inputs: { w: { type: 'length', default: len('1'), ui: ['= x'] } } },
      { inputs: { w: { type: 'length', default: len('1'), ui: 5 } } }]
      .every((d) => { try { lower(d); return false; } catch (e) { return e.message.startsWith('inputs'); } })],
  ['a field path on an input of any type, a derived value, a table, an enum or a datum is a load error; on a context it loads', () => {
    const v = (expr, extra) => ({ language: 'ifcx-param/1.2', ...extra, derived: { ...extra?.derived, r: { type: 'length', expr } } });
    const ctx = { context: { host: { from: 'parent', provides: { thickness: { type: 'length' } } } } };
    return [
      v('= m.ref', { inputs: { m: { type: 'material', default: { uri: 'https://example.org/m' } } } }),
      v('= s.definition', { inputs: { s: { type: { slot: { class: 'IfcMember' } }, optional: true } } }),
      v('= p.start', { inputs: { p: { type: 'path', optional: true } } }),
      v('= w.x', { inputs: { w: { type: 'length', default: len('1') } } }),
      v('= a.x', { datums: { a: { plane: 'x', at: '= 0 m' } } }),
      v('= q.x', { derived: { q: { type: 'length', expr: '= 1 m' } } }),
    ].every((d) => throws(() => lower(d))) && !throws(() => lower(v('= host.thickness', ctx))); }],
  ['a field path on handedness, or on a repeat index in its key or body, is a load error; in its count and after the repeat the index name is free', () => {
    const rep = (index, x, y = '= 1 m') => ({ language: 'ifcx-param/1.1', representations: [{ identifier: 'Body',
      ops: [{ op: 'repeat', id: 'r', index, count: 2, max: 2, body: { op: 'block', id: 'b', x, y, z: '= 1 m' } }, { op: 'block', id: 'c', x: '= 1 m', y, z: '= 1 m' }] }] });
    const ctx = { context: { i: { from: 'parent', provides: { x: { type: 'length' } } } } };
    // Repeat i with members replaced, then a sibling block whose y is given.
    const at = (members, y = '= 1 m') => ({ language: 'ifcx-param/1.1', inputs: {}, representations: [{ identifier: 'Body', ops: [
      { op: 'repeat', id: 'r', index: 'i', count: 2, max: 2, body: { op: 'block', id: 'b', x: '= 1 m', y: '= 1 m', z: '= 1 m' }, ...members },
      { op: 'block', id: 'c', x: '= 1 m', y, z: '= 1 m' }] }] });
    return throws(() => lower({ language: 'ifcx-param/1.1', inputs: {}, properties: { 'x::P': '= handedness.x' } }))
      && throws(() => lower({ inputs: {}, ...rep('i', '= i.x') })) && !throws(() => lower({ inputs: {}, ...rep('i', '= 1 m') }))
      && !throws(() => lower({ inputs: {}, ...ctx, ...rep('j', '= 1 m', '= i.x') }))
      && throws(() => lower(at({ key: '= i.x' })))
      // These two load only because the tools do not check undeclared names; revisit when they do.
      && !throws(() => lower(at({ count: '= i.x' }))) && !throws(() => lower(at({}, '= i.x'))); }],
  ['a lambda is a variable name and a body that is a node', () => {
    const lambda = (args) => () => lowered({ language: 'ifcx-param/1.2', derived: { r: { type: 'length', expr: { op: 'map', args: [{ op: 'list', args: [] }, { op: 'lambda', args }] } } } });
    const malformed = (args) => { try { lambda(args)(); return false; } catch (e) { return e.message.startsWith('malformed lambda'); } };
    return ['y', null, { a: 1 }, 5, true, [], [1, 2], { q: '1', u: 'm' }].every((body) => malformed(['x', body])) && malformed(['x']) && malformed(['x', lit(1), lit(1)])
      && throws(lambda([5, lit(1)])) && !throws(lambda(['x', lit(1)])); }],
  ['a field path on a lambda variable is pending and loads, whatever input it shadows; outside the lambda it is checked', () => {
    const d = (expr) => ({ language: 'ifcx-param/1.2', inputs: { w: { type: 'length', default: len('1') } }, derived: { r: { type: 'length', expr } } });
    return !throws(() => lower(d('= sum(map(range(3), w => w.x))'))) && !throws(() => lower(d('= sum(map(range(3), v => v.x))')))
      && throws(() => lower(d('= w.x'))) && throws(() => lower(d('= sum(map(range(3), v => w.x))'))); }],
  ['in a document that declares a release, an unknown top-level member is reported by name first; expression text in outputGrant or form is a load error', () => {
    const named = (d, k) => { try { lower(d); return false; } catch (e) { return e.message === `document: member ${k} is in no release`; } };
    return named({ language: 'ifcx-param/1.0', inputs: {}, foo: '= x' }, 'foo') && named({ language: 'ifcx-param/1.3', kind: 'package', bogus: { op: 'ref', args: ['x'] } }, 'bogus')
      && named({ language: 'ifcx-param/1.0', kind: 'package', inputs: {} }, 'inputs')
      && [{ outputGrant: '= x' }, { form: '= source' }].every((d) => throws(() => lowered(d)) && throws(() => lowered({ language: 'ifcx-param/1.0', ...d }))); }],
  ['a typed enum literal {enum, member} names a member the enum declares, in a scalar position and in a lit node, as Name.member text must', () => {
    const d = (expr) => ({ inputs: {}, enums: { DN: ['dn25'] }, derived: { a: { type: { enum: 'DN' }, expr } } });
    return rejects(d('= DN.dn99'), /enum member dn99/)
      && rejects(d({ enum: 'DN', member: 'dn99' }), /not declared by enum DN/) && rejects(d({ op: 'lit', args: [{ enum: 'DN', member: 'dn99' }] }), /not declared by enum DN/)
      && rejects(d({ op: 'lit', args: [{ enum: 'DN', member: 'dn25', extra: true }] }), /malformed lit/)
      && rejects(d({ enum: 'Nope', member: 'dn25' }), /not declared by enum Nope/)
      && rejects(d([{ enum: 'DN', member: 'dn99' }]), /not declared by enum DN/) && rejects(d({ op: 'if', args: [true, { enum: 'DN', member: 'dn99' }, { enum: 'DN', member: 'dn25' }].map((v) => lit(v)) }), /not declared by enum DN/)
      && rejects({ inputs: {}, enums: { DN: null }, derived: { a: { type: 'length', expr: { enum: 'DN', member: 'a' } } } }, /not declared by enum DN/)
      && !throws(() => lower(d({ enum: 'DN', member: 'dn25' }))) && !throws(() => lower(d({ op: 'lit', args: [{ enum: 'DN', member: 'dn25' }] }))); }],
  ['a uri is an https URI with a host and, when it has one, an all-digit port', () => {
    const uri = (u) => rejects({ inputs: {}, uri: u }, /absolute https URI/);
    return ['https://example.org:bogus/x', 'https://[::1/x', 'https://example.org:80:80/x', 'https://:80/x', 'http://example.org', 'https://[.]/x', 'https://[1:2]/x',
      'https://a\\b/x', 'https://exa"mple/x', 'https://exa\u0000mple/x', 'https://example.org:99999/x', 'https://example.org/a\\b'].every(uri)
      && ['https://example.org:8080/x', 'https://example.org/x', 'https://[::1]:80/x', 'https://[2001:db8::1]/x', 'https://example.org?q=1'].every((u) => !throws(() => lower({ inputs: {}, uri: u }))); }],
  ['ifc.type reads no instance-scoped input through a datum, by its expression or through a datum its members name', () => {
    const d = (datums) => ({ language: 'ifcx-param/1.3', class: 'IfcBuildingElementProxy', inputs: { width: { type: 'length', scope: 'instance', default: len('1') } }, datums, ifc: { type: { ElementType: '= format(edge / 1 m, "0.0")' } } });
    return rejects(d({ edge: { plane: 'x', at: '= width' } }), /ifc.type reads width/)
      && rejects(d({ base: { plane: 'x', at: '= width' }, edge: { offset: 'base', by: len('0') } }), /ifc.type reads width/)
      && rejects(d({ a: { plane: 'x', at: '= width' }, b: { plane: 'x', at: len('0') }, edge: { midpoint: ['a', 'b'] } }), /ifc.type reads width/)
      && rejects(d({ f: { frame: { origin: '= [width, 0 m, 0 m]' } }, edge: { plane: 'x', at: len('0'), in: 'f' } }), /ifc.type reads width/)
      && rejects(d({ a: { plane: 'x', at: '= width' }, p: { plane: 'x', at: len('0') }, edge: { mirror: 'a', about: 'p' } }), /ifc.type reads width/)
      && rejects(d({ root: { plane: 'x', at: '= width' }, base: { offset: 'root', by: len('0') }, edge: { offset: 'base', by: len('0') } }), /ifc.type reads width/)
      && rejects({ ...d({ edge: { plane: 'x', at: '= width' } }), derived: { t: { type: 'length', expr: '= edge' } }, ifc: { type: { ElementType: '= format(t / 1 m, "0.0")' } } }, /ifc.type reads width/)
      && !throws(() => lower(d({ edge: { plane: 'x', at: len('0') } })))
      && !throws(() => lower(d({ x: { plane: 'x', at: '= width' }, edge: { plane: 'x', at: len('0'), label: { en: 'x' } } }))); }],
  ['a cycle among datums, or through a derived value, is a load error', () => {
    const w = { width: { type: 'length', default: len('1') } };
    return rejects({ language: 'ifcx-param/1.3', inputs: w, datums: { a: { offset: 'b', by: len('0') }, b: { offset: 'a', by: len('0') } } }, /datum cycle/)
      && rejects({ language: 'ifcx-param/1.3', inputs: w, derived: { d: { type: 'length', expr: '= e' } }, datums: { e: { offset: 'e0', by: '= d' }, e0: { plane: 'x', at: len('0') } } }, /datum cycle/)
      && !throws(() => lower({ language: 'ifcx-param/1.3', inputs: w, datums: { a: { plane: 'x', at: len('0') }, b: { offset: 'a', by: len('0') } } })); }],
  ['an unsupported language is reported before an unknown member', () => {
    try { lower({ language: 'ifcx-param/9.9', foo: 1 }); return false; } catch (e) { return e.message === 'language "ifcx-param/9.9" is not a release this loader implements'; } }],
  ['input and op ids follow the id grammar, op ids are unique, the shared namespace has no duplicate and reserves handedness, true and false, and a repeat index is no shared name', () => {
    const w = { w: { type: 'length', default: len('1') } };
    const block = (id) => ({ op: 'block', id, x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' });
    const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
    const rep = (index, id = 'r') => ({ op: 'repeat', id, count: 2, max: 2, index, body: block(id + 'b') });
    return rejects({ inputs: { _width: w.w } }, /id grammar/) && !throws(() => lowered({ inputs: { Width: w.w, B_600: w.w } })) && rejects({ inputs: { true: { type: 'boolean', default: true } } }, /shared namespace/)
      && rejects(body(block('1wall')), /op id/) && rejects(body(block('b'), block('b')), /op id/)
      && rejects({ inputs: w, derived: { w: { type: 'length', expr: '= 1 m' } } }, /shared namespace/)
      && rejects({ inputs: {}, enums: { DN: ['a'] }, tables: { DN: { rows: {} } } }, /shared namespace/)
      && rejects({ inputs: {}, derived: { handedness: { type: 'length', expr: '= 1 m' } } }, /shared namespace/)
      && rejects({ inputs: w, ...body(rep('w')) }, /repeat index/) && rejects(body(rep('handedness')), /repeat index/)
      && !throws(() => lowered({ inputs: w, ...body(rep('i', 'r'), rep('i', 's')) })); }],
  ['an input without a default is optional', () =>
    rejects({ inputs: { w: { type: 'length' } } }, /no default/) && !throws(() => lowered({ inputs: { w: { type: 'length', optional: true } } }))],
  ['on an inline table, lookup reads a lookup column with one key per key column, nearest and range need one numeric key, and key tuples are unique but for null key cells', () => {
    const columns = { k: { role: 'lookup', type: 'length' }, s: { role: 'lookup', type: 'string' }, x: { role: 'text' } };
    const rows = { a: { k: len('1'), s: 'a' }, b: { k: { q: '2000', u: 'mm' }, s: 'b' } };
    const doc = (expr, t = {}) => ({ tables: { t: { keys: ['k'], columns, rows, ...t } }, derived: { v: { type: 'string', expr } } });
    return rejects(doc('= lookup(t, [1 m], "x", "exact")'), /not a lookup column/) && rejects(doc('= lookup(t, [1 m, 2 m], "s", "exact")'), /one key value/)
      && rejects(doc('= lookup(t, ["a"], "s", "nearest")', { keys: ['s'] }), /numeric key/)
      && rejects(doc('= lookup(t, [1 m], "s", "exact")', { rows: { ...rows, c: { k: { q: '1000', u: 'mm' }, s: 'c' } } }), /key tuple/)
      && !throws(() => lowered(doc('= lookup(t, [1 m], "s", "nearest")', { rows: { ...rows, y: { k: null, s: 'y' }, z: { k: null, s: 'z' } } }))); }],
  ['a lambda is allowed only as an argument of map, and one as a lambda body is pending and loads; its variable is one name, not a parenthesised one', () => {
    const d = (expr) => ({ language: 'ifcx-param/1.2', derived: { r: { type: 'integer', expr } } });
    return rejects(d('= x => x'), /only as an argument of map/) && rejects(d('= map([1], (x) => x)'), /parenthesised/)
      && !throws(() => lowered(d('= map([1], x => y => x)'))); }],
  ['a use or element needs an id, a use one of ref and slot, and a repeat whose body holds a use or element a key', () => {
    const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
    const pin = { definition: 'example.org/a@1.0.0', digest: 'sha256-00' };
    const rep = (extra) => ({ op: 'repeat', id: 'r', count: 2, max: 2, index: 'i', body: { op: 'group', id: 'g', ops: [{ op: 'use', id: 'u', slot: 's' }] }, ...extra });
    return rejects(body({ op: 'use', slot: 's' }), /needs an id/) && rejects(body({ op: 'element', class: 'IfcMember' }), /needs an id/)
      && rejects(body({ op: 'use', id: 'u', slot: 's', ref: pin }), /exactly one/) && rejects(body({ op: 'use', id: 'u' }), /exactly one/)
      && rejects(body(rep({})), /needs a key/) && !throws(() => lowered(body(rep({ key: '= "k"' })))); }],
  ['a cycle among derived values or among op references is a load error', () => {
    const block = (id) => ({ op: 'block', id, x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' });
    const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
    return rejects({ derived: { a: { type: 'length', expr: '= b' }, b: { type: 'length', expr: '= a + 1 m' } } }, /derived cycle/)
      && rejects(body({ op: 'place', id: 'a', of: ['b'] }, { op: 'mirror', id: 'b', of: ['a'], plane: { x: '= 0 m' } }), /op cycle/)
      && !throws(() => lowered(body(block('p'), block('q'), { op: 'difference', id: 'd', of: ['p', 'q'] }))); }],
  ['ifc.type reads no instance-scoped input and no context, directly or through a derived value', () => {
    const inputs = { size: { type: 'integer', default: 1, scope: 'instance' }, n: { type: 'integer', default: 1 } };
    const d = (ifc, derived = {}) => ({ class: 'IfcBuildingElementProxy', inputs, derived, ifc });
    return rejects(d({ type: { PredefinedType: '= if(a > 1, "A", "B")' } }, { a: { type: 'integer', expr: '= size' } }), /ifc.type reads size/)
      && rejects(d({ type: { PredefinedType: '= if(handedness == "mirrored", "A", "B")' } }), /ifc.type reads handedness/)
      && !throws(() => lowered(d({ type: { PredefinedType: '= if(n > 1, "A", "B")' }, occurrence: { PredefinedType: '= if(size > 1, "A", "B")' } }))); }],
  ['an object key that is not NFC and an expression deeper than 256 nodes are load errors', () =>
    rejects({ inputs: {}, properties: { 'é': '= 1' } }, /not NFC/)
    && rejects({ inputs: {}, derived: { b: { type: 'boolean', expr: '= ' + '!'.repeat(300) + 'true' } } }, /deeper than 256/)
    && !throws(() => lowered({ derived: { b: { type: 'boolean', expr: '= ' + '!'.repeat(250) + 'true' } } }))],
  ['a canonical document holds only AST nodes in expression positions', () =>
    ['= 1', 1, [1]].every((expr) => rejects({ form: 'canonical', inputs: {}, derived: { a: { type: 'integer', expr } } }, /canonical document/))
    && !throws(() => lowered({ form: 'canonical', derived: { a: { type: 'integer', expr: lit(1) } } }))],
  ['a lambda variable shadows a derived value or an instance-scoped input of the same name in its body', () => {
    const inputs = { n: { type: 'integer', default: 2 }, size: { type: 'integer', default: 1, scope: 'instance' } };
    return loads('1.2', { inputs, derived: { a: { type: 'integer', expr: '= sum(map(range(n), b => b * 2))' }, b: { type: 'integer', expr: '= a + 1' } } })
      && loads('1.2', { class: 'IfcBuildingElementProxy', inputs, ifc: { type: { PredefinedType: '= if(sum(map(range(n), size => size)) > 1, "A", "B")' } } })
      && rejects({ language: 'ifcx-param/1.2', class: 'IfcBuildingElementProxy', inputs, ifc: { type: { PredefinedType: '= if(sum(map(range(n), x => size)) > 1, "A", "B")' } } }, /ifc.type reads size/); }],
  ['isSet of a material input is its presence: false when unset, true with a default or a given value', () => {
    const uri = { uri: 'https://example.org/m' };
    const code = (finish, given) => {
      const d = lowered({ class: 'IfcDoor', inputs: { finish: { type: 'material', ...finish } }, ifc: { occurrence: { PredefinedType: '= if(isSet(finish), "DOOR", "GATE")' } } });
      return evalIfc(d, 'occurrence', evaluator(d, given).ev).occurrence.PredefinedType; };
    const flex = runFlex(lowered({ class: 'IfcDoor', inputs: { finish: { type: 'material', optional: true } },
      ifc: { occurrence: { PredefinedType: '= if(isSet(finish), "DOOR", "GATE")' } }, flex: [{ values: {}, expect: {} }, { values: { finish: uri }, expect: {} }] }));
    return flex.every((r) => !r.problems.length) && code({ optional: true }, {}) === 'GATE' && code({ default: uri }, {}) === 'DOOR'
      && code({ optional: true }, { finish: uri }) === 'DOOR'; }],
  ['a literal dimension is within the exponent limit even where a division cancels it, and a malformed attribute is not typed', () => {
    const lit = (m) => ({ op: 'lit', args: [1, { m }] });
    const doc = (m) => ({ class: 'IfcDoor', inputs: {}, ifc: { occurrence: { PredefinedType: { op: 'if', args: [
      { op: '==', args: [{ op: '/', args: [lit(m), lit(m)] }, { op: 'lit', args: [1] }] }, { op: 'lit', args: ['DOOR'] }, { op: 'lit', args: ['GATE'] }] } } } });
    const errors = (...a) => ifcErrors(...a).map((e) => `${e.code} ${e.path}`).join();
    const at = '/ifc/occurrence/PredefinedType';
    const two = { class: 'IfcDoor', inputs: {}, ifc: { occurrence: { PredefinedType: { op: 'lit' } }, type: { PredefinedType: { op: 'lit', args: ['BANANA'] } } } };
    return errors(doc(2 ** 31)) === `limitExponent ${at}` && errors(doc(-(2 ** 31))) === `limitExponent ${at}` && errors(doc(2 ** 31 - 1)) === ''
      && errors(two, (path) => path === at) === 'load /ifc/type/PredefinedType'; }],
  ['a chain of 6000 derived values declared last-first loads without overflowing the stack', () => {
    const derived = {};
    for (let i = 5999; i >= 0; i--) derived[`d${i}`] = { type: 'integer', expr: i ? `= d${i - 1} + 1` : '= 1' };
    return !throws(() => lowered({ derived })); }],
  ['a null default is not a literal of the input\'s type', () =>
    rejects({ inputs: { w: { type: 'length', default: null } } }, /default is not a literal/)
    && rejects({ inputs: { w: { type: 'length', optional: true, default: null } } }, /default is not a literal/)],
  ['a flex case with a rejected value may expect no derived values or checks, and geometry only as "none"', () => {
    const d = { inputs: { w: { type: 'length', default: len('1'), range: [len('0'), len('3')] } },
      derived: { q: { type: 'length', expr: '= w' } }, checks: { c: { expr: '= w > 0 m', severity: 'warning' } } };
    const problems = (expect, w = '5') => runFlex(lowered({ ...d, flex: [{ values: { w: len(w) }, expect }] }))[0].problems.join('; ');
    const rejected = 'value rejected (range), so no derived values or checks are computed, but the case expects some';
    return problems({ error: 'range', geometry: 'none', derived: { q: len('5') } }) === rejected
      && problems({ error: 'range', geometry: 'none', checks: { c: 'pass' } }) === rejected
      && problems({ error: 'range', geometry: 'none', derived: {}, checks: {} }) === ''
      && problems({ geometry: 'some' }, '1') === 'geometry: expected "none" or absent, got "some"'; }],
  ['a flex expect.derived or expect.checks that is not a map is reported once, whether or not the value is rejected', () => {
    const d = { inputs: { w: { type: 'length', default: len('1'), range: [len('0'), len('3')] } } };
    const problems = (expect, w = '1') => runFlex(lowered({ ...d, flex: [{ values: { w: len(w) }, expect }] }))[0].problems.join('; ');
    return problems({ derived: [] }) === 'derived: expected a map' && problems({ checks: null }) === 'checks: expected a map'
      && problems({ error: 'range', geometry: 'none', derived: [] }, '5') === 'derived: expected a map'
      && problems({ derived: 'ab', checks: [] }) === 'derived: expected a map; checks: expected a map'; }],
  ['form and kind take their listed values, a package is canonical and has for, and licence and outputGrant are not null', () =>
    rejects({ form: 'raw' }, /form is/) && rejects({ kind: 'catalog' }, /kind is/)
    && rejects({ form: 'source', kind: 'package', for: 'example.org/a' }, /package is canonical/) && rejects({ kind: 'package' }, /has for/)
    && rejects({ licence: null }, /licence is null/) && rejects({ kind: 'package', for: 'example.org/a', outputGrant: null }, /outputGrant is null/)
    && !throws(() => lowered({ form: 'source', kind: 'definition', licence: 'CC0-1.0' }))
    && !throws(() => lowered({ form: 'canonical', kind: 'package', for: 'example.org/a', outputGrant: 'ifcx-param-output-1.0' }))],
  ['a lookup reads key columns only when they are lookup columns', () => {
    const doc = (role) => ({ inputs: { k: { type: 'integer', default: 1 } }, derived: { n: { type: 'integer', expr: '= lookup(t, [1], "v", "exact")' } },
      tables: { t: { keys: ['k'], columns: { k: { role, ...(role === 'lookup' ? { type: 'integer' } : {}) }, v: { role: 'lookup', type: 'integer' } }, rows: { r: { k: 1, v: 2 } } } } });
    return rejects(doc('input'), /key column/) && !throws(() => lowered(doc('lookup'))); }],
  ['every argument of an AST node but a name is a node, and a dimension is of base units, with exponents within limitExponent', () => {
    const d = (expr) => ({ derived: { n: { type: 'length', expr } } });
    const code = (expr) => { try { lower(d(expr)); return null; } catch (e) { return e.code; } };
    return [1, true, 'a', '= 1 m', len('1'), [ref('a')], { enum: 'E', member: 'm' }, null].every((a) => rejects(d({ op: '+', args: [ref('a'), a] }), /malformed \+/))
      && [{ x: 1 }, { mm: 1 }, { m: 0.5 }, { m: '1' }, [1], null].every((dim) => rejects(d({ op: 'lit', args: [1, dim] }), /malformed lit/))
      && code({ op: 'lit', args: [1, { m: -(2 ** 31) }] }) === 'limitExponent' && code({ op: 'lit', args: [1, { m: 2 ** 31 - 1 }] }) === null; }],
  ['an expression nests as deep as limitAstDepth in text and in AST form, and parentheses add no depth', () => {
    const code = (f) => { try { f(); return null; } catch (e) { return e.code; } };
    const forms = [(n) => '!'.repeat(n) + 'true', (n) => '['.repeat(n) + '1' + ']'.repeat(n), (n) => '1' + '+1'.repeat(n), (n) => '1' + '+(1'.repeat(n) + ')'.repeat(n), (n) => 'abs('.repeat(n) + '1' + ')'.repeat(n)];
    const nested = (n) => { let x = lit(true); for (let i = 0; i < n; i++) x = { op: '!', args: [x] }; return x; };
    return forms.every((f) => code(() => exprOf(`= ${f(255)}`)) === null && [256, 50000].every((n) => code(() => exprOf(`= ${f(n)}`)) === 'limitAstDepth'))
      && jcs(exprOf(`= ${'('.repeat(50000)}1${')'.repeat(50000)}`)) === jcs(lit(1))
      && code(() => exprOf(nested(255))) === null && code(() => exprOf(nested(256))) === 'limitAstDepth'; }],
  ['the keys of a use op\'s values and of a switch\'s cases are ids', () => {
    const body = (op) => ({ representations: [{ identifier: 'Body', ops: [op] }] });
    const use = (k) => body({ op: 'use', id: 'u', slot: 's', values: { [k]: 1 } }); const on = (k) => body({ op: 'switch', id: 'u', on: '= e', cases: { [k]: [] } });
    return ['9 bad', 'a-b', 'true', '_a', ''].every((k) => rejects(use(k), /outside the id grammar/) && rejects(on(k), /outside the id grammar/))
      && !throws(() => lowered(use('op'))) && !throws(() => lowered(on('values'))); }],
  ['a unit holds at most 64 unit names; a string of other names is no unit', () => {
    const code = (u) => { try { exprOf({ q: '1', u }); return null; } catch (e) { return e.code; } }; const names = (n, x = 'm') => Array(n).fill(x).join('.');
    return code(names(64)) === null && code(names(65)) === 'limitUnitNames' && code(`m/(${names(64)})`) === 'limitUnitNames' && code(names(65, 'furlong')) === undefined; }],
  ['a datum is a length and a mirror checks its product before reading the other plane', () => {
    const plane = (at) => ({ plane: 'x', at });
    const code = (datums, expr) => {
      try { evaluator({ inputs: {}, datums }, {}).ev(parseExpression(expr)); return null; } catch (e) { return e.code; }
    };
    const a = plane(parseExpression('= 1 m / 0'));
    const b = plane({ op: 'lit', args: [1e308, { m: 1 }] });
    return code({ c: plane(parseExpression('= 1 m')) }, '= floor(c / 0.0000000000000001 m)') === 'integerOverflow'
      && code({ a, b, c: { mirror: 'a', about: 'b' } }, '= c') === 'nonFinite'; }],
  ['a rounded lookup, sine, cosine or tangent is a range-checked integer', () => {
    const table = { keys: ['k'], columns: { k: { role: 'lookup', type: 'integer' }, v: { role: 'lookup', type: 'dimensionless' } }, rows: { a: { k: 1, v: { q: '1' + '0'.repeat(20), u: '1' } } } };
    const big = '100000000000000000000.0'; const value = 'lookup(t, [1], "v", "exact")';
    const code = (doc, packages, t) => { try { evaluator({ inputs: {}, ...doc }, {}, packages).ev(parseExpression(t)); return null; } catch (e) { return e.code; } };
    const all = (t) => [`= floor(${t})`, `= ceil(${t})`, `= round(${t})`];
    return all(value).every((t) => code({ tables: { t: table } }, {}, t) === 'integerOverflow' && code({ tables: { t: { package: 'p' } } }, { t: table }, t) === 'integerOverflow')
      && ['sin', 'cos', 'tan'].flatMap((f) => all(`${f}(1 rad) * ${big}`)).every((t) => code({}, {}, t) === 'integerOverflow') && code({}, {}, '= round(sin(1 rad))') === null; }],
  ['a lookup in a pinned package takes one key value per key column of the package', () => {
    const column = { role: 'lookup', type: 'integer' }; const table = { keys: ['a', 'b'], columns: { a: column, b: column, v: column }, rows: { r: { a: 1, b: 2, v: 3 } } };
    const look = (keys) => evaluator({ inputs: {}, tables: { t: { package: 'p' } } }, {}, { t: table }).ev(parseExpression(`= lookup(t, ${keys}, "v", "exact")`));
    return look('[1, 2]') === 3 && ['[1]', '[1, 2, 3]', '[]'].every((k) => { try { look(k); return false; } catch (e) { return !(e instanceof EvaluationError) && /one key value per key column/.test(e.message); } }); }],
  ['an integer step is tested exactly, whatever the size of the value', () => {
    const on = (v, step, lo) => valueTest({ type: 'integer', step, ...(lo !== undefined && { range: [lo, Number.MAX_SAFE_INTEGER] }) })(v);
    const max = Number.MAX_SAFE_INTEGER; // 2^53 - 1 = 6361 x 69431 x 20394401
    return on(max, 6361) === null && on(max - 1, 6361) === 'step' && on(max, max - 1, 1) === null && on(max, 2, -max) === null && on(max, 2, -max + 1) === 'step'
      && on(-7, 2) === 'step' && on(-7, 2, -9) === null && on(2.5, 1) === 'step'; }],
  ['canonical JSON has no form for a lone surrogate, in a string or a member name', () =>
    ['\ud800', 'a\udc00', '\udc00\ud800'].every((s) => throws(() => jcs(s)) && throws(() => jcs({ a: [s] })) && throws(() => jcs({ [s]: 1 }))) && jcs('\u{1f600}') === '"\u{1f600}"'],
  ['an unset optional slot or material is null in sourceHash, and a material without a node is its default URI', () => {
    const slot = { type: { slot: { class: 'IfcDoor', requires: {} } }, optional: true };
    const doc = { inputs: { s: slot, m: { type: 'material', optional: true }, d: { type: 'material', default: { uri: 'https://example.org/oak' } } } };
    return jcs(normValues(doc, {})) === '{"d":"https://example.org/oak","m":null,"s":null}' && normValues(doc, { d: { ref: 'n' } }).d === 'n'; }],
  ['the values of a slot default enter sourceHash in SI, as the same values of a slot key do', () => {
    const pin = { definition: 'example.org/a@1.0.0', digest: 'sha256-0' };
    const doc = { inputs: { s: { type: { slot: { class: 'IfcDoor', requires: {} } }, default: { ...pin, values: { l: { q: '110', u: 'mm' }, e: { enum: 'E', member: 'x' }, b: true } } } } };
    const key = { s: { ...pin, values: { l: 0.11, e: 'x', b: true } } };
    return jcs(normValues(doc, {})) === jcs(normValues(doc, key)) && jcs(normValues(doc, {})) === '{"s":{"definition":"example.org/a","values":{"b":true,"e":"x","l":0.11}}}'; }],
  ['the errors in the values of a slot default come in the order of their keys, not of the text', () => {
    const slot = { type: { slot: { class: 'IfcDoor', requires: {} } }, optional: true };
    const doc = { class: 'IfcDoor', inputs: { s: slot }, representations: [] };
    const candidate = { class: 'IfcDoor', inputs: { a: { type: 'length' }, c: { type: 'length' } } };
    return jcs(slotDefaultErrors(doc, 's', candidate, { values: { c: 'x', b: 1, a: 'x' } }).map((e) => `${e.code} ${e.pointer}`))
      === '["valueType /values/a","undeclaredKey /values/b","valueType /values/c"]'; }],
  ['an envelope whose when is false has no mesh', () => {
    const box = { kind: 'operation', op: 'block', x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' };
    const d = lowered({ inputs: { on: { type: 'boolean', default: false } }, interface: { envelopes: { a: { ...box, when: '= on' }, b: box } } });
    const at = (on) => Object.keys(envelopeMeshes(d, evaluator(d, { on }).ev)).join();
    return at(false) === 'b' && at(true) === 'a,b'; }],
  ['a port frame whose direction has no length, or whose directions are not at right angles, is frameAxis', () => {
    const code = (frame) => { const d = lowered({ interface: { ports: { p: { domain: 'DUCT', flow: 'SINK', frame, size: '= 1 m' } } } });
      try { evalPorts(d, evaluator(d, {}).ev); return null; } catch (e) { return e.code; } };
    return code({ axis: [0, 0, 0], refDirection: [1, 0, 0] }) === 'frameAxis' && code({ axis: [0, 0, 1], refDirection: [0, 0, 0] }) === 'frameAxis'
      && code({ axis: [0, 0, 1], refDirection: [1, 0, 1] }) === 'frameAxis' && code({ axis: [0, 0, 1], refDirection: [0, 1, 0] }) === null && code({}) === null; }],
  ['a canonical lit holds no null, no zero exponent and no {q, u}', () => {
    const d = (expr) => ({ form: 'canonical', derived: { n: { type: 'length', expr } } });
    return rejects(d({ op: 'lit', args: [null] }), /malformed lit/) && rejects(d({ op: 'lit', args: [1, { m: 1, s: 0 }] }), /malformed lit/)
      && rejects(d({ op: 'lit', args: [{ q: '5', u: 'm' }] }), /malformed lit/) && !throws(() => lowered(d({ op: 'lit', args: [5, { m: 1 }] }))); }],
  ['a repeat index is a name, never true or false, and never a list', () => {
    const body = (index) => ({ representations: [{ identifier: 'Body', ops: [{ op: 'repeat', id: 'r', count: 1, max: 1, index, body: { op: 'block', id: 'b', x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' } }] }] });
    return rejects(body('true'), /repeat index/) && rejects(body('1i'), /repeat index/) && rejects(body(['i']), /expected a repeat index name, got \["i"\]/)
      && !throws(() => lowered(body('i'))); }],
  ['the ops place, mirror and element and the builtins switch, len, at, sum and flatten are 1.1: in a v1.0 document each is a load error', () => {
    const b = { op: 'block', id: 'b', x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]', emit: false };
    const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
    const w = { w: { type: 'integer', default: 1 } };
    const docs = [body(b, { op: 'place', id: 'p', of: ['b'] }), body(b, { op: 'mirror', id: 'm', of: ['b'], plane: { x: '= 0 m' } }), body({ op: 'element', id: 'e', class: 'IfcMember' }),
      ...['switch(w, 1, w)', 'len([w])', 'at([w], 0)', 'sum([w])', 'flatten([[w]])'].map((x) => ({ inputs: w, derived: { n: { type: 'integer', expr: '= ' + x } } }))];
    return docs.every((d) => rejects({ language: 'ifcx-param/1.0', inputs: {}, ...d }, /(op|builtin) \w+ needs ifcx-param\/1\.1/) && loads('1.1', d)); }],
  ['an of names an op of its own scope once, forms no cycle, and holds no supplied mesh in a difference and no shared use', () => {
    const b = (id) => ({ op: 'block', id, x: '= [0 m, 1 m]', y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' });
    const of = (op, id, ...ids) => ({ op, id, of: ids });
    const m = { op: 'mesh', id: 'm', digest: 'sha256-' + '0'.repeat(64) };
    const body = (...ops) => ({ representations: [{ identifier: 'Body', ops }] });
    const use = { op: 'use', id: 's', ref: { definition: 'example.org/x@1.0.0', digest: 'sha256-' + '0'.repeat(64) }, shared: true };
    const inGroup = { op: 'group', id: 'g', ops: [b('a')] };
    const inRepeat = { op: 'repeat', id: 'r', count: 1, max: 1, index: 'i', body: b('a') };
    return !throws(() => lowered(body(of('union', 'u', 'a', 'c'), inGroup, b('c')))) && !throws(() => lowered(body(m, b('a'), of('union', 'u', 'm', 'a'))))
      && rejects(body(b('a'), of('union', 'u', 'a', 'zz')), /names no op/) && rejects(body(inRepeat, of('union', 'u', 'a')), /names no op/)
      && rejects(body(of('union', 'u')), /empty of/) && rejects(body(b('a'), of('union', 'u', 'u', 'a')), /cycle/)
      && rejects(body(m, b('a'), of('union', 'v', 'm'), of('difference', 'd', 'a', 'v')), /supplied mesh/)
      && rejects(body(b('a'), of('union', 'u', 'a', 'a')), /named twice/) && !throws(() => lowered(body(b('a'), of('union', 'u', 'a'), of('union', 'v', 'a'))))
      && rejects(body({ ...inGroup, ops: [use] }, of('union', 'u', 'g')), /shared use/) && !throws(() => lowered(body({ ...inGroup, ops: [{ ...use, shared: false }] }, of('union', 'u', 'g')))); }],
  ['a lambda variable shadows an enum name in its body; outside it a bare enum name is still a load error', () => {
    const d = (expr) => ({ enums: { DN: ['a'] }, derived: { r: { type: 'integer', expr } } });
    return loads('1.2', d('= sum(map([1], DN => DN))')) && !loads('1.2', d('= sum(map([1], x => DN))')); }],
  ['with the name check on, a repeat index is read in its key and body only, an outer index in a nested body, and an op id is no name', () => {
    const box = (x = '= [0 m, 1 m]') => ({ op: 'block', id: 'b', x, y: '= [0 m, 1 m]', z: '= [0 m, 1 m]' });
    const rep = (members, extra = {}) => ({ inputs: {}, ...extra, representations: [{ identifier: 'Body', ops: [
      { op: 'repeat', id: 'r', index: 'i', count: 2, max: 2, body: box(), ...members }] }] });
    const loads = (d) => !throws(() => lowerChecked(d));
    const unnamed = (d) => { try { lowerChecked(d); return false; } catch (e) { return /not declared or bound/.test(e.message); } };
    const nested = { op: 'repeat', id: 'q', index: 'j', count: 2, max: 2, body: box('= [0 m, (i + j) * 1 m]') };
    return loads(rep({ key: '= concat("k", format(i, "0"))' })) && loads(rep({ body: box('= [0 m, i * 1 m]') })) && loads(rep({ body: nested }))
      && unnamed(rep({ count: '= i' })) && unnamed(rep({}, { derived: { d: { type: 'integer', expr: '= i' } } }))
      && unnamed(rep({}, { derived: { d: { type: 'integer', expr: '= r' } } })); }],
  ['a table reads neither its repeated keys nor a list of its input or enum once for each row', () => {
    const N = 1000; const ids = Array.from({ length: N }, (_, i) => `r${i}`); const mm = (i) => ({ q: String(i), u: 'mm' });
    let reads = 0;
    const counted = (x) => new Proxy(x, { get: (o, k, self) => { reads++; return Reflect.get(o, k, self); } });
    const rowsOf = (cells) => Object.fromEntries(ids.map((id, i) => [id, counted(cells(i))]));
    const few = (errors, count) => { const n = reads; reads = 0; return errors.length === count && n > N && n < 20 * N; };
    const keyed = { keys: Array(N).fill('k'), columns: { k: { role: 'lookup', type: 'integer' } }, rows: rowsOf((i) => ({ k: i })) };
    const of = (input, cells, enums) => inlineTableErrors({ enums, inputs: { x: input }, tables: { t: { columns: { x: { role: 'input' } }, rows: rowsOf((i) => ({ x: cells(i) })) } } });
    const steps = ids.map((_, i) => counted({ range: [mm(2 * i), mm(2 * i + 1)], step: mm(1) }));
    return few(packageErrors(keyed), 0) && few(inlineTableErrors({ tables: { t: keyed } }), 0)
      && few(of({ type: 'length', allowed: counted(ids.map((_, i) => mm(i))) }, (i) => mm(i + 1)), 1)
      && few(of({ type: 'length', steps: counted(steps) }, (i) => mm(2 * i + 1)), 0)
      && few(of({ type: { enum: 'E' } }, (i) => ({ enum: 'E', member: ids[i] }), { E: counted(ids.slice(1)) }), 1); }],
  ['each row of the example files expands into the type node stored for it, but for what the writer adds', () => {
    let nodes = 0;
    return [original, casement].every((f) => f.data.filter((n) => n.attributes?.[P + 'row'] !== undefined).every(({ attributes: a }) => {
      const pinned = (id) => { const { attributes } = docNode(f, id.split('@')[0]); return { doc: getDoc({ attributes }), digest: sha(attributes[P + 'definition']) }; };
      const definition = pinned(a[P + 'ref'].definition); const pin = a[P + 'catalog'].package;
      const keys = Object.entries(a).map(([k, v]) => [k.split('::').at(-1), v]);
      // The writer gives the node of each material and the slot values the row leaves to it.
      const given = Object.fromEntries(keys.filter(([id]) => own(definition.doc.inputs, id)?.type === 'material' || own(definition.doc.inputs, id)?.type?.slot));
      const { attributes = {} } = expandRow(definition, a[P + 'row'], given, pin && pinned(pin), (d) => pinned(d).doc);
      const added = ['bsi::ifc::class', P + 'ifc', ...Object.keys(definition.doc.properties)];
      nodes++;
      return jcs(attributes) === jcs(Object.fromEntries(Object.entries(a).filter(([k]) => !added.includes(k))));
    })) && nodes === 3; }],
  ['a cell that is no literal and holds a string not in NFC is one error, at the string', () => {
    const at = (s) => packageErrors({ columns: { s: { role: 'status' } }, rows: { r: { s } } }).map((e) => e.path).join();
    return at({ en: 'e\u0301' }) === '#/rows/r/s/en' && at({ en: '\u00e9' }) === '#/rows/r/s' && at('e\u0301') === '#/rows/r/s'; }],
  ['two rows whose keys are one string in NFC have one key tuple', () => {
    const at = (a, b) => packageErrors({ keys: ['k'], columns: { k: { role: 'lookup', type: 'string' } }, rows: { a: { k: a }, b: { k: b } } }).map((e) => e.path).join();
    return at('e\u0301', '\u00e9') === '#/rows/a/k,#/rows/b' && at('\u00e8', '\u00e9') === ''; }],
  ['a value at the end two steps segments share passes the step of either; one between segments is out of range', () => {
    const mm = (q) => ({ q: String(q), u: 'mm' }); const seg = (a, b, s) => ({ range: [mm(a), mm(b)], step: mm(s) });
    const at = valueTest({ type: 'length', steps: [seg(0, 100, 30), seg(100, 200, 50), seg(300, 400, 100)] });
    const got = [0, 90, 95, 100, 150, 160, 200, 250, 300, 350, 400, 401, -1].map((q) => at(si(mm(q))));
    return JSON.stringify(got) === JSON.stringify([null, null, 'step', null, null, 'step', null, 'range', null, 'step', null, 'range', 'range']); }],
];
for (const [name, fn] of direct) {
  let pass = false; try { pass = fn(); } catch { pass = false; }
  if (!pass) bad++;
  console.log(`${pass ? 'ok  ' : 'FAIL'} ${name}`);
}
console.log(`${cases.length + direct.length} cases, ${bad} disagreements`);
process.exitCode = bad ? 1 : 0;
