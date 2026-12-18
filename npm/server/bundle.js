/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// The local bundle a server is given: the JSON files of one directory, named at start.
import { closeSync, constants, fstatSync, openSync, readFileSync, readdirSync, realpathSync } from 'node:fs';
import { isAbsolute, join, relative, sep } from 'node:path';

import { MAX_BUNDLE, MAX_DOCUMENT } from '../tools/index.js';
import { utf8 } from './lines.js';

/** Whether the real path `path` is inside the real directory `root`. */
function inside(root, path) {
  const to = relative(root, path);
  return to !== '' && to !== '..' && !to.startsWith(`..${sep}`) && !isAbsolute(to);
}

/**
 * The `.json` files directly in `dir` as `{name, text}`, in name order. Each path is resolved
 * first, so a link that leads out of `dir` is not followed. A file that is not read gives
 * `{name, problem}`. Throws when `dir` is no readable directory or its files pass the size of a
 * bundle.
 */
export function readBundle(dir) {
  const root = realpathSync(dir);
  const files = [];
  const refuse = (name, problem) => files.push({ name, problem });
  let total = 0;
  for (const name of readdirSync(root).filter((f) => f.endsWith('.json')).sort()) {
    let fd;
    try {
      const path = realpathSync(join(root, name));
      if (!inside(root, path)) {
        refuse(name, 'it leads out of the bundle directory');
        continue;
      }
      // The path is resolved, so a link in its place by now is refused; a pipe does not block.
      fd = openSync(path, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
      const stat = fstatSync(fd);
      if (!stat.isFile()) refuse(name, 'it is no file');
      else if (stat.size > MAX_DOCUMENT) refuse(name, `it is larger than ${MAX_DOCUMENT} bytes`);
      else {
        total += stat.size;
        if (total <= MAX_BUNDLE) files.push({ name, text: utf8.decode(readFileSync(fd)) });
      }
    } catch (e) {
      refuse(name, e.code ?? 'it cannot be read');
    } finally {
      if (fd !== undefined) closeSync(fd);
    }
  }
  if (total > MAX_BUNDLE) throw new RangeError(`its files hold more than ${MAX_BUNDLE} bytes`);
  return files;
}
