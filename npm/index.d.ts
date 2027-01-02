/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Where a function takes a string, an argument of another type throws a TypeError.

/** Loads the wasm module; by default from `pkg/ifcx_param_wasm_bg.wasm` through `fetch`. */
export function init(source?: URL | string | Response | BufferSource | WebAssembly.Module): Promise<void>;

/** Loads the wasm module synchronously from its bytes or a compiled module. */
export function initSync(module: BufferSource | WebAssembly.Module): void;

/** The version of the `ifcx-param` crate in the wasm module. */
export function version(): string;

/** Load a source or canonical definition with optional canonical definitions and lookup packages,
 * and the supplied meshes a `mesh` op may place, as JSON strings. `maxBytes` cuts each list of
 * the report of a document that does not load ({@link Report.truncated}). */
export function load(doc: string | object, documents?: readonly string[], options?: { meshes?: readonly string[]; maxBytes?: number }): Loaded;

/** The document digest of a canonical definition, data package or supplied mesh, over its
 * canonical bytes. Digest a source definition's `Document.canonical`. */
export function digest(doc: string | object): { ok: true; digest: string } | ({ ok: false } & Report);

/** A stored material whose `ref` names no node. `node` holds the key `attribute` itself, `pointer` leads to
 * the material inside a slot value, and `material` is the path that names no node. */
export interface MissingMaterial {
  node: string;
  attribute: string;
  pointer?: string;
  material: string;
}

/** The stored materials whose `ref` names none of `nodes`, one for each key that holds one: a warning for
 * the user, not an error, with no effect on what evaluates. `nodes` are the nodes by path of all layers you
 * open, composed, since the node may be in another layer than the value. */
export function missingMaterials(nodes: Record<string, FileNode>): MissingMaterial[];

export type Loaded = { ok: true; document: Document } | ({ ok: false } & Report);

/** The failures, then apart from them the constructs this evaluator does not implement yet. */
export interface Report {
  diagnostics: Entry[];
  unsupported: Entry[];
  /** Present when `maxBytes` cut a list or a map, or a load found more than the 1,000 errors a
   * report lists: the JSON Pointer of each in this object, to the number of entries it has in all. */
  truncated?: Record<string, number>;
  /** Present when a watchdog stopped the load or left the instance pending: the member reached.
   * Neither a failure nor unsupported; its diagnostic has no kind and no code. */
  pending?: Entry[];
}

/** One diagnostic: the spec's members, a message, and for an error inside expression text the
 * JSON Pointer of the string and offsets in UTF-16 code units, as JavaScript strings count. */
export interface Entry {
  diagnostic: Diagnostic;
  message: string;
  pointer?: string;
  start?: number;
  end?: number;
}

/** The members of `spec/evaluation.md`, Diagnostics, that apply. */
export interface Diagnostic {
  /** Absent for `unsupported`, which has no kind. */
  kind?: 'load' | 'evaluation' | 'validation';
  /** A registry code; absent for a check that is false and in `pending`. Beside `check` it is
   * the error that reached the check. */
  code?: string;
  /** The field path where the failure arose, `#/derived/area/expr`. One past 4,096 characters is
   * cut and ends in `…` and its length in parentheses. */
  path?: string;
  /** For an error in a derived value, the field path that read it. */
  at?: string;
  /** For a failed check, its field path. */
  check?: string;
  /** For an error on a node of a file, the node's path. */
  node?: string;
  /** For a rejected flex value, or a slot value that fails, the input's key; for an error on a node,
   * the attribute. */
  attribute?: string;
  /** For a member of a slot value's `values`, its JSON Pointer within the key's value,
   * `/values/bracket`. */
  pointer?: string;
}

/** What `Document.describe` returns. Declarations are as the canonical form writes them. */
export interface Description {
  form: 'source' | 'canonical';
  id?: string;
  version?: string;
  language?: string;
  class?: string;
  /** Each input's declaration without `ui`: `type`, `default`, `range`, `step`, ... */
  inputs: Record<string, Record<string, unknown>>;
  /** Each derived value's declaration without `expr`. */
  derived: Record<string, Record<string, unknown>>;
  /** Each datum (1.1): the `axis` it is normal to, `label` and `description`, and as `input` the input that an `offset`
   * takes as its whole `by`, a labelled dimension. Absent when the definition declares none. */
  datums?: Record<string, { axis: 'x' | 'y' | 'z'; input?: string; label?: unknown; description?: unknown }>;
  /** The contexts that it declares (1.1), as written. Absent when it declares none. */
  context?: Record<string, Record<string, unknown>>;
  /** Each check's declaration without `expr`. */
  checks: Record<string, Record<string, unknown>>;
  /** Each property's `displayUnit` and `ifcProperty`, and the `type` of its value as an input declares one, such
   * as `'length'` or `{ enum: 'Hand' }`. No `type` for a dimension that no declared type has. */
  properties: Record<string, Record<string, unknown>>;
  /** The identifier of each representation entry, in order. */
  representations: string[];
  /** The envelope ids. */
  envelopes: string[];
}

/** What `Document.flex` returns. */
export interface Flex extends Report {
  /** Each derived value that evaluated, in its stored form: a quantity in SI. */
  derived: Record<string, unknown>;
  /** Each datum (1.1) that evaluated: its signed offset in metres. Absent when the definition declares none. */
  datums?: Record<string, number>;
  /** Each root check evaluated. */
  checks: Record<string, 'pass' | 'fail'>;
  /** What `ui.enabled` and `ui.visible` of each input come to, also when a check failed or the instance did not
   * evaluate. An input that declares neither is not listed. A member is absent when its expression ends in an
   * error; take it as `true`, so that the input stays in reach. Absent when the values were rejected, since
   * then nothing is evaluated, and when a watchdog stopped this work or that of the derived values: keep
   * what was shown last. */
  ui?: Record<string, { enabled?: boolean; visible?: boolean }>;
  /** Present when the instance evaluated. */
  sourceHash?: string;
  /** The record set, present when the instance evaluated. */
  records?: Record<string, unknown>;
  /** The material partition of the records, present when the instance evaluated. */
  partition?: Record<string, unknown>;
  /** Each property's stored value, present when the instance evaluated. */
  properties?: Record<string, unknown>;
  /** Each port's evaluated form, present when the instance evaluated and declares ports. */
  ports?: Record<string, unknown>;
  /** The `interface.outputs` (1.1) by id, present when the instance evaluated and declares them. */
  outputs?: Record<string, unknown>;
  /** The IFC attributes of the instance as `ifcxparam::ifc` stores them, present when it evaluated and declares
   * `ifc.occurrence`. Those of `ifc.type` belong on the type node. */
  ifc?: { occurrence: Record<string, unknown> };
  sharedChildren?: Record<string, SharedChild>;
}

export interface FlexOptions {
  representations?: string[];
  handedness?: 'normal' | 'mirrored';
  /** Binds the contexts the definition declares (1.1), by name: the fields each provides, as typed literals, as in
   * `{ host: { thickness: { q: '300', u: 'mm' } } }`. One left out, or `null`, is unbound. */
  context?: Record<string, Record<string, unknown> | null>;
  maxBytes?: number;
}
export type FlexValues = Omit<Flex, 'records' | 'partition' | 'sharedChildren'>;
export type FlexGeometry = Omit<Flex, 'derived' | 'datums' | 'checks' | 'ui' | 'properties' | 'ports' | 'outputs' | 'ifc' | 'sharedChildren'> & { sharedChildren?: Record<string, SharedGeometry> };
export type SharedGeometry = Omit<SharedChild, 'properties' | 'ports' | 'outputs' | 'ifc' | 'sharedChildren'> & { sharedChildren?: Record<string, SharedGeometry> };

export interface SharedChild {
  /** The frames that place it, innermost first. One can be a mirror plane, `{mirror: {x}}`, and those of a mirrored
   * child start with the plane x = 0 of its own, so that composed in order they give its rigid placement. */
  frames: unknown[];
  records: Record<string, unknown>;
  partition: Record<string, unknown>;
  properties: Record<string, unknown>;
  ports?: Record<string, unknown>;
  outputs?: Record<string, unknown>;
  /** The IFC attributes that the child declares. It has no type node, so it carries those of `type` too. */
  ifc?: { type?: Record<string, unknown>; occurrence?: Record<string, unknown> };
  /** Absent for the child of an `element` (1.1), which has `class` instead. */
  sourceHash?: string;
  /** The class of the child of an `element`. */
  class?: string;
  /** The material of the child of an `element` as a whole, when it names one. */
  material?: { ref: string } | { uri: string };
  sharedChildren?: Record<string, SharedChild>;
}

/** A node of a file, its layers composed. Other members, such as `children`, are not read. */
export interface FileNode {
  attributes?: Record<string, unknown>;
  inherits?: Record<string, string>;
}

/** What `Document.checkPackage` returns. `catalog` is false for a lookup package. */
export type PackageResult = { ok: true; catalog: boolean } | ({ ok: false } & Report);

/** What `Document.typeNode` returns: the attributes of the type node, in stored form, and the values of
 * the row and those given, by input id, as `flex` takes them. The attributes include the properties that belong
 * on the type node, but for one whose `when` is false, and `ifcxparam::ifc`, `{ type }`, when the definition
 * declares `ifc.type`. Both are evaluated with the values of the type node, and an error there, or a value
 * outside its range or off its step, gives `ok: false`. The writer adds `bsi::ifc::class`, the key of every material
 * input not given as `{ ref }`, and the key of each slot input it resolves itself. No check runs, and a slot value
 * given beside the row is not held to its candidate: `flex` does both. `unchecked` names the tables that did not check the values, each with the
 * instance-scoped inputs left open: an occurrence with a value for them is checked instead. */
export type TypeNodeResult = { ok: true; attributes: Record<string, unknown>; values: Record<string, FlexValue>; unchecked: Record<string, string[]> } | ({ ok: false } & Report);

/** What `Document.typeNode` returns with `part: 'values'`. */
export type RowValues = { ok: true; values: Record<string, FlexValue>; unchecked: Record<string, string[]> } | ({ ok: false } & Report);

export interface TypeNodeOptions {
  /** The package the row is in. */
  catalog?: { package: string; digest: string };
  /** About how many bytes each list of a refusal takes at most. */
  maxBytes?: number;
}

/** What `Document.runCase` returns. `pass`, `actual` and `mismatches` are absent when the case
 * reached an unsupported construct or a watchdog, which decides nothing. */
export interface CaseResult extends Report {
  index: number;
  pass?: boolean;
  /** The case's `expect`. */
  expected: Record<string, unknown>;
  /** The evaluated values of the members `expected` names. */
  actual?: Record<string, unknown>;
  /** JSON Pointers in `expected` of the members that differ. */
  mismatches?: string[];
}

/** A typed literal, as a flex case writes it, or its stored form, which a flex case itself does
 * not take. A material is its URI, bare or as `{ uri }`. */
export type FlexValue = number | boolean | string | { q: string; u: string } | { enum: string; member: string } | { uri: string } | { ref: string } | { definition: string; digest: string; values?: Record<string, FlexValue> };

/** A loaded definition document. */
export class Document {
  private constructor();
  readonly form: 'source' | 'canonical';
  readonly canonical: string;
  describe(): Description;
  /** Values a definition rejects come back as diagnostics; throws an Error only when `values`
   * is not a JSON object. With `part`, only the values (no records, partition or shared
   * children) or only the geometry (no derived values, checks, `ui`, properties, ports or `ifc`), where an
   * instance whose meshes would pass the vertices of `limitOutput` has that diagnostic.
   * `maxBytes` applies with `part`: about the most bytes of JSON each list and map takes,
   * records and partition aside. */
  flex(values?: Record<string, FlexValue>, options?: Omit<FlexOptions, 'maxBytes'>): Flex;
  flex(values: Record<string, FlexValue>, options: FlexOptions & { part: 'values' }): FlexValues;
  flex(values: Record<string, FlexValue>, options: FlexOptions & { part: 'geometry' }): FlexGeometry;
  /** Checks that the generated children of an instance store the values its use sites give. `path` is
   * the instance's node, `nodes` the nodes of the file by path, and `values` the values the instance
   * resolves to, in stored form; the profile is the one it was baked with. Each value or slot key of a child that is missing, extra
   * or different is `childValue`, and so is its `ifcxparam::ref`, alone. A child that is not in `nodes` is not
   * checked. An instance that does not evaluate gives its own diagnostics. */
  checkChildren(path: string, nodes: Record<string, FileNode>, values?: Record<string, FlexValue>, options?: FlexOptions): { ok: boolean } & Report;
  /** The type node a writer writes from a row of the definition's tables, with `values` beside the row:
   * one for a type-scoped input goes over the row's cell, one for an instance-scoped input is an
   * occurrence's and in `values` only. A definition with a catalog table needs `catalog`, the
   * package that holds the row, as one of the documents given to `load`. Its rows are read once. So is the
   * candidate of a slot cell with `values`. A definition without a `manufacturer` or `uri` is refused as
   * `catalogField`, since its type nodes are invalid; `part: 'values'` gives the values alone, of such a
   * one too. */
  typeNode(row: string, values?: Record<string, FlexValue>, options?: TypeNodeOptions): TypeNodeResult;
  typeNode(row: string, values: Record<string, FlexValue>, options: TypeNodeOptions & { part: 'values' }): RowValues;
  /** Checks a data package by itself and for this definition, before anything pins it. Each error is at
   * its path in the package. */
  checkPackage(pkg: string | object, options?: { maxBytes?: number }): PackageResult;
  /** The source form as JSON text with every quantity in SI; undefined when an expression has no
   * text form. */
  source(): string | undefined;
  /** The number of flex cases the definition holds. */
  readonly caseCount: number;
  /** Runs flex case `index` and compares it bit for bit; undefined past the last. The
   * comparison is whole; `maxBytes` cuts each list and map returned. */
  runCase(index: number, options?: { maxBytes?: number }): CaseResult | undefined;
  free(): void;
}
