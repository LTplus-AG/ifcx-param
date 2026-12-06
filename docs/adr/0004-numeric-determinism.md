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
* **Three claims, kept apart** ([hashes](../../spec/hashes-records.md)): byte consistency
  (digests match payloads), input match (stamps match current inputs) and local output
  comparison (this reader re-evaluated and matched within its own tolerance). The third is
  never stored. No hash says how geometry was made, who made it, that it is current or that
  it may be reused.
* **Booleans.** From v1.1, voids are proposed to overshoot the host by at least 1 mm per face that
  would otherwise be coplanar with a host face, checked against the host's declared thickness. The
  rule and its consequence are not yet in the sketch's
  [Hosts and cutting](../spec-sketch.md#hosts-and-cutting). A boolean failure is
  an evaluation error with a diagnostic. Whether the kernel's degraded fallbacks count as failure
  will be settled in M0 by the wasm32 determinism check of the public geometry API
  ([0005](0005-geometry-ops-emit-procedural-tier.md)).

### Consequences

* Scalar and record conformance cases can compare exact bits once the vectors exist.
* An implementer adopts the reference code or implements the text, instead of proving a
  library.
* A defect in the specified algorithm is a defect in the standard until a new language
  version fixes it.
* Exact angles such as `sin(180 deg) == 0` are not promised.
* fdlibm is not correctly rounded: the experiment saw up to 0.75 ulp for `sin`, `cos` and
  `tan` and 1.2 ulp for `atan2`. These are maxima over the inputs tested, not proven bounds.
* pxfm was rejected: its FMA and non-FMA builds round three `tan` inputs differently, so
  neither build can be the norm. Correct rounding was not pursued: it needs error bounds,
  rounding tests, a fallback path and large tables, and is hard to state in prose.
* The experiment ran on Apple Silicon (aarch64 native, x86_64 under Rosetta 2, wasm32 in V8 and
  wasmtime). Since m0d, CI runs the vectors on Linux x86_64, Windows x86_64, macOS aarch64 and
  wasm32 (wasmtime). x86 with x87 only and JavaScript engines other than V8 stay open.
