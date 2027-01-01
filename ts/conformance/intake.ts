// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// spec/vectors/intake.json. Each case is a recipe; the bytes are built, compared and then judged. The
// large class, files of up to 500 MB, is left out unless the command line has `--large`.

import { createHash } from "node:crypto";
import { intakeFault, INTAKE_LIMITS, type IntakeLimits } from "../src/intake.ts";
import type { Json } from "../src/json.ts";
import { Collector, fail, notYet, pass, same, vectors } from "./suite.ts";

type Part = string | { hex: string } | [Part | Part[], number];

function build(part: Part): Buffer {
  if (typeof part === "string") return Buffer.from(part, "utf8");
  if (!Array.isArray(part)) return Buffer.from(part.hex, "hex");
  const [what, times] = part;
  const one = Array.isArray(what) && typeof what[1] !== "number" ? Buffer.concat((what as Part[]).map(build)) : build(what as Part);
  return Buffer.alloc(one.length * times, one);
}

export function runIntake(out: Collector): void {
  const file = vectors("intake.json");
  out.add("limits", "the numbers of the table", () => same(INTAKE_LIMITS as unknown as Json, file.limits));
  for (const c of file.cases) {
    out.add("cases", c.id, () => {
      if (c.bytes > file.classes.medium && !process.argv.includes("--large")) return notYet("a large file, left out without --large");
      const bytes = Buffer.concat(c.file.map(build));
      if (bytes.length !== c.bytes || createHash("sha256").update(bytes).digest("hex") !== c.sha256) return fail("the built file is not the one described");
      const limits: any = structuredClone(INTAKE_LIMITS);
      for (const code of Object.keys(c.limits ?? {})) Object.assign(limits[code], c.limits[code]);
      const code = intakeFault(bytes, limits as IntakeLimits);
      if (c.expect.accept) return code === undefined ? pass : fail(`refused with ${code}`);
      return same(code, c.expect.code);
    });
  }
}
