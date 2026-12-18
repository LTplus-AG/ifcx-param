/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Builds pkg/: the bindings crate rust/param-wasm for wasm32-unknown-unknown, then wasm-bindgen
// (`--target web`). The wasm-bindgen CLI must be the version Cargo.lock pins for the crate, since
// the generated glue and the wasm must match; `WASM_BINDGEN` names the binary if it is not on PATH.
// Last, the registry and the examples the authoring tools serve (tool-data.mjs).
import { execFileSync } from 'node:child_process';
import { copyFileSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { toolData } from './tool-data.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, stdio: ['ignore', 'pipe', 'inherit'] }).toString();

const lock = readFileSync(join(root, 'Cargo.lock'), 'utf8');
const pinned = /\[\[package\]\]\r?\nname = "wasm-bindgen"\r?\nversion = "([^"]+)"/.exec(lock)?.[1];
const bindgen = process.env.WASM_BINDGEN || 'wasm-bindgen';
let cli;
try {
  cli = run(bindgen, ['--version']).trim().split(' ')[1];
} catch {
  console.error(`cannot run the wasm-bindgen CLI \`${bindgen}\`; install ${pinned} or set WASM_BINDGEN`);
  process.exit(1);
}
if (cli !== pinned) {
  console.error(`wasm-bindgen CLI ${cli} does not match the crate ${pinned} in Cargo.lock`);
  process.exit(1);
}

run('cargo', ['build', '-p', 'ifcx-param-wasm', '--release', '--locked', '--target', 'wasm32-unknown-unknown']);
// Cargo's own answer, so CARGO_TARGET_DIR, CARGO_BUILD_TARGET_DIR and build.target-dir all count.
const target = JSON.parse(run('cargo', ['metadata', '--format-version', '1', '--no-deps', '--locked'])).target_directory;
const wasm = join(target, 'wasm32-unknown-unknown', 'release', 'ifcx_param_wasm.wasm');
run(bindgen, ['--target', 'web', '--out-dir', join(root, 'npm', 'pkg'), wasm]);
// The wasm carries the crate's MIT-derived maths, so the package carries its notices with the licence.
const math = join(root, 'rust', 'param', 'src', 'math');
for (const [from, name] of [[root, 'LICENSE'], [math, 'NOTICE.md'], [math, 'LICENSE-libm.txt']]) {
  copyFileSync(join(from, name), join(root, 'npm', name));
}
writeFileSync(join(root, 'npm', 'pkg', 'tool-data.js'), toolData(root));
console.log('built npm/pkg');
