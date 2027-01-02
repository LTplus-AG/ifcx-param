/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The rules of the frame convention lint, on evaluation results written by hand.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { frameWarnings, keyWarnings, nameWarnings, voidWarnings } from '../tools/lint.js';

const ETIM = { frameConvention: 'etim-mc' };
const port = (origin, axis) => ({ frame: { origin, ...(axis && { axis, refDirection: [1, 0, 0] }) } });
const box = (lo, hi, more = {}) => ({ record: 'extrude', frames: [], block: { x: [lo[0], hi[0]], y: [lo[1], hi[1]], z: [lo[2], hi[2]] }, ...more });
/** Off the origin in every axis, so L2 warns of it. */
const AWAY = box([1, 1, 1], [2, 2, 2]);
const instance = (Body, more = {}) => ({ sourceHash: 'x', records: { representations: { Body } }, ...more });
const lint = (ports, geometry, { doc = ETIM, values = {}, mesh } = {}) => {
  const parts = { values: { sourceHash: 'x', ports: Object.fromEntries(ports.map((p, i) => [`p${i}`, p])), ...values }, geometry };
  return frameWarnings(doc, (part) => parts[part], mesh);
};
const says = (found, message) => {
  assert.deepEqual(found.map((w) => w.path), ['#/frameConvention']);
  assert.match(found[0].message, message);
};
const MEET = /centrelines of the \d ports meet at/;
const PLANE = /on no boundary plane of the Body/;

test('without the convention, or when the defaults do not evaluate, there is no lint', () => {
  assert.deepEqual(lint([], instance([AWAY]), { doc: {} }), []);
  assert.deepEqual(lint([], instance([AWAY]), { values: { sourceHash: undefined } }), []);
  assert.deepEqual(lint([], { diagnostics: [] }), []);
  assert.deepEqual(lint([], instance([])), []);
});

test('centrelines that meet in one point want the origin there', () => {
  const elbow = (x, z) => [port([x, -0.1, z], [0, -1, 0]), port([x + 0.1, 0, z], [1, 0, 0])];
  assert.deepEqual(lint(elbow(0, 0), instance([AWAY])), []);
  says(lint(elbow(0.02, 0.03), instance([box([0, 0, 0], [1, 1, 1])])), /meet at \[20, 0, 30\] mm/);
  // Three, the third of which runs along the first.
  says(lint([...elbow(0.02, 0), port([0.02, 0.1, 0], [0, 1, 0])], instance([AWAY])), /3 ports meet at \[20, 0, 0\] mm/);
  // An axis of any length, and the default one, local z.
  says(lint([port([0.05, 0, 9]), port([9, 0, 0.01], [-7, 0, 0])], instance([AWAY])), /meet at \[50, 0, 10\] mm/);
});

test('an offset is rounding up to half a millimetre', () => {
  const crossing = (gap, x) => [port([x, 0, 0], [0, 0, 1]), port([0, gap, 0], [1, 0, 0])];
  assert.deepEqual(lint(crossing(0, 0.0004), instance([AWAY])), []);
  says(lint(crossing(0, 0.0006), instance([AWAY])), MEET);
  // Lines 0.8 mm apart meet halfway; lines 2 mm apart do not.
  says(lint(crossing(0.0008, 0.1), instance([AWAY])), MEET);
  says(lint(crossing(0.002, 0.1), instance([AWAY])), PLANE);
  assert.deepEqual(lint([], instance([box([1, 1, 0.0004], [2, 2, 2])])), []);
  says(lint([], instance([box([1, 1, 0.0006], [2, 2, 2])])), PLANE);
});

test('at a shallow bend the origin is near the centrelines and not their crossing', () => {
  // The second line passes `gap` beside the origin, at `deg` to the first, which passes through it.
  const bend = (deg, gap) => {
    const [c, s] = [Math.cos((deg * Math.PI) / 180), Math.sin((deg * Math.PI) / 180)];
    return [port([0, 0, -0.1], [0, 0, -1]), port([gap * c + 0.1 * s, 0, -gap * s + 0.1 * c], [s, 0, c])];
  };
  for (const deg of [90, 45, 15, 5, 1]) {
    assert.deepEqual(lint(bend(deg, 0.0004), instance([AWAY])), [], `${deg} deg`);
    says(lint(bend(deg, 0.0006), instance([AWAY])), MEET);
  }
  // Both lines off the origin.
  assert.deepEqual(lint([port([0.0004, 0, 0], [0, 0, 1]), port([0, 0, 0.0004], [1, 0, 0])], instance([AWAY])), []);
});

test('ports that share one centreline want the origin on it, or on the Body', () => {
  const straight = (y) => [port([0, y, -0.1], [0, 0, -1]), port([0, y, 0.1], [0, 0, 1])];
  assert.deepEqual(lint(straight(0), instance([AWAY])), []);
  says(lint(straight(0.05), instance([AWAY])), PLANE);
  assert.deepEqual(lint(straight(0.05), instance([box([1, 0, 1], [2, 1, 2])])), []);
  // Within 0.1 deg of parallel, whose crossing far away is no point to put an origin at.
  assert.deepEqual(lint([port([0, 0, 0], [0, 0, 1]), port([0, 0.0001, 0], [0.001, 0, 1])], instance([AWAY])), []);
});

test('otherwise the origin is on a boundary plane of the Body', () => {
  // One port, two that are parallel, and three of which two meet.
  const parallel = [port([0.1, 0.1, 0]), port([0.2, 0.1, 0])];
  for (const ports of [[], [port([1, 1, 1])], parallel, [...parallel, port([0, 0.1, 0.3], [1, 0, 0])]]) {
    assert.deepEqual(lint(ports, instance([box([-1, -1, 0], [1, 1, 1])])), []);
    assert.deepEqual(lint(ports, instance([box([-1, -1, -1], [1, 0, 1])])), []);
    says(lint(ports, instance([box([-1, -1, -1], [1, 1, 1])])), /bounds are \[-1000, -1000, -1000\] to \[1000, 1000, 1000\] mm/);
    says(lint(ports, instance([AWAY])), PLANE);
  }
  // The planes are unbounded: an origin beside a face but in its plane passes.
  assert.deepEqual(lint([], instance([box([5, 5, 0], [6, 6, 1])])), []);
  // The bounds are those of every record together, so a face between two of them is none.
  says(lint([], instance([box([-1, -1, 0], [1, 1, 1]), box([-1, -1, -1], [1, 1, 0])])), PLANE);
});

test('the Body is its entries of every view and its shared children, and no other representation', () => {
  const inside = box([-1, -1, -1], [1, 1, 1]);
  const set = (representations) => ({ sourceHash: 'x', records: { representations } });
  assert.deepEqual(lint([], set({ 'Body@PLAN_VIEW': [box([0, 1, 1], [1, 2, 2])] })), []);
  assert.deepEqual(lint([], set({ FootPrint: [inside] })), []);
  const child = (z) => ({ ...set({ Body: [box([-1, -1, 0], [1, 1, 1])] }), frames: [{ origin: [0, 0, z] }] });
  assert.deepEqual(lint([], { ...set({}), sharedChildren: { u: child(0) } }), []);
  says(lint([], { ...set({}), sharedChildren: { u: child(-0.5) } }), PLANE);
  // A shared child in a shared child, each moved.
  assert.deepEqual(lint([], { ...set({}), sharedChildren: { u: { ...set({}), frames: [{ origin: [0, 0, 1] }], sharedChildren: { v: child(-1) } } } }), []);
  const mesh = { points: [[1, 1, 0], [2, 1, 0], [1, 2, 3]] };
  assert.deepEqual(lint([], set({ Body: [{ record: 'mesh', digest: 'd', frames: [] }] }), { mesh: (d) => d === 'd' && mesh }), []);
});

test('bounds that may be larger than the solid warn only of an origin outside them on every axis', () => {
  const cut = (operand) => instance([{ record: 'boolean', operation: 'difference', frames: [], operands: [operand, AWAY] }]);
  assert.deepEqual(lint([], cut(box([-1, -1, -1], [1, 1, 1]))), []);
  // Outside on one axis: the solid may have a boundary plane at x = 0 or y = 0.
  assert.deepEqual(lint([], cut(box([-1, -1, 9], [1, 1, 10]))), []);
  says(lint([], instance([box([-1, -1, 9], [1, 1, 10])])), PLANE);
  says(lint([], cut(AWAY)), PLANE);
});

test('a result the evaluator cut gives no lint', () => {
  assert.deepEqual(lint([], instance([AWAY]), { values: { truncated: { '/ports': 9 } } }), []);
  assert.deepEqual(lint([], instance([AWAY], { truncated: { '/sharedChildren': 9 } })), []);
  says(lint([], instance([AWAY]), { values: { truncated: { '/properties': 9 } } }), PLANE);
});

test('a property that only repeats an input is its name in an export, and frees the id', () => {
  const ref = (id) => ({ op: 'ref', args: [id] });
  const half = { op: '/', args: [ref('width'), { op: 'lit', args: [2] }] };
  const set = (id) => ({ op: 'isSet', args: [ref(id)] });
  const at = (properties, tables = []) => nameWarnings({ inputs: { width: { type: 'length' }, height: { type: 'length' } }, properties }, tables).warnings.map((w) => w.path);
  assert.deepEqual(at({ 'x::width': half }), ['#/properties/x::width']);
  assert.deepEqual(at({ 'x::Size': ref('width'), 'x::width': half }), []);
  assert.deepEqual(at({ 'x::width': half, 'x::Size': ref('width') }), []);
  assert.deepEqual(at({ 'x::width': ref('width') }), []);
  // Two of one name for one input are one value; for two inputs they are not.
  assert.deepEqual(at({ 'x::Size': ref('width'), 'y::Size': ref('width') }), []);
  assert.deepEqual(at({ 'x::Size': ref('width'), 'y::Size': ref('height') }), ['#/properties/y::Size']);
  // Only one that is there whenever the input has a value frees the id.
  assert.deepEqual(at({ 'x::Size': { expr: ref('width'), when: set('width') }, 'x::width': half }), []);
  assert.deepEqual(at({ 'x::Size': { expr: ref('width'), when: set('height') }, 'x::width': half }), ['#/properties/x::width']);
  // The TypeName is no property in an export.
  assert.deepEqual(at({ 'bsi::ifc::prop::TypeName': ref('width'), 'x::width': half }), ['#/properties/x::width']);
  // An ifcProperty may not fit the target schema, and the value then has its id again.
  assert.equal(nameWarnings({ inputs: { width: { type: 'length', ifcProperty: { set: 'Pset_A', name: 'W' } } }, properties: { 'x::width': half } }, []).total, 1);
  // A column of the type node takes the free id too.
  const column = [['#/tables/t', { a: { role: 'property', property: 'y::width' } }]];
  assert.deepEqual(at({ 'x::Size': ref('width') }, column), []);
  assert.deepEqual(at({}, column), ['#/tables/t/columns/a/property']);
});

test('a repeat key built from the index alone is an ordinal', () => {
  const [i, n] = ['i', 'step'].map((name) => ({ op: 'ref', args: [name] }));
  const concat = (...args) => ({ op: 'concat', args });
  const lit = { op: 'lit', args: ['p'] };
  const warned = (key, more = {}, derived = {}) => {
    const repeat = { op: 'repeat', index: 'i', key, body: [], ...more };
    return keyWarnings({ derived, representations: [{ identifier: 'Body', ops: [{ op: 'group', ops: [] }, { op: 'group', ops: [repeat] }] }] }).warnings.map((w) => w.path);
  };
  const at = ['#/representations/0/ops/1/ops/0/key'];
  assert.deepEqual(warned(concat(lit, i)), at);
  assert.deepEqual(warned(concat(lit, i), { keyKind: 'ordinal' }), []);
  // An input tells the parts apart, itself or through a derived value, and a derived constant does not.
  assert.deepEqual(warned(concat(n, i)), []);
  assert.deepEqual(warned(concat(n, i), {}, { step: { expr: { op: 'ref', args: ['width'] } } }), []);
  assert.deepEqual(warned(concat(n, i), {}, { step: { expr: lit } }), at);
  // The index of a repeat around it is another name.
  assert.deepEqual(warned({ op: 'ref', args: ['j'] }), []);
});

const HOST = { language: 'ifcx-param/1.1', context: { host: { from: 'parent', provides: { thickness: { type: 'length' }, name: { type: 'string' } } } } };
/** The warnings for voids that `at(thickness in mm)` gives as `[lo, hi]` in mm along y. */
const voids = (at, doc = {}, ids = ['hole']) => voidWarnings(
  { ...HOST, interface: { voids: Object.fromEntries(ids.map((id) => [id, {}])) }, ...doc },
  (_, context) => {
    const { q, u } = context.host.thickness;
    const spans = at(Number(q) * { mm: 1, m: 1000 }[u]);
    return spans && { records: { representations: Object.fromEntries(Object.entries(spans).map(([key, [lo, hi]]) => [key, [box([0, lo / 1000, 0], [0.3, hi / 1000, 0.3])]])) } };
  },
);

test('a void that falls short of the host is warned of', () => {
  const one = (from, past) => voids((t) => ({ Void: [from, t + past] }));
  for (const [from, past] of [[-10, 10], [-1, 1], [-1.0005, 1.0005], [5, 25]]) assert.deepEqual(one(from, past), [], `${from} ${past}`);
  for (const [from, past] of [[0, 0], [-0.9, 0.9], [7, 7], [0, 10], [-10, 0.5], [0.5, 10]]) {
    const [found, ...more] = one(from, past);
    assert.deepEqual([found?.path, more], ['#/interface/voids/hole', []], `${from} ${past}`);
    assert.match(found.message, /voidOvershoot/);
  }
  // Mirrored, a void runs to the other side.
  assert.deepEqual(voids((t) => ({ Void: [-t - 10, 10] })), []);
  assert.equal(voids((t) => ({ Void: [-t, 0] })).length, 1);
  // One that does not grow with the host, as a niche or its width and height, says nothing.
  assert.deepEqual(voids(() => ({ Void: [-10, 300] })), []);
  // Of several, the one that falls short.
  assert.deepEqual(voids((t) => ({ 'Void.a': [-10, t + 10], 'Void.b': [0, t] }), {}, ['a', 'b']).map((w) => w.path), ['#/interface/voids/b']);
});

test('a void is measured in the flex cases that give the host', () => {
  const flex = (thickness) => [{ values: {}, context: {} }, { values: {}, context: { host: { thickness } } }];
  // Short only in a thin host.
  const at = (t) => ({ Void: t < 250 ? [0, t] : [-10, t + 10] });
  assert.deepEqual(voids(at), []);
  const [found] = voids(at, { flex: flex({ q: '0.1', u: 'm' }) });
  assert.match(found.message, /^in flex case 1 .*thickness is 100 mm/);
  assert.deepEqual(voids(() => undefined, { flex: flex({ q: '100', u: 'mm' }) }), []);
});

test('a ninth case outside the void check is reported and the defaults are still checked', () => {
  const flex = Array.from({ length: 9 }, (_, i) => ({ context: { host: { thickness: { q: i === 8 ? '100' : '200', u: 'mm' } } } }));
  const at = (t) => ({ Void: t < 200 ? [0, t] : [-10, t + 10] });
  const [warning] = voids(at, { flex });
  assert.equal(warning?.path, '#/flex/8');
  assert.match(warning.message, /overshoot.*first 8 of 9/);
  const defaults = voids((t) => ({ Void: t >= 300 ? [0, t] : [-10, t + 10] }), { flex });
  assert.ok(defaults.some((w) => /^at the defaults.*voidOvershoot/.test(w.message)));
});

test('a cutOut without a void cuts nothing from 1.1 on', () => {
  const face = { envelopes: { round: { kind: 'cutOut' }, room: { kind: 'operation' } } };
  const lint = (doc) => voidWarnings(doc, () => assert.fail('nothing to measure')).map((w) => w.path);
  assert.deepEqual(lint({ language: 'ifcx-param/1.1', interface: face }), ['#/interface/envelopes/round']);
  assert.deepEqual(lint({ language: 'ifcx-param/1.0', interface: face }), []);
  assert.deepEqual(lint({ language: 'ifcx-param/1.1', interface: { envelopes: { room: face.envelopes.room } } }), []);
});
