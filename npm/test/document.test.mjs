/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The npm package under Node: the wasm build against the reference tools and the basin's own
// flex cases, and diagnostic offsets that slice JavaScript strings.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { test } from 'node:test';

import { lower } from '../../docs/examples/tools/lower.mjs';
import { jcs } from '../../docs/examples/tools/canon.mjs';
import { digest, initSync, load, missingMaterials, version } from '../index.js';

initSync(readFileSync(new URL('../pkg/ifcx_param_wasm_bg.wasm', import.meta.url)));

const examples = new URL('../../docs/examples/', import.meta.url);
const read = (name) => readFileSync(new URL(name, examples), 'utf8');
const basin = read('wall-basin.json');

/** A source document with a length input `w` and the given members. */
const source = (members) => ({
  form: 'source', kind: 'definition', id: 'example.org/test/box', version: '1.0.0', language: 'ifcx-param/1.0',
  inputs: { w: { type: 'length', default: { q: '1', u: 'm' } } },
  representations: [],
  ...members,
});

const loaded = (doc) => {
  const r = load(doc);
  assert.ok(r.ok, JSON.stringify(r));
  return r.document;
};

test('version and the package version are the crate version', () => {
  const cargo = readFileSync(new URL('../../Cargo.toml', import.meta.url), 'utf8');
  const crate = /\nversion = "([^"]+)"/.exec(cargo)[1];
  assert.equal(version(), crate);
  assert.equal(JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8')).version, crate);
});

test('every source example lowers as the reference tools lower it, or stops at unsupported', () => {
  for (const name of readdirSync(examples).filter((f) => f.endsWith('.json'))) {
    const text = read(name);
    const doc = JSON.parse(text);
    if (doc.form !== 'source') continue;
    const r = load(text, [read('pipe-elbow-dims.json')]);
    if (name === 'pipe-elbow.json') assert.ok(r.ok, JSON.stringify(r));
    if (r.ok) {
      assert.equal(r.document.form, 'source');
      assert.equal(r.document.canonical, jcs(lower(doc).doc), name);
    } else {
      assert.deepEqual(r.diagnostics, [], name);
      assert.ok(r.unsupported.length > 0, name);
    }
  }
});

test('describe lists inputs with their types and ranges', () => {
  const d = loaded(basin).describe();
  assert.equal(d.form, 'source');
  assert.equal(d.inputs.width.type, 'length');
  assert.deepEqual(d.inputs.width.range, [{ q: '400', u: 'mm' }, { q: '900', u: 'mm' }]);
  assert.deepEqual(d.derived.wasteY, { type: 'length' });
  assert.equal(d.checks.wasteFits.severity, 'error');
  assert.deepEqual(d.representations, ['Body']);
  assert.deepEqual(d.properties, { 'bsi::ifc::prop::Depth': { type: 'length' }, 'bsi::ifc::prop::Width': { type: 'length' } });
});

test('flex says which inputs to show, and gives the attributes of ifc.occurrence', () => {
  const doc = loaded(source({
    class: 'IfcMechanicalFastener',
    inputs: {
      l: { type: 'length', default: { q: '100', u: 'mm' } },
      washer: { type: 'boolean', default: false, ui: { enabled: '=l > 50 mm' } },
      thickness: { type: 'length', default: { q: '2', u: 'mm' }, ui: { visible: '=washer' } },
    },
    ifc: { occurrence: { NominalLength: '=l' } },
    representations: [],
  }));
  const r = doc.flex();
  assert.deepEqual(r.diagnostics, []);
  assert.deepEqual(r.ui, { thickness: { visible: false }, washer: { enabled: true } });
  assert.deepEqual(r.ifc, { occurrence: { NominalLength: 0.1 } });
  const values = doc.flex({ washer: true }, { part: 'values' });
  assert.deepEqual([values.ui.thickness, values.ifc], [{ visible: true }, r.ifc]);
  const geometry = doc.flex({}, { part: 'geometry' });
  assert.deepEqual([geometry.ui, geometry.ifc], [undefined, undefined]);
  assert.equal(doc.flex({ washer: 1 }).ui, undefined);
  doc.free();
});

test('typeNode evaluates ifc.type and the properties that belong on the type node', () => {
  const doc = loaded(source({
    class: 'IfcSanitaryTerminal', manufacturer: 'Example', uri: 'https://example.org/tap',
    inputs: {
      kind: { type: 'string', default: 'SINK' },
      rim: { type: 'boolean', default: false },
      steel: { type: 'material', optional: true },
    },
    derived: { side: { type: 'string', expr: '=if(handedness == "mirrored", "L", "R")' } },
    tables: {
      taps: {
        columns: { kind: { role: 'input' }, rim: { role: 'input' } },
        rows: { sink: { kind: 'SINK', rim: false }, bath: { kind: 'BATH', rim: true }, wrong: { kind: 'TAP', rim: false } },
      },
    },
    properties: {
      'bsi::ifc::prop::Kind': '=kind',
      'bsi::ifc::prop::Rim': { expr: '=kind', when: '=rim' },
      'bsi::ifc::prop::Side': '=side',
    },
    ifc: { type: { PredefinedType: '=kind' } },
    representations: [],
  }));
  const evaluated = (row) => {
    const r = doc.typeNode(row);
    assert.ok(r.ok, JSON.stringify(r));
    const { 'bsi::ifc::prop::Kind': kind, 'bsi::ifc::prop::Rim': rim, 'bsi::ifc::prop::Side': side, 'ifcxparam::ifc': ifc } = r.attributes;
    return { kind, rim, side, ifc };
  };
  assert.deepEqual(evaluated('sink'), { kind: 'SINK', rim: undefined, side: undefined, ifc: { type: { PredefinedType: 'SINK' } } });
  assert.deepEqual(evaluated('bath'), { kind: 'BATH', rim: 'BATH', side: undefined, ifc: { type: { PredefinedType: 'BATH' } } });
  const wrong = doc.typeNode('wrong');
  assert.equal(wrong.ok, false);
  assert.deepEqual(wrong.diagnostics.map((e) => [e.diagnostic.kind, e.diagnostic.path]), [['validation', '#/ifc/type/PredefinedType']]);
  assert.equal(doc.typeNode('wrong', {}, { part: 'values' }).values.kind, 'TAP');
  doc.free();
});

test("flex passes the basin's own flex cases", () => {
  const doc = loaded(basin);
  const cases = JSON.parse(basin).flex;
  assert.ok(cases.length > 0);
  for (const c of cases) {
    const r = doc.flex(c.values);
    for (const [id, want] of Object.entries(c.expect.derived ?? {})) {
      assert.equal(want.u, 'm');
      assert.equal(r.derived[id], Number(want.q), id);
    }
    for (const [id, want] of Object.entries(c.expect.checks ?? {})) assert.equal(r.checks[id], want, id);
    assert.equal(r.records === undefined, c.expect.geometry === 'none');
    assert.equal(r.sourceHash === undefined, c.expect.geometry === 'none');
  }
});

test('source and canonical forms flex to the same records and sourceHash', () => {
  const fromSource = loaded(basin);
  const fromCanonical = loaded(fromSource.canonical);
  assert.equal(fromCanonical.form, 'canonical');
  const values = { width: { q: '550', u: 'mm' } };
  const a = fromSource.flex(values, { representations: ['Clearance'] });
  const b = fromCanonical.flex(values, { representations: ['Clearance'] });
  assert.ok(a.sourceHash);
  assert.deepEqual(a, b);
});

test('a diagnostic offset slices the expression string in UTF-16 code units', () => {
  // Two UTF-16 code units for the emoji before the undeclared name.
  const expr = '=concat("😀", zz)';
  const r = load(source({ derived: { s: { type: 'string', expr } } }));
  assert.equal(r.ok, false);
  assert.equal(r.diagnostics.length, 1);
  const [e] = r.diagnostics;
  assert.deepEqual(e.diagnostic, { kind: 'load', code: 'load', path: '#/derived/s/expr' });
  assert.equal(e.pointer, '/derived/s/expr');
  assert.equal(expr.slice(e.start, e.end), 'zz');
});

test('flex reports rejected values, a failed check and evaluation errors', () => {
  const doc = loaded(basin);
  const rejected = doc.flex({ nope: 1, width: { q: '2', u: 's' } });
  assert.deepEqual(rejected.diagnostics.map((e) => [e.diagnostic.code, e.diagnostic.attribute]), [
    ['undeclaredKey', 'nope'],
    ['valueType', 'width'],
  ]);
  assert.deepEqual(rejected.derived, {});

  const failed = doc.flex({ depth: { q: '300', u: 'mm' }, wasteDiameter: { q: '90', u: 'mm' } });
  assert.deepEqual(failed.diagnostics, [
    { diagnostic: { kind: 'evaluation', check: '#/checks/wasteFits' }, message: 'check wasteFits failed' },
  ]);
  assert.deepEqual(failed.checks, { tapHoleOnRim: 'pass', wasteFits: 'fail' });
});

test('a document that does not parse gives one load diagnostic', () => {
  const r = load('{');
  assert.equal(r.ok, false);
  assert.equal(r.diagnostics.length, 1);
  assert.equal(r.diagnostics[0].diagnostic.kind, 'load');
});

test('flex values must be an object', () => {
  const doc = loaded(basin);
  assert.throws(() => doc.flex([]), { name: 'Error', message: /not a JSON object/ });
});

test('an argument that is no string is a TypeError and never reaches the module', () => {
  const doc = loaded(basin);
  const before = JSON.stringify(doc.flex());
  const none = [5, true, {}, [], ['x'], 5n, Symbol('s'), () => 'x', new String('x'), { length: 3 }];
  const places = {
    row: (v) => doc.typeNode(v),
    'catalog.package': (v) => doc.typeNode('B500', {}, { catalog: { package: v, digest: 'x' } }),
    'catalog.digest': (v) => doc.typeNode('B500', {}, { catalog: { package: 'x', digest: v } }),
    part: (v) => doc.typeNode('B500', {}, { part: v }),
    handedness: (v) => doc.flex({}, { handedness: v }),
  };
  for (const [name, f] of Object.entries(places)) {
    for (const v of none) assert.throws(() => f(v), { name: 'TypeError', message: `${name} must be a string` });
  }
  for (const v of none) assert.throws(() => doc.flex({}, { part: v }), { name: 'TypeError', message: 'part must be a string' });
  for (const v of [undefined, null]) assert.throws(() => doc.typeNode(v), { name: 'TypeError', message: 'row must be a string' });
  for (const v of ['Body', 5, null, {}, [5], [undefined]]) {
    assert.throws(() => doc.flex({}, { representations: v }), { name: 'TypeError', message: 'representations must be an array of strings' });
  }
  for (const v of [5, 'x', [5]]) {
    assert.throws(() => load(basin, v), { name: 'TypeError', message: 'documents must be an array of JSON strings' });
    assert.throws(() => load(basin, [], { meshes: v }), { name: 'TypeError', message: 'meshes must be an array of JSON strings' });
  }
  // What JSON cannot write.
  const unwritten = [Symbol('s'), () => 1, { toJSON() {} }];
  for (const v of unwritten) {
    assert.throws(() => doc.flex(v), { name: 'TypeError', message: 'values must be a JSON value' });
    assert.throws(() => doc.typeNode('B500', v), { name: 'TypeError', message: 'values must be a JSON value' });
  }
  for (const v of [undefined, ...unwritten]) {
    assert.throws(() => load(v), { name: 'TypeError', message: 'doc must be a JSON value' });
    assert.throws(() => digest(v), { name: 'TypeError', message: 'doc must be a JSON value' });
    assert.throws(() => doc.checkPackage(v), { name: 'TypeError', message: 'pkg must be a JSON value' });
  }
  // An option left out or null is absent, and the document still gives what it gave.
  assert.equal(JSON.stringify(doc.flex({}, { handedness: null, part: null })), before);
  assert.equal(JSON.stringify(doc.flex()), before);
  doc.free();
});

test('flex binds the contexts of a definition and gives its outputs', () => {
  const reveal = source({
    language: 'ifcx-param/1.1',
    context: { host: { from: 'parent', class: ['IfcWall'], provides: { thickness: { type: 'length' } } } },
    interface: { outputs: { depth: { type: 'length', expr: '= if(isBound(host), host.thickness, w)' } } },
  });
  const doc = loaded(reveal);
  assert.deepEqual(doc.flex().outputs, { depth: 1 });
  const thick = { host: { thickness: { q: '300', u: 'mm' } } };
  assert.deepEqual(doc.flex({}, { context: thick }).outputs, { depth: 0.3 });
  assert.notEqual(doc.flex({}, { context: thick }).sourceHash, doc.flex().sourceHash);
  assert.deepEqual(doc.flex({}, { context: { host: null } }).outputs, { depth: 1 });
  assert.throws(() => doc.flex({}, { context: { wall: {} } }), { message: /^context: .*\/wall/ });
  doc.free();
});

test('lookup packages resolve only at their canonical digest', () => {
  const elbow = read('pipe-elbow.json');
  const dims = read('pipe-elbow-dims.json');
  const altered = JSON.stringify({ ...JSON.parse(dims), licence: 'changed' });
  for (const documents of [[], [altered]]) {
    const result = load(elbow, documents);
    assert.equal(result.ok, false);
    assert.deepEqual(result.diagnostics.map((e) => e.diagnostic), [
      { kind: 'load', code: 'unresolved', path: '#/tables/dims' },
    ]);
  }
  assert.throws(() => load(elbow, ['{']), TypeError);
  const result = load(elbow, [dims]);
  assert.equal(result.ok, true);
  const flex = result.document.flex({});
  assert.deepEqual(flex.diagnostics, []);
  assert.ok(flex.sourceHash);
});

test('shared uses retain separate records and a child stamp', () => {
  const child = loaded(basin).canonical;
  const digest = 'sha256-' + createHash('sha256').update(child).digest('hex');
  const { id, version } = JSON.parse(child);
  const parent = source({
    class: 'IfcBuildingElementProxy',
    representations: [{ identifier: 'Body', ops: [{
      op: 'use', id: 'sink', shared: true, ref: { definition: id + '@' + version, digest },
    }] }],
  });
  const result = load(parent, [child]);
  assert.equal(result.ok, true, JSON.stringify(result));
  const flex = result.document.flex({});
  assert.deepEqual(flex.diagnostics, []);
  assert.deepEqual(flex.records.representations, {});
  assert.ok(flex.sharedChildren.sink.records.representations.Body.length);
  assert.notEqual(flex.sharedChildren.sink.sourceHash, flex.sourceHash);
});

test('a stored child is held to the values its use site gives', () => {
  const { definitions, cases } = JSON.parse(readFileSync(new URL('../../spec/vectors/resolution.json', import.meta.url), 'utf8'));
  // The vectors write a real as {real} and a digest within them as zeros.
  const digests = {};
  const stored = (x) => {
    if (x === null || typeof x !== 'object') return x;
    if (Object.keys(x).join() === 'real') return Number(x.real);
    if (Array.isArray(x)) return x.map(stored);
    const o = Object.fromEntries(Object.entries(x).map(([k, v]) => [k, stored(v)]));
    return o.digest && digests[o.definition] ? { ...o, digest: digests[o.definition] } : o;
  };
  const documents = [];
  let doc;
  for (const name of ['stud', 'drawer', 'chest']) {
    const pin = `example.org/test/${name}@1.0.0`;
    doc?.free();
    const r = load(stored(definitions[pin]), documents);
    assert.ok(r.ok, JSON.stringify(r));
    doc = r.document;
    digests[pin] = 'sha256-' + createHash('sha256').update(doc.canonical).digest('hex');
    documents.push(doc.canonical);
  }
  const nodes = stored(cases.find((c) => c.id === 'child-values').nodes);
  const values = { width: 0.6, wood: { ref: 'ash' } };
  const clean = { ok: true, diagnostics: [], unsupported: [] };
  assert.deepEqual(doc.checkChildren('occ', nodes, values), clean);
  // A child that is not in the file is not checked.
  assert.deepEqual(doc.checkChildren('occ', {}, values), clean);

  const child = '4a7dd7f7-0b92-58ca-a6b0-547c528da1c1';
  const attribute = 'ifcxparam::value::org.example::test.drawer::width';
  nodes[child].attributes[attribute] = 0.5;
  const wrong = doc.checkChildren('occ', nodes, values);
  assert.equal(wrong.ok, false);
  assert.deepEqual(wrong.diagnostics.map((e) => e.diagnostic), [{ kind: 'validation', code: 'childValue', node: child, attribute }]);
  // An instance that does not evaluate gives its own diagnostics.
  const failed = doc.checkChildren('occ', nodes, { width: 'wide' });
  assert.equal(failed.ok, false);
  assert.ok(failed.diagnostics.length && failed.diagnostics.every((e) => e.diagnostic.code !== 'childValue'), JSON.stringify(failed));

  for (const v of [undefined, null, 5, {}]) assert.throws(() => doc.checkChildren(v, {}), { name: 'TypeError', message: 'path must be a string' });
  assert.throws(() => doc.checkChildren('occ'), { name: 'TypeError', message: 'nodes must be a JSON value' });
  assert.throws(() => doc.checkChildren('occ', []), { name: 'Error', message: /not a JSON object/ });
  assert.throws(() => doc.checkChildren('occ', { a: 5 }), { name: 'Error', message: /not a node/ });
  assert.throws(() => doc.checkChildren('occ', {}, Symbol('s')), { name: 'TypeError', message: 'values must be a JSON value' });
  assert.throws(() => doc.checkChildren('occ', {}, {}, { representations: 'Body' }), { name: 'TypeError', message: 'representations must be an array of strings' });
  assert.throws(() => doc.checkChildren('occ', {}, {}, { handedness: 5 }), { name: 'TypeError', message: 'handedness must be a string' });
  doc.free();
});

test('missingMaterials lists the stored materials whose node is not there', () => {
  const { cases } = JSON.parse(readFileSync(new URL('../../spec/vectors/resolution.json', import.meta.url), 'utf8'));
  const listed = cases.filter((c) => c.expect.missingMaterials);
  assert.ok(listed.length >= 5);
  const byKey = (list) => list.map((m) => JSON.stringify(m, ['node', 'attribute', 'pointer', 'material'])).sort();
  for (const c of listed) assert.deepEqual(byKey(missingMaterials(c.nodes)), byKey(c.expect.missingMaterials), c.id);
  assert.deepEqual(missingMaterials({}), []);
  assert.throws(() => missingMaterials(), { name: 'TypeError', message: 'nodes must be a JSON value' });
  assert.throws(() => missingMaterials([]), { name: 'Error', message: /not a JSON object/ });
  assert.throws(() => missingMaterials({ a: 5 }), { name: 'Error', message: /not a node/ });
});
