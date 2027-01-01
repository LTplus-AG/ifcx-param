/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The load rules of datums (spec/datums.md) and the value of one, over a canonical definition.
import { held } from './booleans.mjs';

const AXES = ['x', 'y', 'z'];
const FORMS = { plane: ['at'], offset: ['by'], midpoint: [], mirror: ['about'] };
const own = (o, k) => (o && Object.hasOwn(o, k) ? o[k] : undefined);
const token = (s) => s.replaceAll('~', '~0').replaceAll('/', '~1');
const listed = (x) => (Array.isArray(x) ? x : []);
const isPlain = (x) => x !== null && typeof x === 'object' && !Array.isArray(x);
const nameOf = (x) => (x?.op === 'ref' && x.args?.length === 1 ? x.args[0] : undefined);

/** The form of datum `d`, the one of its members that names it, or undefined when it has none or several. */
const formOf = (d) => {
  const forms = Object.keys(FORMS).filter((k) => Object.hasOwn(d, k));
  return forms.length === 1 ? forms[0] : undefined;
};

/** The datums that `d` names, as [name, member path]. */
const named = (d, form) => ({
  plane: [], offset: [[d.offset, 'offset']], midpoint: listed(d.midpoint).map((n, i) => [n, `midpoint/${i}`]),
  mirror: [[d.mirror, 'mirror'], [d.about, 'about']],
})[form];

/** The axis of each datum that has one. */
export function datumAxes(doc) {
  const datums = isPlain(doc.datums) ? doc.datums : {};
  const axes = new Map(); const busy = new Set();
  const axis = (id) => {
    if (axes.has(id)) return axes.get(id);
    const d = own(datums, id); const form = isPlain(d) ? formOf(d) : undefined;
    if (form === undefined || busy.has(id)) return undefined;
    busy.add(id);
    const of = named(d, form).map(([n]) => axis(n));
    busy.delete(id);
    const got = form === 'plane' ? d.plane : of.every((a) => a === of[0]) ? of[0] : undefined;
    if (got !== undefined) axes.set(id, got);
    return got;
  };
  Object.keys(datums).forEach(axis);
  return axes;
}

/** The load errors of the datums of `doc` but cycles and those of their expressions, and of a datum in
 * the slot of another axis, as {path, why} sorted by path. A 1.3 `frame` or `in` is the release check's. */
export function datumErrors(doc) {
  const errors = []; const add = (path, why) => errors.push({ path, why });
  const datums = isPlain(doc.datums) ? doc.datums : {}; const axes = datumAxes(doc);
  for (const [id, d] of Object.entries(datums)) {
    const at = `/datums/${token(id)}`;
    if (!isPlain(d)) { add(at, 'not an object'); continue; }
    if (['frame', 'in'].some((k) => Object.hasOwn(d, k))) continue;
    const form = formOf(d);
    if (!form) { add(at, 'not exactly one of plane, offset, midpoint and mirror'); continue; }
    for (const k of Object.keys(d)) if (![form, ...FORMS[form], 'label', 'description'].includes(k)) add(`${at}/${k}`, `no member of a ${form} datum`);
    for (const k of FORMS[form]) if (!Object.hasOwn(d, k)) add(`${at}/${k}`, 'missing');
    if (form === 'plane' && !AXES.includes(d.plane)) add(`${at}/plane`, 'not x, y or z');
    if (form === 'midpoint' && listed(d.midpoint).length !== 2) { add(`${at}/midpoint`, 'not a list of two datums'); continue; }
    const names = named(d, form).filter(([n]) => n !== undefined);
    for (const [n, member] of names) if (typeof n !== 'string' || !Object.hasOwn(datums, n)) add(`${at}/${member}`, `${JSON.stringify(n)} names no datum`);
    const of = names.map(([n]) => axes.get(n));
    if (of.length === 2 && of.every(Boolean) && of[0] !== of[1]) add(`${at}/${form === 'mirror' ? 'about' : 'midpoint'}`, `${names[0][0]} and ${names[1][0]} are not parallel`);
  }
  // A bare datum in a slot of another axis.
  const wrong = (x, axis) => axes.has(nameOf(x)) && axes.get(nameOf(x)) !== axis;
  const elements = (x) => (x?.op === 'list' ? x.args : []);
  const slot = (bad, path) => { if (bad) add(path, 'a datum normal to another axis'); };
  const point = (x, path) => slot(elements(x).slice(0, 3).some((e, i) => wrong(e, AXES[i])), path);
  const visit = ([op, path]) => {
    if (!isPlain(op)) return;
    point(op.at?.origin, `${path}/at/origin`);
    if (op.at && Object.hasOwn(op.at, 'axis')) return;
    if (op.op === 'block') for (const a of AXES) slot(elements(op[a]).some((e) => wrong(e, a)), `${path}/${a}`);
    if (op.op === 'mirror' && isPlain(op.plane)) for (const a of AXES) slot(wrong(op.plane[a], a), `${path}/plane/${a}`);
    for (const h of held(op, path)) h.ops.forEach(visit);
  };
  if (axes.size) {
    listed(doc.representations).forEach((entry, r) => listed(entry.ops).forEach((op, i) => visit([op, `/representations/${r}/ops/${i}`])));
    for (const [id, env] of Object.entries(doc.interface?.envelopes ?? {})) visit([env, `/interface/envelopes/${token(id)}`]);
    for (const [id, port] of Object.entries(doc.interface?.ports ?? {})) point(port?.frame?.origin, `/interface/ports/${token(id)}/frame/origin`);
    for (const [id, anchor] of Object.entries(doc.interface?.anchors ?? {})) point(anchor?.point, `/interface/anchors/${token(id)}/point`);
  }
  return errors.sort((a, b) => (a.path < b.path ? -1 : 1));
}

/** The signed offset of datum `id` and the field path of an error in it: `value(name)` gives that of another name and
 * `expr(ast)` evaluates an expression. */
export function datumOffset(id, d, value, expr, finite) {
  const form = formOf(d); const path = `/datums/${token(id)}/${{ plane: 'at', offset: 'by' }[form] ?? form}`;
  const offset = {
    plane: () => expr(d.at),
    offset: () => value(d.offset) + expr(d.by),
    midpoint: () => (value(d.midpoint[0]) + value(d.midpoint[1])) / 2,
    mirror: () => finite(2 * value(d.about)) - value(d.mirror),
  }[form];
  return { path, offset };
}
