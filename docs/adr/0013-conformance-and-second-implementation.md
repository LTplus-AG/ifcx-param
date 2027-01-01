---
status: accepted
date: 2026-12-23
decision-makers: Louis Trümpler
---

# Conformance suite; Rust reference plus a second TypeScript evaluator

**Release:** v1.0. The suite grows one subset per release; second-evaluator parity over the
whole suite is planned for v1.3.


## Context and Problem Statement

GDL was declared open in 1999 but one closed interpreter remained the spec; JSONLogic
drifted because no shared suite existed ([02](../research/02-gdl-pythonparts.md),
[07](../research/07-ecosystem-runtime.md)). A second evaluator that covers only expressions
leaves geometry ops with one implementation.

## Considered Options

* Rust reference and a second TS evaluator covering evaluation down to records
* Rust reference and a second TS evaluator for expressions, units and tables only
* Rust reference and Python
* Reference only; recruit a third party

## Decision Outcome

Chosen option: "Rust and a second TS evaluator, down to records". The Rust
evaluator is the reference and is released as the crate `ifcx-param`. The TypeScript evaluator,
[`param-ts`](../../ts/README.md), is written from the spec and covers the whole
evaluation: expressions, units, tables, nested definitions, op graph, datums (v1.1) and
procedural records.

The Rust evaluator runs a pinned reference math library
([0004](0004-numeric-determinism.md)), and `param-ts` transcribes the same fdlibm algorithms. The norm is the
algorithm: the library is the reference implementation of its text, and stands in for that text
until it is written (Annex C item 13). It is not the thing under test here. Because the
same maintainer's tools wrote both, the second evaluator does not count as an external implementation: a formal submission
needs an external implementer to pass the catalog suite. Modules and milestone sequencing are in the
[implementation plan](../implementation.md#modules).

The suite is data: definitions, inputs, expected outputs and expected errors, organised by
release. It will be published standalone with the reference evaluator, so an external
implementer can run it without ifc-lite's build.

* **Pass criteria per role** (as in the [proposal](../proposal.md#conformance)): a reader
  loads every suite file, recomputes stamps and document digests, displays stored meshes and
  applies the baked-only port contract; a writer's files pass the reader checks with
  digests, paths, stamps, row expansion and catalog fields as specified; an evaluator
  produces bit-identical canonical records and the error codes of the
  [registry](../../spec/error-codes.md), located as
  [Evaluation order and diagnostics](../../spec/evaluation.md) says; an exporter meets
  the [export acceptance](0012-ifc4-export.md#export-acceptance) criterion.
* **Note 2027-01-01.** `param-ts` covers v1.0 but for a geometry kernel. Its author, an AI agent, did not read
  the Rust evaluator, but the same maintainer's tools wrote both, so it is not the different author this record
  asks for. It has its own transcription of fdlibm in place of the shared library, so the maths functions are
  under test too. It does not count as an external implementation either
  ([how independent it is](../../ts/README.md)).
* **Amended 2026-12-11.** A `revolve` evaluates every member, `material` included, before
  its O7 tests (`revolveAngle`, `revolveProfile`), so an expression error in a member is the
  error reported ([Evaluation order](../../spec/evaluation.md#canonical-order), Annex C item 91).
* **Mesh comparison is separate.** Boolean meshes are kernel-specific; the others follow the
  [mesh rules](../../spec/ops.md#meshes). Comparing volume, area,
  bounding box and Hausdorff distance within a tolerance is a local diagnostic; it decides
  no pass. From v1.1, voids overshoot the host
  ([0004](0004-numeric-determinism.md), Annex C item 62).
* **Amended 2026-12-07 (maintainer).** The previous point no longer holds for every mesh.
  Meshes made under the [mesh rules](../../spec/ops.md#meshes) for a representation without a
  boolean are conformance values, compared bit for bit like records (Annex C item 96). Boolean
  meshes stay kernel-specific and decide no pass; two kernels may disagree on whether a boolean
  fails (item 57). The record `tolerance` member is dropped from v1.0, since records compare
  exactly (item 20). From v1.1 a void overshoots its host by at least 1 mm per face that would
  otherwise be coplanar, as a load-time lint plus an evaluation error (item 62). See
  [Annex C](../spec-sketch.md#annex-c-open-items).
* Digests are not conformance. A matching `outputDigest` shows byte consistency: the stored
  payload is the one the record names, not that it is right. Comparing output means
  re-evaluating locally; that result is never stored
  ([Hashes and records](../../spec/hashes-records.md)).
* A boolean the kernel rejects is an evaluation error with a diagnostic; the stored body is
  kept.
* Exceeding a deterministic limit in the [resource limits](0017-resource-limits.md) is a
  validation, load or evaluation error as
  [Limits](../../spec/limits.md#rules) says, with a specified error code, and
  gets a case in the milestone that introduces the limited feature. A per-file limit is none of
  these: it leaves instances pending and is tested at file level only
  ([Limits](../../spec/limits.md#watchdogs-and-per-file-limits), [0017](0017-resource-limits.md)). An
  implementation watchdog (peak memory, kernel work, wall time) leaves
  the instance pending, or stops the evaluator when it is the per-file wall time, and is not
  conformance-tested.
* The runner in the npm package and the Python wheel runs the vector files of the spec. It does not run each table row,
  range boundary and published flex case of a definition.

By v1.0, the reference evaluator runs the catalog suite. No second mesh implementation is
required for v1.0.

### Consequences

* Spec ambiguities in geometry ops surface as record disagreements.
* The second evaluator is a large job and independence needs a second author.
* Mesh agreement rests on one kernel until a third party implements meshing.
