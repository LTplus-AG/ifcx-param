# M0.5 exit record

The [M0.5 exit criteria](../implementation.md#milestones) as checked on 2026-12-18, with this
repository at `1941a8c` and ifc-lite at `2b83102f4c0e`. Trackers:
[#25](https://github.com/LTplus-AG/ifcx-param/issues/25) and
[ifc-lite#13035](https://github.com/LTplus-AG/ifc-lite/issues/13035).

All M0.5 criteria are met: the slice works end to end, the Pop!_OS Linux A/A runs are recorded
[below](#linux-aa-baseline), the [Performance](../implementation.md#performance) targets are set
from them, and the demo video is posted.

| Criterion | Status | Evidence |
|---|---|---|
| Every PR passes its gates | Met | All [merged](#m05-pull-requests). In this repo, #29, #30, #32, #33 and #35 merged past the retired required Claude review check, which could not run (maintainer decision of 2026-12-07); stand-in correctness reviews covered all but #32, a version bump. On the ifc-lite side, the Pop!_OS Linux A/A calibration ([below](#linux-aa-baseline)) and the [demo video](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7699340364) close the remaining [PR list](../implementation.md#m05-pull-requests) gates. |
| A value edit re-evaluates in the ifc-lite viewer | Met | [Automated run](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7612500416) on ifc-lite main `f15d032ac9` (Chrome on WebGPU: opening `param-slice.ifcx` and adding `param-slice-lever-length.ifcx` takes the handle's lever extent from 0.146 m to 0.226 m; worker and `ifcx-param` wasm load lazily on layer commit) and [M0.5 demo video](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7699340364) uploaded by the maintainer on 2026-12-14. |
| Determinism pins on x86_64, arm64 and wasm32: records from b0 | Met | `record_determinism_pins` in [`tests/definition.rs`](../../rust/param/tests/definition.rs) and the bake pins in [`tests/bake.rs`](../../rust/param/tests/bake.rs) pass on main in [CI run 48738645159](https://github.com/LTplus-AG/ifcx-param/actions/runs/48738645159): x86_64 Linux and wasm32-wasip1 under wasmtime in the ubuntu job, aarch64 in the macos job (image `macos-26-arm64`). wasm32-unknown-unknown is built here, not tested, so the record pins ran on wasip1 only. |
| Determinism pins: geometry from b0-i | Met on PR heads | Pins in ifc-lite [`rust/ifcx-kernel/tests/slice/mod.rs`](https://github.com/LTplus-AG/ifc-lite/blob/99cbab139d5bcc14c9f38fdce63bc53b25e6295f/rust/ifcx-kernel/tests/slice/mod.rs), run by `tests/kernel.rs`. x86_64: the [merge queue Rust tests](https://github.com/LTplus-AG/ifc-lite/actions/runs/48059241593/job/147452929066) of the batch that landed #13073. arm64 natively on `ubuntu-24.04-arm`, wasm32-unknown-unknown in Node: [`determinism.yml`](https://github.com/LTplus-AG/ifc-lite/actions/runs/47996622255) dispatched on #13073's head, 6 of 6 tests on each, and [again](https://github.com/LTplus-AG/ifc-lite/actions/runs/48518547114) on #13183 at `f5468369d6`, not its merged head `be8c2c7f61`. Not run on main since b0-i landed; geometry has changed since. |
| IFCX load probe numbers, before and after the change | Met | macOS before/after comparison on PR e ([below](#ifcx-load-probe)) plus calibrated Linux A/A noise floors on Pop!_OS ([below](#linux-aa-baseline)). |
| A Linux commit-cost run with an A/A; targets set from them | Met | Two independent 5x5 Pop!_OS Linux A/A runs ([below](#linux-aa-baseline)); targets recorded in [Performance](../implementation.md#performance). |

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

## Linux A/A baseline

Recorded on 2026-12-18 against `LTplus-AG/ifc-lite` `main` at `2b83102f4c0e` (`dirty: false`, build
job `9579ffea-547b-406d-b37a-59356a7cb546`, exclusive bench job `fbbcfc46-6e78-4f4c-b798-5321198c0ec8`)
on Pop!_OS (`pop-os`, Linux `7.2.15-76070215-generic` `x86_64`, Node `v24.22.0`, 13th Gen Intel
i9-13950HX 32 cores / 125 GiB, `Balanced -> Balanced`, `scalingMaxFreqKHz: 5300000`, `noTurbo: "0"`,
NVIDIA RTX 4000 Ada Generation Laptop GPU driver `595.104.02` / `12282 MiB` VRAM, WebGPU adapter
`{"vendor":"nvidia","architecture":"lovelace"}` on every row/session, Playwright Chromium
`159.0.8154.6`, private Xvfb `2:21.1.12-1ubuntu1.9` on `DISPLAY=:97`). Served `index.html` SHA-256
`b8c60ddc4cbf7faaa93c9647937f948d8b8ae5eff4a44a11d572f9cae3bd0cf6`, `POST_TURBO_WASM_MATCH=true`
(`ifc-lite_bg` `52138bcc...`, `ifc-lite-ifcx-param_bg` `8f80e079...`), and fixture SHA-256s verified
(`Tekla_House_TeklaHouse.ifcx` `41,766,481` bytes `c5a42d14...`; `IFC_Hero_Model_IFC_Hero_Model.ifcx`
`19,846,535` bytes `12e9dd3f...`).

### IFCX load probe A/A

`load-scoreboard-ifcx.mjs` (`kind: aa`, `timedEvidence: true`, `launchMode: "local"`, `fullyCold: true`,
`isolation: "process"`, `fixtureRead: "direct"`, `n=5` per side, `20/20` rows `ok: true`,
`underLoad: 0`, `inputDelayed: 0`, `0` stalls, `no significant difference` on all 5 metrics).
`frameMs` / `interactiveMs` A/A gain was `+0.2%` (`+0.00162`, ratio `0.081`) on `tekla-house` and
`+0.6%` (`+0.00634`, ratio `0.659`) on `ifc-hero`:

| Fixture | Metric | Base median | Branch median | Pooled [min-max] | Noise floor | 2x threshold |
|---|---|---|---|---|---|---|
| `tekla-house` (39.8 MB) | `firstGeometryMs` | 8575.06 | 8566.21 | 8571 [8384-8763] | 1.9% (0.0186) | 3.7% |
| `tekla-house` (39.8 MB) | `frameMs` / `interactiveMs` | 8840.43 | 8826.08 | 8833 [8693-9034] | 2.0% (0.0201) | 4.0% |
| `tekla-house` (39.8 MB) | `peakMemoryMiB` | 1389.92 | 1388.70 | 1389 [1341-1487] | 5.1% (0.0513) | 10.3% |
| `tekla-house` (39.8 MB) | `uiQuietMs` | 9426.90 | 9488.21 | 9458 [9296-9715] | 2.2% (0.0217) | 4.3% |
| `ifc-hero` (18.9 MB) | `firstGeometryMs` | 1131.36 | 1125.37 | 1131 [1112-1168] | 1.1% (0.0108) | 2.2% |
| `ifc-hero` (18.9 MB) | `frameMs` / `interactiveMs` | 1281.44 | 1273.31 | 1279 [1257-1321] | 1.0% (0.0096) | 1.9% |
| `ifc-hero` (18.9 MB) | `peakMemoryMiB` | 979.24 | 970.54 | 975 [948-1068] | 10.4% (0.1041) | 20.8% |
| `ifc-hero` (18.9 MB) | `uiQuietMs` | 1378.76 | 1381.75 | 1379 [1344-1445] | 1.3% (0.0132) | 2.6% |

### Overlay commit cost A/A

Two independent `ifcx-commit-cost.mjs` runs (`ifcx-commit-aa-1.json` and `ifcx-commit-aa-2.json`), both
`timedEvidence: true`, `launchMode: "local"`, `fullyCold: true`, `dirty: false`, `quietTimeouts: 0`,
5/5 cold sessions x 5/5 commits per fixture (`n=25` commits per fixture per run):

| Fixture (meshes) | Run | `coldMs` median [Q1-Q3 / min-max] | `commitMs` median [Q1-Q3 / min-max] | `commitPublishMs` median [Q1-Q3 / min-max] | `commitMedianByIndexMs` [1..5] | `load1` |
|---|---|---|---|---|---|---|
| `tekla-house` (8788) | Run 1 | 8604 [8604-8621 / 8584-8630] | 5583 [5541-5632 / 5490-5800] | 5501 [5460-5553 / 5403-5716] | [5786, 5549, 5504, 5573, 5591] | 3 [2.3-3.7] |
| `tekla-house` (8788) | Run 2 | 8657 [8639-8704 / 8621-8710] | 5613 [5543-5653 / 5457-5835] | 5534 [5460-5570 / 5377-5749] | [5822, 5540, 5503, 5634, 5623] | 2.4 [1.9-2.6] |
| `ifc-hero` (122) | Run 1 | 1272 [1247-1284 / 1241-1318] | 695 [656-734 / 620-794] | 651 [613-690 / 577-742] | [750, 659, 695, 720, 628] | 2.3 [2.1-3.2] |
| `ifc-hero` (122) | Run 2 | 1256 [1251-1259 / 1235-1277] | 704 [655-747 / 618-764] | 662 [610-697 / 575-706] | [758, 659, 707, 730, 622] | 2.6 [1.9-2.9] |

Inter-run repeatability is within `~0.5%` on `tekla-house` (`5583` vs `5613` ms) and `~1.3%` on
`ifc-hero` (`695` vs `704` ms). Full-reload overlay commit tracks `~55-65%` of cold open and shows
a repeatable first-commit Layers-panel tax (commit 1 is `~230-280` ms higher on `tekla-house` and
`~90` ms higher on `ifc-hero` than commits 2-5). These numbers set the
[Performance](../implementation.md#performance) targets.

## Closed exit items

All previously open M0.5 items are closed:

- Linux bench-host A/A runs for the IFCX load probe ([ifc-lite#12758](https://github.com/LTplus-AG/ifc-lite/pull/12758))
  and the overlay commit cost ([ifc-lite#13030](https://github.com/LTplus-AG/ifc-lite/pull/13030), [carried from M0](m0-exit.md#commit-cost-provisional)).
- Derived targets set in [Performance](../implementation.md#performance).
- Demo video posted on [ifc-lite#13035](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7699340364).

## Deferred

Among the deferrals in [ifc-lite#13035](https://github.com/LTplus-AG/ifc-lite/issues/13035):

- Textured appearance is dropped on evaluated meshes, and a new non-envelope part with no stored
  edge renders in the default grey, not its material colour ([comment](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7600469987)).
- Collab rooms parse without evaluation, so a room holds the file's stored bakes; parametric collab
  is M1c ([comment](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7606141364)).
- The wasm32 leg of the geometry pins has no guard against running zero tests
  ([comment](https://github.com/LTplus-AG/ifc-lite/issues/13035#issuecomment-7507513519)).
