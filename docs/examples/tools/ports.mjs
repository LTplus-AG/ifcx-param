/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The closed sets of a port's `domain`, `flow` and `system` and of a repeat's `keyKind`
// (spec-sketch.md, Ports; Annex C item 42), and the rule that a port's `size` and `height` are above
// zero (item 143). The sets are those of spec/schemas/common-1.schema.json, so a copy of the examples
// folder runs on its own; spec/tools/check.mjs checks that the two are equal.
import { digestOf, own } from './canon.mjs';
import { normalAxis, orthogonal } from './frames.mjs';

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
// What a reader without the definition finds wrong first with the `ports` and `portsDigest` of a
// derived record: {code, pointer}, `pointer` within the record, or undefined. The ports come in id
// order, the members of each in name order, and the digest after them.
export function portRecordError(rec) {
  const digest = { code: 'portDigest', pointer: '/portsDigest' };
  const ports = own(rec, 'ports');
  if (ports === undefined) return own(rec, 'portsDigest') === undefined ? undefined : digest;
  const map = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
  if (!map(ports)) return { code: 'portShape', pointer: '/ports' };
  for (const id of Object.keys(ports).sort()) {
    const at = `/ports/${token(id)}`;
    if (!map(ports[id])) return { code: 'portShape', pointer: at };
    const member = portFault(ports[id]);
    if (member !== undefined) return { code: 'portShape', pointer: `${at}/${token(member)}` };
  }
  return rec.portsDigest === digestOf(portsPreimage(ports)) ? undefined : digest;
}

const token = (k) => k.replace(/~/g, '~0').replace(/\//g, '~1');
// The `keyKind` of each repeat under `v`, at `at`, that is outside its set.
const keyKinds = (v, at) => (v === null || typeof v !== 'object' ? [] : [
  ...(v.op === 'repeat' && Object.hasOwn(v, 'keyKind') && !KEY_KINDS.includes(v.keyKind) ? [{ code: 'load', path: `${at}/keyKind`, message: 'is not a keyKind' }] : []),
  ...Object.entries(v).flatMap(([k, x]) => keyKinds(x, `${at}/${token(k)}`))]);
// The load errors these rules find in a lowered definition, each {code, path, message}, `path` a JSON
// Pointer: a stated member or a literal `voltageType` outside its set, and a literal length that is not above zero.
export const portErrors = (doc) => [
  ...Object.entries(doc?.interface?.ports ?? {}).flatMap(([id, p]) => {
    const at = `/interface/ports/${token(id)}`;
    return [
      ...Object.keys(PORT_SETS).filter((k) => Object.hasOwn(p, k) && !PORT_SETS[k].includes(p[k])).map((k) => ({ code: 'load', path: `${at}/${k}`, message: `is not in the set of a port's ${k}` })),
      ...['height', 'size'].filter((k) => own(p, k)?.op === 'lit' && p[k].args[1]?.m === 1 && portValueError(k, p[k].args[0])).map((k) => ({ code: 'portSize', path: `${at}/${k}`, message: 'is not above zero' })),
      ...(own(p, 'voltageType')?.op === 'lit' && typeof p.voltageType.args[0] === 'string' && portValueError('voltageType', p.voltageType.args[0])
        ? [{ code: 'load', path: `${at}/voltageType`, message: 'is not AC, DC or ACDC' }] : []),
    ];
  }),
  ...keyKinds(doc?.representations, '/representations'),
];
