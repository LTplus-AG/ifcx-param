// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// What a vector file's runner reports. A case passes only when this evaluator computed the expected
// value from the case's own input; comparing two members of the vector with each other is no pass.

import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { canonical, parseJson, type Json, type JsonObject } from "../src/json.ts";

export const ROOT = fileURLToPath(new URL("../../", import.meta.url));

export type Outcome = { status: "pass" } | { status: "fail"; message: string } | { status: "notYet"; reason: string };

export const pass: Outcome = { status: "pass" };
export const fail = (message: string): Outcome => ({ status: "fail", message });
export const notYet = (reason: string): Outcome => ({ status: "notYet", reason });

export interface Result {
  section: string;
  name: string;
  outcome: Outcome;
}

export function readJson(path: string): JsonObject {
  return parseJson(readFileSync(ROOT + path, "utf8")) as JsonObject;
}

export function vectors(file: string): any {
  return readJson(`spec/vectors/${file}`);
}

export function same(actual: Json | undefined, expected: Json | undefined): Outcome {
  const a = actual === undefined ? "nothing" : safe(actual);
  const e = expected === undefined ? "nothing" : safe(expected);
  return a === e ? pass : fail(`got ${clip(a, e)}, expected ${clip(e, a)}`);
}

function safe(value: Json): string {
  try {
    return canonical(value);
  } catch {
    return JSON.stringify(value);
  }
}

/** The part around the first difference, so that a long value stays readable. */
function clip(text: string, other: string): string {
  if (text.length <= 400) return text;
  let i = 0;
  while (i < text.length && text[i] === other[i]) i++;
  const from = Math.max(0, i - 80);
  return `...${text.slice(from, from + 320)}...`;
}

/** The first outcome that is no pass. */
export function all(...outcomes: Outcome[]): Outcome {
  return outcomes.find((outcome) => outcome.status !== "pass") ?? pass;
}

export class Collector {
  readonly results: Result[] = [];
  add(section: string, name: string, test: () => Outcome): void {
    let outcome: Outcome;
    try {
      outcome = test();
    } catch (error) {
      outcome = fail(error instanceof Error ? `threw ${error.stack?.split("\n").slice(0, 4).join(" | ")}` : String(error));
    }
    this.results.push({ section, name, outcome });
  }
}
