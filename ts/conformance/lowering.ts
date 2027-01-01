// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// spec/vectors/lowering.json

import { checkAst } from "../src/check-ast.ts";
import { isObject, names, parseJson, type Json, type JsonObject } from "../src/json.ts";
import { LoadFault, lowerValue } from "../src/lower.ts";
import { Scope, type NameInfo } from "../src/scope.ts";
import { INTEGER, quantity, UNKNOWN } from "../src/types.ts";
import { Collector, fail, pass, same, vectors, type Outcome } from "./suite.ts";

function buildScope(declared: JsonObject): Scope {
  const known = new Map<string, NameInfo>();
  const inputs = declared.inputs as JsonObject;
  for (const id of names(inputs)) known.set(id, { kind: "input", type: inputs[id] === "length" ? quantity({ m: 1 }) : UNKNOWN });
  for (const id of declared.derived as string[]) known.set(id, { kind: "derived", type: INTEGER });
  for (const id of declared.tables as string[]) known.set(id, { kind: "table", table: { catalog: false, keys: [], columns: new Map() } });
  for (const id of declared.datums as string[]) known.set(id, { kind: "datum" });
  for (const id of declared.contexts as string[]) known.set(id, { kind: "context" });
  const enums = new Map(names(declared.enums as JsonObject).map((id) => [id, new Set((declared.enums as JsonObject)[id] as string[])]));
  for (const members of enums.values()) {
    for (const id of members) if (id === "true" || id === "false") throw new LoadFault("load", "an enum member id");
  }
  return new Scope(known, enums);
}

/** The scope at the host's "$value": a repeat's index holds in its key and body. */
function scopeAt(value: Json, scope: Scope): Scope | undefined {
  if (value === "$value") return scope;
  if (Array.isArray(value)) return first(value.map((item) => scopeAt(item, scope)));
  if (!isObject(value)) return undefined;
  return first(names(value).map((name) => {
    if (value.op !== "repeat" || (name !== "key" && name !== "body")) return scopeAt(value[name]!, scope);
    const index = value.index as string;
    if (scope.name(index)) throw new LoadFault("load", `the index ${index} is taken`);
    return scopeAt(value[name]!, scope.withIndex(index));
  }));
}
const first = <T>(found: (T | undefined)[]): T | undefined => found.find((item) => item !== undefined);

export function runLowering(out: Collector): void {
  const file = vectors("lowering.json");
  for (const c of file.cases) {
    out.add("cases", c.id, (): Outcome => {
      try {
        let scope = buildScope({ ...file.scope, ...c.scope });
        if (c.host) scope = scopeAt(file.hosts[c.host], scope)!;
        const value: Json = c.valueJson !== undefined ? parseJson(c.valueJson) : (c.text ?? c.value);
        const ast = lowerValue(value, scope);
        const report = checkAst(ast, scope);
        if (report.codes.size > 0) throw new LoadFault([...report.codes].join(), "refused");
        return c.error ? fail(`lowers, though ${c.why}`) : same(ast, c.ast);
      } catch (error) {
        if (!(error instanceof LoadFault)) throw error;
        return c.error === "load" ? pass : fail(`refused with ${error.code}: ${error.message}`);
      }
    });
  }
}
