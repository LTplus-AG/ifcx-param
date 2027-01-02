/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Checks the reference definitions, whose documents check.mjs has validated against the schemas:
// every flex case passes; every package is canonical bytes and loads by itself and against its
// definition, with sound trade item and article numbers; every row evaluates with no check of severity `error` failing
// and the mesh of its solids is where EXPECTED says, as in every flex case with geometry;
// and the draft importer profile of each definition agrees with its classes, inputs and enum members.
// spec/tools/check.mjs checks the form of a profile. Usage:
// node check-reference.mjs <reference dir>; exits 1 on any failure.
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { catalogErrors, checkValues, evalIfc, evalPorts, evaluator, inlineTableErrors, isWritten, jcs, lower, own, packageErrors, propExpr, runFlex, si } from './lib.mjs';
import { emitRecords } from '../../../spec/tools/emit.mjs';
import * as geometry from '../../../spec/tools/geometry.mjs';
import * as trig from '../../../spec/tools/trig.mjs';

const dir = process.argv[2];
if (!dir) { console.error('usage: node check-reference.mjs <reference dir>'); process.exit(2); }
let checks = 0; let fails = 0;
const ok = (cond, what) => { checks++; if (!cond) { fails++; console.log(`FAIL ${what}`); } };
const none = (errors, what) => ok(!errors.length, `${what}: ${errors.map((e) => `${e.path} ${e.what}`).join('; ')}`);
const read = (d) => readdirSync(d).filter((f) => f.endsWith('.json')).sort().map((f) => [f, readFileSync(join(d, f), 'utf8')]);

const files = read(dir).map(([f, text]) => [f, text, JSON.parse(text)]);
const profiles = read(join(dir, 'profiles')).map(([f, text]) => [f, JSON.parse(text)]);
const definitions = files.filter(([, , d]) => d.kind === 'definition').map(([f, , d]) => [f, lower(d).doc]);
const packages = files.filter(([, , d]) => d.kind === 'package');
ok(definitions.length > 0, `${dir} holds no definition`);

// What a definition should give, written by hand and not read from it: its IFC class, and for the input values
// of a row or a flex case in SI, null where not set, the extent of each op at the top of a representation
// along x, y and z. `round` names the axis that round ops turn around, 0 for x, and those ops, or all: their corners
// then stand at the same angles, or one part shows a gap to the next between two corners. A new definition adds its own.
const EXPECTED = {
  'example.org/electrical/charging-device': {
    class: 'IfcElectricFlowStorageDevice',
    body: ({ width: w, height: h, depth: d }) => ({ body: [[-w / 2, w / 2], [-d / 2, d / 2], [0, h]] }),
  },
  'example.org/ventilation/duct-valve': {
    class: 'IfcDamper',
    round: { axis: 0 },
    body: (v) => {
      const round = (x0, x1, d) => [[x0, x1], [-d / 2, d / 2], [-d / 2, d / 2]];
      const { diameter: d, plate: s, dn1, dn2, working1: z1, working2: z2, rim1, rim2 } = v;
      return {
        end1: round(-v.length1, s - z1, dn1),
        shoulder1: round(-z1, s - z1, Math.max(d, dn1)),
        casing: round(-z1, z2, d),
        shoulder2: round(z2 - s, z2, Math.max(d, dn2)),
        end2: round(z2 - s, v.length2, dn2),
        ...(rim1 !== null && { rim1: round(-z1, rim1 - z1, dn1 + 0.01) }),
        ...(rim2 !== null && { rim2: round(z2 - rim2, z2, dn2 + 0.01) }),
      };
    },
  },
  'example.org/heating/expansion-vessel': {
    class: 'IfcTank',
    round: { axis: 2, ops: ['body', 'rim', 'pipe'] },
    body: (v) => {
      const round = (d, z0, z1) => [[-d / 2, d / 2], [-d / 2, d / 2], [z0, z1]];
      const { height: h, diameter: d, connectionLength: l, rimDiameter: rim, rimHeight, flangeThickness: t, faceHeight } = v;
      const known = (...ids) => ids.every((id) => v[id] !== null);
      const flange = known('flangeDiameter', 'flangeThickness');
      const holes = flange && known('boltCircle', 'boltHole', 'boltCount', 'boltAngle');
      const face = flange && known('faceDiameter', 'faceHeight') ? faceHeight : 0;
      const bottom = v.withLegs ? 0.1 : 0; const dome = Math.min(d / 4, 0.4 * (h - bottom));
      // One leg at the front and two at the back, 30 deg off the side; each 60 mm wide and 30 mm deep.
      const r = v.legRadius ?? 0.4 * d; const side = r * Math.sqrt(3) / 2 + 0.015;
      return {
        body: round(d, bottom, h),
        ...(known('rimDiameter', 'rimHeight') && rim > d && { rim: round(rim, rimHeight - 0.01, rimHeight + 0.01) }),
        ...(v.withLegs && { legs: [[-side, side], [-r, r / 2 + 0.03 * Math.sqrt(3) / 2], [0, bottom + dome]] }),
        pipe: round(v.pipeDiameter, h - dome, h + l - (flange ? t : 0)),
        // The cutters of the holes stand out by 1 mm below the plate and above it, so past the raised face where it is lower.
        ...(flange && { flange: round(v.flangeDiameter, h + l - t - (holes ? 0.001 : 0), h + l + (holes ? Math.max(0, 0.001 - face) : 0)) }),
      };
    },
  },
};
// The meshes one evaluation gives in every representation, by the id of the op at its top; throws where one fails. Of a
// boolean it makes the mesh of each operand, since these tools have no kernel.
function solids(doc, given) {
  const mesh = (r) => {
    if (r.record === 'boolean') return r.operands.flatMap(mesh);
    const profile = r.profile && { ...r.profile, op: r.profile.profile, at: r.profile.frame };
    const made = r.block ? geometry.block(r.block) : geometry[r.record]({ ...r, profile }, trig);
    return [geometry.bake(made, r.frames.map(geometry.recordFrame))];
  };
  const representations = doc.representations ?? [];
  const records = Object.values(emitRecords(doc, given, { representations: [...new Set(representations.map((e) => e.identifier))] }).representations).flat();
  const empty = representations.find((e) => !records.some((r) => r.path.startsWith(`#/representations/${representations.indexOf(e)}/`)) && (e.when === undefined || evaluator(doc, given).ev(e.when)));
  if (empty) throw new Error(`representation ${empty.identifier} has no solid`);
  const top = ({ path }) => { const [, i, , n] = path.slice(2).split('/'); return representations[i].ops[n].id; };
  return Object.entries(Object.groupBy(records, top)).map(([id, rs]) => [id, rs.flatMap(mesh)]);
}
// The extent of every op along x, y and z against EXPECTED, of a boolean over all its operands.
function bodyProblem(doc, given, values) {
  const parts = solids(doc, given);
  // In quarters of a degree: a baked point is rounded, and its angle with it.
  const { round } = EXPECTED[doc.id];
  const angle = (p) => (Math.round(Math.atan2(p[(round.axis + 2) % 3], p[(round.axis + 1) % 3]) * 720 / Math.PI) + 1440) % 1440;
  const angles = (meshes) => jcs([...new Set(meshes.flatMap((m) => m.points.map(angle)))].sort((a, b) => a - b));
  if (round && new Set(parts.filter(([id]) => !round.ops || round.ops.includes(id)).map(([, meshes]) => angles(meshes))).size > 1) return ['the round parts do not have their corners at the same angles'];
  const got = Object.fromEntries(parts.map(([id, meshes]) => [id, [0, 1, 2].map((k) => {
    const along = meshes.flatMap((m) => m.points.map((p) => p[k]));
    return [along.reduce((a, b) => Math.min(a, b)), along.reduce((a, b) => Math.max(a, b))];
  })]));
  const want = EXPECTED[doc.id].body(values);
  const near = (a, b) => a.flat().every((v, i) => Math.abs(v - b.flat()[i]) < 1e-6);
  return [...new Set([...Object.keys(want), ...Object.keys(got)])].filter((id) => !want[id] || !got[id] || !near(got[id], want[id]))
    .map((id) => `op ${id} is at ${jcs(got[id] ?? null)}, not ${jcs(want[id] ?? null)}`);
}

// Whether one row evaluates as a type node that holds its cells: its values, checks, ports, properties and attributes.
// A check that only warns is printed and refuses nothing.
function rowProblem(doc, columns, row, where) {
  const cells = Object.entries(row).filter(([k, cell]) => columns[k].role === 'input' && cell !== null);
  const given = Object.fromEntries(cells.map(([k, cell]) => [k, si(cell)]));
  const rejected = checkValues(doc, given);
  if (rejected) return rejected;
  const { ev, run } = evaluator(doc, given);
  const { checks: results, values } = run((id, e) => { throw e; });
  const failed = Object.entries(results).filter(([id, r]) => r !== 'pass' && doc.checks[id].severity !== 'warning').map(([id]) => `check ${id} fails`);
  for (const [id, r] of Object.entries(results)) if (r !== 'pass' && doc.checks[id].severity === 'warning') console.log(`warning: ${where}: ${doc.checks[id].message.en} (${id})`);
  evalPorts(doc, ev);
  for (const p of Object.values(doc.properties ?? {})) if (isWritten(p, ev)) ev(propExpr(p));
  for (const node of ['type', 'occurrence']) evalIfc(doc, node, ev);
  return (failed.length ? failed : bodyProblem(doc, given, values)).join('; ');
}

// The numbers a row is found by: a GTIN of 8, 12, 13 or 14 digits with its check digit, an article number
// that is not empty, and neither twice.
const checkDigit = (gtin) => [...gtin].reverse().slice(1).reduce((sum, c, i) => sum + c * (i % 2 ? 1 : 3), 0);
const isGtin = (v) => /^(?:\d{8}|\d{12,14})$/.test(v) && (checkDigit(v) + Number(v.at(-1))) % 10 === 0;
function numberErrors({ columns, rows }) {
  const seen = new Set();
  return Object.entries(columns).filter(([, { role }]) => role === 'gtin' || role === 'article').flatMap(([k, { role }]) => Object.entries(rows).flatMap(([id, row]) => {
    const v = row[k] ?? '';
    const what = seen.has(`${role} ${v}`) ? 'is there twice' : (role === 'gtin' ? !isGtin(v) : !v.trim()) && 'is no such number';
    seen.add(`${role} ${v}`);
    return what ? [{ path: `/rows/${id}/${k}`, what: `${role} ${jcs(v)} ${what}` }] : [];
  }));
}

for (const [f, doc] of definitions) {
  none(inlineTableErrors(doc), f);
  const expected = own(EXPECTED, doc.id);
  ok(expected?.class === doc.class, `${f}: EXPECTED has ${expected?.class ?? 'no entry'} for the class ${doc.class}`);
  const flex = runFlex(doc);
  ok(flex.length > 0, `${f} has no flex case`);
  for (const r of flex) ok(!r.problems.length, `${f} flex case ${r.index}: ${r.problems.join('; ')}`);
  doc.flex?.forEach((c, i) => {
    if (c.expect.geometry === 'none' || c.expect.error !== undefined) return;
    let problem;
    try {
      const given = Object.fromEntries(Object.entries(c.values).map(([k, v]) => [k, si(v)]));
      problem = bodyProblem(doc, given, evaluator(doc, given).run((id, e) => { throw e; }).values).join('; ');
    } catch (e) { problem = e.message; }
    ok(!problem, `${f} flex case ${i + 1}: ${problem}`);
  });
  ok(packages.some(([, , p]) => p.for === doc.id), `${f} has no package`);
  ok(profiles.some(([, p]) => p.definition === `${doc.id}@${doc.version}`), `${f} has no profile`);
}
for (const [f, text, pkg] of packages) {
  const doc = definitions.find(([, d]) => d.id === pkg.for)?.[1];
  ok(doc, `${f} is for no definition of ${dir}`);
  ok(text === jcs(pkg), `${f} is not in canonical bytes`);
  none(packageErrors(pkg), f);
  none(numberErrors(pkg), f);
  if (!doc) continue;
  none(catalogErrors(pkg, doc), f);
  for (const [id, row] of Object.entries(pkg.rows)) {
    let problem;
    try { problem = rowProblem(doc, pkg.columns, row, `${f} row ${id}`); } catch (e) { problem = e.message; }
    ok(!problem, `${f} row ${id}: ${problem}`);
  }
}
// An input is filled by one feature, or by one part of one, and its `uri`, `portCode`, `part`, `displayUnit`, type and
// `default` agree with the profile. One that no feature of the class states is listed with its `uri`, and is optional.
for (const [f, p] of profiles) {
  const doc = definitions.find(([, d]) => `${d.id}@${d.version}` === p.definition)?.[1];
  ok(doc, `profiles/${f} is for no definition of ${dir}`);
  if (!doc) continue;
  for (const c of Object.values(p.classes)) {
    ok(doc.classification.some((k) => k.code === c.code && k.version === c.version && k.uri === c.uri), `profiles/${f}: ${c.code} version ${c.version} at ${c.uri} is no classification of the definition`);
  }
  const listed = [...p.features, ...(p.ignored ?? [])];
  const places = listed.map(({ classOf, portCode, feature }) => `${classOf} ${portCode ?? ''} ${feature}`);
  ok(new Set(places).size === places.length, `profiles/${f} lists a feature twice`);
  for (const { feature, uri } of listed) ok(uri.endsWith(`/prop/${feature}`), `profiles/${f}: ${uri} is not ${feature}`);
  const filled = p.features.filter(({ to }) => to !== undefined)
    .flatMap(({ to, ...feature }) => (typeof to === 'string' ? [[undefined, to]] : Object.entries(to)).map(([part, id]) => ({ ...feature, id, part })));
  const absent = p.notInClass?.inputs ?? {};
  const named = [...filled.map(({ id }) => id), ...Object.keys(absent)];
  ok(new Set(named).size === named.length, `profiles/${f} names an input twice`);
  for (const id of Object.keys(doc.inputs)) ok(named.includes(id), `profiles/${f} does not name the input ${id}`);
  for (const [id, uri] of Object.entries(absent)) {
    const input = own(doc.inputs, id);
    ok(input?.optional === true && (input.uri ?? null) === uri, `profiles/${f}: ${id} is no optional input with the uri ${uri}`);
  }
  for (const { id, part, classOf, portCode = classOf === 'product' ? '0' : undefined, feature, uri, type, unit, values, required } of filled) {
    const input = own(doc.inputs, id);
    ok(input, `profiles/${f}: ${feature} fills ${id}, which is no input`);
    if (!input) continue;
    ok(input.uri === uri && input.part === part && (input.portCode ?? '0') === portCode,
      `profiles/${f}: ${id} is ${input.uri} ${input.portCode ?? '0'} ${input.part ?? ''}, not ${uri} ${portCode} ${part ?? ''}`);
    const kind = input.type.enum !== undefined ? 'value' : input.type === 'boolean' ? 'logical' : 'number';
    ok(kind === (type === 'range' || type === 'coordinate' ? 'number' : type), `profiles/${f}: ${feature} is a ${type}, and ${id} takes a ${kind}`);
    ok(input.displayUnit === unit, `profiles/${f}: ${feature} is in ${unit}, and ${id} is shown in ${input.displayUnit}`);
    ok(required === (input.default !== undefined), `profiles/${f}: ${feature} is ${required ? '' : 'not '}required, and ${id} has ${input.default === undefined ? 'no' : 'a'} default`);
    const members = Object.fromEntries((doc.enums?.[input.type.enum] ?? []).map((m) => [m.code, m.id]));
    ok(jcs(members) === jcs(values ?? {}), `profiles/${f}: the values of ${feature} are not the members of ${id}`);
  }
  // A feature that counts only for some values of another input: one that a feature fills, and has these values.
  for (const { feature, onlyWhen, to, required } of p.features) {
    if (!onlyWhen) continue;
    const input = filled.find(({ id }) => id === onlyWhen.input) && own(doc.inputs, onlyWhen.input);
    const values = input?.type === 'boolean' ? [true, false] : (doc.enums?.[input?.type.enum] ?? []).map((m) => m.id);
    ok(onlyWhen.is.every((v) => values.includes(v)), `profiles/${f}: ${feature} depends on ${jcs(onlyWhen)}, which no other feature gives`);
    ok(!required && to !== onlyWhen.input, `profiles/${f}: ${feature} depends on another input, so it is not required and does not fill it`);
  }
  // An unconfirmed sideways part of a coordinate can be wrong with no check to find it.
  const open = Object.values(p.axes).filter(({ from, confirmed }) => from !== 'z' && !confirmed).map(({ from }) => from);
  for (const { feature, refuseUnlessAccepted: refuse, type, to } of p.features) {
    if (type === 'coordinate') ok(jcs([...refuse].sort()) === jcs(open.filter((part) => Object.hasOwn(to, part)).sort()), `profiles/${f}: ${feature} refuses ${refuse}, and ${open} are not confirmed`);
  }
}
console.log(`reference definitions: ${checks} checks, ${fails} failures`);
process.exit(fails ? 1 : 0);
