/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The closed sets of a port's `domain`, `flow` and `system` and of a repeat's `keyKind`
// (spec-sketch.md, Ports; Annex C item 42), and the rule that a port's `size` and `height` are above
// zero (item 143). The sets are those of spec/schemas/common-1.schema.json, so a copy of the examples
// folder runs on its own; spec/tools/check.mjs checks that the two are equal.
import { own } from './canon.mjs';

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

// The evaluation error of the port member `name` at the SI value `v`, or undefined.
export function portValueError(name, v) {
  if (name === 'phases') return v >= 1 && v <= 3 ? undefined : 'portPhases';
  return name === 'size' || name === 'height' ? (v > 0 ? undefined : 'portSize') : undefined;
}

const token = (k) => k.replace(/~/g, '~0').replace(/\//g, '~1');
// The `keyKind` of each repeat under `v`, at `at`, that is outside its set.
const keyKinds = (v, at) => (v === null || typeof v !== 'object' ? [] : [
  ...(v.op === 'repeat' && Object.hasOwn(v, 'keyKind') && !KEY_KINDS.includes(v.keyKind) ? [{ code: 'load', path: `${at}/keyKind`, message: 'is not a keyKind' }] : []),
  ...Object.entries(v).flatMap(([k, x]) => keyKinds(x, `${at}/${token(k)}`))]);
// The load errors these rules find in a lowered definition, each {code, path, message}, `path` a JSON
// Pointer: a stated member outside its set, and a literal length that is not above zero.
export const portErrors = (doc) => [
  ...Object.entries(doc?.interface?.ports ?? {}).flatMap(([id, p]) => {
    const at = `/interface/ports/${token(id)}`;
    return [
      ...Object.keys(PORT_SETS).filter((k) => Object.hasOwn(p, k) && !PORT_SETS[k].includes(p[k])).map((k) => ({ code: 'load', path: `${at}/${k}`, message: `is not in the set of a port's ${k}` })),
      ...['height', 'size'].filter((k) => own(p, k)?.op === 'lit' && p[k].args[1]?.m === 1 && portValueError(k, p[k].args[0])).map((k) => ({ code: 'portSize', path: `${at}/${k}`, message: 'is not above zero' })),
    ];
  }),
  ...keyKinds(doc?.representations, '/representations'),
];
