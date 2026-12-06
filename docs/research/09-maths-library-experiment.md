# Reference maths library experiment

M0 deliverable 1. The decision it led to is recorded in
[ADR 0004](../adr/0004-numeric-determinism.md).

Research date: 2026-12-05. PR m0d adds the corpus generator (`rust/param/tests/math/corpus.rs`)
and draws the conformance vectors from it; the comparison harness is not published. The generator
leaves out the 5,260 `sqrt` control cases, which the experiment drew last, so it yields 123,239 of
the 128,499 cases.

## Question

Which `sin`, `cos`, `tan` and `atan2` give bit-identical binary64 results on x86_64, aarch64 and
wasm32? `sqrt` is the IEEE operation and was included as a control.

## Candidates

- (a) pxfm 0.1.30, a pure-Rust crate with near correct rounding.
- (b) A hand port of fdlibm, about 1.5k lines.
- (c) `libm` 0.2.16, the crate already in ifc-lite's lock.

## What ran

Apple Silicon Mac, rustc nightly-2025-11-15.

- aarch64-apple-darwin native: release, release with `-C target-cpu=native`, and debug.
- x86_64-apple-darwin under Rosetta 2: baseline, and `-C target-cpu=haswell` (181 `vfmadd`
  instructions in the binary; Rosetta runs them but reports no FMA through CPUID).
- wasm32-unknown-unknown: full dumps and stress runs in Node 22.14 (V8), corpus digests in
  wasmtime 47.0.3.

Inputs come from a fixed seed (SplitMix64) using integer operations, `from_bits` and IEEE basic
operations.

- Corpus: 128,499 cases with full dumps. Edge values (±0, subnormals, the smallest normal, the
  fdlibm thresholds, 2^20·π/2, the largest finite value, ±inf, NaNs, and ±2 ulp around each),
  k·π/2 ±2 ulp for k up to 2000 and at 2^20 to 2^1000 and 10^6 to 10^15, and uniform and
  random-bit draws. The corpus meant to include the hard reduction case 6381956970095103·2^797
  but used the bits of 8347490384243823·2^457, an ordinary input; the hard case was not run. PR
  m0d adds it to the vectors, where the port matches `libm` 0.2.16. For `atan2`: 169 special pairs,
  quadrant diagonals and axes with signed zeros, and ratios from 2^-70 to 2^70.
- Stress: 20 million inputs per function and mode (uniform in [-10, 10], random bits, k·π/2
  ±8 ulp, |x| < 2^-20, near `cos` midpoints below 1), folded into digests: 400 million
  evaluations per candidate per target.
- Reference values: mpmath 1.4.1 with gmpy2 at 173 bits plus the exponent; C Annex F values for
  zero, infinite and NaN inputs.

## Results

| | (a) pxfm 0.1.30 | (b) fdlibm hand port | (c) libm 0.2.16 |
|---|---|---|---|
| Corpus mismatches against aarch64, all builds and wasm runtimes | 0 | 0 | 0 |
| Stress mismatches against aarch64 (400M per target) | **3 `tan`** on x86_64 baseline and wasm32 | 0 | 0 |
| Results change with FMA or `target-cpu` | **yes** | no | no |
| Largest error over the corpus, ulp: sin / cos / tan / atan2 | 0.5 / 0.500001 / 0.5 / 0.5 | 0.747 / 0.743 / 0.729 / 1.196 | as (b), bit-identical |
| Not correctly rounded (corpus) | 4 `cos` | 382 / 374 / 428 / 1,530 | as (b) |
| Licence | BSD-3-Clause or Apache-2.0 | MIT (`libm`) plus the Sun fdlibm notice | MIT |
| Dependencies | none; 103k lines, about 8k for these four | none; 1.5k lines | none |
| Builds `no_std` | no | yes (thumbv7em) | yes |
| wasm size, four functions | 58.9 KB | 15.7 KB | 9.2 KB |

`sqrt` had no mismatches and was correctly rounded for every candidate.

pxfm's FMA and non-FMA builds round these `tan` inputs differently. Each pair sits within
0.000005 ulp of a rounding midpoint, and in each pair one build misrounds, so neither build can
be the norm:

| x | FMA | error (ulp) | no FMA | error (ulp) |
|---|---|---|---|---|
| -1.5630602563807567 | c06028626d92d75c | 0.500002 | c06028626d92d75b | 0.499998 |
| 7.852330426219318 | 4082ecef1ffe7fa5 | 0.499999 | 4082ecef1ffe7fa6 | 0.500001 |
| -1.5609025603444557 | c059448228cbd041 | 0.500005 | c059448228cbd042 | 0.499995 |

Other pxfm findings:

- FMA, not the architecture, decides the bits: aarch64 and x86_64 with FMA agree, x86_64
  baseline and wasm32 agree, and the two groups differ.
- `cos` misrounds x = ±1.0536712127723505e-08 (it returns 3fefffffffffffff; the correct value
  is 1.0), and 42 of 200k inputs near `cos` midpoints below 1 (`libm`: 3).
- `atan2` picks its code path from CPUID at run time on x86.
- pxfm with FMA compiled out matches stock pxfm on wasm32 over the whole corpus and all stress
  inputs, on aarch64 and x86_64. That build is bit-stable but not correctly rounded (it misrounds the
  second `tan` input above); it is the fallback if near-correct rounding is ever required, at the
  cost of a fork.

The worst case for (b) and (c) is atan2(-1.9071163966358746, -0.67172850311559), 1.196 ulp.

For comparison: macOS `libm` differs between aarch64 and x86_64 on 6,186 corpus cases, and V8's
`Math` functions differ from fdlibm on 51 to 161 cases per function.

## Why (b)

1. Agreement follows from IEEE 754, not only from tests: the port uses binary64 `+ - * /`,
   comparisons and integer and bit operations in a fixed order, with no FMA and no
   CPU-dependent branch, and Rust never contracts `a * b + c`.
2. It can be specified in prose in a few pages: argument reduction and fixed polynomials. A
   correctly rounded algorithm needs error bounds, rounding tests, a fallback and large tables.
3. It builds `no_std`, has no dependencies and is 15.7 KB as wasm.
4. It is bit-identical to `libm` 0.2.16, which stays a test oracle, not the norm, because its
   maintainers may change algorithms in a minor release.

The cost is accuracy: up to 0.75 ulp for `sin`, `cos` and `tan`, and 1.2 ulp for `atan2`. ADR
0004 does not promise exact angles.

## Not run

- x86_64 on real Intel or AMD hardware (Rosetta 2 only).
- Linux, Windows, i686 with x87.
- wasm32-wasip1 (a toolchain component conflict); wasm ran as wasm32-unknown-unknown.
- JavaScript engines other than V8.
- The `param-ts` path itself: Node loaded the wasm module directly.
- MPFR through `rug`, and the CORE-MATH C sources.
- Proven error bounds: the ulp figures are maxima over the inputs tested.

## Open for m0d

- A third-party notice for the Sun and `libm` licences.
- Keep or trim the 690-entry 2/π table.
- Conformance vectors drawn from the corpus.

Planned beyond the experiment, not a result of it: m0d runs the vectors in CI on Linux x86_64
and Windows, the targets this experiment did not cover.
