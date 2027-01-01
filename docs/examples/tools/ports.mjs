/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The closed sets of a port's `domain`, `flow` and `system`, of a repeat's `keyKind`
// (spec-sketch.md, Ports; Annex C item 42) and of an input's `part` (Inputs; item 166), and the rule that a port's `size` and `height` are above
// zero (item 143). The sets are those of spec/schemas/common-1.schema.json, so a copy of the examples
// folder runs on its own; spec/tools/check.mjs checks that the two are equal.
import { digestOf, own } from './canon.mjs';
import { normalAxis, orthogonal } from './frames.mjs';

// The expression of a port member, which may stand in {expr, when}.
const exprOf = (v) => (v !== null && typeof v === 'object' && Object.hasOwn(v, 'expr') ? v.expr : v);

export const PORT_SETS = {
  domain: ['CABLE', 'CABLECARRIER', 'DUCT', 'PIPE'],
  flow: ['SINK', 'SOURCE', 'SOURCEANDSINK'],
  system: ['AIRCONDITIONING', 'AUDIOVISUAL', 'CATENARY_SYSTEM', 'CHEMICAL', 'CHILLEDWATER', 'COMMUNICATION', 'COMPRESSEDAIR',
    'CONDENSERWATER', 'CONTROL', 'CONVEYING', 'DATA', 'DISPOSAL', 'DOMESTICCOLDWATER', 'DOMESTICHOTWATER', 'DRAINAGE', 'EARTHING',
    'ELECTRICAL', 'ELECTROACOUSTIC', 'EXHAUST', 'FIREPROTECTION', 'FIXEDTRANSMISSIONNETWORK', 'FUEL', 'GAS', 'HAZARDOUS', 'HEATING',
    'LIGHTING', 'LIGHTNINGPROTECTION', 'MOBILENETWORK', 'MONITORINGSYSTEM', 'MUNICIPALSOLIDWASTE', 'OIL', 'OPERATIONAL',
    'OPERATIONALTELEPHONYSYSTEM', 'OVERHEAD_CONTACTLINE_SYSTEM', 'POWERGENERATION', 'RAINWATER', 'REFRIGERATION', 'RETURN_CIRCUIT',
    'SECURITY', 'SEWAGE', 'SIGNAL', 'STORMWATER', 'TELEPHONE', 'TV', 'VACUUM', 'VENT', 'VENTILATION', 'WASTEWATER', 'WATERSUPPLY'],
};
export const KEY_KINDS = ['ordinal'];
export const INPUT_PARTS = ['max', 'min', 'x', 'y', 'z'];

// The closed set of a CABLE port's `voltageType` (item 70), an expression.
export const VOLTAGE_TYPES = ['AC', 'ACDC', 'DC'];

// The evaluation error of the port member `name` at the SI value `v`, or undefined.
export function portValueError(name, v) {
  if (name === 'phases') return v >= 1 && v <= 3 ? undefined : 'portPhases';
  if (name === 'voltageType') return VOLTAGE_TYPES.includes(v) ? undefined : 'portVoltageType';
  return name === 'size' || name === 'height' ? (v > 0 ? undefined : 'portSize') : undefined;
}

// The preimage of a derived record's `portsDigest` (hashes-records.md, Port digest; item 146).
export const portsPreimage = (ports) => ({ v: 'ifcx-param-ports/1', ports });
const finite3 = (v) => Array.isArray(v) && v.length === 3 && v.every(Number.isFinite);
// All three members and no other, with directions that pass the evaluator's own `frameAxis` test.
const FRAME = ['axis', 'origin', 'refDirection'];
const storedFrame = (v) => v !== null && typeof v === 'object' && Object.keys(v).length === FRAME.length && FRAME.every((k) => finite3(own(v, k)))
  && normalAxis(v.axis) && normalAxis(v.refDirection) && orthogonal(v.axis, v.refDirection);
const text = (v) => typeof v === 'string';
// Whether a stored port may hold `v` as each member; those of CABLE only on a CABLE port.
const STORED = {
  domain: (v) => PORT_SETS.domain.includes(v), flow: (v) => PORT_SETS.flow.includes(v), system: (v) => PORT_SETS.system.includes(v),
  frame: storedFrame,
  code: text, nominalSize: text, connectionTypes: (v) => Array.isArray(v) && v.every(text),
  size: (v) => Number.isFinite(v) && v > 0, height: (v) => Number.isFinite(v) && v > 0,
};
const STORED_CABLE = { voltage: Number.isFinite, crossSection: Number.isFinite, phases: (v) => [1, 2, 3].includes(v), voltageType: (v) => VOLTAGE_TYPES.includes(v) };
// The first member of a stored port, by name, that is missing or that no evaluator writes.
function portFault(p) {
  const cable = p.domain === 'CABLE';
  const rules = cable ? { ...STORED, ...STORED_CABLE } : STORED;
  const names = new Set([...Object.keys(p), 'domain', 'flow', 'frame', ...(!cable || Object.hasOwn(p, 'height') ? ['size'] : [])]);
  return [...names].sort().find((k) => !Object.hasOwn(rules, k) || !Object.hasOwn(p, k) || !rules[k](p[k]));
}
const map = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
const digest = (v) => text(v) && /^sha256-[0-9a-f]{64}$/.test(v);
const digests = (v) => map(v) && Object.values(v).every(digest);
const vector4 = (v) => Array.isArray(v) && v.length === 4;
const only = (v, required, optional = []) => map(v) && required.every((k) => Object.hasOwn(v, k)) && Object.keys(v).every((k) => required.includes(k) || optional.includes(k));
// The members of an instance's derived record but for `ports` and `portsDigest`, each with the release it
// is part of and whether it may hold `v`, as spec/schemas/record-1.schema.json types it.
const RELEASES = 3; // 1.0 to 1.3
const RECORD = {
  bakeProfileDigest: [0, digest], inputsHash: [0, digest], sourceHash: [0, digest],
  dependencies: [0, (v) => only(v, ['definition', 'uses', 'packages'], ['meshes']) && digest(v.definition) && digests(v.uses) && digests(v.packages)
    && (!Object.hasOwn(v, 'meshes') || (Array.isArray(v.meshes) && v.meshes.length > 0 && v.meshes.every(digest) && new Set(v.meshes).size === v.meshes.length))],
  // From 1.1 on a name can be that of a child of an `element`, `flight/Body`.
  outputDigest: [0, (v, minor) => digests(v) && Object.keys(v).every((k) => (minor >= 1 ? /^[^/]+(?:\/[^/]+)*$/ : /^[^/]+$/).test(k))],
  evaluator: [0, (v) => text(v) && /^\S+@(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)(?:-(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*))*)?(?:\+[0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*)?$/u.test(v)],
  language: [0, (v) => releaseOf(v) !== undefined],
  context: [0, (v) => map(v) && Object.keys(v).length > 0 && Object.entries(v).every(([k, x]) => (k === '$mirrorX' && x === true ? Object.hasOwn(v, 'handedness') : k === 'handedness' ? x === 'normal' || x === 'mirrored' : map(x)))],
  outputs: [1, map],
  cuts: [1, (v) => Array.isArray(v) && v.every((c) => only(c, ['child', 'void', 'digest', 'transform']) && text(c.child) && text(c.void) && digest(c.digest)
    && vector4(c.transform) && c.transform.every((r) => vector4(r) && r.every(Number.isFinite)))
    // Each after the one before it, by `child` and then `void` (cuts.md, The stamp).
    && v.every((c, i) => i === 0 || v[i - 1].child < c.child || (v[i - 1].child === c.child && v[i - 1].void < c.void))],
  baseKnown: [1, (v) => typeof v === 'boolean'],
};
// The minor release `language` names, from 1.0 on, `Infinity` for one of a later major release.
function releaseOf(language) {
  const [, major, minor] = (text(language) && /^ifcx-param\/([1-9][0-9]*)\.(0|[1-9][0-9]*)$/.exec(language)) || [];
  return major === undefined ? undefined : major === '1' ? Number(minor) : Infinity;
}
// What a reader without the definition finds wrong first with a derived record: {code, pointer}, `pointer`
// within the record, or undefined (hashes-records.md, Record shape; item 190). `recordShape` comes
// before what portRecordError finds. A plain host's record (1.1) is checked for its ports only, and one of a
// release this reader does not know only for the digest of them, since a port may have new members there.
export function recordError(rec) {
  if (!map(rec)) return { code: 'recordShape', pointer: '' };
  const has = (k) => Object.hasOwn(rec, k);
  const release = releaseOf(own(rec, 'language')) ?? 0;
  if (release > RELEASES) return portDigestError(rec);
  if (!has('language') && !has('inputsHash') && has('cuts')) return portRecordError(rec);
  const names = new Set([...Object.keys(rec), 'bakeProfileDigest', 'dependencies', 'evaluator', 'inputsHash', 'language', 'outputDigest', 'sourceHash',
    ...(release >= 1 && (has('cuts') || has('baseKnown')) ? ['baseKnown', 'cuts'] : [])]);
  names.delete('ports'); names.delete('portsDigest');
  const fault = [...names].sort().find((k) => { const [since, holds] = own(RECORD, k) ?? [Infinity]; return since > release || !has(k) || !holds(rec[k], release); });
  return fault === undefined ? portRecordError(rec) : { code: 'recordShape', pointer: `/${token(fault)}` };
}

// What it finds wrong first with the record's `ports` and `portsDigest`, as recordError gives it. The ports
// come in id order, the members of each in name order, and the digest after them.
export function portRecordError(rec) {
  const ports = own(rec, 'ports');
  if (ports === undefined) return portDigestError(rec);
  if (!map(ports)) return { code: 'portShape', pointer: '/ports' };
  for (const id of Object.keys(ports).sort()) {
    const at = `/ports/${token(id)}`;
    if (!map(ports[id])) return { code: 'portShape', pointer: at };
    const member = portFault(ports[id]);
    if (member !== undefined) return { code: 'portShape', pointer: `${at}/${token(member)}` };
  }
  return portDigestError(rec);
}
// Whether `portsDigest` is there exactly with `ports` and is their digest.
function portDigestError(rec) {
  const ports = own(rec, 'ports');
  const stated = own(rec, 'portsDigest');
  return stated === (ports === undefined ? undefined : digestOf(portsPreimage(ports))) ? undefined : { code: 'portDigest', pointer: '/portsDigest' };
}

const token = (k) => k.replace(/~/g, '~0').replace(/\//g, '~1');
// The `keyKind` of each repeat under `v`, at `at`, that is outside its set.
const keyKinds = (v, at) => (v === null || typeof v !== 'object' ? [] : [
  ...(v.op === 'repeat' && Object.hasOwn(v, 'keyKind') && !KEY_KINDS.includes(v.keyKind) ? [{ code: 'load', path: `${at}/keyKind`, message: 'is not a keyKind' }] : []),
  ...Object.entries(v).flatMap(([k, x]) => keyKinds(x, `${at}/${token(k)}`))]);
// The load errors these rules find in a lowered definition, each {code, path, message}, `path` a JSON
// Pointer: an input's `part`, a stated member or a literal `voltageType` outside its set, a required `size` with a `when`,
// and a literal length that is not above zero.
export const portErrors = (doc) => [
  ...Object.entries(doc?.interface?.ports ?? {}).flatMap(([id, p]) => {
    const at = `/interface/ports/${token(id)}`;
    return [
      ...Object.keys(PORT_SETS).filter((k) => Object.hasOwn(p, k) && !PORT_SETS[k].includes(p[k])).map((k) => ({ code: 'load', path: `${at}/${k}`, message: `is not in the set of a port's ${k}` })),
      ...(['expr', 'when'].every((k) => own(p, 'size')?.[k] !== undefined) && (p.domain !== 'CABLE' || Object.hasOwn(p, 'height')) ? [{ code: 'load', path: `${at}/size`, message: 'is required, so it has no when' }] : []),
      ...['height', 'size'].filter((k) => exprOf(own(p, k))?.op === 'lit' && exprOf(p[k]).args[1]?.m === 1 && portValueError(k, exprOf(p[k]).args[0])).map((k) => ({ code: 'portSize', path: `${at}/${k}`, message: 'is not above zero' })),
      ...(exprOf(own(p, 'voltageType'))?.op === 'lit' && typeof exprOf(p.voltageType).args[0] === 'string' && portValueError('voltageType', exprOf(p.voltageType).args[0])
        ? [{ code: 'load', path: `${at}/voltageType`, message: 'is not AC, DC or ACDC' }] : []),
    ];
  }),
  ...Object.entries(doc?.inputs ?? {}).filter(([, i]) => Object.hasOwn(i, 'part') && !INPUT_PARTS.includes(i.part))
    .map(([id]) => ({ code: 'load', path: `/inputs/${token(id)}/part`, message: 'is not min, max, x, y or z' })),
  ...keyKinds(doc?.representations, '/representations'),
];
