// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// spec/vectors/load.json and the document cases of spec/vectors/limits.json

import { digest } from "../src/hash.ts";
import { canonical, isObject, names, type Json, type JsonObject } from "../src/json.ts";
import { Library, loadDefinition, packageForDefinition, parseDocument, report, type Fault } from "../src/load.ts";
import { loadPackage } from "../src/package.ts";
import { evaluateCase, outcomeOf } from "./expressions.ts";
import { Collector, fail, pass, same, vectors, type Outcome } from "./suite.ts";

const ZEROS = "sha256-" + "0".repeat(64);

export function library(bundle: JsonObject | undefined, pins: Json[] = []): Library {
  const definitions = new Map<string, JsonObject>();
  const packages = new Map<string, JsonObject>();
  for (const pin of bundle ? names(bundle) : []) {
    const document = bundle![pin] as JsonObject;
    (document.kind === "package" ? packages : definitions).set(pin, document);
  }
  return new Library({
    definitions, packages, meshPins: new Set(pins as string[]),
    definitionDigest: (given, document) => given === ZEROS || given === digest(document),
  });
}

/** Loads a document from its canonical bytes, or a source definition as it stands. */
export function faultsOf(document: JsonObject, bundle: Library, definition?: string): Fault[] {
  const parsed = document.form === "source" ? document : parseDocument(canonical(document));
  if (!isObject(parsed as unknown as Json) || "path" in parsed) return [parsed as unknown as Fault];
  const read = parsed as JsonObject;
  if (read.kind !== "package") return loadDefinition(read, bundle).faults;
  const loaded = loadPackage(read);
  if (loaded.faults.length > 0 || definition === undefined) return loaded.faults;
  const found = bundle.definition(definition, ZEROS);
  if (!("definition" in found)) throw new Error(`${definition} does not load: ${JSON.stringify(found)}`);
  return packageForDefinition(loaded, found.definition);
}

export function runLoad(out: Collector): void {
  const file = vectors("load.json");
  for (const c of file.cases) {
    out.add("cases", c.id, (): Outcome => {
      const { diagnostics, total } = report(faultsOf(c.document, library(c.bundle, file.pins), c.definition));
      const got = same(diagnostics as unknown as Json, c.expect);
      return got.status !== "pass" ? got : total === (c.total ?? c.expect.length) ? pass : fail(`total ${total}`);
    });
  }
}

export function runLimits(out: Collector): void {
  const file = vectors("limits.json");
  for (const c of file.cases) {
    out.add("cases", c.id, (): Outcome => {
      let outcome = "ok";
      if (c.document) {
        const faults = faultsOf(c.document, library(c.bundle));
        if (faults.length > 0) outcome = "load " + [...new Set(faults.map((fault) => fault.code))].join("+");
      } else outcome = outcomeOf(() => void evaluateCase(c.text ?? c.value, { ...file.scope, ...c.scope }));
      if (c.outcome === "ok") return outcome === "ok" ? pass : fail(`${outcome}, expected ok`);
      const { kind, code } = c.outcome;
      if (code === undefined) return outcome.startsWith(kind + " ") && !outcome.split(/[ +]/).includes(c.code) ? pass : fail(`${outcome}, expected another ${kind} error`);
      return outcome === `${kind} ${code}` ? pass : fail(`${outcome}, expected ${kind} ${code}`);
    });
  }
}
