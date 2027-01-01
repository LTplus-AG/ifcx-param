// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The checks of a stored derived record that need no evaluator (spec/hashes-records.md, Record shape
// and Port digest).

import { axesFault, type Vec3 } from "./frames.ts";
import { byCodeUnit, has, isObject, names, token, type Json, type JsonObject } from "./json.ts";
import { portsDigest } from "./projection.ts";

export interface RecordFault {
  code: "recordShape" | "portShape" | "portDigest";
  pointer: string;
}

const RELEASE = /^ifcx-param\/([1-9][0-9]*)\.(0|[1-9][0-9]*)$/;
const DIGEST = /^sha256-[0-9a-f]{64}$/;
const IDENT = "(?:0|[1-9][0-9]*|[0-9]*[a-zA-Z-][0-9a-zA-Z-]*)";
const EVALUATOR = new RegExp(
  `^\\S+@(?:0|[1-9][0-9]*)\\.(?:0|[1-9][0-9]*)\\.(?:0|[1-9][0-9]*)(?:-${IDENT}(?:\\.${IDENT})*)?(?:\\+[0-9a-zA-Z-]+(?:\\.[0-9a-zA-Z-]+)*)?$`);

export const PORT_DOMAINS = ["CABLE", "CABLECARRIER", "DUCT", "PIPE"];
export const PORT_FLOWS = ["SINK", "SOURCE", "SOURCEANDSINK"];
export const PORT_SYSTEMS = [
  "AIRCONDITIONING", "AUDIOVISUAL", "CATENARY_SYSTEM", "CHEMICAL", "CHILLEDWATER", "COMMUNICATION",
  "COMPRESSEDAIR", "CONDENSERWATER", "CONTROL", "CONVEYING", "DATA", "DISPOSAL", "DOMESTICCOLDWATER",
  "DOMESTICHOTWATER", "DRAINAGE", "EARTHING", "ELECTRICAL", "ELECTROACOUSTIC", "EXHAUST", "FIREPROTECTION",
  "FIXEDTRANSMISSIONNETWORK", "FUEL", "GAS", "HAZARDOUS", "HEATING", "LIGHTING", "LIGHTNINGPROTECTION",
  "MOBILENETWORK", "MONITORINGSYSTEM", "MUNICIPALSOLIDWASTE", "OIL", "OPERATIONAL",
  "OPERATIONALTELEPHONYSYSTEM", "OVERHEAD_CONTACTLINE_SYSTEM", "POWERGENERATION", "RAINWATER", "REFRIGERATION",
  "RETURN_CIRCUIT", "SECURITY", "SEWAGE", "SIGNAL", "STORMWATER", "TELEPHONE", "TV", "VACUUM", "VENT",
  "VENTILATION", "WASTEWATER", "WATERSUPPLY",
];
export const VOLTAGE_TYPES = ["AC", "ACDC", "DC"];
export const CABLE_ONLY = ["voltage", "voltageType", "phases", "crossSection"];

type Test = (value: Json) => boolean;
const isDigest: Test = (v) => typeof v === "string" && DIGEST.test(v);
const isNumber: Test = (v) => typeof v === "number" && Number.isFinite(v);
const isText: Test = (v) => typeof v === "string";
const allOf = (test: Test): Test => (v) => isObject(v) && names(v).every((name) => test(v[name]!));
const numbers = (v: Json | undefined, count: number): boolean => Array.isArray(v) && v.length === count && v.every(isNumber);
const only = (v: JsonObject, allowed: string[]) => names(v).every((name) => allowed.includes(name));

const MEMBERS_10: Record<string, Test> = {
  inputsHash: isDigest,
  sourceHash: isDigest,
  bakeProfileDigest: isDigest,
  dependencies: (v) =>
    isObject(v) && only(v, ["definition", "uses", "packages", "meshes"]) && isDigest(v.definition ?? null) &&
    allOf(isDigest)(v.uses ?? null) && allOf(isDigest)(v.packages ?? null) &&
    (!has(v, "meshes") ||
      (Array.isArray(v.meshes) && v.meshes.length > 0 && v.meshes.every(isDigest) && new Set(v.meshes).size === v.meshes.length)),
  outputDigest: (v) => allOf(isDigest)(v) && names(v as JsonObject).every((name) => /^[^/]+$/.test(name)),
  evaluator: (v) => typeof v === "string" && EVALUATOR.test(v),
  language: (v) => typeof v === "string" && RELEASE.test(v),
  context: (v) =>
    isObject(v) && names(v).length > 0 &&
    names(v).every((name) => (name === "handedness" ? v[name] === "normal" || v[name] === "mirrored" : isObject(v[name]))),
};
const MEMBERS_11: Record<string, Test> = {
  outputs: (v) => isObject(v),
  baseKnown: (v) => typeof v === "boolean",
  cuts: (v) =>
    Array.isArray(v) &&
    v.every((cut) =>
      isObject(cut) && only(cut, ["child", "void", "digest", "transform"]) && isText(cut.child ?? null) &&
      isText(cut.void ?? null) && isDigest(cut.digest ?? null) && Array.isArray(cut.transform) &&
      cut.transform.length === 4 && cut.transform.every((row) => numbers(row, 4))),
};
const REQUIRED = ["bakeProfileDigest", "dependencies", "evaluator", "inputsHash", "language", "outputDigest", "sourceHash"];

const KNOWN_MINORS = 3;

/** The one fault of a stored derived record, or nothing. */
export function derivedRecordFault(record: Json): RecordFault | undefined {
  if (!isObject(record)) return { code: "recordShape", pointer: "" };
  const plainHost = has(record, "cuts") && !has(record, "language") && !has(record, "inputsHash");
  const release = typeof record.language === "string" ? RELEASE.exec(record.language) : null;
  const unknown = release !== null && (Number(release[1]) > 1 || Number(release[2]) > KNOWN_MINORS);
  if (!plainHost && !unknown) {
    const member = shapeFault(record, release !== null && Number(release[2]) >= 1);
    if (member !== undefined) return { code: "recordShape", pointer: token(member) };
  }
  return portsFault(record, unknown);
}

function shapeFault(record: JsonObject, later: boolean): string | undefined {
  const required = new Set(REQUIRED);
  if (later) {
    if (has(record, "cuts")) required.add("baseKnown");
    if (has(record, "baseKnown")) required.add("cuts");
  }
  for (const name of [...new Set([...names(record), ...required])].sort(byCodeUnit)) {
    if (name === "ports" || name === "portsDigest") continue;
    if (!has(record, name)) return name;
    const test = has(MEMBERS_10, name) ? MEMBERS_10[name] : later && has(MEMBERS_11, name) ? MEMBERS_11[name] : undefined;
    if (!test || !test(record[name]!)) return name;
  }
  return undefined;
}

/** The port checks: the shape of every port, then the digest over them. */
export function portsFault(record: JsonObject, digestOnly = false): RecordFault | undefined {
  if (has(record, "ports") && !digestOnly) {
    const pointer = portShapeFault(record.ports!);
    if (pointer !== undefined) return { code: "portShape", pointer };
  }
  if (!has(record, "ports") && !has(record, "portsDigest")) return undefined;
  const holds = has(record, "ports") && record.portsDigest === portsDigest(record.ports!);
  return holds ? undefined : { code: "portDigest", pointer: "/portsDigest" };
}

const PORT_MEMBERS: Record<string, Test> = {
  frame: portFrame,
  domain: (v) => PORT_DOMAINS.includes(v as string),
  flow: (v) => PORT_FLOWS.includes(v as string),
  system: (v) => PORT_SYSTEMS.includes(v as string),
  code: isText,
  connectionTypes: (v) => Array.isArray(v) && v.every(isText),
  nominalSize: isText,
  size: (v) => isNumber(v) && (v as number) > 0,
  height: (v) => isNumber(v) && (v as number) > 0,
  voltage: isNumber,
  voltageType: (v) => VOLTAGE_TYPES.includes(v as string),
  phases: (v) => v === 1 || v === 2 || v === 3,
  crossSection: isNumber,
};

function portFrame(v: Json): boolean {
  return isObject(v) && only(v, ["origin", "axis", "refDirection"]) &&
    numbers(v.origin, 3) && numbers(v.axis, 3) && numbers(v.refDirection, 3) &&
    axesFault(v.axis as unknown as Vec3, v.refDirection as unknown as Vec3) === undefined;
}

function portShapeFault(ports: Json): string | undefined {
  if (!isObject(ports)) return "/ports";
  for (const id of names(ports)) {
    const at = "/ports" + token(id);
    const port = ports[id]!;
    if (!isObject(port)) return at;
    const cable = port.domain === "CABLE";
    const required = ["domain", "flow", "frame"];
    if (!cable || has(port, "height")) required.push("size");
    for (const name of [...new Set([...names(port), ...required])].sort(byCodeUnit)) {
      const good = has(port, name) && has(PORT_MEMBERS, name) && PORT_MEMBERS[name]!(port[name]!) &&
        (cable || !CABLE_ONLY.includes(name));
      if (!good) return at + token(name);
    }
  }
  return undefined;
}
