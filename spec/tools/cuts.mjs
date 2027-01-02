/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The cut contract of spec/cuts.md: builds spec/vectors/cuts.json and checks it, and searches every state of a
// small wall with two openings.
//   node tools/cuts.mjs           check (CI)
//   node tools/cuts.mjs --write   regenerate

import { readFileSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { digestOf, jcs } from '../../docs/examples/tools/canon.mjs';

// ---- The rules ----

const key = (c) => JSON.stringify([c.child, c.void]);
// JavaScript compares strings by UTF-16 code units.
const order = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
export const sorted = (cuts) => [...cuts].sort((a, b) => order(a.child, b.child) || order(a.void, b.void));
const same = (a, b) => a.digest === b.digest && a.transform.every((row, i) => row.every((x, j) => x === b.transform[i][j]));

/** What differs between the `cuts` of a host and the voids of its openings as composed. */
export function differences(stored, composed) {
  const repeated = new Set();
  const [a, b] = [stored, composed].map((cuts) => {
    const map = new Map();
    for (const c of cuts) {
      if (map.has(key(c))) repeated.add(key(c));
      map.set(key(c), c);
    }
    return map;
  });
  return sorted([...a.values(), ...[...b.values()].filter((c) => !a.has(key(c)))]).flatMap((c) => {
    const [was, is] = [a.get(key(c)), b.get(key(c))];
    const change = repeated.has(key(c)) ? 'changed' : !was ? 'added' : !is ? 'removed' : same(was, is) ? null : 'changed';
    return change ? [{ child: c.child, void: c.void, change }] : [];
  });
}

/** What a recut cuts from what, and the `cuts` it stamps; or the void it is refused at. */
export function recut(baseKnown, stored, composed) {
  const all = sorted(composed);
  const twice = all.find((c, i) => i > 0 && key(c) === key(all[i - 1]));
  if (twice) return { error: 'duplicateCut', child: twice.child, void: twice.void };
  if (baseKnown) return { from: 'BodyBase', voids: all, cuts: all };
  const found = differences(stored, composed);
  const fault = found.find((d) => d.change !== 'added');
  if (fault) return { error: 'baseUnknown', child: fault.child, void: fault.void };
  const added = new Set(found.map(key));
  return { from: 'Body', voids: all.filter((c) => added.has(key(c))), cuts: all };
}

/** The `sourceHash` preimage of a plain host. */
export const plainSource = (base, cuts) => ({ v: 'ifcx-param-source/1', ...(base && { base }), cuts: sorted(cuts) });

// ---- A host, its openings and the writers, step by step ----

// The state: what the host evaluates to now, its openings, its record, what its Body was cut from, and the recut that
// is under way. `wrong` breaks one rule.
const start = ({ base, baseKnown, openings }) => {
  const cuts = sorted(openings.map(({ stale, ...c }) => c));
  return { base, baseKnown, openings, record: { base, cuts }, body: { base, voids: cuts }, job: null };
};
const composed = (s) => s.openings.map(({ stale, ...c }) => c);
const pending = (s, wrong) => differences(s.record.cuts, composed(s)).some((d) => wrong !== 'pathsOnly' || d.change !== 'changed');
const current = (s, wrong) => jcs(s.record.base) === jcs(s.base) && !pending(s, wrong) && (wrong === 'staleOpening' || s.openings.every((o) => !o.stale));

function step(s, x, wrong) {
  switch (x.do) {
    case 'host': return { ...s, base: x.base, openings: s.openings.map((o) => ({ ...o, stale: x.stale.includes(o.child) })) };
    case 'opening': {
      const { do: _, ...c } = x;
      const rest = s.openings.filter((o) => o.child !== c.child);
      return { ...s, openings: c.digest ? [...rest, { ...c, stale: false }].sort((a, b) => order(a.child, b.child)) : rest };
    }
    case 'read': {
      const plan = recut(s.baseKnown, s.record.cuts, composed(s));
      if (plan.error && wrong !== 'unknownBase') return { ...s, refused: plan };
      return { ...s, job: { base: s.base, plan: plan.error ? { from: 'Body', voids: composed(s), cuts: sorted(composed(s)) } : plan } };
    }
    case 'write': {
      // After a read that was refused there is nothing to write.
      if (!s.job) return s;
      const { base, plan } = s.job;
      // What a cut from the stored Body leaves: every void that was ever cut from it.
      const fromBody = plan.from === 'Body' || wrong === 'fromBody';
      const kept = fromBody ? s.body.voids.filter((v) => !plan.voids.some((c) => key(c) === key(v) && same(c, v))) : [];
      const stamp = wrong === 'stampAtWrite' ? { base: s.base, cuts: sorted(composed(s)) } : { base, cuts: plan.cuts };
      return { ...s, job: null, record: stamp, body: { base, voids: sorted([...kept, ...plan.voids]) } };
    }
    // The cut did not finish.
    case 'stop': return { ...s, job: null, ...(wrong === 'stampOnStop' && { record: { base: s.job.base, cuts: s.job.plan.cuts } }) };
    default: throw new Error(`no step ${x.do}`);
  }
}
// What `current` promises: the Body is that of the present host, cut by the present voids and nothing else, each
// made for the present host.
const right = (s) => jcs(s.body) === jcs({ base: s.base, voids: sorted(composed(s)) }) && s.openings.every((o) => !o.stale);

// ---- The cases ----

const sha = (s) => `sha256-${createHash('sha256').update(s).digest('hex')}`;
const at = (x, y = 0, z = 0) => [[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [x, y, z, 1]];
const cut = (child, digest, x, name = 'Void') => ({ child, void: name, digest: sha(digest), transform: at(x) });
const [A, B] = [cut('a', 'window', 1), cut('b', 'door', 3)];
const A2 = { ...A, digest: sha('wide window') };
const A3 = { ...A, transform: at(1.5) };
const base = (s) => ({ BodyBase: sha(s) });
const thin = base('thin wall'); const thick = base('thick wall');

const compare = [
  ['the same', [A, B], [A, B]],
  ['a repeated stamp key cannot be current', [A2, A], [A]],
  ['the same opening twice', [A], [A, A]],
  ['the same, in another order', [A, B], [B, A]],
  ['none', [], []],
  ['one added', [A], [A, B]],
  ['one removed', [A, B], [B]],
  ['another void at the same path', [A], [A2]],
  ['moved', [A], [A3]],
  ['moved by the last bit', [cut('a', 'window', 0.3)], [cut('a', 'window', 0.1 + 0.2)]],
  ['replaced by one at another path', [A], [{ ...A, child: 'c' }]],
  ['two voids of one opening, one changed', [A, cut('a', 'sill', 1, 'Void.sill')], [A, cut('a', 'deep sill', 1, 'Void.sill')]],
  ['in the order of UTF-16 code units', [], [cut('\uFF5E', 'x', 1), cut('\u{1F6AA}', 'x', 2)]],
].map(([name, stored, now]) => ({ name, stored, composed: now, differs: differences(stored, now) }));

const recuts = [
  ['repeated openings in cut order, with conflicting digests', true, [], [B, B, A2, A]],
  ['no base, identical repeated opening before a removal', false, [B], [A, A]],
  ['a clean recut from the base replaces a repeated stamp', true, [A2, A], [A]],
  ['a moved opening from the base', true, [A], [A3]],
  ['all voids from the base', true, [A], [B, A2]],
  ['the last opening removed', true, [A], []],
  ['no base, nothing differs', false, [A], [A]],
  ['no base, one added', false, [A], [B, A]],
  ['no base, one removed', false, [A, B], [B]],
  ['no base, one moved', false, [A, B], [A3, B]],
  ['no base, one added and a later one changed', false, [B], [A, { ...B, digest: sha('wide door') }]],
].map(([name, baseKnown, stored, now]) => {
  const r = recut(baseKnown, stored, now);
  return { name, baseKnown, stored, composed: now, result: r };
});

const sources = [
  ['one opening', thin, [A]],
  ['in the order of cuts', thin, [B, A]],
  ['a wall with two parts', { 'BodyBase.brick': sha('brick'), 'BodyBase.plaster': sha('plaster') }, [A]],
  ['no base', null, [A]],
  ['no opening', thin, []],
].map(([name, of, cuts]) => {
  const preimage = plainSource(of, cuts);
  return { name, ...(of && { base: of }), cuts, preimage, digest: digestOf(preimage) };
});

// Each `breaks` names the wrong rule of `wrong` under which its last state is shown as current and is not right.
const host = (to, stale = []) => ({ do: 'host', base: to, stale });
const put = (c) => ({ do: 'opening', ...c });
const gone = (child) => ({ do: 'opening', child });
const [read, write, stop] = ['read', 'write', 'stop'].map((x) => ({ do: x }));
const protocol = [
  ['the host changes between read and write: the stamp names what was read', 'stampAtWrite', true, [], [host(thick), read, host(thin), write, read, write]],
  ['an opening gets another void at the same path', 'pathsOnly', true, [A], [put(A2), read, write]],
  ['an opening moves', 'pathsOnly', true, [A], [put(A3), read, write]],
  ['an opening is removed: the hole closes, since the base is cut and not the body', 'fromBody', true, [A], [gone('a'), read, write]],
  ['an opening is removed and there is no base: refused', 'unknownBase', false, [A], [gone('a'), read, write]],
  ['no base: an opening is added', null, false, [A], [put(B), read, write]],
  ['the cut does not finish: no stamp', 'stampOnStop', true, [A], [gone('a'), read, stop, read, write]],
  ['a thicker host with the void of another party: no cut is pending, and it is not current', 'staleOpening', true, [A], [host(thick, ['a']), read, write, put(A2), read, write]],
  ['an opening changes between read and write', 'stampAtWrite', true, [A], [host(thick), read, put(A2), write, read, write]],
].map(([name, breaks, baseKnown, openings, steps]) => {
  const first = { base: thin, baseKnown, openings };
  let s = start({ ...first, openings: openings.map((o) => ({ ...o, stale: false })) });
  const expect = steps.map((x) => {
    s = step({ ...s, refused: undefined }, x);
    return { pending: pending(s), current: current(s), ...(s.refused && { refused: s.refused }) };
  });
  return { case: { name, ...first, steps, expect, record: { base: s.record.base, cuts: s.record.cuts } }, breaks };
});

const file = {
  spec: 'spec/cuts.md',
  compare, recut: recuts, plainSource: sources, protocol: protocol.map((p) => p.case),
};

// ---- Checks ----

let failures = 0;
const check = (ok, what) => { if (!ok) { failures += 1; console.log(`FAIL ${what}`); } };

// Every state that up to three edits reach, of a wall in two thicknesses and two openings at one of two places, with a
// known base and without. `wrong` breaks a rule, and the search gives the shortest way to a host shown as current that is not right.
export function search(wrong) {
  const voidOf = (child, place, wall) => ({ child, void: 'Void', digest: `${child}-${jcs(wall)}`, transform: at(place) });
  const walls = [thin, thick];
  const queue = []; const seen = new Map(); let edges = 0;
  const visit = (node, path) => { const id = jcs(node); if (!seen.has(id)) { seen.set(id, path); queue.push([node, path]); } };
  for (const baseKnown of [true, false]) visit({ edits: 3, s: start({ base: thin, baseKnown, openings: [{ ...voidOf('a', 1, thin), stale: false }] }) }, []);
  for (let i = 0; i < queue.length; i++) {
    const [{ edits, s }, path] = queue[i];
    if (current(s, wrong) && !right(s)) return { broken: path, states: seen.size, edges };
    const next = [];
    if (edits) {
      // A host without a base is no host that a party evaluates again.
      if (s.baseKnown) { const to = walls.find((w) => w !== s.base && jcs(w) !== jcs(s.base)); next.push([edits - 1, `host`, { do: 'host', base: to, stale: s.openings.filter((o) => o.digest !== `${o.child}-${jcs(to)}`).map((o) => o.child) }]); }
      for (const child of ['a', 'b']) for (const place of [null, 1, 2]) {
        const was = s.openings.find((o) => o.child === child);
        if ((was?.transform[3][0] ?? null) === place) continue;
        next.push([edits - 1, `${child} to ${place}`, place ? put(voidOf(child, place, s.base)) : gone(child)]);
      }
    }
    // The other party evaluates a stale opening.
    for (const o of s.openings) if (o.stale) next.push([edits, `evaluate ${o.child}`, put(voidOf(o.child, o.transform[3][0], s.base))]);
    if (!s.job && !(jcs(s.record.base) === jcs(s.base) && !pending(s, wrong))) next.push([edits, 'read', read]);
    if (s.job) next.push([edits, 'write', write], [edits, 'stop', stop]);
    for (const [left, name, x] of next) { edges += 1; const { refused, ...to } = step(s, x, wrong); visit({ edits: left, s: to }, [...path, name]); }
  }
  return { states: seen.size, edges };
}

const found = search(null);
check(!found.broken, `the rules show a host as current that is not right: ${found.broken?.join(', ')}`);
for (const wrong of ['stampAtWrite', 'pathsOnly', 'fromBody', 'unknownBase', 'stampOnStop', 'staleOpening']) {
  const broken = search(wrong);
  check(broken.broken, `the search does not find that ${wrong} is wrong`);
  console.log(`without the rule that ${wrong} breaks: ${broken.broken?.join(', ')}`);
  check(protocol.some((p) => p.breaks === wrong), `no protocol case for ${wrong}`);
}
// Each protocol case tells its wrong rule apart, and ends in a host that is right wherever it is current.
for (const { case: c, breaks } of protocol) {
  for (const wrong of [null, breaks]) {
    let s = start({ ...c, openings: c.openings.map((o) => ({ ...o, stale: false })) }); let sound = true;
    for (const x of c.steps) { s = step(s, x, wrong); sound &&= !current(s, wrong) || right(s); }
    if (wrong === null) check(sound, `"${c.name}" shows a wrong host as current`);
    else check(!sound, `"${c.name}" does not tell ${wrong} apart`);
  }
}

const path = new URL('../vectors/cuts.json', import.meta.url);
const line = (x) => JSON.stringify(x).replace(/[\u007f-\uffff]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`);
const text = `{\n${Object.entries(file).map(([k, v]) => `  ${JSON.stringify(k)}: ${Array.isArray(v) ? `[\n${v.map((x) => `    ${line(x)}`).join(',\n')}\n  ]` : line(v)}`).join(',\n')}\n}\n`;
if (process.argv.includes('--write')) writeFileSync(path, text);
check(readFileSync(path, 'utf8') === text, 'vectors/cuts.json is not what this tool generates');
const cases = compare.length + recuts.length + sources.length + protocol.length;
console.log(`${cases} cut cases, ${found.states} states, ${found.edges} steps, ${failures} failures`);
process.exit(failures ? 1 : 0);
