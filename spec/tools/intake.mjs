/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds spec/vectors/intake.json and checks it (limits.md, Intake vectors).
//   node tools/intake.mjs                 check (CI)
//   node tools/intake.mjs --write         regenerate
//   node tools/intake.mjs --max medium    check without building the files of the large class, whose
//                                         stored hashes are taken as they stand

import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import { Counter } from './intake-count.mjs';

// ---- The numbers of limits.md ----

const MD = readFileSync(new URL('../limits.md', import.meta.url), 'utf8').split('\n');
const numbers = (code, ...names) => {
  const cell = MD.find((l) => l.split('|')[2]?.trim() === `\`${code}\``)?.split('|')[4] ?? '';
  const found = [...cell.replace(/\([^)]*\)/g, '').matchAll(/\d[\d,]*/g)].map((m) => Number(m[0].replaceAll(',', '')));
  if (found.length !== names.length) throw new Error(`limits.md: ${code} has ${found.length} numbers, not ${names.length}`);
  return Object.fromEntries(names.map((n, i) => [n, found[i]]));
};
const LIMITS = {
  limitFileBytes: numbers('limitFileBytes', 'file'),
  limitEmbedded: numbers('limitEmbedded', 'each', 'file'),
  limitMesh: numbers('limitMesh', 'node', 'file'),
  limitStructure: numbers('limitStructure', 'entries', 'attributes', 'depth'),
  limitJsonDepth: numbers('limitJsonDepth', 'mesh'),
};
// The most bytes a file of the class has; a file past both is large.
const CLASSES = { small: 65_536, medium: 134_217_728 };
const classOf = (bytes) => (bytes <= CLASSES.small ? 'small' : bytes <= CLASSES.medium ? 'medium' : 'large');
// The count of tools/intake-count.mjs that each number bounds.
const COUNTED = {
  limitFileBytes: { file: 'bytes' },
  limitEmbedded: { each: 'embedded', file: 'embeddedFile' },
  limitMesh: { node: 'points', file: 'pointsFile' },
  limitStructure: { entries: 'entries', attributes: 'attributes', depth: 'depth' },
  limitJsonDepth: { mesh: 'meshDepth' },
};

// ---- Recipes: a list of parts, a part a string, {hex: bytes} or [one of these or a list of parts, times] ----

const CHUNK = 1 << 20;
const plain = (part) => !Array.isArray(part);
const raw = (part) => (typeof part === 'string' ? Buffer.from(part, 'utf8') : Buffer.from(part.hex, 'hex'));
const unit = (what) => (plain(what) ? raw(what) : Buffer.concat(what.map(whole)));
const whole = (part) => {
  if (plain(part)) return raw(part);
  const one = unit(part[0]);
  return Buffer.alloc(one.length * part[1], one);
};
const lengthOf = (part) => (typeof part === 'string' ? Buffer.byteLength(part, 'utf8') : plain(part) ? part.hex.length / 2
  : (plain(part[0]) ? lengthOf(part[0]) : part[0].reduce((n, p) => n + lengthOf(p), 0)) * part[1]);
// The bytes of a recipe in blocks of about CHUNK, so that no file is held whole.
function* blocks(parts) {
  for (const part of parts) {
    if (lengthOf(part) <= CHUNK) { yield whole(part); continue; }
    const [what, times] = part;
    const size = lengthOf([what, 1]);
    if (size > CHUNK) { for (let i = 0; i < times; i++) yield* blocks(plain(what) ? [what] : what); continue; }
    const most = Math.floor(CHUNK / size);
    const block = whole([what, most]);
    for (let left = times; left > 0; left -= most) yield left >= most ? block : block.subarray(0, left * size);
  }
}

// ---- Building blocks ----

// `x` n times as a part, left out when n is 0.
const times = (x, n) => (n > 0 ? [[x, n]] : []);
// `x` n times with a comma between.
const listed = (x, n) => (n > 0 ? [...times(typeof x === 'string' ? x + ',' : [...x, ','], n - 1), ...(typeof x === 'string' ? [x] : x)] : []);
const HEAD = '{"header":{"id":"intake","ifcxVersion":"ifcx_alpha","dataVersion":"1.0.0","author":"ifcx-param","timestamp":"2026-12-22T00:00:00Z"},"imports":[],"schemas":{},"data":[';
const TAIL = ']}';
const join = (entries) => entries.flatMap((e, i) => (i ? [',', ...e] : e));
// A file of these entries, each a list of parts.
const file = (...entries) => [HEAD, ...join(entries), TAIL];
// An entry with one attribute, whose value is these parts.
const entry = (path, key, ...value) => [`{"path":"${path}","attributes":{"${key}":`, ...value, '}}'];
const DEFINITION = 'ifcxparam::definition', EMBEDDED_MESH = 'ifcxparam::mesh', BAKED = 'usd::usdgeom::mesh';
const POINT = '[0,0,0]';
const baked = (path, n, key = BAKED) => entry(path, key, '{"faceVertexIndices":[],"points":[', ...listed(POINT, n), ']}');
const escaped = (s) => JSON.stringify(s).slice(1, -1);
const string = (...parts) => ['"', ...parts, '"'];
const EMPTY_MESH = '{"faceVertexIndices":[],"points":[]}';
const embedded = (path, n) => entry(path, EMBEDDED_MESH, ...string(escaped('{"faceVertexIndices":[],"points":['), ...listed(POINT, n), ']}'));
const text = (path, n) => entry(path, DEFINITION, ...string(...times('x', n)));
// An embedded mesh of n bytes: spaces after the object.
const meshBytes = (path, n) => entry(path, EMBEDDED_MESH, ...string(escaped(EMPTY_MESH), ...times(' ', n - EMPTY_MESH.length)));
const nested = (n, inner = '') => [...times('[', n), ...(inner ? [inner] : []), ...times(']', n)];
const nestedObjects = (n) => [...times('{"a":', n - 1), '{}', ...times('}', n - 1)];
// An embedded mesh whose text nests n deep: the object, its `points` and n - 2 lists in them.
const meshNested = (n) => entry('a', EMBEDDED_MESH, ...string(escaped('{"faceVertexIndices":[],"points":'), ...nested(n - 1), '}'));

// ---- Cases ----

const FILE = new URL('../vectors/intake.json', import.meta.url);
let current = null;
try { current = readFileSync(FILE, 'utf8'); } catch (e) { if (e.code !== 'ENOENT') throw e; }
const WRITE = process.argv.includes('--write');
const names = ['small', 'medium', 'large'];
const flag = process.argv.indexOf('--max');
const max = flag < 0 || WRITE ? 2 : names.indexOf(process.argv[flag + 1]);
if (max < 0) throw new Error('--max takes small, medium or large');
const built = (bytes) => names.indexOf(classOf(bytes)) <= max;
const stored = new Map(max < 2 && current ? JSON.parse(current).cases.map((c) => [c.id, c.sha256]) : []);

const TABLE = 'limits.md#the-table';
const cases = [];
const CLAIMS = new Map(); // case id to the counts its recipe is built to reach
function add(id, parts, expect, { note, limits, claims, section = TABLE } = {}) {
  // Strings side by side are one part.
  const recipe = [];
  for (const p of parts) if (typeof p === 'string' && typeof recipe.at(-1) === 'string') recipe[recipe.length - 1] += p; else recipe.push(p);
  const bytes = recipe.reduce((n, p) => n + lengthOf(p), 0);
  let sha256 = stored.get(id) ?? null;
  if (built(bytes)) {
    const hash = createHash('sha256');
    for (const b of blocks(recipe)) hash.update(b);
    sha256 = hash.digest('hex');
  }
  cases.push({ id, section, ...(note && { note }), ...(limits && { limits }), file: recipe, bytes, sha256, expect });
  CLAIMS.set(id, claims ?? {});
}
const ACCEPT = { accept: true };
const accept = (id, note, parts, options) => add(id, parts, ACCEPT, { note, ...options });
// Two files, at `number` of `code` and one past it. `lowered` gives the case's limits.
function pair(id, code, number, build, { note, lowered, claims = (n) => ({ [COUNTED[code][number]]: n }) } = {}) {
  const at = lowered?.[code]?.[number] ?? LIMITS[code][number];
  const rest = { note, limits: lowered };
  add(`${id}-at`, build(at), ACCEPT, { ...rest, claims: claims(at) });
  add(`${id}-past`, build(at + 1), { code }, { ...rest, claims: claims(at + 1) });
}

// File bytes.
const padded = (filler) => (n) => {
  const parts = file(entry('a', 'a', '""'));
  const size = Buffer.byteLength(filler);
  const left = n - parts.reduce((s, p) => s + lengthOf(p), 0);
  return filler === ' ' ? [HEAD, ...times(' ', left), parts.join('').slice(HEAD.length)]
    : file(entry('a', 'a', ...string(...times(filler, Math.floor(left / size)), ...times('x', left % size))));
};
const FILE_LOW = { limitFileBytes: { file: 1000 } };
pair('file-bytes', 'limitFileBytes', 'file', padded(' '), { note: 'the bytes that make up the size are spaces' });
pair('file-bytes-lowered', 'limitFileBytes', 'file', padded(' '), { lowered: FILE_LOW });
pair('file-bytes-multibyte', 'limitFileBytes', 'file', padded('é'), { lowered: FILE_LOW, note: 'bytes, not characters: an é is two' });
pair('file-bytes-trailing', 'limitFileBytes', 'file', (n) => {
  const parts = file(entry('a', 'a', '0'));
  return [...parts, ...times('\n', n - parts.reduce((s, p) => s + lengthOf(p), 0))];
}, { lowered: FILE_LOW, note: 'line feeds after the last brace are bytes of the file' });

// Embedded documents and meshes.
const EMBEDDED_LOW = { limitEmbedded: { each: 1000 } };
pair('embedded', 'limitEmbedded', 'each', (n) => file(text('a', n)));
pair('embedded-lowered', 'limitEmbedded', 'each', (n) => file(text('a', n)), { lowered: EMBEDDED_LOW });
pair('embedded-mesh', 'limitEmbedded', 'each', (n) => file(meshBytes('a', n)), { lowered: EMBEDDED_LOW });
// 16 UTF-8 bytes, 10 UTF-16 code units and 42 bytes in the file.
const ESCAPES = String.raw`é\u00e9\u20ac\ud83d\ude00\n\"\\\/\u0041`;
pair('embedded-escapes', 'limitEmbedded', 'each', (n) => file(entry('a', DEFINITION, ...string(...times(ESCAPES, Math.floor(n / 16)), ...times('x', n % 16)))),
  { lowered: EMBEDDED_LOW, note: 'the UTF-8 bytes after unescaping: ten characters in 16 bytes, which the file writes in more' });
pair('embedded-escaped-name', 'limitEmbedded', 'each', (n) => file(entry('a', String.raw`ifcxparam\u003a:definition`, ...string(...times('x', n)))),
  { lowered: EMBEDDED_LOW, note: 'the key is ifcxparam::definition, with one colon escaped' });
const EACH = LIMITS.limitEmbedded.each;
pair('embedded-file', 'limitEmbedded', 'file', (n) => file(
  listed(text('a', EACH), Math.floor(n / EACH)), ...(n % EACH ? [text('b', n % EACH)] : [])));
pair('embedded-file-lowered', 'limitEmbedded', 'file', (n) => file(text('a', 1000), meshBytes('b', 1000), text('c', n - 2000)),
  { lowered: { limitEmbedded: { each: 1000, file: 2500 } }, note: 'definitions and meshes sum' });
pair('embedded-file-one-path', 'limitEmbedded', 'file', (n) => file(text('a', 1000), text('a', n - 1000)),
  { lowered: { limitEmbedded: { each: 1000, file: 1500 } }, note: 'both entries of one path count' });
accept('embedded-elsewhere', 'the key in a nested object embeds nothing, nor does a long string under another key',
  file(entry('a', 'example::b', `{"${DEFINITION}":`, ...string(...times('x', 1001)), '}'), entry('b', 'example::c', ...string(...times('x', 1001)))),
  { limits: EMBEDDED_LOW, claims: { embedded: 0, embeddedFile: 0 } });

// Points.
const MESH_LOW = { limitMesh: { node: 10 } };
pair('mesh', 'limitMesh', 'node', (n) => file(baked('a', n)));
pair('mesh-lowered', 'limitMesh', 'node', (n) => file(baked('a', n)), { lowered: MESH_LOW });
pair('mesh-embedded', 'limitMesh', 'node', (n) => file(embedded('a', n)),
  { lowered: MESH_LOW });
// The quotes of the text and the brackets of its points are escapes in the file, and in the text a
// letter of `points` is one.
const bracketed = (n) => entry('a', EMBEDDED_MESH, ...string(String.raw`{\u0022faceVertexIndices\u0022:[],\u0022p\u005cu006fints\u0022:\u005b`, ...listed(String.raw`\u005b0,0,0\u005d`, n), String.raw`\u005d\u007d`));
pair('mesh-embedded-escapes', 'limitMesh', 'node', (n) => file(bracketed(n)),
  { lowered: MESH_LOW, note: 'brackets and quotes of the text are escapes in the file, and the name points has one in the text' });
const TWICE = '[0,0,0],[0,0,0]';
pair('mesh-embedded-points-twice', 'limitMesh', 'node', (n) => file(entry('a', EMBEDDED_MESH, ...string(escaped(`{"points":[${TWICE}],"points":[`), ...listed(POINT, n - 2), ']}'))),
  { lowered: MESH_LOW, claims: (n) => ({ points: n, duplicates: 0 }), note: 'intake does not judge names in an embedded text, and both lists count for the mesh' });
accept('mesh-embedded-not-json', 'a text that is not JSON has no points: the last bracket is missing',
  file(entry('a', EMBEDDED_MESH, ...string(escaped('{"faceVertexIndices":[],"points":['), ...listed(POINT, 11), ']'))), { limits: MESH_LOW, claims: { points: 0, meshDepth: 3 } });
// Six elements, no point among them.
const ODD = '0,null,"[0,0,0],[0,0,0]",[],{"points":[0,0]},[[0,0,0],[0,0,0]]';
pair('mesh-any-element', 'limitMesh', 'node', (n) => file(entry('a', BAKED, `{"faceVertexIndices":[],"points":[${ODD},`, ...listed(POINT, n - 6), ']}')),
  { lowered: MESH_LOW, note: 'every element of points counts one, whatever it is' });
pair('mesh-embedded-any-element', 'limitMesh', 'node', (n) => file(entry('a', EMBEDDED_MESH, ...string(escaped(`{"faceVertexIndices":[],"points":[${ODD},`), ...listed(POINT, n - 6), ']}'))),
  { lowered: MESH_LOW, note: 'the same in an embedded mesh' });
pair('mesh-numbers', 'limitMesh', 'node', (n) => file(entry('a', BAKED, '{"faceVertexIndices":[],"points":[', ...listed('[-1.5E+3,1e-7,-0.0]', n), ']}')),
  { lowered: MESH_LOW, note: 'numbers with a sign, a fraction and an exponent' });
pair('mesh-whitespace', 'limitMesh', 'node', (n) => file(entry('a', BAKED, String.raw`${'{ "faceVertexIndices" : [ ] ,\n\t"points"\r\n:\t[ '}`, ...listed(' [ 0 , 0\n,\t0 ] ', n), ' ] }')),
  { lowered: MESH_LOW, note: 'whitespace of all four kinds between tokens' });
accept('mesh-empty-whitespace', 'a list that holds only a space has no element',
  file(entry('a', BAKED, '{"faceVertexIndices":[ ],"points":[ ]}')), { limits: MESH_LOW, claims: { points: 0 } });
pair('mesh-escaped-name', 'limitMesh', 'node', (n) => file(entry('a', String.raw`usd::usdgeom::m\u0065sh`, String.raw`{"faceVertexIndices":[],"p\u006fints":[`, ...listed(POINT, n), ']}')),
  { lowered: MESH_LOW, note: 'both names have an escape' });
accept('mesh-one-path', 'the limit for one mesh is on each value as it stands: two entries of one path, 6 points each',
  file(baked('a', 6), baked('a', 6)), { limits: MESH_LOW, claims: { points: 6, pointsFile: 12 } });
accept('mesh-other-lists', 'indices are no points, nor is a list named points below another member',
  file(entry('a', BAKED, '{"faceVertexIndices":[', ...listed('0', 11), '],"points":[],"example":{"points":[', ...listed(POINT, 11), ']}}')),
  { limits: MESH_LOW, claims: { points: 0, pointsFile: 0 } });
const NODE = LIMITS.limitMesh.node;
pair('mesh-file', 'limitMesh', 'file', (n) => file(listed(baked('a', NODE), Math.floor(n / NODE)), ...(n % NODE ? [embedded('b', n % NODE)] : [])),
  { note: 'the last point of the file past the limit is in an embedded mesh' });
pair('mesh-file-lowered', 'limitMesh', 'file', (n) => file(baked('a', 10), embedded('b', 10), baked('c', n - 20)),
  { lowered: { limitMesh: { node: 10, file: 25 } }, note: 'baked and embedded meshes sum' });
pair('mesh-file-one-path', 'limitMesh', 'file', (n) => file(baked('a', 6), baked('a', n - 6)),
  { lowered: { limitMesh: { node: 10, file: 11 } }, note: 'both entries of one path count' });

// Entries, attributes and depth.
const structure = (number, n) => ({ limitStructure: { [number]: n } });
const ENTRY = '{"path":"a"}';
pair('entries', 'limitStructure', 'entries', (n) => file(listed(ENTRY, n)));
pair('entries-lowered', 'limitStructure', 'entries', (n) => file(listed(ENTRY, n)), { lowered: structure('entries', 10) });
pair('entries-escaped-name', 'limitStructure', 'entries', (n) => [HEAD.replace('"data"', String.raw`"d\u0061ta"`), ...listed(ENTRY, n), TAIL],
  { lowered: structure('entries', 10), note: 'the member data, with one letter escaped' });
accept('entries-elsewhere', 'only the member data of the file holds entries',
  file(entry('a', 'example::b', '{"data":[', ...listed(ENTRY, 11), ']}')), { limits: structure('entries', 10), claims: { entries: 1 } });
const LETTERS = [...'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_'];
const attributes = (n) => `{"path":"a","attributes":{${LETTERS.slice(0, n).map((c) => `"${c}":0`).join(',')}}}`;
const attributed = (n) => file(listed(attributes(64), Math.floor(n / 64)), ...(n % 64 ? [[attributes(n % 64)]] : []));
pair('attributes', 'limitStructure', 'attributes', attributed, { note: '64 attributes in each entry of one path' });
pair('attributes-lowered', 'limitStructure', 'attributes', attributed,
  { lowered: structure('attributes', 128), note: 'every entry of one path counts, also for an attribute that an earlier one has' });
pair('attributes-null', 'limitStructure', 'attributes', (n) => file(...Array.from({ length: n }, () => entry('a', 'b', 'null'))),
  { lowered: structure('attributes', 4), note: 'a null value is a member too' });
pair('attributes-empty', 'limitStructure', 'attributes', (n) => file(['{"path":"a","attributes":{}}'], [ENTRY], ['{"path":"a","attributes":{ }}'], [attributes(n)]),
  { lowered: structure('attributes', 4), note: 'entries with no attribute, and one without the member attributes, add none' });
pair('attributes-whitespace', 'limitStructure', 'attributes', (n) => file(...Array.from({ length: n }, () => ['{ "path" : "a" ,\n"attributes"\t: { "b" : 0 } }'])),
  { lowered: structure('attributes', 4), note: 'whitespace between tokens' });
accept('attributes-nested', 'the members of a value are no attributes',
  file(entry('a', 'b', '{"c":0,"d":0,"e":{"attributes":{"f":0,"g":0}}}')), { limits: structure('attributes', 1), claims: { attributes: 1 } });
pair('depth', 'limitStructure', 'depth', (n) => file(entry('a', 'b', ...nested(n - 4))), { note: 'lists; the innermost, which is empty, counts one' });
pair('depth-objects', 'limitStructure', 'depth', (n) => file(entry('a', 'b', ...nestedObjects(n - 4))));
pair('depth-lowered', 'limitStructure', 'depth', (n) => file(entry('a', 'b', ...nested(n - 4, '0'))), { lowered: structure('depth', 8) });
pair('depth-whitespace', 'limitStructure', 'depth', (n) => file(entry('a', 'b', ...times('[ ', n - 6), '[ { "c" :\n0 } ]', ...times(' ]', n - 6))),
  { lowered: structure('depth', 8), note: 'whitespace between tokens' });
accept('depth-strings', 'brackets in a string nest nothing, an escaped quote does not end it, and a name is a string',
  file(entry('a', 'b', String.raw`["\"`, ...times('[', 65), String.raw`\\",{"`, ...times('{', 65), '":0}]')), { claims: { depth: 6 } });
accept('depth-embedded', 'the nesting of an embedded mesh is not that of the file', file(meshNested(100)), { claims: { depth: 4, meshDepth: 100 } });

// The nesting of an embedded mesh.
pair('json-depth-mesh', 'limitJsonDepth', 'mesh', (n) => file(meshNested(n)));
pair('json-depth-mesh-lowered', 'limitJsonDepth', 'mesh', (n) => file(meshNested(n)), { lowered: { limitJsonDepth: { mesh: 8 } } });
pair('json-depth-mesh-escapes', 'limitJsonDepth', 'mesh', (n) => file(entry('a', EMBEDDED_MESH, ...string(String.raw`{\u0022points\u0022:`, ...times(String.raw`\u005B`, n - 1), ...times(String.raw`\u005d`, n - 1), String.raw`\u007D`))),
  { lowered: { limitJsonDepth: { mesh: 8 } }, note: 'brackets of the text that are escapes in the file' });
pair('json-depth-mesh-not-json', 'limitJsonDepth', 'mesh', (n) => file(entry('a', EMBEDDED_MESH, ...string(escaped(']}"[[\\"[["'), ...times('[', n + 2)))),
  { lowered: { limitJsonDepth: { mesh: 8 } }, note: 'a text that is not JSON counts its brackets outside strings too, a closing one down, here two before any opens' });
accept('json-depth-mesh-strings', 'brackets in a string of the embedded mesh nest nothing',
  file(entry('a', EMBEDDED_MESH, ...string(escaped('{"faceVertexIndices":[],"points":[],"\\"'), ...times('[', 601), escaped('":0}')))), { claims: { meshDepth: 2 } });
accept('json-depth-definition', 'the nesting of an embedded definition is a load error of the document, not found at intake',
  file(entry('a', DEFINITION, ...string(...nested(601)))));

// Duplicate member names.
const NAMES = '../docs/spec-sketch.md#trust-and-strings';
const duplicate = (id, parts, note) => add(id, parts, { code: 'duplicateMember' }, { note, claims: { duplicates: 1 }, section: NAMES });
const distinct = (id, parts, note) => add(id, parts, ACCEPT, { note, claims: { duplicates: 0 }, section: NAMES });
const twice = (a, b) => file(entry('a', 'example::b', `{"${a}":0,"${b}":0}`));
duplicate('duplicate-file', [HEAD, ENTRY, '],"data":[', ENTRY, TAIL], 'the member data twice');
duplicate('duplicate-header', [HEAD.replace('"author"', '"id":"intake","author"'), ENTRY, TAIL], 'in the header, with one value');
duplicate('duplicate-entry', file(['{"path":"a","path":"b"}']), 'in an entry');
duplicate('duplicate-attribute', file(['{"path":"a","attributes":{"example::b":0,"example::b":0}}']), 'an attribute');
duplicate('duplicate-nested', twice('c', 'c'), 'in the value of an attribute');
duplicate('duplicate-in-list', file(entry('a', 'example::b', '[[{"c":0,"d":{"c":0},"c":0}]]')), 'in an object in a list, with another member between');
duplicate('duplicate-empty-name', twice('', ''), 'the name with no characters');
duplicate('duplicate-escape', twice('c', String.raw`\u0063`), 'one written as an escape');
duplicate('duplicate-escape-case', twice(String.raw`\u00E9`, String.raw`\u00e9`), 'two escapes of one character');
duplicate('duplicate-escape-multibyte', twice('é', String.raw`\u00e9`), 'one as UTF-8, one as an escape');
duplicate('duplicate-escape-pair', twice('😀', String.raw`\ud83d\ude00`), 'one as UTF-8, one as a surrogate pair');
duplicate('duplicate-escape-solidus', twice('/', String.raw`\/`), 'one with the short escape');
duplicate('duplicate-proto', twice('__proto__', '__proto__'), 'a name that some languages treat apart');
distinct('names-of-siblings', file(['{"path":"a","attributes":{"example::b":[{"c":0},{"c":0}],"example::c":{"example::c":0}}}'], entry('a', 'example::b', '0')),
  'one name in two objects, in an object and one below it, and in two entries of one path');
distinct('names-of-values', file(entry('a', 'example::b', '{"c":"d","d":"c","e":["e","e"]}')), 'a value that equals a name');
distinct('names-letter-case', twice('c', 'C'), 'two names');
distinct('names-normalisation', twice('é', String.raw`e\u0301`), 'names compare by code point, without normalisation');
distinct('names-built-in', twice('constructor', '__proto__'), 'names that some languages predefine, once each');
distinct('names-escaped-backslash', twice(String.raw`\\u0063`, 'c'), 'the first is a backslash and u0063');
distinct('names-embedded', file(entry('a', DEFINITION, ...string(escaped('{"a":0,"a":0}')))),
  'a duplicate in an embedded definition is a load error of the document, not found at intake');

// The encoding. A byte sequence stands in a string, where any text of UTF-8 may stand.
const ENCODING = 'limits.md#counting-at-intake';
const hex = (bytes) => ({ hex: bytes });
const misread = (id, parts, note) => add(id, parts, { code: 'fileEncoding' }, { note, claims: { misread: 1 }, section: ENCODING });
const read = (id, parts, note) => add(id, parts, ACCEPT, { note, claims: { misread: 0 }, section: ENCODING });
const holding = (bytes) => file(entry('a', 'example::b', ...string('x', hex(bytes), 'y')));
misread('encoding-mark', [hex('efbbbf'), ...file([ENTRY])], 'a byte order mark, then a file that is valid without it');
misread('encoding-utf-16', [hex('fffe'), hex(Buffer.from('{"data":[]}', 'utf16le').toString('hex'))], 'UTF-16 with its byte order mark');
misread('encoding-latin-1', holding('e9'), 'é in ISO 8859-1');
misread('encoding-continuation', holding('80'), 'a continuation byte that continues nothing');
misread('encoding-short', holding('e282'), 'two bytes of a character of three');
misread('encoding-long', holding('c0af'), 'a solidus in two bytes, longer than it needs');
misread('encoding-surrogate', holding('eda080'), 'U+D800, a surrogate');
misread('encoding-range', holding('f4908080'), 'U+110000, past the last code point');
misread('encoding-embedded', file(entry('a', DEFINITION, ...string(hex('ff')))), 'in an embedded definition');
misread('encoding-name', file(['{"path":"a","attributes":{"example::', hex('ff'), '":0}}']), 'in the name of a member');
misread('encoding-first', file(entry('a', 'example::b', '{"c":0,"c":0}'), entry('a', 'example::b', ...string(hex('ff')))), 'a name that occurs twice stands before the byte: the encoding is reported, alone');
misread('encoding-end', [...file([ENTRY]), hex('c3')], 'half a character after the end');
read('encoding-mark-inside', holding('efbbbf'), 'U+FEFF is a byte order mark at the start of the file only');
read('encoding-last', holding('f48fbfbf'), 'U+10FFFF, the last code point');
read('encoding-replacement', holding('efbfbd'), 'U+FFFD, which many decoders put for a byte they cannot read');

// ---- The file: strict JSON, one case per line, so a diff names the cases it changes ----

const FIELDS = {
  format: 'ifcx-param-intake-vectors/1',
  description: 'Vectors for the checks an IFCX reader makes before it parses a file, generated by spec/tools/intake.mjs; the Intake vectors section of limits.md defines this format.',
  limits: LIMITS,
  classes: CLASSES,
};
const out = `{\n${Object.entries(FIELDS).map(([k, v]) => `  ${JSON.stringify(k)}: ${JSON.stringify(v)},\n`).join('')}`
  + `  "cases": [\n${cases.map((c) => '    ' + JSON.stringify(c)).join(',\n')}\n  ]\n}\n`;
console.log(`limitFileBytes is ${LIMITS.limitFileBytes.file.toLocaleString('en')} bytes, from limits.md`);
if (WRITE) { writeFileSync(FILE, out); console.log(`wrote ${cases.length} cases`); process.exit(0); }

// ---- Checks ----

let failures = 0;
const check = (cond, what) => { if (!cond) { failures++; console.log('FAIL ' + what); } };
check(current === out, 'spec/vectors/intake.json is not what tools/intake.mjs gives; run it with --write');
check(new Set(cases.map((c) => c.id)).size === cases.length, 'duplicate case id');
const registry = readFileSync(new URL('../error-codes.md', import.meta.url), 'utf8').split('\n');
for (const code of [...Object.keys(LIMITS), 'duplicateMember', 'fileEncoding']) {
  check(registry.some((l) => l.startsWith(`| \`${code}\` |`) && l.split('|')[2].includes('validation of the file')), `error-codes.md has no row for ${code} as a validation error of the file`);
}

// Counts each file again from its bytes, and gives its verdict from the counts.
const skipped = {};
for (const c of cases) {
  const size = classOf(c.bytes);
  if (!built(c.bytes)) { skipped[size] = (skipped[size] ?? 0) + 1; continue; }
  const counter = new Counter();
  const held = [];
  for (const b of blocks(c.file)) { counter.push(b); if (size !== 'large') held.push(b); }
  const counts = counter.end();
  for (const [name, n] of Object.entries(CLAIMS.get(c.id))) check(counts[name] === n, `case ${c.id}: ${counts[name]} ${name}, not ${n}`);
  const broken = Object.entries(COUNTED).flatMap(([code, parts]) => Object.entries(parts)
    .filter(([part, name]) => counts[name] > (c.limits?.[code]?.[part] ?? LIMITS[code][part])).map(() => code));
  if (counts.duplicates) broken.push('duplicateMember');
  // The encoding comes before all but the size of the file.
  if (counts.misread && !broken.includes('limitFileBytes')) broken.splice(0, Infinity, 'fileEncoding');
  check(isDeepStrictEqual(broken, c.expect.accept ? [] : [c.expect.code]), `case ${c.id}: breaks ${broken.join(', ') || 'nothing'}`);
  // Every file is JSON, but one in another encoding.
  if (size !== 'large' && !counts.misread) try { JSON.parse(Buffer.concat(held).toString('utf8')); } catch (e) { check(false, `case ${c.id}: ${e.message}`); }
}
for (const [size, n] of Object.entries(skipped)) console.log(`skipped ${n} cases of the ${size} class: not built, their stored hashes taken as they stand`);
console.log(`${cases.length} intake cases, ${failures} failures`);
process.exit(failures ? 1 : 0);
