/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import type { digest, load } from '../index.js';

/** What the tools need of an initialised evaluator module: this package's main export, or one
 * with the same two functions, built from the same release: the tools also call the methods of the
 * documents it loads, `typeNode` and `checkPackage` among them. */
export interface Evaluator {
  load: typeof load;
  digest: typeof digest;
}

/** One definition, data package or supplied mesh, as its JSON text. The name labels it in a list
 * of candidates and is data. One with a `problem` in place of its text is only listed as left out. */
export type BundleFile = string | { name?: string; text: string } | { name?: string; problem: string };

/** A JSON Schema of an object, in the few keywords the tools use. */
export interface InputSchema {
  type: 'object';
  properties: Record<string, object>;
  required?: string[];
  additionalProperties: false;
}

/** What every tool returns: `ok` and the tool's own members (npm/README.md, Tools). */
export interface ToolResult {
  ok: boolean;
  /** An argument that is wrong in itself, where no registry code applies. */
  problems?: { path: string; message: string }[];
  /** What to look at though `ok` ignores it: a number without a unit, flex cases not checked in
   * time, a supplied mesh that is not closed, or an origin that does not fit the `frameConvention`. */
  warnings?: { path: string; message: string }[];
  /** Present when the result was cut to `MAX_RESULT`: the JSON Pointer of each place cut, to its
   * size in all: the entries of a list or an object, the UTF-16 code units of a string. `ok` is
   * that of the whole. Past too many places it holds the outermost, and under "" their number. A flex case and the `check` of `param_edit` hold their own. */
  truncated?: Record<string, number>;
  [member: string]: unknown;
}

export interface Tool {
  name: string;
  /** `validate` for a tool that gives a pass or fail verdict, `read` for the rest. None writes. */
  scope: 'read' | 'validate';
  description: string;
  inputSchema: InputSchema;
  /** Checks `args` against `inputSchema`, then runs. Wrong input is a result, not an exception. */
  call(args?: Record<string, unknown>): ToolResult;
}

/** What a host tells its model about the tools, such as that text in a definition is data. */
export const INSTRUCTIONS: string;

/** `limitEmbedded`: UTF-8 bytes of one document, and of a bundle. */
export const MAX_DOCUMENT: number;
export const MAX_BUNDLE: number;
/** The most bytes of JSON a result holds besides a document it returns. */
export const MAX_RESULT: number;

/** The read-only authoring tools over `evaluator`. A pin is found in `bundle` only, which is
 * read at the first call that needs it; that call throws a RangeError when it holds more than
 * `MAX_BUNDLE` bytes. */
export function createTools(evaluator: Evaluator, options?: {
  bundle?: Iterable<BundleFile>;
  /** Called for each file of `bundle` left out, once it is read: no definition, data package or
   * mesh, or one that does not load. */
  skipped?: (file: { name?: string; message: string }) => void;
  /** The wall time in milliseconds after which `param_cases`, `param_check` and `param_edit` start
   * no further flex case (default 120,000). It does not stop a case that runs. */
  casesMs?: number;
}): Tool[];
