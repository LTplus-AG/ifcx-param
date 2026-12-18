/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The IFC bound of an `ifc` attribute's value (spec/settable-attributes.md, decision 3): outside it
// a literal is the load error `ifcBound` and a computed value the evaluation error of that code.
import { readFileSync } from 'node:fs';

const { classes } = JSON.parse(readFileSync(new URL('../settable-attributes.json', import.meta.url), 'utf8'));
const BOUNDS = { IfcPositiveLengthMeasure: (v) => v > 0 };
const own = (o, k) => (o !== undefined && Object.hasOwn(o, k) ? o[k] : undefined);

// Whether the SI value `v` of `ifc.<node>.<name>` on class `cls` is within its bound.
export const inBound = (cls, node, name, v) => own(BOUNDS, own(own(own(classes, cls), node), name)?.ifc)?.(v) ?? true;
// The pointers of a canonical definition's `ifc` attributes whose length literal is out of bound.
export const literalsOutOfBound = (doc) => ['occurrence', 'type'].flatMap((node) => Object.entries(doc?.ifc?.[node] ?? {})
  .filter(([name, x]) => x?.op === 'lit' && x.args?.length === 2 && x.args[1].m === 1 && Object.keys(x.args[1]).length === 1 && !inBound(doc.class, node, name, x.args[0]))
  .map(([name]) => `/ifc/${node}/${name}`));
