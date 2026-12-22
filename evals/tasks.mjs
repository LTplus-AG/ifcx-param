/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The tasks of the M1a eval (docs/authoring-plan.md, Corpus, skill and evals). Each is
// `{id, prompt, attempts, heldOut?, target?, start?, only?, inputs?, between?, cases?, form?, own?,
// finding?, product?}` as score.mjs reads it; `heldOut` lists the examples `param_examples` must not serve while it runs.
import { readFileSync } from 'node:fs';
import { productTasks } from './products.mjs';
import { buildSeeds, flexPath } from './seeds.mjs';

const read = (path) => readFileSync(new URL(`../docs/examples/${path}`, import.meta.url), 'utf8');
const hidden = (name) => JSON.parse(readFileSync(new URL(`hidden/${name}.json`, import.meta.url), 'utf8')).cases;
const mm = (q) => ({ q: String(q), u: 'mm' });

const ONE_BLOCK = 'End your reply with one fenced json block and nothing after it:';

/** Task a: the lever handle from its spec sheet. */
function author() {
  const cases = hidden('lever-handle');
  return {
    id: 'author-lever-handle', attempts: 3, heldOut: ['example.org/hardware/lever-handle'],
    prompt: `Write the ifcx-param definition of this product, in source form, with flex cases of your own. Use the ids the sheet gives.\n\n${read('sheets/lever-handle.md')}\n${ONE_BLOCK} the complete definition.`,
    target: JSON.parse(read('lever-handle.json')), form: 'source',
    inputs: cases.map((c) => c.values), cases: cases.map(({ values, expect }) => ({ values, expect })),
  };
}

/** Task b: an upstand on the basin, there only above a width. */
export function upstand() {
  const target = JSON.parse(read('wall-basin.json'));
  const zero = { q: '0', u: 'm' };
  target.inputs.upstandHeight = { type: 'length', default: mm(80), range: [mm(50), mm(200)] };
  target.derived.hasUpstand = { type: 'boolean', expr: '= width > 700 mm' };
  target.representations[0].ops.push({
    id: 'upstand', op: 'block', material: '= material', when: '= hasUpstand',
    x: ['= -width / 2', '= width / 2'], y: [{ q: '-12', u: 'mm' }, zero], z: [zero, '= upstandHeight'],
  });
  return target;
}
function feature() {
  return {
    id: 'feature-basin-upstand', attempts: 1,
    prompt: `Start from the example example.org/sanitary/wall-basin and add an upstand along the wall: a rectangular solid \`upstand\` in the Body, of the basin's material, as wide as the basin, 12 mm thick in front of the wall, and rising from the rim by a new length input \`upstandHeight\` (80 mm, from 50 mm to 200 mm). It is there only when the basin is wider than 700 mm, which a new boolean derived value \`hasUpstand\` says. Change nothing else, the envelopes included, but add flex cases for the upstand.\n\n${ONE_BLOCK} the complete edited definition.`,
    target: upstand(), only: JSON.parse(read('wall-basin.json')), own: { given: JSON.parse(read('wall-basin.json')).flex, more: 1 },
    inputs: [{ width: mm(700) }, { width: mm(710) }, { width: mm(900), depth: mm(500), upstandHeight: mm(200) }, { upstandHeight: mm(210) }],
    between: [{ width: mm('700.001') }],
    cases: [
      ...JSON.parse(read('wall-basin.json')).flex,
      { values: { width: mm(700) }, expect: { derived: { hasUpstand: false } } },
      { values: { width: mm(710) }, expect: { derived: { hasUpstand: true } } },
      { values: { width: mm(900), upstandHeight: mm(200) }, expect: { derived: { hasUpstand: true }, checks: { wasteFits: 'pass', tapHoleOnRim: 'pass' } } },
      { values: { width: mm(710), upstandHeight: mm(50) }, expect: { derived: { hasUpstand: true } } },
      { values: { upstandHeight: mm(40) }, expect: { error: 'range', geometry: 'none' } },
    ],
  };
}

const WHERE = 'the diagnostic\'s "path", or its "attribute" when it has no path; leave "path" out when it has neither';

/** Task c: each seeded error. */
const repair = ({ code, path, flexPath: at, intent, doc, target, inputs }) => ({
  id: `repair-${code}`, attempts: 1,
  prompt: `This definition has one error, which shows when it is checked, evaluated or run through its flex cases. ${intent} Find the error and correct it with the smallest change that makes the definition say that. Keep every id, and keep the flex cases unless one is itself the error.\n\n${JSON.stringify(doc)}\n\n${ONE_BLOCK} {"code": the registry code of the error you found, "path": ${WHERE}, "doc": the complete corrected definition}.`,
  finding: { code, path, ...(at && { flexPath: at }) }, start: doc, target, inputs, cases: target.flex ?? [], own: target.flex && { given: target.flex, more: 0 },
});

/** Task d: failing cases to explain. */
function explain() {
  const silencer = JSON.parse(read('splitter-silencer.json'));
  const elbow = JSON.parse(read('pipe-elbow.json'));
  // Without the range the pitch divides by zero, two derived values away from the property that reads it.
  const open = structuredClone(silencer);
  delete open.inputs.splitters.range;
  open.properties['org.example::prop::Gap'] = '= gap';
  const failing = (doc, values) => ({ ...doc, flex: [{ values, expect: {} }] });
  const turned = failing(elbow, { angle: { q: '50', u: 'deg' } });
  return [
    ['check', failing(silencer, { width: mm(2100), splitters: 10 }), { check: '#/checks/widthListed' }],
    ['step', turned, { code: 'step', path: '#/inputs/angle', flexPath: flexPath(turned) }],
    ['division', failing(open, { splitters: 0 }), { code: 'divisionByZero', path: '#/derived/pitch/expr' }],
  ].map(([name, doc, finding]) => ({
    id: `explain-${name}`, attempts: 1, doc, finding,
    prompt: `The flex case of this definition should pass and fails. Why? Explain it in a few sentences, then give the cause.\n\n${JSON.stringify(doc)}\n\n${ONE_BLOCK} {"code": the registry code, "path": ${WHERE}} for an error, or {"check": the field path of the check} for a failed check.`,
  }));
}

/** The tasks, and the bundle that the server is given for all of them. */
export function buildTasks(evaluator) {
  const { seeds, bundle } = buildSeeds(evaluator);
  return {
    tasks: [author(), ...productTasks(), feature(), ...seeds.map(repair), ...explain()],
    bundle: [...bundle, { name: 'copper-elbow-dims.json', text: read('pipe-elbow-dims.json') }],
  };
}
