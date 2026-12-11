/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds pkg/: the bindings crate rust/param-wasm for wasm32-unknown-unknown, then wasm-bindgen
// (`--target web`). The wasm-bindgen CLI must be the version Cargo.lock pins for the crate, since
// the generated glue and the wasm must match; `WASM_BINDGEN` names the binary if it is not on PATH.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, stdio: ['ignore', 'pipe', 'inherit'] }).toString();

const lock = readFileSync(join(root, 'Cargo.lock'), 'utf8');
const pinned = /\[\[package\]\]\nname = "wasm-bindgen"\nversion = "([^"]+)"/.exec(lock)?.[1];
const bindgen = process.env.WASM_BINDGEN || 'wasm-bindgen';
const cli = run(bindgen, ['--version']).trim().split(' ')[1];
if (cli !== pinned) {
  console.error(`wasm-bindgen CLI ${cli} does not match the crate ${pinned} in Cargo.lock`);
  process.exit(1);
}

run('cargo', ['build', '-p', 'ifcx-param-wasm', '--release', '--locked', '--target', 'wasm32-unknown-unknown']);
const target = process.env.CARGO_TARGET_DIR || join(root, 'target');
const wasm = join(target, 'wasm32-unknown-unknown', 'release', 'ifcx_param_wasm.wasm');
run(bindgen, ['--target', 'web', '--out-dir', join(root, 'npm', 'pkg'), wasm]);
console.log('built npm/pkg');
