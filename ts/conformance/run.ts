// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Runs the specification's vectors and prints, for each file, how many cases pass, fail and are not
// yet decidable here. Exits 1 when the counts differ from conformance/expected.json, which is how CI
// sees a regression; `--write` stores the new counts, `--verbose` prints every case that is no pass.

import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { runFileLimits, runMeshes, runRecords, runResolution } from "./evaluating.ts";
import { runExpressions } from "./expressions.ts";
import { runIdentity, runTransforms } from "./geometry.ts";
import { runHashes } from "./hashes.ts";
import { runIntake } from "./intake.ts";
import { runLimits, runLoad } from "./loading.ts";
import { runLowering } from "./lowering.ts";
import { Collector, notYet, ROOT, vectors } from "./suite.ts";

const RUNNERS: Record<string, (out: Collector) => void> = {
  "builtins.json": runExpressions("builtins.json"),
  "file-limits.json": runFileLimits,
  "hashes.json": runHashes,
  "identity.json": runIdentity,
  "intake.json": runIntake,
  "limits.json": runLimits,
  "load.json": runLoad,
  "lowering.json": runLowering,
  "meshes.json": runMeshes,
  "numerics.json": runExpressions("numerics.json"),
  "records.json": runRecords,
  "resolution.json": runResolution,
  "transforms.json": runTransforms,
};

interface Count {
  pass: number;
  fail: number;
  notYet: number;
}

const args = process.argv.slice(2);
const verbose = args.includes("--verbose");
const only = args.filter((arg) => !arg.startsWith("--"));
const files = readdirSync(ROOT + "spec/vectors").filter((file) => file.endsWith(".json")).sort();
const counts: Record<string, Count> = {};
let failures = 0;

for (const file of files) {
  if (only.length > 0 && !only.includes(file)) continue;
  const out = new Collector();
  const run = RUNNERS[file];
  const started = performance.now();
  if (run) run(out);
  else {
    for (const [section, cases] of Object.entries(vectors(file))) {
      if (section === "pins" || section === "hosts" || !Array.isArray(cases)) continue;
      cases.forEach((c: any, i) => out.add(section, String(c?.id ?? c?.name ?? i), () => notYet("no runner yet")));
    }
  }
  const count: Count = { pass: 0, fail: 0, notYet: 0 };
  for (const { section, name, outcome } of out.results) {
    count[outcome.status]++;
    if (outcome.status === "fail") console.log(`FAIL ${file} ${section}: ${name}\n     ${outcome.message}`);
    if (outcome.status === "notYet" && verbose) console.log(`not yet ${file} ${section}: ${name}: ${outcome.reason}`);
  }
  failures += count.fail;
  counts[file] = count;
  const ms = Math.round(performance.now() - started);
  console.log(`${file.padEnd(18)} pass ${String(count.pass).padStart(4)}  fail ${String(count.fail).padStart(3)}  not yet ${String(count.notYet).padStart(4)}  (${ms} ms)`);
}

const baseline = ROOT + "ts/conformance/expected.json";
if (args.includes("--write")) {
  const before = existsSync(baseline) ? JSON.parse(readFileSync(baseline, "utf8")) : {};
  writeFileSync(baseline, JSON.stringify({ ...before, ...counts }, null, 2) + "\n");
} else {
  const expected: Record<string, Count> = existsSync(baseline) ? JSON.parse(readFileSync(baseline, "utf8")) : {};
  let changed = false;
  for (const file of new Set([...Object.keys(counts), ...(only.length > 0 ? [] : Object.keys(expected))])) {
    if (JSON.stringify(expected[file]) === JSON.stringify(counts[file])) continue;
    changed = true;
    if (!expected[file]) {
      console.log(`${file}: no counts in conformance/expected.json`);
      continue;
    }
    console.log(`${file}: the counts are ${JSON.stringify(counts[file])}, conformance/expected.json has ${JSON.stringify(expected[file])}`);
  }
  if (changed || failures > 0) process.exit(1);
}
