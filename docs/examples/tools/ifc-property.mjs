/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The load rules of `ifcProperty`, the standard IFC property an input or a property is
// (spec-sketch.md, Properties and IFC attributes; Annex C item 177): its shape, that of `ifcProperty`
// in spec/schemas/common-1.schema.json, and that no two values of one node name the same one.
const token = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');
const isMap = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
const MEMBERS = { name: /^[^=]/u, set: /^Pset_./u };
const fits = (v, k) => Object.hasOwn(v, k) && typeof v[k] === 'string' && MEMBERS[k].test(v[k]);

// The errors of the values of one node, `maps` a list of [pointer, id or key to value], in id or key order.
function nodeErrors(maps) {
  const seen = new Set();
  return maps.flatMap(([at, map]) => Object.keys(map ?? {}).sort().flatMap((key) => {
    if (!isMap(map[key]) || !Object.hasOwn(map[key], 'ifcProperty')) return [];
    const v = map[key].ifcProperty; const path = `${at}/${token(key)}/ifcProperty`;
    const load = (p, message) => ({ code: 'load', path: p, message });
    if (!isMap(v)) return [load(path, 'is not {set, name}')];
    const wrong = [...new Set([...Object.keys(MEMBERS), ...Object.keys(v)])].filter((k) => !Object.hasOwn(MEMBERS, k) || !fits(v, k))
      .map((k) => load(`${path}/${token(k)}`, !Object.hasOwn(MEMBERS, k) ? 'is an unknown member' : k === 'set' ? 'is not a set name beginning with Pset_' : 'is not a property name'));
    if (!fits(v, 'set') || !fits(v, 'name')) return wrong;
    const pair = JSON.stringify([v.set, v.name]);
    if (seen.has(pair)) wrong.push(load(path, 'names the set and name of another value'));
    seen.add(pair);
    return wrong;
  }));
}
// The `properties` of each `element` op (1.1) under `v`, whose child is a node of its own.
const elements = (v, at) => (v === null || typeof v !== 'object' ? [] : [
  ...(v.op === 'element' && isMap(v.properties) ? [[`${at}/properties`, v.properties]] : []),
  ...Object.entries(v).flatMap(([k, x]) => elements(x, `${at}/${token(k)}`))]);

// The load errors in a definition, each {code, path, message}, `path` a JSON Pointer.
export const ifcPropertyErrors = (doc) => [
  ...nodeErrors([['/inputs', doc?.inputs], ['/properties', doc?.properties]]),
  ...elements(doc?.representations, '/representations').flatMap((own) => nodeErrors([own])),
];
