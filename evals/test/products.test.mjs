/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The score of a product written from its sheet: right answers, and answers broken on purpose. No model.
// `answers/<name>.json` is by the author of the sheets, `answers/<name>-2.json` by the agent that reviewed
// them, built in another way.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import * as evaluator from '../../npm/index.js';
import { score, scorer } from '../score.mjs';
import { buildTasks } from '../tasks.mjs';

evaluator.initSync(readFileSync(new URL('../../npm/pkg/ifcx_param_wasm_bg.wasm', import.meta.url)));
const { tasks, bundle } = buildTasks(evaluator);
const scoring = scorer(evaluator, bundle);
const read = (path) => readFileSync(new URL(path, import.meta.url), 'utf8');
const mm = (q) => ({ q: String(q), u: 'mm' });
const op = (doc, i) => doc.representations[0].ops[i];

/** The rules that the answer in the file `answer` fails after `change`. */
function fails(answer, change = () => {}) {
  const name = answer.replace(/-2$/, '');
  const reply = JSON.parse(read(`answers/${answer}.json`));
  change(reply.doc, reply);
  const { pass, parts, notes } = score(scoring, tasks.find((t) => t.id === `product-${name}`), reply);
  const failed = Object.keys(parts).filter((k) => !parts[k]);
  assert.equal(pass, !failed.length);
  // Each verdict says why.
  if (failed.some((rule) => rule !== 'class' && rule !== 'own')) assert.ok(notes.length);
  return failed;
}

/** Each product with its broken answers: what is wrong, the rules that must see it, and the change. */
const BROKEN = {
  'wall-basin': [
    ['a size of one model is wrong', ['bounds', 'points'], (d) => { d.tables.models.rows.m80.a = mm(810); }],
    ['the article numbers of two models are exchanged', ['articles'], (d) => {
      const { m65, m80 } = d.tables.models.rows;
      [m65.article, m80.article] = [m80.article, m65.article];
    }],
    ['the basin is behind the wall', ['bounds', 'points'], (d) => { op(d, 0).y = ['= 0 mm', '= b']; }],
    ['the waste is at half the projection, not at T', ['ports'], (d) => { d.interface.ports.waste.frame.origin[1] = '= -b / 2'; }],
    ['hot and cold are exchanged', ['ports'], (d) => { const { hot, cold } = d.interface.ports; [hot.system, cold.system] = [cold.system, hot.system]; }],
    ['the siphon cover is always there', ['bounds', 'points'], (d) => { delete op(d, 1).when; }],
    ['the siphon cover is too narrow, which the bounds do not show', ['points'], (d) => { op(d, 1).x = ['= -90 mm', '= 90 mm']; }],
    ['the siphon cover is offered for the model 45', ['refused'], (d) => { d.checks.coverFits.severity = 'warning'; d.flex.pop(); d.flex.push({ values: { cover: true }, expect: {} }); }],
  ],
  'pipe-elbow': [
    ['the tube is a solid bar', ['points'], (d) => { for (const o of d.representations[0].ops) { o.profile.op = 'circle'; delete o.profile.wall; } }],
    ['the wall of one size is wrong', ['points'], (d) => { d.tables.sizes.rows.r54.s = mm(3); }],
    ['the bend turns to the other side', ['bounds', 'points', 'ports'], (d) => {
      op(d, 1).at = { origin: ['= -tangent', '= -r', '= 0 mm'], axis: [-1, 0, 0], refDirection: [0, 1, 0] };
      op(d, 2).at.origin[1] = '= -tangent * sin(bend)';
      op(d, 2).at.axis[1] = '= -sin(bend)';
      d.interface.ports.b.frame = { origin: ['= reach * cos(bend)', '= -reach * sin(bend)', '= 0 mm'], axis: ['= cos(bend)', '= -sin(bend)', 0], refDirection: [0, 0, 1] };
    }],
    ['right with 90 degrees only', ['bounds', 'points', 'ports'], (d) => { d.derived.tangent.expr = '= r'; }],
    ['the straight ends are missing', ['bounds', 'points'], (d) => { d.representations[0].ops = [op(d, 1)]; }],
    ['a port points into the fitting', ['ports'], (d) => { d.interface.ports.a.frame.axis = [1, 0, 0]; }],
    ['an article number follows a rule and not the sheet', ['articles'], (d) => { d.tables.sizes.rows.r54.no45 = '61544'; d.flex.splice(1, 1); }],
    ['bends are offered that are not made', ['refused'], (d) => { delete d.checks; d.flex.pop(); }],
  ],
  'duct-silencer': [
    ['the flanges are of one size', ['bounds', 'points'], (d) => { d.derived.f.expr = '= 20 mm'; }],
    ['the flange follows the width only', ['bounds', 'points'], (d) => { d.derived.f.expr = '= if(b > 1000 mm, 30 mm, 20 mm)'; }],
    ['the larger flange starts at 1000 already', ['bounds', 'points'], (d) => { d.derived.f.expr = '= if(max(b, h) >= 1000 mm, 30 mm, 20 mm)'; }],
    ['the first splitter is at the side wall, which the bounds do not show', ['points'], (d) => { op(d, 2).body.x = ['= -b / 2 + i * pitch', '= -b / 2 + i * pitch + thickness']; }],
    ['one splitter is missing', ['points'], (d) => { op(d, 2).count = '= n - 1'; }],
    ['width and height of the ports are exchanged', ['ports'], (d) => { for (const p of Object.values(d.interface.ports)) [p.size, p.height] = [p.height, p.size]; }],
    ['the air goes the other way', ['ports'], (d) => { const p = d.interface.ports; [p.in.flow, p.out.flow] = [p.out.flow, p.in.flow]; }],
    ['any width in steps of 100 is offered', ['refused'], (d) => { delete d.checks; d.flex = [{ values: {}, expect: {} }, { values: { b: mm(1000) }, expect: {} }]; }],
    ['the width goes too far', ['refused'], (d) => { d.inputs.b.range[1] = mm(2700); op(d, 2).max = 14; }],
    ['the order number has the length before the height', ['articles'], (d) => { d.derived.orderNo.expr = d.derived.orderNo.expr.replace('h / 1 mm', 'X').replace('len / 1 mm', 'h / 1 mm').replace('X', 'len / 1 mm'); d.flex.shift(); d.flex.push({ values: {}, expect: {} }); }],
  ],
};

/** Shapes with the right bounds that the review found, each a change of the second answer. */
const plate = (from, to) => (d) => { d.representations[0].ops.push({ id: 'plate', op: 'block', x: ['= -wide / 2', '= wide / 2'], y: [from, to], z: ['= -high / 2', '= high / 2'] }); };
const without = (id) => (d) => { d.representations[0].ops = d.representations[0].ops.filter((o) => o.id !== id); };
const SHAPES = {
  'pipe-elbow-2': [
    ['a disc closes an opening', (d) => { d.representations[0].ops.push({ id: 'cap', op: 'extrude', profile: { op: 'circle', radius: '= tube / 2' }, at: { origin: ['= -c', '= 0 mm', '= 0 mm'], axis: [1, 0, 0], refDirection: [0, 1, 0] }, depth: '= 1 mm' }); }],
    ['a disc closes a joint', (d) => { d.representations[0].ops.push({ id: 'cap', op: 'extrude', profile: { op: 'circle', radius: '= tube / 2' }, at: op(d, 0).ops[0].at, depth: '= thick' }); }],
    ['a gap of 3 mm before the bend', (d) => { const [leg] = op(d, 0).ops; leg.at.origin[0] = '= -cut - 3 mm'; leg.depth = '= leg - 3 mm'; }],
    ['only the bend is solid', (d) => { op(d, 1).profile = { op: 'circle', radius: '= tube / 2', origin: ['= rad', '= 0 mm'] }; }],
  ],
  'duct-silencer-2': [
    ['a plate closes the inlet', plate('= 0 mm', '= 20 mm')],
    ['a plate closes the outlet', plate('= long - 20 mm', '= long')],
    ['a plate closes the duct beside its middle', plate('= long / 2 + 5 mm', '= long / 2 + 15 mm')],
    ['the bottom sheet of the casing is missing', without('cb')],
    ['the top sheet of the casing is missing', without('ct')],
    ['the splitters have half the height', (d) => { op(d, 12).body.profile.y = '= high / 2'; }],
    ['the splitters end 50 mm before the ends', (d) => { const { body } = op(d, 12); body.at.origin[1] = '= long - 50 mm'; body.depth = '= long - 100 mm'; }],
  ],
};
for (const [answer, shapes] of Object.entries(SHAPES)) {
  for (const [what, change] of shapes) test(`${answer}: ${what}`, () => assert.deepEqual(fails(answer, change), ['points']));
}

for (const [name, broken] of Object.entries(BROKEN)) {
  for (const answer of [name, `${name}-2`]) test(`${answer}: the right answer passes`, () => assert.deepEqual(fails(answer), []));
  for (const [what, rules, change] of broken) test(`${name}: ${what}`, () => assert.deepEqual(fails(name, change), rules));

  test(`${name}: what any product must have`, () => {
    const all = ['check', 'choices', 'class', 'own', 'bounds', 'points', 'ports', 'articles', 'refused'];
    assert.deepEqual(fails(name, (d) => { d.class = 'IfcWall'; delete d.ifc; }), ['class']);
    assert.deepEqual(fails(name, (d) => { delete d.flex; }), ['own']);
    assert.deepEqual(fails(name, (d) => { d.flex = [d.flex[0], d.flex[0]]; }), ['own']);
    assert.deepEqual(fails(name, (d) => { d.flex[0].expect = { error: 'range', geometry: 'none' }; }), ['own']);
    assert.deepEqual(fails(name, (d) => { delete d.interface; }), ['ports']);
    assert.deepEqual(fails(name, (d) => { const { ports } = d.interface; ports.more = structuredClone(Object.values(ports)[0]); }), ['ports']);
    // Nothing is measured without a clean document and its choices.
    assert.deepEqual(fails(name, (d) => { op(d, 0).id = '1'; }), all.filter((r) => r !== 'choices'));
    assert.deepEqual(fails(name, (_, reply) => { delete reply.choices; }), all.filter((r) => r !== 'check'));
    assert.deepEqual(fails(name, (_, reply) => { delete reply.doc; }), all);
    assert.deepEqual(fails(name, (d) => { d.representations = []; }), ['bounds', 'points']);
  });
}

test('an answer in other words passes', () => {
  // The document as text, other ids, other units, another box.
  assert.deepEqual(fails('wall-basin', (d, reply) => {
    op(d, 0).id = 'slab';
    op(d, 0).z = ['= -14.5 cm', '= 0 m'];
    op(d, 1).op = 'extrude';
    Object.assign(op(d, 1), { profile: { op: 'polygon', points: [['= -95 mm', '= 0 mm'], ['= -95 mm', '= -250 mm'], ['= 95 mm', '= -250 mm'], ['= 95 mm', '= 0 mm']] }, at: { origin: ['= 0 mm', '= 0 mm', '= -445 mm'], axis: [0, 0, 1], refDirection: [1, 0, 0] }, depth: '= 0.3 m' });
    for (const k of ['x', 'y', 'z']) delete op(d, 1)[k];
    d.interface.ports = Object.fromEntries(Object.entries(d.interface.ports).map(([id, p]) => [`p_${id}`, p]));
    reply.doc = JSON.stringify(d);
  }), []);
  // A port turned by 90 degrees has its width along z.
  assert.deepEqual(fails('duct-silencer', (d) => { for (const p of Object.values(d.interface.ports)) { p.frame.refDirection = [0, 0, 1]; [p.size, p.height] = [p.height, p.size]; } }), []);
  // A row or its values say the same.
  assert.deepEqual(fails('duct-silencer-2', (_, reply) => { reply.choices.type = { 20: { values: { baffle: mm(100), code: '20' } }, 30: { values: { baffle: mm(200), code: '30' } } }; }), []);
});

test('the number may be a cell of the row that the values choose, named or not', () => {
  const cellOnly = (d) => {
    delete d.properties;
    delete d.inputs.article;
    d.tables.models.columns.article = { role: 'article' };
    d.flex[0].expect = {};
  };
  // Without a choice no row is named.
  assert.deepEqual(fails('wall-basin', cellOnly), []);
  // Another number in the row that the defaults choose.
  assert.deepEqual(fails('wall-basin', (d) => { cellOnly(d); d.tables.models.rows.m55.article = '40650'; }), ['articles']);
  // Two rows of the same sizes: neither is the one.
  assert.deepEqual(fails('wall-basin', (d) => { cellOnly(d); d.tables.models.rows.twin = { ...d.tables.models.rows.m55, article: '40550' }; }), ['articles']);
  // One row for each bend that is made, and the size and the angle are chosen apart.
  const bends = (d) => {
    const { rows } = d.tables.sizes;
    d.inputs = { d: { type: 'length', default: mm(28) }, bend: d.inputs.bend };
    d.enums = {};
    const each = Object.values(rows).flatMap((r) => ['90', '45', '30'].map((a) => ({ d: r.d, bend: { q: a, u: 'deg' }, keyD: r.d, keyBend: { q: a, u: 'deg' }, s: r.s, r: r.r, l: r.l, no: r[`no${a}`] })));
    const length = { role: 'lookup', type: 'length' };
    d.tables = { bends: {
      mustMatchRow: true, keys: ['keyD', 'keyBend'],
      columns: { d: { role: 'input' }, bend: { role: 'input' }, keyD: length, keyBend: { role: 'lookup', type: 'angle' }, s: length, r: length, l: length, no: { role: 'article' } },
      rows: Object.fromEntries(each.filter((r) => r.no).map((r) => [`b${r.no}`, r])),
    } };
    for (const k of ['d', 'articleNo']) delete d.derived[k];
    for (const k of ['s', 'r', 'l']) d.derived[k].expr = `= lookup(bends, [d, bend], "${k}", "exact")`;
    delete d.checks;
    d.flex = [{ values: {}, expect: {} }, { values: { d: mm(54), bend: { q: '45', u: 'deg' } }, expect: {} }];
  };
  const sizes = Object.fromEntries(['18', '22', '28', '35', '54'].map((q) => [q, { values: { d: mm(q) } }]));
  assert.deepEqual(fails('pipe-elbow', (d, reply) => { bends(d); reply.choices['pipe d'] = sizes; }), []);
  assert.deepEqual(fails('pipe-elbow', (d, reply) => { bends(d); reply.choices['pipe d'] = sizes; d.tables.bends.rows.b61548.no = '61544'; }), ['articles']);
});

test('a solid may be a difference or a union', () => {
  const block = (id, out, y) => ({ id, op: 'block', x: [`= -wide / 2 - ${out}`, `= wide / 2 + ${out}`], y, z: [`= -high / 2 - ${out}`, `= high / 2 + ${out}`] });
  /** The flanges as the difference of two blocks, of which the inner one is `out` larger than the duct. */
  const cut = (out) => (d) => {
    const [{ ops }] = d.representations;
    d.representations[0].ops = [
      ...ops.filter(({ id }) => !/^[fg]/.test(id)),
      block('frontBlock', 'rim', ['= 0 mm', '= rim']), block('frontHole', out, ['= -1 mm', '= rim + 1 mm']), { id: 'front', op: 'difference', of: ['frontBlock', 'frontHole'] },
      block('rearBlock', 'rim', ['= long - rim', '= long']), block('rearHole', out, ['= long - rim - 1 mm', '= long + 1 mm']), { id: 'rear', op: 'difference', of: ['rearBlock', 'rearHole'] },
    ];
  };
  assert.deepEqual(fails('duct-silencer-2', cut('0 mm')), []);
  assert.deepEqual(fails('duct-silencer-2', cut('rim / 2')), ['points']); // the hole is too large
  const casing = (...of) => (d) => { d.representations[0].ops.push({ id: 'casing', op: 'union', of }); };
  assert.deepEqual(fails('duct-silencer-2', casing('cl', 'cr', 'cb', 'ct')), []);
  assert.deepEqual(fails('duct-silencer-2', (d) => { casing('cl', 'cr', 'ct')(d); d.representations[0].ops = d.representations[0].ops.filter(({ id }) => id !== 'cb'); }), ['points']);
});

test('a prompt holds the sheet and its choices, and no name of our own definitions', () => {
  for (const { id, prompt, product, heldOut } of tasks.filter((t) => t.product)) {
    assert.ok(prompt.includes(read(`../sheets/${id.slice('product-'.length)}.md`)));
    for (const name of Object.keys(product.choices)) assert.ok(prompt.includes(`- "${name}"`));
    for (const word of [...heldOut, 'tapHoleOffset', 'bowlHeight', 'setback', 'splitterThickness', 'gapInRange', 'sizeLabel']) assert.ok(!prompt.includes(word), word);
  }
});
