// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// Compares this evaluator with the published npm package `ifcx-param`, used as a black box: over the
// examples, the reference products and the definitions of the vectors, with seeded random values, and over
// seeded random changes of those documents and random expressions. A difference names no winner; the
// specification does.
//
//   node --experimental-strip-types conformance/crosscheck.ts <unpacked package> [--seed N] [--rounds N] [--show N]

import { readdirSync, readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { Bake } from "../src/bake.ts";
import { Evaluation, Failure, FileMeter, frameJson, type Body } from "../src/evaluate.ts";
import { digest, digestText } from "../src/hash.ts";
import { useSite } from "../src/identity.ts";
import { Pending } from "../src/geometry.ts";
import { byCodeUnit, canonical, has, isObject, names, object, parseJson, type Json, type JsonObject } from "../src/json.ts";
import { Library, loadDefinition, report } from "../src/load.ts";
import type { Definition } from "../src/model.ts";
import { expandRow, resolveFlex } from "../src/resolve.ts";
import { sourcePreimage } from "../src/stamp.ts";
import { suppliedMesh } from "../src/supplied.ts";
import { ZEROS, recordSet } from "./evaluating.ts";
import { ROOT, vectors } from "./suite.ts";

const args = process.argv.slice(2);
const option = (name: string, other: number) => (args.includes(name) ? Number(args[args.indexOf(name) + 1]) : other);
const folder = args[0]!;
const rounds = option("--rounds", 20);
const show = option("--show", 3);
const theirs = await import(pathToFileURL(`${folder}/index.js`).href);
theirs.initSync(readFileSync(`${folder}/pkg/ifcx_param_wasm_bg.wasm`));

let state = option("--seed", 1) >>> 0;
const random = (): number => {
  state = (state + 0x6d2b79f5) >>> 0;
  let t = state;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = <T>(list: readonly T[]): T => list[Math.floor(random() * list.length)]!;
const int = (n: number): number => Math.floor(random() * n);

// Documents, each with its real digests

const known = new Map<string, JsonObject>();
const addAll = (from: Record<string, JsonObject>, pass: (pin: string) => boolean = () => true): void => {
  const made = new Map<string, JsonObject>();
  const settle = (pin: string, stack: readonly string[]): JsonObject | undefined => {
    const found = made.get(pin) ?? known.get(pin);
    if (found || stack.includes(pin) || !has(from as unknown as JsonObject, pin)) return found;
    let document = from[pin]!;
    if (document.form === "source") document = loadable(document);
    const repin = (value: Json): Json => {
      if (Array.isArray(value)) return value.map(repin);
      if (!isObject(value)) return value;
      const next = object();
      for (const name of names(value)) next[name] = repin(value[name]!);
      if (next.digest === ZEROS) {
        const inner = settle(String(next.definition ?? next.package), [...stack, pin]);
        if (inner) next.digest = digest(inner);
      }
      return next;
    };
    const next = repin(document) as JsonObject;
    made.set(pin, next);
    return next;
  };
  for (const pin of Object.keys(from)) if (pass(pin)) settle(pin, []);
  for (const [pin, document] of made) if (!known.has(pin)) known.set(pin, document);
};
const loadable = (source: JsonObject): JsonObject => {
  const r = theirs.load(JSON.stringify(source), []);
  return r.ok ? (parseJson(r.document.canonical) as JsonObject) : source;
};
const roots: string[] = [];
for (const place of ["docs/examples/", "reference/"]) {
  const found: Record<string, JsonObject> = {};
  for (const name of readdirSync(ROOT + place).filter((name) => name.endsWith(".json"))) {
    const document = parseJson(readFileSync(ROOT + place + name, "utf8")) as JsonObject;
    found[`${document.id}@${document.version}`] = document;
  }
  addAll(found);
  roots.push(...Object.keys(found).filter((pin) => found[pin]!.kind === "definition"));
}
const resolution = vectors("resolution.json");
addAll({ ...resolution.packages, ...resolution.definitions });
const all = [...new Set([...roots, ...Object.keys(resolution.definitions)])].filter((pin) => known.get(pin)?.kind === "definition");
const texts = [...known.values()].map(canonical);

// Supplied meshes of the vectors
const meshTexts = Object.values(resolution.meshes as Record<string, Json>).map((mesh) => (typeof mesh === "string" ? mesh : canonical(mesh))).filter((mesh) => suppliedMesh(mesh, digestText(mesh)));
const meshes = new Map(meshTexts.map((mesh) => [digestText(mesh), suppliedMesh(mesh, digestText(mesh))!]));
const library = (): Library =>
  new Library({
    definitions: known, packages: new Map([...known].filter(([, document]) => document.kind === "package")),
    definitionDigest: (given, document) => given === digest(document), meshPins: new Set(meshTexts.map(digestText)),
  });

// The two outcomes in one form

const text = (value: unknown): string => {
  try {
    return canonical(JSON.parse(JSON.stringify(value)) as Json);
  } catch {
    return JSON.stringify(value);
  }
};
const diagnosticsOf = (entries: { diagnostic: Json }[]): Json[] => entries.map((entry) => entry.diagnostic);

interface Mine {
  faults: Json[];
  definition: Definition | undefined;
  from: Library;
}
function load(document: JsonObject): Mine {
  const from = library();
  const { definition, faults } = loadDefinition(document, from);
  return { faults: report(faults).diagnostics as unknown as Json[], definition: faults.length > 0 ? undefined : definition, from };
}

function childOf(body: Body): Json {
  const made = object();
  for (const child of body.children) made[useSite(child.steps)] = bodyJson(child, object({ frames: child.frames.map(frameJson) }));
  return made;
}
function bodyJson(body: Body, made: JsonObject): JsonObject {
  const { records, partition } = recordSet(body);
  Object.assign(made, { records, partition, properties: body.properties, sourceHash: digest(sourcePreimage(body)) });
  if (body.ports) made.ports = body.ports;
  if (names(body.ifc as unknown as JsonObject).length > 0) made.ifc = body.ifc as unknown as Json;
  if (body.children.length > 0) made.sharedChildren = childOf(body);
  return made;
}

function flex(mine: Mine, values: JsonObject): { result: JsonObject; note: string | undefined } {
  const result = object({ diagnostics: [], checks: object(), derived: object() });
  const resolved = resolveFlex(mine.from, mine.definition!, values);
  if ("outside" in resolved) throw new Error("a flex case is never outside");
  if ("diagnostics" in resolved) {
    result.diagnostics = resolved.diagnostics as unknown as Json[];
    return { result, note: undefined };
  }
  const run = new Evaluation(mine.from, new FileMeter(), ["Body", "Clearance", "Axis", "FootPrint", "Box"], meshes);
  let note: string | undefined;
  try {
    if (resolved.graph.over) throw new Failure({ kind: "evaluation", code: resolved.graph.over });
    run.charge(resolved.instance, resolved.graph);
    const evaluated = run.run(resolved.instance);
    bodyJson(evaluated.body, result);
    try {
      new Bake(run).body(evaluated.body);
    } catch (error) {
      if (!(error instanceof Pending) && !(error instanceof Failure)) throw error;
      if (error instanceof Failure) note = `bake: ${JSON.stringify(error.diagnostic)}`;
    }
  } catch (error) {
    if (!(error instanceof Failure)) throw error;
    result.diagnostics = [error.diagnostic as unknown as Json];
  }
  const tested = (result.diagnostics as JsonObject[]).some((one) => String(one.path).startsWith("#/inputs/"));
  if (!tested) result.derived = new Evaluation(mine.from, new FileMeter(), [], new Map()).derivedValues(resolved.instance);
  result.checks = object(Object.fromEntries(run.checks));
  return { result, note };
}

// Random material

const QUANTITY = ["0", "1", "5", "0.1", "12.5", "100", "333.3", "600", "900", "1210", "2400", "-3", "1e3", "0.0000001"];
const UNITS = ["mm", "m", "cm", "deg", "rad", "kg", "W", "l/s", "Pa", "kW", "m2", "K", "xx"];
function literalFor(d: Definition, id: string): Json {
  const declared = (d.doc.inputs as JsonObject)[id] as JsonObject;
  const type = declared.type!;
  const roll = random();
  if (roll < 0.04) return pick<Json>([null, true, "x", [], object(), object({ q: "1" }), object({ uri: 3 })]);
  const near: Json[] = [];
  const gather = (value: Json | undefined): void => {
    if (Array.isArray(value)) value.forEach(gather);
    else if (isObject(value) && has(value, "range")) names(value).forEach((name) => gather(value[name]));
    else if (value !== undefined) near.push(value);
  };
  ["default", "range", "allowed", "steps", "step"].forEach((name) => gather(declared[name]));
  if (isObject(type) && typeof type.enum === "string") {
    const members = ((d.doc.enums as JsonObject)[type.enum] as Json[]).map((one) => (isObject(one) ? String(one.id) : String(one)));
    return object({ enum: type.enum, member: pick([...members, ...members, "nothing"]) });
  }
  if (type === "boolean") return random() < 0.5;
  if (type === "integer") return pick<Json>([0, 1, 2, 3, 4, 7, 12, 40, -1, ...near]);
  if (type === "string") return pick<Json>(["", "a", "é", "M8", "x".repeat(70), ...near]);
  if (type === "material") return pick<Json>(["https://example.org/oak", object({ uri: "https://example.org/oak" })]);
  if (near.length > 0 && roll < 0.35) return pick(near);
  const quantity = near.find((one): one is JsonObject => isObject(one) && typeof one.q === "string");
  if (quantity) {
    const q = Number(quantity.q);
    const shifted = pick([q * 2, q / 2, q + 10, q - 10, q * 1.1, q + 0.5, q + 1e-9, q + 50, q + 100, q - 100]);
    return object({ q: String(Number(shifted.toPrecision(9))).replace(/e.*/, ""), u: roll < 0.95 ? quantity.u! : pick(UNITS) });
  }
  return object({ q: pick(QUANTITY).replace("1e3", "1000"), u: pick(UNITS) });
}
function valuesFor(d: Definition): JsonObject {
  const values = object();
  for (const [id, input] of d.inputs) {
    if (random() < 0.45) continue;
    if (input.slot) {
      const pins = all.filter((pin) => pin.includes("handle") || pin.includes("bracket"));
      if (pins.length === 0 || random() < 0.5) continue;
      const pin = pick(pins);
      values[id] = object({ definition: pin, digest: digest(known.get(pin)!) });
    } else values[id] = literalFor(d, id);
  }
  if (random() < 0.02) values.nothing = 1;
  return values;
}

/** One random change of a document: a member removed, moved, replaced or renamed. */
function mutate(document: JsonObject): JsonObject {
  const made = JSON.parse(JSON.stringify(document)) as JsonObject;
  const places: { holder: any; key: string | number }[] = [];
  const walk = (value: any, depth: number): void => {
    if (Array.isArray(value)) value.forEach((item, i) => (places.push({ holder: value, key: i }), walk(item, depth + 1)));
    else if (isObject(value)) for (const key of Object.keys(value)) if (depth > 0 || !["flex", "description", "label", "form"].includes(key)) places.push({ holder: value, key }), walk(value[key], depth + 1);
  };
  walk(made, 0);
  const { holder, key } = pick(places);
  const other = pick(places);
  const copy = (value: any) => JSON.parse(JSON.stringify(value));
  const value = holder[key];
  const roll = int(7);
  if (roll === 0) Array.isArray(holder) ? holder.splice(key as number, 1) : delete holder[key];
  else if (roll === 1) holder[key] = copy(other.holder[other.key]);
  else if (roll === 2 && !Array.isArray(holder)) {
    delete holder[key];
    holder[pick(["zz", String(other.key), "when", "material", "é", "a b", "emit"])] = value;
  } else if (roll === 3) holder[key] = pick<any>([null, true, false, 0, 1, -1, 1.5, "", "x", [], {}, { op: "ref", args: ["zz"] }, { op: "lit", args: [1] }, { q: "1", u: "mm" }]);
  else if (roll === 4 && typeof value === "number") holder[key] = pick([value + 1, -value, value * 1e6, 0.5, 0]);
  else if (roll === 4 && typeof value === "string") holder[key] = pick([value + "x", value.slice(1), value.toUpperCase(), "min", "+", "-", "*", "/", "==", "<"]);
  else if (roll === 5 && Array.isArray(holder)) holder.push(copy(value));
  else if (roll === 6) {
    const twin = pick(places.filter((one) => typeof one.holder[one.key] === typeof value && Array.isArray(one.holder[one.key]) === Array.isArray(value)));
    holder[key] = copy(twin.holder[twin.key]);
  } else holder[key] = copy(pick(places).holder[other.key] ?? 1);
  return made;
}

type Kind = "length" | "angle" | "integer" | "number" | "boolean" | "string";
const pow10 = () => pick(["0", "1", "2", "3", "7", "0.1", "0.3", "12.5", "1000", "1e-9", "1e300", "0.000001"]).replace(/^1e-9$/, "0.000000001").replace(/^1e300$/, "1" + "0".repeat(300));
function expression(kind: Kind, depth: number): string {
  const e = (one: Kind) => expression(one, depth - 1);
  const leaf = depth <= 0 || random() < 0.12;
  const both = (kind: Kind, signs: readonly string[]) => `(${e(kind)} ${pick(signs)} ${e(kind)})`;
  switch (kind) {
    case "length":
      if (leaf) return pick(["len", "wide", `${pow10()} mm`, `${pow10()} m`, "0 m"]);
      return pick([() => both("length", ["+", "-"]), () => `(${e("length")} * ${e("number")})`, () => `(${e("length")} / ${e("number")})`, () => `${pick(["min", "max"])}(${e("length")}, ${e("length")})`,
        () => `abs(${e("length")})`, () => `-${e("length")}`, () => `sqrt(abs(${e("length")} * ${e("length")}))`, () => `if(${e("boolean")}, ${e("length")}, ${e("length")})`,
        () => `roundTo(${e("length")}, ${e("length")})`, () => `${pick(["floor", "ceil", "round"])}(${e("length")})`, () => `(${e("length")} * ${e("integer")})`])();
    case "angle":
      if (leaf) return pick(["turn", `${pow10()} deg`, "1 rad"]);
      return pick([() => both("angle", ["+", "-"]), () => `atan2(${e("length")}, ${e("length")})`, () => `atan2(${e("number")}, ${e("number")})`, () => `(${e("angle")} * ${e("number")})`, () => `if(${e("boolean")}, ${e("angle")}, ${e("angle")})`])();
    case "number":
      if (leaf) return pick(["part", "0.5", "1.25", "0.1", "3.0"]);
      return pick([() => both("number", ["+", "-", "*", "/"]), () => `${pick(["sin", "cos", "tan"])}(${e("angle")})`, () => `(${e("length")} / ${e("length")})`, () => `pow(${e("number")}, ${int(6)})`,
        () => `sqrt(${e("number")})`, () => `(${e("integer")} / ${e("integer")})`, () => `min(${e("number")}, ${e("number")})`, () => `roundTo(${e("number")}, ${e("number")})`, () => `if(${e("boolean")}, ${e("number")}, ${e("number")})`])();
    case "integer":
      if (leaf) return pick(["n", "0", "1", "2", "3", "17", "9007199254740991"]);
      return pick([() => both("integer", ["+", "-", "*"]), () => `${pick(["div", "mod"])}(${e("integer")}, ${e("integer")})`, () => `${pick(["floor", "ceil", "round"])}(${e("number")})`, () => `abs(${e("integer")})`,
        () => `max(${e("integer")}, ${e("integer")})`, () => `-${e("integer")}`, () => `if(${e("boolean")}, ${e("integer")}, ${e("integer")})`, () => `floor(${e("length")} / ${e("length")})`])();
    case "boolean":
      if (leaf) return pick(["on", "true", "false", "isSet(maybe)", "side == Side.left"]);
      return pick([() => both(pick<Kind>(["length", "integer", "number", "angle"]), ["<", "<=", ">", ">=", "==", "!="]), () => both("boolean", ["&&", "||"]), () => `!${e("boolean")}`, () => both("string", ["==", "!="]),
        () => `approx(${e("length")}, ${e("length")}, ${e("length")})`, () => `(isSet(maybe) && maybe > ${e("length")})`])();
    case "string":
      if (leaf) return pick(["name", '"a"', '"é"', '"DN "']);
      return pick([() => `concat(${e("string")}, ${e("string")})`, () => `format(${e("integer")}, "0")`, () => `format(${e("number")}, "${pick(["0", "0.0", "0.00", "00.000", "0.##", "#.0"])}")`, () => `if(${e("boolean")}, ${e("string")}, ${e("string")})`])();
  }
}
function expressionDocument(round: number): JsonObject {
  const q = (value: string, u: string) => ({ q: value, u });
  const derived: Record<string, Json> = {};
  (["length", "angle", "integer", "number", "boolean", "string", "length", "number"] as Kind[]).forEach((kind, i) => {
    derived[`d${i}`] = { type: kind === "number" ? "dimensionless" : kind, expr: `= ${expression(kind, 4)}` } as unknown as Json;
  });
  return parseJson(JSON.stringify({
    form: "source", kind: "definition", id: "example.org/cross/expressions", version: `1.0.${round}`, language: "ifcx-param/1.0", class: "IfcBuildingElementProxy",
    enums: { Side: ["left", "right"] },
    inputs: {
      len: { type: "length", default: q(pick(["600", "333.3", "0.1", "-50"]), "mm") }, wide: { type: "length", default: q(pick(["2", "1", "0"]), "m") },
      turn: { type: "angle", default: q(pick(["90", "30", "180", "1e0", "-45"]).replace("1e0", "1"), "deg") }, n: { type: "integer", default: pick([0, 1, 5, -3]) },
      part: { type: "dimensionless", default: q(pick(["0", "0.1", "2.5", "-1"]), "1") }, on: { type: "boolean", default: random() < 0.5 }, maybe: { type: "length", optional: true },
      name: { type: "string", default: pick(["", "e\u0301".normalize("NFC"), "abc"]) }, side: { type: { enum: "Side" }, default: { enum: "Side", member: pick(["left", "right"]) } },
    },
    derived,
    representations: [{ identifier: "Body", ops: [{ op: "block", id: "a", x: "= [0 m, 1 m]", y: "= [0 m, 1 m]", z: "= [0 m, 1 m]" }] }],
  })) as JsonObject;
}

// The comparison

interface Tally {
  same: number;
  different: number;
  skipped: number;
}
const tallies = new Map<string, Tally>();
const shown = new Map<string, number>();
function compare(part: string, label: string, mine: unknown, other: unknown, input: () => string, skip = false): boolean {
  let tally = tallies.get(part);
  if (!tally) tallies.set(part, (tally = { same: 0, different: 0, skipped: 0 }));
  if (skip) {
    tally.skipped++;
    return true;
  }
  const [a, b] = [text(mine), text(other)];
  if (a === b) {
    tally.same++;
    return true;
  }
  tally.different++;
  const count = shown.get(part) ?? 0;
  shown.set(part, count + 1);
  if (count < show) console.log(`DIFFERENT ${part}: ${label}\n  here: ${a.slice(0, 700)}\n  npm:  ${b.slice(0, 700)}\n  for:  ${input().slice(0, 1500)}`);
  return false;
}

function compareLoad(part: string, label: string, document: JsonObject, input: () => string): { mine: Mine; other: any } | undefined {
  const mine = load(document);
  const given = document.form === "source" ? JSON.stringify(document) : canonical(document);
  const other = theirs.load(given, texts, { meshes: meshTexts });
  const skip = !other.ok && ((other.unsupported?.length ?? 0) > 0 || (other.pending?.length ?? 0) > 0);
  const listed = other.ok ? [] : diagnosticsOf(other.diagnostics);
  compare(`${part}: whether it loads`, label, mine.faults.length === 0 ? "loads" : listed.length > 0 ? "refused" : ["refused", mine.faults as any],
    listed.length === 0 ? "loads" : mine.faults.length > 0 ? "refused" : ["refused", listed as any], input, skip);
  if (mine.faults.length > 0 && listed.length > 0) compare(`${part}: the errors`, label, mine.faults, listed, input, skip);
  if (!other.ok || !mine.definition) return undefined;
  compare("canonical form", label, canonical(mine.definition.doc), other.document.canonical, input);
  return { mine, other: other.document };
}

const notes = new Map<string, number>();
function compareFlex(part: string, label: string, pair: { mine: Mine; other: any }, values: JsonObject): void {
  const r = pair.other.flex(JSON.parse(JSON.stringify(values)), { representations: ["Body", "Clearance", "Axis", "FootPrint", "Box"] });
  const { result, note } = flex(pair.mine, values);
  const other: Record<string, unknown> = { ...r, diagnostics: diagnosticsOf(r.diagnostics) };
  for (const member of ["ui", "unsupported", "pending", "truncated"]) delete other[member];
  if (note && (other.diagnostics as Json[]).length === 0) notes.set(note, (notes.get(note) ?? 0) + 1);
  const skip = (r.unsupported?.length ?? 0) > 0 || (r.pending?.length ?? 0) > 0;
  const input = () => JSON.stringify(values);
  // Errors of several values have no stated order.
  const sort = (one: any) => ({ ...one, diagnostics: one.diagnostics.map(text).sort(byCodeUnit) });
  compare(part, label, sort(result), sort(other), input, skip);
}

for (const pin of all) {
  const document = known.get(pin)!;
  const source = () => pin;
  const pair = compareLoad("load", pin, document, source);
  if (!pair) continue;
  compareFlex("flex, defaults", pin, pair, object());
  for (let i = 0; i < rounds; i++) compareFlex("flex, random values", pin, pair, valuesFor(pair.mine.definition!));
  pair.other.free?.();
}
for (const pin of all) {
  for (const [packagePin, table] of known) {
    if (table.kind !== "package" || table.for !== known.get(pin)!.id) continue;
    const pair = compareLoad("load", pin, known.get(pin)!, () => pin);
    if (!pair) break;
    for (const row of names(table.rows as JsonObject).slice(0, 40)) {
      const catalog = { package: packagePin, digest: digest(table) };
      const other = pair.other.typeNode(row, {}, { catalog, part: "values" });
      const written = expandRow(pair.mine.from, pair.mine.definition!, digest(known.get(pin)!), object({ id: row, ...catalog }));
      const mine = "diagnostics" in written ? written.diagnostics.map((one) => one.code ?? "").sort(byCodeUnit) : written.values;
      compare("rows", `${pin} ${row}`, mine, other.ok ? other.values : diagnosticsOf(other.diagnostics).map((one: any) => one.code).sort(byCodeUnit), () => row);
    }
  }
}
for (let i = 0; i < rounds * 100; i++) {
  const pin = pick(all);
  const document = mutate(known.get(pin)!);
  const input = () => `${pin}: ${changed(known.get(pin)!, document, "")}`;
  try {
    const pair = compareLoad("load, one random change", pin, document, input);
    if (pair) compareFlex("flex, one random change", `${pin}: ${input()}`, pair, object());
  } catch (error) {
    console.log(`THROWN ${input().slice(0, 800)}\n  ${error instanceof Error ? error.stack?.split("\n").slice(0, 4).join("\n  ") : error}`);
  }
}
for (let i = 0; i < rounds * 100; i++) {
  const document = expressionDocument(i);
  const pair = compareLoad("load, random expressions", `round ${i}`, document, () => canonical(document.derived!));
  if (pair) compareFlex("flex, random expressions", `round ${i}: ${canonical(document.derived!)} ${canonical(document.inputs!).slice(0, 900)}`, pair, object());
}

/** Where two documents differ. */
function changed(a: Json | undefined, b: Json | undefined, path: string): string {
  if (a !== undefined && b !== undefined && text(a) === text(b)) return "";
  if (Array.isArray(a) && Array.isArray(b) && a.length === b.length) return a.map((item, i) => changed(item, b[i], `${path}/${i}`)).filter(Boolean).join("; ");
  if (isObject(a) && isObject(b)) return [...new Set([...names(a), ...names(b)])].map((name) => changed(a[name], b[name], `${path}/${name}`)).filter(Boolean).join("; ");
  return `${path}: ${JSON.stringify(a)?.slice(0, 250)} -> ${JSON.stringify(b)?.slice(0, 250)}`;
}

console.log(`\nifcx-param ${theirs.version()}, ${all.length} definitions`);
for (const [part, { same, different, skipped }] of tallies) console.log(`${part.padEnd(28)} same ${String(same).padStart(6)}  different ${String(different).padStart(5)}  not comparable ${skipped}`);
for (const [note, count] of notes) console.log(`found at the bake only, which npm does not do: ${count} x ${note.slice(0, 200)}`);
