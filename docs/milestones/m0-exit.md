# M0 exit record

The [M0 exit criteria](../implementation.md#milestones) as run on 2026-12-07, with this repository
at `386cfaa`. Tracker: [#3](https://github.com/LTplus-AG/ifcx-param/issues/3).

All eight have evidence. The commit cost is provisional, and the wasm32 report and commit cost are
in ifc-lite PRs that [had not merged](#not-merged-when-written).

| Criterion | Status | Evidence |
|---|---|---|
| ISO 16757 comparison reported | Met, partial | [Research note 10](../research/10-iso-16757-comparison.md) ([#10](https://github.com/LTplus-AG/ifcx-param/pull/10)), from public previews only. The ISO 16757-5 silencer example was not attempted; the maintainer dropped that half. |
| Math library chosen and recorded, licence checked | Met | A hand port of fdlibm: [ADR 0004](../adr/0004-numeric-determinism.md) ([#2](https://github.com/LTplus-AG/ifcx-param/pull/2), [#5](https://github.com/LTplus-AG/ifcx-param/pull/5)), notices in [NOTICE.md](../../rust/param/src/math/NOTICE.md). The crate is `MPL-2.0 AND MIT`. |
| Crate on crates.io with an API snapshot | Met | [`ifcx-param` 0.1.0](https://crates.io/crates/ifcx-param/0.1.0), published 2026-12-06. [`public-api.txt`](../../rust/param/public-api.txt) matches `cargo public-api` 0.51.0 and `ci.yml` diffs it. 0.1.0 predates the evaluator and the last limits; they ship in 0.2.0. |
| Rust passes the expression, unit, error and expression-limit suite | Met | Evaluator [#21](https://github.com/LTplus-AG/ifcx-param/pull/21), limits [#23](https://github.com/LTplus-AG/ifcx-param/pull/23). [Counts below](#conformance-counts), no failure. |
| Grammar round-trips every v1.0 example | Met | `node tools/check-lowering.mjs ../../spec/vectors/lowering.json .` in `docs/examples` (Node 22): 223 vectors, 18 documents, 1052 round trips, 0 failures. The Rust test `examples_round_trip` also passes. |
| wasm32 report says which ops the API serves; uncovered ops move to the release that needs them | Met | [Report](https://github.com/LTplus-AG/ifc-lite/blob/7ef3e8fe9049f4852ec9e44fc2adecb46102a71e/rust/geometry/tests/wasm32_op_parity/REPORT.md) ([ifc-lite#13003](https://github.com/LTplus-AG/ifc-lite/pull/13003)): `extrude_profile`, `subtract_operand`, `clip_mesh`, both union entries and the production revolve are bit-identical between aarch64 native, wasm32-wasip1 and wasm32-unknown-unknown on its fixed cases. x86_64 Linux matched in [CI](https://github.com/LTplus-AG/ifc-lite/actions/runs/47758557157/job/146428983681); the log does not name the CPU. None is exported through `rust/wasm-bindings`. `subtract_mesh`, needed for M2 openings, has no parity case. |
| Degraded-boolean policy decided | Met | [ADR 0004](../adr/0004-numeric-determinism.md#decision-outcome) ([#22](https://github.com/LTplus-AG/ifcx-param/pull/22)). |
| Commit cost recorded | Provisional | [ifc-lite#13030](https://github.com/LTplus-AG/ifc-lite/pull/13030), [below](#commit-cost-provisional). |

## Conformance counts

`cargo test --test conformance -- --nocapture` in `rust/param`, toolchain `nightly-2025-11-15`,
aarch64 macOS. These are the files that hold the suite:

```text
builtins.json    run 101, pass 101, fail 0, not yet 0
limits.json      run 23, pass 23, fail 0, not yet 16 (16 needs document loading)
lowering.json    run 223, pass 223, fail 0, not yet 0
numerics.json    run 170, pass 170, fail 0, not yet 0
```

The 16 cases not yet decided in `limits.json` are document cases, not expression cases. The other
vector files belong to later scope.

## Commit cost (provisional)

One `addIfcxOverlays` commit on a loaded IFCX stack, ifc-lite product code at
`7ca2cba0dc2b3205647f0c8e55bf224bf01642d0`. Numbers are taken from the description of ifc-lite#13030
(head `89b14398abea76f529e98243539c912b4f8090dc`), not re-run for this record.

| Fixture | Cold open, median (n=5) | Commit, median (min to max, n=25) |
|---|---|---|
| Tekla House | 3761 ms | 3356 ms (2841 to 3890) |
| IFC Hero | 636 ms | 382 ms (327 to 537) |

Measured on macOS, 15 cores, with a 1-minute load average of 8.5 to 17. Each commit changes one
`FireRating` string on one wall: no geometry moves and no evaluator runs.

Open into M0.5, all waiting for the Linux bench host:

- A commit-cost run with an A/A, moved by the maintainer to M0.5 target setting. The script first
  needs the host's Xvfb launch flags. No M0.5 PR is assigned to it yet.
- The IFCX load probe's A/A, not run in
  [ifc-lite#12758](https://github.com/LTplus-AG/ifc-lite/pull/12758). For the same reason
  [ifc-lite#12773](https://github.com/LTplus-AG/ifc-lite/pull/12773) merged without before and after
  probe numbers.

## Other M0 work

- Baked paths: a TypeScript test shows two payloads at one body key get different paths
  ([ifc-lite#13002](https://github.com/LTplus-AG/ifc-lite/pull/13002), merged; 3 of 3 pass). ifc-lite
  has no production path derivation yet, so the test states the rule itself.
- ifc-lite cleanup (W1.16): [ifc-lite#12963](https://github.com/LTplus-AG/ifc-lite/pull/12963).
- A 45 s M0 demo reel was recorded. It is not published and was not checked for this record.

## Not merged when written

ifc-lite [#13003](https://github.com/LTplus-AG/ifc-lite/pull/13003) and
[#12963](https://github.com/LTplus-AG/ifc-lite/pull/12963) were in the merge queue;
[#13030](https://github.com/LTplus-AG/ifc-lite/pull/13030) was open and not queued. Their work
packages are done only once merged ([how work is done](../delivery-plan.md#how-work-is-done)).
