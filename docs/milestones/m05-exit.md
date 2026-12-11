# M0.5 exit record

The [M0.5 exit criteria](../implementation.md#milestones) as checked on 2026-12-11, with this
repository at `7b73703`. Trackers: [#25](https://github.com/LTplus-AG/ifcx-param/issues/25) and
[ifc-lite#13035](https://github.com/LTplus-AG/ifc-lite/issues/13035).

The slice works end to end; the Linux A/A runs and the targets are [open](#open).

| Criterion | Status | Evidence |
|---|---|---|
| Every PR passes its gates | Met, with gaps | All [merged](#m05-pull-requests). #30 (`--admin`), #29, #32 and #33 (ruleset bypass) merged without the required Claude review check, which could not run (maintainer decision of 2026-12-07); #32 has no correctness review, #35 had stand-in reviews. Of the [PR list](../implementation.md#m05-pull-requests) gates: a has no probe numbers and e only macOS ones ([below](#ifcx-load-probe)); the probe A/A needs the Linux bench host ([open](#open)); e's screenshot was taken locally and is not attached to [ifc-lite#13285](https://github.com/LTplus-AG/ifc-lite/pull/13285) or #13035. |
| A value edit re-evaluates in the ifc-lite viewer | Met | [Automated run](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7612500416) on ifc-lite main `f15d032ac9`, a Playwright spec in Chrome on WebGPU: opening `param-slice.ifcx` and adding the layer `param-slice-lever-length.ifcx` takes the handle's lever extent from 0.146 m to 0.226 m. The evaluator worker and the `ifcx-param` wasm load only on the layer commit, not on the base open. |
| Determinism pins on x86_64, arm64 and wasm32: records from b0 | Met | `record_determinism_pins` in [`tests/definition.rs`](../../rust/param/tests/definition.rs) and the bake pins in [`tests/bake.rs`](../../rust/param/tests/bake.rs) pass on main in [CI run 48738645159](https://github.com/LTplus-AG/ifcx-param/actions/runs/48738645159): x86_64 Linux and wasm32-wasip1 under wasmtime in the ubuntu job, aarch64 in the macos job (image `macos-26-arm64`). wasm32-unknown-unknown is built here, not tested, so the record pins ran on wasip1 only. |
| Determinism pins: geometry from b0-i | Met on PR heads | Pins in ifc-lite [`rust/ifcx-kernel/tests/slice/mod.rs`](https://github.com/LTplus-AG/ifc-lite/blob/99cbab139d5bcc14c9f38fdce63bc53b25e6295f/rust/ifcx-kernel/tests/slice/mod.rs), run by `tests/kernel.rs`. x86_64: the [merge queue Rust tests](https://github.com/LTplus-AG/ifc-lite/actions/runs/48059241593/job/147452929066) of the batch that landed #13073. arm64 natively on `ubuntu-24.04-arm`, wasm32-unknown-unknown in Node: [`determinism.yml`](https://github.com/LTplus-AG/ifc-lite/actions/runs/47996622255) dispatched on #13073's head, 6 of 6 tests on each, and [again](https://github.com/LTplus-AG/ifc-lite/actions/runs/48518547114) on #13183 at `f5468369d6`, before its last commits. arm64 and wasm32 have not run on main since b0-i landed, though geometry changes have merged since. |
| IFCX load probe numbers, before and after the change | Partial | a has none; e has macOS numbers only ([below](#ifcx-load-probe)). |
| A Linux commit-cost run with an A/A; targets set from them | Open | [Open](#open). |

## M0.5 pull requests

| # | PR | Merge commit |
|---|---|---|
| b0 | Slice evaluator, [#26](https://github.com/LTplus-AG/ifcx-param/pull/26), [#27](https://github.com/LTplus-AG/ifcx-param/pull/27), [#29](https://github.com/LTplus-AG/ifcx-param/pull/29), [#30](https://github.com/LTplus-AG/ifcx-param/pull/30); release 0.2.0 [#32](https://github.com/LTplus-AG/ifcx-param/pull/32) | `d8e144d`, `f7dfd5d`, `64e0214`, `e895809`; `f18bc68` |
| 0.2.1 | `kernel::spec_mesh`, [#33](https://github.com/LTplus-AG/ifcx-param/pull/33) | `010d9ff` |
| plan | Viewer demo before 0.3.0, [#35](https://github.com/LTplus-AG/ifcx-param/pull/35) | `0d89350` |
| h | [ADR 0022](../adr/implementation/0022-python-exposure.md), [#36](https://github.com/LTplus-AG/ifcx-param/pull/36) | `7b73703` |
| f | IFCX load probe, [ifc-lite#12758](https://github.com/LTplus-AG/ifc-lite/pull/12758) | `cffa9af64e` |
| a | Shared async finalize, [ifc-lite#12773](https://github.com/LTplus-AG/ifc-lite/pull/12773) | `94d48617f9` |
| b0-i | Adapter crate, [ifc-lite#13073](https://github.com/LTplus-AG/ifc-lite/pull/13073) | `99cbab139d` |
| b | wasm export, [ifc-lite#13183](https://github.com/LTplus-AG/ifc-lite/pull/13183) | `34140348e8` |
| c | `Evaluator` seam, `inputsHash`, [ifc-lite#13188](https://github.com/LTplus-AG/ifc-lite/pull/13188) | `08ca21d119` |
| d | `param-runtime` worker, [ifc-lite#13219](https://github.com/LTplus-AG/ifc-lite/pull/13219) | `5d0dac3c6f` |
| e | Viewer evaluation, sample and layer, [ifc-lite#13285](https://github.com/LTplus-AG/ifc-lite/pull/13285) | `6a6efe780b` |

## IFCX load probe

Taken from the PR descriptions, not re-run for this record.

a ([ifc-lite#12773](https://github.com/LTplus-AG/ifc-lite/pull/12773)) has none. e
([ifc-lite#13285](https://github.com/LTplus-AG/ifc-lite/pull/13285)) measured cold open and overlay
commit with f's readiness rule through `scripts/perf/ifcx-commit-cost.mjs`, not f's probe lanes.
Base was #13219's head, run interleaved on an M5 Pro, macOS. Medians in ms, two runs each:

| Fixture | Cold base | Cold branch | Commit base | Commit branch |
|---|---|---|---|---|
| Tekla House | 4255 / 4266 | 4192 / 4079 | 3323 / 3282 | 3492 / 3201 |
| IFC Hero | 702 / 694 | 681 / 657 | 387 / 396 | 395 / 377 |

Neither fixture has parametric content, so the evaluator never starts. The runs show no change
beyond their own spread; without the Linux A/A that is unproven.

## Open

Waiting for the maintainer:

- On the Linux bench host, the A/A runs for the IFCX load probe ([ifc-lite#12758](https://github.com/LTplus-AG/ifc-lite/pull/12758))
  and the overlay commit cost ([ifc-lite#13030](https://github.com/LTplus-AG/ifc-lite/pull/13030), [carried from M0](m0-exit.md#commit-cost-provisional)).
- The targets set from them. Until then the [Performance](../implementation.md#performance) targets
  stay "set after M0.5".
- Demo video: an automated run is posted; the recording upload is pending with the maintainer.

## Deferred

Among the deferrals in [ifc-lite#13035](https://github.com/LTplus-AG/ifc-lite/issues/13035):

- Textured appearance is dropped on evaluated meshes, and a new non-envelope part with no stored
  edge renders in the default grey, not its material colour ([comment](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7600469987)).
- Collab rooms parse without evaluation, so a room holds the file's stored bakes; parametric collab
  is M1c ([comment](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7606141364)).
- The wasm32 leg of the geometry pins has no guard against running zero tests
  ([comment](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7507513519)).
