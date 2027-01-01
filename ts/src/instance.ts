// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// One instance from its resolution to its outcome (docs/spec-sketch.md, Steps 4 to 7).

import { Bake, type Baked } from "./bake.ts";
import { Evaluation, Failure, FileMeter, type Diagnostic, type Evaluated } from "./evaluate.ts";
import { Pending, type Mesh } from "./geometry.ts";
import type { Library } from "./load.ts";
import type { Resolution } from "./resolve.ts";

export type InstanceOutcome =
  | { status: "current"; evaluated: Evaluated; baked: Baked; vertices: number }
  | { status: "failed"; diagnostic: Diagnostic; checks: Map<string, "pass" | "fail"> }
  | { status: "notEvaluable"; diagnostics: Diagnostic[] }
  /** Nothing is baked: a watchdog tripped, or a boolean needs the kernel this evaluator lacks. */
  | { status: "pending"; reason: string; evaluated: Evaluated | undefined };

export interface Options {
  /** The identifiers of the project's bake profile. */
  profile: readonly string[];
  meshes?: ReadonlyMap<string, Mesh>;
  file?: FileMeter;
}

/** Evaluates a resolved instance and bakes it. Throws only `FileStop`, when a per-file limit ends the file. */
export function evaluateInstance(library: Library, resolution: Resolution, options: Options): InstanceOutcome {
  const file = options.file ?? new FileMeter();
  file.charge("instances", 1);
  if ("outside" in resolution) return { status: "notEvaluable", diagnostics: [] };
  if ("diagnostics" in resolution) return { status: "notEvaluable", diagnostics: resolution.diagnostics };
  const run = new Evaluation(library, file, options.profile, options.meshes ?? new Map());
  let evaluated: Evaluated | undefined;
  try {
    const { instance, graph } = resolution;
    if (graph.over) throw new Failure({ kind: "evaluation", code: graph.over });
    run.charge(instance, graph);
    evaluated = run.run(instance);
    const bake = new Bake(run);
    const baked = bake.body(evaluated.body);
    return { status: "current", evaluated, baked, vertices: bake.total };
  } catch (error) {
    if (error instanceof Pending) return { status: "pending", reason: error.message, evaluated };
    if (!(error instanceof Failure)) throw error;
    const { diagnostic } = error;
    if (diagnostic.kind === "load") return { status: "notEvaluable", diagnostics: [diagnostic] };
    return { status: "failed", diagnostic, checks: run.checks };
  }
}
