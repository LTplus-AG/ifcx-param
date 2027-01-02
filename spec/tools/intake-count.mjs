/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Counts what the intake limits count (limits.md, Intake vectors) in the bytes of an IFCX file, in
// one pass and without parsing it into values. tools/intake.mjs runs this counter and checks its own
// arithmetic against these counts; the counter takes nothing from it.
//   node tools/intake-count.mjs <file.ifcx>...    prints the counts of each file
// It expects a file that is JSON and does not check that; an embedded mesh may be any text. A file that is
// not UTF-8, or starts with a byte order mark, is counted up to the block of bytes that shows it.

import { isAscii } from 'node:buffer';
import { createReadStream } from 'node:fs';
import { pathToFileURL } from 'node:url';

const QUOTE = 0x22, BACKSLASH = 0x5c, COMMA = 0x2c, COLON = 0x3a;
const OPEN_LIST = 0x5b, CLOSE_LIST = 0x5d, OPEN_OBJECT = 0x7b, CLOSE_OBJECT = 0x7d;

const MARK = Buffer.from([0xef, 0xbb, 0xbf]);

// What an open array or object is to the counts.
const [OTHER, FILE, DATA, ENTRY, ATTRIBUTES, MESH, POINTS] = [0, 1, 2, 3, 4, 5, 6];
const EMBEDDED = new Set(['ifcxparam::definition', 'ifcxparam::mesh']);

export class Counter {
  // `root` is what the outermost object is: a file, or the mesh of an embedded string.
  constructor(root = FILE) {
    this.root = root;
    this.counts = {
      bytes: 0, entries: 0, attributes: 0, depth: 0,
      embedded: 0, embeddedFile: 0, points: 0, pointsFile: 0, meshDepth: 0, duplicates: 0, misread: 0,
    };
    this.decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
    this.inside = false; // whether the bytes so far may end within a character
    this.start = Buffer.alloc(0); // the first bytes, until there are three
    this.open = []; // of { list, role, key, names, points }
    this.top = null;
    this.quoted = false; this.skip = false; this.isKey = false;
    this.pieces = null; // the bytes of the string being read, when they are needed
    this.wantsKey = false; this.fresh = true; // a member name, or a value, comes next
  }

  push(buffer) {
    this.counts.bytes += buffer.length;
    if (!this.readable(buffer)) return;
    let start = 0; // where the string being read begins in this buffer
    for (let i = 0; i < buffer.length; i++) {
      const b = buffer[i];
      if (this.quoted) {
        if (this.skip) this.skip = false;
        else if (b === BACKSLASH) this.skip = true;
        else if (b === QUOTE) {
          this.quoted = false;
          if (this.pieces) { this.pieces.push(buffer.subarray(start, i)); this.string(); }
        }
        continue;
      }
      if (b === 0x20 || b === 0x0a || b === 0x0d || b === 0x09) continue;
      if (b === COMMA) { if (this.top.list) this.fresh = true; else this.wantsKey = true; continue; }
      if (b === COLON) { this.fresh = true; continue; }
      if (b === CLOSE_LIST || b === CLOSE_OBJECT) { this.close(); continue; }
      if (this.wantsKey) { // a name's opening quote
        this.wantsKey = false; this.quoted = true; this.isKey = true; this.pieces = []; start = i + 1;
        continue;
      }
      if (this.fresh) this.value();
      if (b === OPEN_LIST || b === OPEN_OBJECT) this.enter(b === OPEN_LIST);
      else if (b === QUOTE) {
        this.quoted = true; this.isKey = false; start = i + 1;
        this.pieces = this.top?.role === ATTRIBUTES && EMBEDDED.has(this.top.key) ? [] : null;
      }
    }
    if (this.quoted && this.pieces) this.pieces.push(Buffer.from(buffer.subarray(start)));
  }

  // Whether the file is UTF-8 without a byte order mark up to the end of `buffer`.
  readable(buffer) {
    if (this.counts.misread) return false;
    if (this.start.length < 3) {
      this.start = Buffer.concat([this.start, buffer.subarray(0, 3 - this.start.length)]);
      if (this.start.equals(MARK)) this.counts.misread = 1;
    }
    if (this.inside || !isAscii(buffer)) {
      this.inside = true;
      try { this.decoder.decode(buffer, { stream: true }); } catch { this.counts.misread = 1; }
    }
    return !this.counts.misread;
  }

  // The counts once the last bytes were given.
  end() {
    if (!this.counts.misread) try { this.decoder.decode(); } catch { this.counts.misread = 1; }
    return this.counts;
  }

  // A value begins.
  value() {
    this.fresh = false;
    if (this.top?.role === DATA) this.counts.entries++;
    if (this.top?.role === POINTS) this.top.points++;
  }

  enter(list) {
    const { top } = this;
    let role = OTHER;
    if (!top) role = list ? OTHER : this.root;
    else if (top.role === FILE && list && top.key === 'data') role = DATA;
    else if (top.role === DATA && !list) role = ENTRY;
    else if (top.role === ENTRY && !list && top.key === 'attributes') role = ATTRIBUTES;
    else if (top.role === ATTRIBUTES && !list && ['usd::usdgeom::mesh', 'usd::usdgeom::basiscurves'].includes(top.key)) role = MESH;
    else if (top.role === MESH && list && top.key === 'points') role = POINTS;
    this.top = { list, role, key: null, names: null, points: 0 };
    this.open.push(this.top);
    this.counts.depth = Math.max(this.counts.depth, this.open.length);
    this.fresh = list; this.wantsKey = !list;
  }

  close() {
    const { role, points } = this.top;
    this.open.pop();
    this.top = this.open.at(-1) ?? null;
    if (role === POINTS) this.top.points += points;
    if (role === MESH) this.mesh(points);
    this.fresh = false; this.wantsKey = false;
  }

  // A mesh ends: the elements of its `points`, of every one where the name is repeated.
  mesh(points) {
    this.counts.points = Math.max(this.counts.points, points);
    this.counts.pointsFile += points;
  }

  // A name, or the string of an embedded document or mesh, ends.
  string() {
    const { counts, top } = this;
    const raw = this.pieces.length === 1 ? this.pieces[0] : Buffer.concat(this.pieces);
    this.pieces = null;
    const text = raw.includes(BACKSLASH) ? JSON.parse(`"${raw.toString('utf8')}"`) : raw.toString('utf8');
    if (this.isKey) {
      top.key = text;
      top.names ??= new Set();
      if (top.names.has(text)) counts.duplicates++;
      top.names.add(text);
      if (top.role === ATTRIBUTES) counts.attributes++;
      return;
    }
    const bytes = Buffer.from(text, 'utf8');
    counts.embedded = Math.max(counts.embedded, bytes.length);
    counts.embeddedFile += bytes.length;
    if (top.key !== 'ifcxparam::mesh') return;
    counts.meshDepth = Math.max(counts.meshDepth, nesting(bytes));
    // Points stand in a text that is JSON only.
    try { JSON.parse(text); } catch { return; }
    const inner = new Counter(MESH);
    inner.push(bytes);
    this.mesh(inner.counts.pointsFile);
  }
}

// The nesting of a text, JSON or not (evaluation.md, Vectors): an opening bracket outside strings
// counts one up and a closing one down; a backslash in a string escapes the next character.
function nesting(bytes) {
  let depth = 0, most = 0, quoted = false;
  for (let i = 0; i < bytes.length; i++) {
    const b = bytes[i];
    if (quoted) { if (b === BACKSLASH) i++; else if (b === QUOTE) quoted = false; }
    else if (b === QUOTE) quoted = true;
    else if (b === OPEN_LIST || b === OPEN_OBJECT) most = Math.max(most, ++depth);
    else if (b === CLOSE_LIST || b === CLOSE_OBJECT) depth--;
  }
  return most;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  for (const file of process.argv.slice(2)) {
    const counter = new Counter();
    for await (const chunk of createReadStream(file)) counter.push(chunk);
    console.log(`${file} ${JSON.stringify(counter.end())}`);
  }
}
