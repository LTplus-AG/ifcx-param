---
status: draft
date: 2026-12-04
decision-makers: Louis Trümpler
---

# Bit-identical scalars from one pinned math library, tolerant geometry

**Release:** v1.0.


## Context and Problem Statement

`sourceHash` and conformance need reproducible numbers. JavaScript `Math.sin` and its
relatives may differ between engines by spec ([07](../research/07-ecosystem-runtime.md)).
Leaving the choice of elementary functions to each implementer would make every one of them
find or prove a suitable library.

## Considered Options

* float64 with one pinned reference math library that every implementation runs; scalars bit-exact,
  geometry within tolerance
* Correctly rounded elementary functions from any conforming library
* ULP-bounded platform libm throughout

For the pinned library, the M0 experiment compared three candidates
([09](../research/09-maths-library-experiment.md)):

* pxfm 0.1.30, a pure-Rust crate with near correct rounding
* a hand port of fdlibm
* `libm` 0.2.16, the crate already in ifc-lite's lock

## Decision Outcome

Chosen option: "one pinned reference math library, bit-identical scalars, tolerant geometry".

* Expressions use IEEE 754 binary64, round-to-nearest-even, and the evaluation order of the
  AST. Each node rounds to binary64: no FMA contraction, no `relaxed-simd`, no x87
  extended precision.
* **Reference math library.** The standard specifies one algorithm for `sin`, `cos`, `tan`
  and `atan2`, with test vectors. `sqrt` is the IEEE operation. Every evaluator runs that
  algorithm; none may call platform trig. Until a prose transcription exists, the port in
  `rust/param/src/math` at a pinned commit is the definition: conformance is bit identity with
  it, and its vectors are a necessary, not sufficient, test set
  ([Types and numerics](../../spec/types-numerics.md#elementary-functions), Annex C item 13).
  Once the prose exists, the Rust source and a small wasm module are a reference implementation
  of that text, not the norm.
* **The algorithm is fdlibm** (Sun's freely distributable libm), as ported to Rust in `libm`
  0.2.16: argument reduction followed by fixed polynomials, using only binary64 `+ - * /`,
  comparisons and integer and bit operations in a fixed order, with no FMA and no CPU-dependent
  branch. The reference implementation is an in-tree port in `rust/param` (PR m0d); `libm`
  `=0.2.16` is kept as a test oracle only, since its maintainers may change algorithms in a
  minor release. Decided on 2026-12-05 by the M0 experiment
  ([09](../research/09-maths-library-experiment.md)).
* `round` ties to even. NaN never occurs: non-finite is an error. One conformance case per
  tie and per signed-zero input.
* **Records.** Conformance would require bit-identical canonical records
  ([0013](0013-conformance-and-second-implementation.md)). Shared trig alone does not fix
  conversions, accumulation or record encoding; the record encoding and its vectors are in
  [Hashes and records](../../spec/hashes-records.md).
* **Meshes.** Curves tessellate under the [segment-count rule](../../spec/ops.md#tessellation),
  and the [mesh rules](../../spec/ops.md#meshes) fix the mesh of every record but a boolean's;
  boolean meshes are kernel-specific. Meshes are compared by volume, area, bounding box and
  Hausdorff distance within a tolerance the verifier chooses. The meaning of the stored
  `tolerance` is open, and so is whether the meshes the rules fix become conformance values
  ([Annex C](../spec-sketch.md#annex-c-open-items)); until then a `Body` `outputDigest` verifies
  the stored mesh and is not a cross-implementation conformance value.
  Amended 2026-12-07 (maintainer): the stored `tolerance` is dropped from v1.0 (Annex C item 20),
  and meshes the rules fix, for representations without a boolean, are conformance values
  (item 96, [0013](0013-conformance-and-second-implementation.md)); boolean meshes are not.
  Amended 2026-12-22 (provisional, the maintainer has yet to rule): a circle has 32 points and no
  longer 16 (Annex C item 14, [below](#sides-of-a-circle)).
* **Three claims, kept apart** ([hashes](../../spec/hashes-records.md)): byte consistency
  (digests match payloads), input match (stamps match current inputs) and local output
  comparison (this reader re-evaluated and matched within its own tolerance). The third is
  never stored. No hash says how geometry was made, who made it, that it is current or that
  it may be reused.
* **Booleans.** From v1.1, voids are proposed to overshoot the host by at least 1 mm per face that
  would otherwise be coplanar with a host face, checked against the host's declared thickness. The
  rule and its consequence are not yet in the sketch's
  [Hosts and cutting](../spec-sketch.md#hosts-and-cutting).
  Amended 2026-12-07 (maintainer): the 1 mm rule is adopted from v1.1 as a load-time lint plus an
  evaluation error (Annex C item 62), specified in M2.
* **Degraded booleans.** Decided on 2026-12-07: a boolean known to be degraded never gives a silent
  result ([Geometry calls](../../spec/ops.md#geometry-calls)). One case ifc-lite does not detect is
  under **Union entry**.
  * A work-budget trip leaves the instance pending: the result is not baked, the stored geometry
    stays under the stale rules, and the instance is evaluated again later.
  * Any other known degradation, and an empty result caused by a kernel failure, is an evaluation
    error with a diagnostic (`kernelBoolean`).
  * An empty result with no failure is valid, such as the union of two empty operands.
  * An informational audit note a kernel records on a result it keeps is not a failure.
* **Union entry.** The ifc-lite adapter uses `kernel::mesh_bridge::union` as the one union entry
  for both `difference` and `union`. It returns a bare mesh with no failure channel, so its only
  signals are that mesh and `budget::tripped()`. Without a trip, an empty mesh when either operand
  encloses volume after the kernel's snap is a kernel failure, since that union cannot be empty;
  operands the snap flattens are untested. A non-conforming arrangement is not detected: `union`
  discards the bit `union_with_conformity` returns.
* **Evidence.** [ifc-lite#13003](https://github.com/LTplus-AG/ifc-lite/pull/13003)
  (`rust/geometry/tests/wasm32_op_parity/REPORT.md`) ran `extrude_profile`, `subtract_operand`,
  `clip_mesh`, both union entries and a revolve: on the report's fixed cases, all six match aarch64
  native bit for bit on wasm32-wasip1 and wasm32-unknown-unknown. x86_64 Linux matched in
  [that PR's CI](https://github.com/LTplus-AG/ifc-lite/actions/runs/47758557157/job/146428983681);
  the log does not name the CPU. On a budget trip:
  * `mesh_bridge::union` returns an empty mesh with `tripped()` true. Two empty operands also give
    an empty mesh, with `tripped()` false.
  * `ClippingProcessor::union_mesh` returns `Ok` with a plain merge that keeps the overlap and
    records only `KernelOutputInvalid`, which does not name the budget. It was not chosen.
  * `subtract_operand` returns `Rejected(BudgetTripped)` and records `OperandTooLarge`.

  Both `subtract_operand` and `union_mesh` also record an informational open-topology `KernelError`
  on results they keep.

### Sides of a circle

Amended 2026-12-22 (provisional, the maintainer has yet to rule; Annex C item 14). A circle had 16 points
and a full `revolve` 32 segments. A revolved tube around an extruded pipe of the same radius then shows
gaps of up to 0.02 r, and two reference definitions were written without seeing it. The counts are now
equal. The choice was between 32 for the circle and 16 for the `revolve`:

| | Before | Circle 32 (chosen) | `revolve` 16 |
|---|---|---|---|
| Middle of a side inside the true circle, circle | 1.9 % of r | 0.5 % | 1.9 % |
| The same, full `revolve` | 0.5 % | 0.5 % | 1.9 % |
| At a diameter of 219, 750 and 1250 mm, circle | 2.1, 7.2, 12 mm | 0.5, 1.8, 3.0 mm | 2.1, 7.2, 12 mm |
| Points and triangles of an extruded circle | 34, 64 | 66, 128 | 34, 64 |
| Those of an elbow of 90 deg | 288, 576 | 576, 1152 | 160, 320 |

* Two parts of one radius have to fit, whichever ops draw them. With equal counts their corners are
  the same numbers around the same axis, from the same direction and with the same radius in binary64, since
  both rules take the sine and cosine of the same numbers. From another direction, or with a radius that
  another sum gives, they differ by a rounding, which the baked mesh almost always rounds away.
* The mesh lies inside the true circle, so a clash check misses a contact within that distance and a bore is
  drawn too small by it. The chosen counts cut it to a quarter for pipes and bores.
* The cost is about twice the points for a round `extrude`. An instance holds 15,151 extruded circles
  within `limitOutput`, before 29,411. A boolean with round operands gets twice their triangles; what
  that costs a kernel has not been measured.
* A count that depends on the size would save points on small parts, and two parts of nearly one radius
  could then differ in their sides. The rule keeps to the op and its angle.

### Consequences

* Scalar and record conformance cases can compare exact bits once the vectors exist.
* An implementer adopts the reference code or implements the text, instead of proving a
  library.
* A defect in the specified algorithm is a defect in the standard until a new language
  version fixes it.
* Exact angles such as `sin(180 deg) == 0` are not promised.
* A pending boolean may stay pending: ifc-lite's budget counts work, not time, so the same operands
  trip again under the same kernel and cap.
* fdlibm is not correctly rounded: the experiment saw up to 0.75 ulp for `sin`, `cos` and
  `tan` and 1.2 ulp for `atan2`. These are maxima over the inputs tested, not proven bounds.
* pxfm was rejected: its FMA and non-FMA builds round three `tan` inputs differently, so
  neither build can be the norm. Correct rounding was not pursued: it needs error bounds,
  rounding tests, a fallback path and large tables, and is hard to state in prose.
* The experiment ran on Apple Silicon (aarch64 native, x86_64 under Rosetta 2, wasm32 in V8 and
  wasmtime). Since m0d, CI runs the vectors on Linux x86_64, Windows x86_64, macOS aarch64 and
  wasm32 (wasmtime). x86 with x87 only and JavaScript engines other than V8 stay open.
