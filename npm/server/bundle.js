/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The local bundle a server is given: the JSON files of one directory, named at start.
import { closeSync, constants, fstatSync, openSync, readSync, readdirSync, realpathSync, statSync } from 'node:fs';
import { isAbsolute, join, relative, sep } from 'node:path';

import { MAX_BUNDLE, MAX_DOCUMENT } from '../tools/index.js';
import { utf8 } from './lines.js';

/** Whether the real path `path` is inside the real directory `root`. */
function inside(root, path) {
  const to = relative(root, path);
  return to !== '' && to !== '..' && !to.startsWith(`..${sep}`) && !isAbsolute(to);
}

/** Why a file is left out, where the system gives no code of its own. */
class Refused extends Error {}

/** The real path of `name` in the real directory `root`. */
function resolveIn(root, name) {
  const path = realpathSync(join(root, name));
  if (!inside(root, path)) throw new Refused('it leads out of the bundle directory');
  return path;
}

/** The bytes of the file `name` in `root`, in `buffer`, which is one byte longer than a document
 * may be, so a file that grows while it is read is refused and never read whole. */
function readIn(root, name, buffer) {
  const path = resolveIn(root, name);
  // The path is resolved, so a link in its last place by now is refused; a pipe does not block.
  const fd = openSync(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
  try {
    const opened = fstatSync(fd, { bigint: true });
    if (!opened.isFile()) throw new Refused('it is no file');
    // A directory on the way may have been swapped for a link before the open: what is open must
    // be what the name leads to now, inside the directory.
    const now = statSync(resolveIn(root, name), { bigint: true });
    if (now.dev !== opened.dev || now.ino !== opened.ino) throw new Refused('it changed while it was opened');
    let length = 0;
    for (let n = -1; n !== 0 && length < buffer.length; length += n) n = readSync(fd, buffer, length, buffer.length - length, null);
    if (length === buffer.length) throw new Refused(`it is larger than ${MAX_DOCUMENT} bytes`);
    return buffer.subarray(0, length);
  } finally {
    closeSync(fd);
  }
}

/**
 * The `.json` files directly in `dir` as `{name, text}`, in name order. A link that leads out of
 * `dir` is not followed (npm/README.md, MCP server, says what that covers). A file that is not
 * read gives `{name, problem}`. Throws when `dir` is no readable directory or its files pass the
 * size of a bundle.
 */
export function readBundle(dir) {
  const root = realpathSync(dir);
  const buffer = Buffer.allocUnsafe(MAX_DOCUMENT + 1);
  let total = 0;
  return readdirSync(root).filter((f) => f.endsWith('.json')).sort().map((name) => {
    let bytes;
    let text;
    try {
      bytes = readIn(root, name, buffer);
      text = utf8.decode(bytes);
    } catch (e) {
      return { name, problem: e instanceof Refused ? e.message : e.code ?? 'it cannot be read' };
    }
    total += bytes.length;
    if (total > MAX_BUNDLE) throw new RangeError(`its files hold more than ${MAX_BUNDLE} bytes`);
    return { name, text };
  });
}
