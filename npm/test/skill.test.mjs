/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The skill (skills/ifcx-param/SKILL.md) run through the real tools, so it cannot drift from them:
// its worked examples as a session, each row of its notation table, and its list of tools.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import * as evaluator from '../index.js';
import { createTools } from '../tools/index.js';

evaluator.initSync(readFileSync(new URL('../pkg/ifcx_param_wasm_bg.wasm', import.meta.url)));
const tools = Object.fromEntries(createTools(evaluator).map((t) => [t.name, t.call]));
const skill = readFileSync(new URL('../skills/ifcx-param/SKILL.md', import.meta.url), 'utf8');

/** The fenced blocks, each `{info, value}`. Every one must be JSON the tests below know. */
const blocks = [...skill.matchAll(/^```(.*)\n([\s\S]*?)^```$/gm)].map(([, info, text]) => ({ info, value: JSON.parse(text) }));
const shelf = blocks.find((b) => b.info === 'json document').value;

/** The cells of the table rows under the heading `title`. */
const rows = (title) => skill.split(`## ${title}\n`)[1].split('\n## ')[0].split('\n')
  .filter((l) => l.startsWith('| `')).map((l) => l.split('|').slice(1, -1).map((c) => c.trim().replace(/^`|`$/g, '')));

/** The members and items of `value` that `like` names. */
const only = (value, like) => (like && typeof like === 'object' && value && typeof value === 'object'
  ? Object.assign(Array.isArray(value) ? [] : {}, Object.fromEntries(Object.keys(like).map((k) => [k, only(value[k], like[k])]))) : value);

test('the worked examples run as written', () => {
  let doc;
  let result;
  for (const { info, value } of blocks) {
    if (info === 'json document') {
      doc = value;
      for (const name of ['param_check', 'param_cases', 'param_flex', 'param_preview']) {
        const r = tools[name]({ doc });
        assert.ok(r.ok, `${name}: ${JSON.stringify(r)}`);
      }
    } else if (info === 'json result') {
      assert.deepEqual(only(result, value), value);
    } else {
      const call = tools[/^json (param_\w+)$/.exec(info)?.[1]];
      assert.ok(call, `the block \`${info}\` is neither a document, a result nor a call`);
      result = call({ doc, ...value });
      doc = result.doc ?? doc;
    }
  }
  assert.deepEqual(doc, shelf, 'the repair gives the first document back');
});

test('each row of the notation table holds: the first form is accepted, the second is not', () => {
  const table = rows('Notation');
  assert.ok(table.length >= 10);
  for (const [at, write, not] of table) {
    const ok = (cell) => {
      const members = JSON.parse(`{${cell}}`);
      if (at === 'values') return tools.param_flex({ doc: shelf, values: members }).ok;
      const ops = Object.entries(members).map(([k, value]) => ({ op: 'add', path: `${at}/${k}`, value }));
      const edited = tools.param_edit({ doc: shelf, ops });
      assert.ok(edited.ok, JSON.stringify(edited));
      return edited.check.ok;
    };
    assert.equal(ok(write), true, `${at}: ${write}`);
    assert.equal(ok(not), false, `${at}: ${not}`);
  }
});

test('a bare number for a length is metres', () => {
  assert.equal(tools.param_flex({ doc: { ...shelf, checks: {}, properties: { 'org.example::prop::Depth': '= depth' } }, values: { depth: 900 } }).properties['org.example::prop::Depth'], 900);
  assert.deepEqual(tools.param_flex({ doc: shelf, values: { depth: 900 } }).warnings.map((w) => w.path), ['/values/depth']);
  const { cases: [stored] } = tools.param_cases({ doc: { ...shelf, flex: [{ values: { depth: 900 }, expect: {} }] } });
  assert.equal(stored.actual.error, 'valueType');
  const [{ diagnostic }] = tools.param_check({ doc: { ...shelf, flex: [{ values: { depth: 900 }, expect: {} }] } }).diagnostics;
  assert.deepEqual([diagnostic.code, diagnostic.path], ['valueType', '#/flex/0/values/depth']);
});

test('a material value is {uri} or the bare URI', () => {
  const { uri } = shelf.inputs.material.default;
  const hashes = [uri, { uri }].map((material) => tools.param_flex({ doc: shelf, values: { material } }).sourceHash);
  assert.ok(hashes[0]);
  assert.equal(hashes[0], hashes[1]);
});

test('a derived value that fails unread is left out of param_flex', () => {
  const r = tools.param_flex({ doc: { ...shelf, derived: { ...shelf.derived, unread: { type: 'length', expr: '= 1 mm / (brackets - 2)' } } } });
  assert.deepEqual([r.ok, Object.keys(r.derived).sort()], [true, ['brackets', 'pitch']]);
});

test('a failed check leaves no solids at severity error only, and `when` switches an op', () => {
  const preview = (doc, values) => tools.param_preview({ doc, values });
  const at = (severity) => preview({ ...shelf, checks: { deepEnough: { ...shelf.checks.deepEnough, severity } } }, { depth: { q: '80', u: 'mm' } });
  assert.equal(at('error').ok, false);
  assert.deepEqual([at('warning').ok, at('warning').representations[0].records], [true, 3]);

  const { when } = JSON.parse(`{${/takes `when`.*`("when": .*)`/.exec(skill)[1]}}`);
  const doc = structuredClone(shelf);
  doc.representations[0].ops[1].when = when;
  const records = (width) => preview(doc, { width: { q: width, u: 'mm' } }).representations[0].records;
  assert.deepEqual([records('800'), records('1000')], [1, 4]);
});

test('the skill lists every tool and no other, and stays short', () => {
  assert.deepEqual(rows('Tools').map(([name]) => name).sort(), Object.keys(tools).sort());
  assert.deepEqual([...new Set(skill.match(/param_[a-z]+/g))].sort(), Object.keys(tools).sort());
  assert.ok(Buffer.byteLength(skill) < 16_384, 'an agent loads it in full');
});
