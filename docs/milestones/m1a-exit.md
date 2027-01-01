# M1a exit record

We first checked the [M1a exit criteria](../implementation.md#milestones) on 2026-12-22,
with ifc-lite at `a4e2a63887`. On 2026-12-29 we checked the open items against the merged code and
tests in ifc-lite at `61e204b44e5`, which uses `ifcx-param` 0.5.0. On 2027-01-01 we ran the open items on
ifc-lite's `main` at `5015ecc04499`, which uses 0.6.0 ([runs](#runs-of-2027-01-01)).
Trackers:
[#34](https://github.com/LTplus-AG/ifcx-param/issues/34) and the ifc-lite pull requests
[below](#m1a-pull-requests).

**M1a is open** on two points: the final watchdog values and the [demo video in the released
viewer](#demo-video).

The [open M1a items](#open-m1a-items) name the owners. What M1b and M1d still need is in the [M1b](m1b-exit.md) and
[M1d](m1d-exit.md) records. On 2026-12-22 the maintainer decided most of the rules that were provisional, among
them the measured op weights (item 22) and the bound of the frame axis test (item 35); [Annex C](../spec-sketch.md#annex-c-open-items) has the state of each.

| Criterion | Status | Evidence |
|---|---|---|
| A definition without tables renders as instances via `loadFile` at `models.size` 1 and N | Met | `useIfcFederation.paramSlice.test.tsx` in ifc-lite ([#13285](https://github.com/LTplus-AG/ifc-lite/pull/13285)): the sample loads its stored bake at size 1, and a stale file added after another model is evaluated again at size 2. N is tested as 2. It uses the real loader, worker client and wasm, with the worker body run in process, and skips when the wasm is not built. Run on 2027-01-01, none skipped ([runs](#runs-of-2027-01-01)). |
| Stale detection by `inputsHash` without an evaluator | Met | `evaluator.test.ts`, "compares the stamp when reading baked-only", and `inputs-hash.test.ts` in ifc-lite ([#13188](https://github.com/LTplus-AG/ifc-lite/pull/13188)). Run on 2027-01-01 ([runs](#runs-of-2027-01-01)). |
| Rust passes the record suite for M1a scope | Met | [Conformance counts](#conformance-counts). |
| Every M1a semantic limit has a case | Met | Every limit of [the table](../../spec/limits.md#the-table) but `limitListLength`, which belongs to 1.2, has cases at its number and one past it: load and evaluation limits in [limits.json](../../spec/vectors/limits.json) or [file-limits.json](../../spec/vectors/file-limits.json), and the limits before parsing in [intake.json](../../spec/vectors/intake.json). ifc-lite's reader runs the intake cases ([below](#runs-of-2027-01-01)); the crate reads no IFCX file. |
| `catalog-products.ifcx` read baked-only: `DefinesByType` for its MEP types, verifier passes, zero reference validator errors | Met | [Below](#catalog-products-read-baked-only). |
| Nothing here needs M1b | Met | No criterion above evaluates a data package. `catalog-products.ifcx` names one, and is only read. |

## Conformance counts

`cargo test -p ifcx-param --locked --test conformance -- --nocapture` on
`main`, after the release of 0.6.0.

| | |
|---|---|
| Commit | `784e17da` |
| CI run | [53137348276](https://github.com/LTplus-AG/ifcx-param/actions/runs/53137348276), all jobs passed |

These are the files that hold the suite. The job "Rust native (ubuntu-latest)" of the run prints the
counts, and prints `intake.json` a second time with its medium files. "Not yet" there counts the files
that the run does not build because of their size.

| File | Run | Pass | Fail | Not yet |
|---|---|---|---|---|
| `builtins.json` | 108 | 108 | 0 | 0 |
| `file-limits.json` | 112 | 112 | 0 | 0 |
| `hashes.json` | 261 | 261 | 0 | 0 |
| `identity.json` | 23 | 23 | 0 | 0 |
| `intake.json` | 114 | 114 | 0 | 14 |
| `intake.json`, medium files too | 124 | 124 | 0 | 4 |
| `limits.json` | 125 | 125 | 0 | 0 |
| `load.json` | 138 | 138 | 0 | 0 |
| `lowering.json` | 257 | 257 | 0 | 0 |
| `meshes.json` | 135 | 135 | 0 | 0 |
| `numerics.json` | 185 | 185 | 0 | 0 |
| `records.json` | 21 | 21 | 0 | 0 |
| `resolution.json` | 501 | 501 | 0 | 0 |
| `transforms.json` | 39 | 39 | 0 | 0 |

## catalog-products read baked-only

Run on 2026-12-22 in `docs/examples`, Node 22.14, macOS, with an ifc-lite build whose
`packages/ifcx` equals the one of `a4e2a63887`.

| Command | Result |
|---|---|
| `IFCX_DIST=<dist> node tools/check-ifclite.mjs catalog-products.ifcx` | `IfcSanitaryTerminalType` B600 defines 2 occurrences and B500 one, `IfcPipeFittingType` DN25-90 one; 4 meshes, none on a type node |
| `node tools/verify.mjs catalog-products.ifcx` | 0 failures |
| `IFC5_DEV=<checkout> npx --yes tsx tools/check-bsi.mts catalog-products.ifcx`, buildingSMART/IFC5-development at `1a63082` | validator errors: 0 |

In that run `checkBakedNodes` found no mismatch. Without an evaluator the reader reported all four
occurrences as `unverified`. The three basins matched their stamps. The elbow's stamp named a data
package that the reader then could not resolve. The [M1b record](m1b-exit.md#catalog-products-evaluated)
compares the two copies of the example as of 2026-12-29.

## Runs of 2027-01-01

In ifc-lite at `5015ecc04499`, built from source on Linux and run on macOS with Node 22:

| What | Result |
|---|---|
| `packages/ifcx`: `intake.test.ts` with the four large cases, every test of `src/param` and its writer | 612 of 612 pass, one of the files after a missing sample was put in its place. All 128 cases of our `intake.json` are in the first, duplicate member names among them |
| `packages/param-runtime`: worker, deadlines, time of a file | 19 of 19 pass |
| Viewer: slice (`useIfcFederation.paramSlice.test.tsx`), parameter panel, private drafts | 105 of 105 pass |

A record that lacks a member is not a fault in ifc-lite: the reader marks the occurrence `unverified`, and can evaluate it
again. A member that is unknown, or has the wrong kind of value, is one
([derived-record.ts](https://github.com/LTplus-AG/ifc-lite/blob/5015ecc04499/packages/ifcx/src/param/derived-record.ts)).

## Demo video

**Pending**: no recording exists yet. A script drives the released viewer and records it, and the
maintainer watches the recording before it is linked here. It is one take, with the version of the
viewer visible, that shows:

1. `param-slice.ifcx` opened on its own: the products appear from their stored geometry.
2. The layer `param-slice-lever-length.ifcx` added: the lever grows, and nothing else moves.
3. An ordinary IFC model opened first, then a copy of `param-slice.ifcx` whose lever length was
   changed without a new bake: the longer lever appears beside the model.
4. `catalog-products.ifcx`: B600, B500 and DN25-90 in the type tree, `IfcxParam_Values` on a type and
   on its occurrence, locked and with units, and no geometry at the origin.
5. A copy of `catalog-products.ifcx` with one changed mesh point: a warning, the product still
   visible, and its body absent from an export.
6. `lever-handle.json` in the definition editor, opened in source form, where an expression is text: an error
   typed inside one is marked where it stands, and is gone after the fix. In canonical form the mark is on the
   member that holds the expression, not on the word.
7. An assistant connected to the MCP server that checks and flexes the lever handle.

Booleans are not part of it: ifc-lite bakes them from 0.5.0 on.

In step 5 only the changed body is left out of the export. The product itself and its two clearances, whose digests
fit, are written. A run on 2027-01-01 with one changed point showed this. ifc-lite's `convert` names the body it left out in a
warning and ends with exit code 0.

## Known limitations

- **A later error can hide behind a broken name.** An independent error inside an expression that
  reads a broken name is reported only once the name is fixed. No wrong result follows. Left for after
  v1.0.
- **A removed child is still drawn in older versions of ifc-lite.** When a layer sets a child edge to
  `null`, a reader must not show the child ([Layering](../spec-sketch.md#ifcx-carrier)). `@ifc-lite/ifcx` up
  to 5.0.0 makes it a root that keeps its mesh. In `@ifc-lite/collab` up to 0.11.3, and so in the layer store
  of the MCP server, it comes back with the next snapshot. ifc-lite's `main` has both fixes
  ([#14482](https://github.com/LTplus-AG/ifc-lite/pull/14482),
  [#14514](https://github.com/LTplus-AG/ifc-lite/pull/14514)).
- **`childValue` had no implementation in the crate** and no vectors when this record was written. Both exist
  since ([Generated children](../../spec/value-resolution.md#generated-children), Annex C item 187).

## Open M1a items

| Item | Owner |
|---|---|
| Settle the watchdog values (Annex C item 16). Kernel steps are decided. ifc-lite stops an occurrence after 30 s and a file after [120 s](https://github.com/LTplus-AG/ifc-lite/blob/5015ecc04499/packages/param-runtime/src/evaluator/evaluator-client.ts), the number in [Limits](../../spec/limits.md#watchdogs-and-per-file-limits). For memory it lets a load or an evaluation [add 384 MiB](https://github.com/LTplus-AG/ifc-lite/blob/5015ecc04499/rust/wasm-bindings/src/ifcx_param_file.rs) and starts nothing past 3 GiB, and it has no limit for baking. Limits has 1 GiB for the whole geometry job, a placeholder that nobody measured. | the maintainer: a number, or the rule that each host sets its own |
| Record the [demo video](#demo-video) and watch it | the maintainer |

The [M1b record](m1b-exit.md#catalog-products-evaluated) covers the baked-only port check (Annex C items 10 and 146).

## M1a pull requests

In this repository, in groups:

| Scope | Pull requests |
|---|---|
| Loader, load report, document API, npm package | #38, #39, #40, #42, #43, #45, #87 |
| Hashes, records, identity, bake | #41, #60, #72, #74, #77, #78, #84, #86, #89, #97, #98 |
| Ops, `use`, slots, supplied meshes, lookup | #46 to #52, #54, #55, #59, #61 to #63, #65 to #71 |
| Value resolution, checks, limits | #53, #56, #58, #75, #76, #80, #82, #83, #85, #91, #99 |
| Authoring tools, MCP server, skill, eval ([results](../../evals/results/2026-12-18.md)) | #79, #81, #88, #90, #93 |
| Releases 0.3.0 and 0.4.0 | #44, #92 |
| `difference` and `union`, baked through the kernel | #100, #103 |
| Value types, later versions of the schema descriptors, form of an expected quantity | #101, #104, #105 |
| Bounded work: nested definitions, op weights, passed-on values | #108, #110 |
| Pinned documents read once, frame axes, the unsupported constructs settled | #111, #115, #117 |
| Frames and texts of records, limits before parsing, the first text of this record | #123 |
| Time limit of an MCP call, example tools, rulings of 2026-12-22, CI | #114, #116, #119, #120 |
| Round solids | #126 |
| Operands of a boolean in `limitCost`, checks of the example tools, ETIM codes of the example basin | #127 |
| Release 0.5.0 | #128 |
| Vectors for mesh records, error codes and list order | #129 |
| Research notes and ADR texts corrected, later work listed by release | #130 |
| Members of later releases in a record, the node that holds a property | #134 |
| Measured weights of round profiles and booleans | #135 |
| Arguments of the npm package | #136 |
| Joined text, ears of a polygon, diagnostics of checks, basins baked again by the mesh rules, the exit records | #138 |
| Generated children, file encoding, shape of records, the rules decided on 2026-12-22, `displayUnit`, missing materials | #144, #145, #148, #149, #151, #153 |
| Findings deferred in reviews, decided rules, licences, accepted ADRs | #140, #147, #150, #154 |
| Release 0.6.0 | #155 |
| The exit records brought up to date | #157, #168 |

The pull requests after #99 for catalogue data are in the [M1b record](m1b-exit.md#m1b-pull-requests),
those for the IFC export in the [M1d record](m1d-exit.md#m1d-pull-requests).

In ifc-lite:

| Scope | Pull request | Merge commit |
|---|---|---|
| Carrier ownership and stored bake identity | [#13344](https://github.com/LTplus-AG/ifc-lite/pull/13344) | `f5e4ccc449` |
| Move to 0.3.0 | [#13303](https://github.com/LTplus-AG/ifc-lite/pull/13303) | `140a715448` |
| Move to 0.4.0 | [#14209](https://github.com/LTplus-AG/ifc-lite/pull/14209) | `fc285f1268` |
| Move to 0.5.0 and bake booleans | [#14538](https://github.com/LTplus-AG/ifc-lite/pull/14538) | `c8fb335df1` |
| Evaluate occurrences from their nodes and check stored records | [#15534](https://github.com/LTplus-AG/ifc-lite/pull/15534) | `6e6843bccb` |
| Authoring tools in `packages/mcp` | [#14250](https://github.com/LTplus-AG/ifc-lite/pull/14250) | `a29662d6fd` |
| Slice tests in CI | [#14253](https://github.com/LTplus-AG/ifc-lite/pull/14253) | `0edd74d2e6` |
| MEP types, parameter values as properties | [#14254](https://github.com/LTplus-AG/ifc-lite/pull/14254) | `52c36b6ed3` |
| Definition checks in the code editor | [#14259](https://github.com/LTplus-AG/ifc-lite/pull/14259) | `a2056ceed2` |
| Type geometry at occurrences, `unverified`, `checkBakedNodes` | [#14261](https://github.com/LTplus-AG/ifc-lite/pull/14261) | `b4492f381a` |
| Relationship classes for IFCX | [#14290](https://github.com/LTplus-AG/ifc-lite/pull/14290) | `40fe077b95` |
| Mismatched bakes visible, out of analysis and export | [#14357](https://github.com/LTplus-AG/ifc-lite/pull/14357) | `18bded39c2` |
| One definition registry, edit locks on derived values only | [#14358](https://github.com/LTplus-AG/ifc-lite/pull/14358) | `9c7ec9b015` |
| Units of IFCX measures | [#14378](https://github.com/LTplus-AG/ifc-lite/pull/14378) | `93ef908ca5` |
| Children removed with `null`, merged after `a4e2a63887` | [#14482](https://github.com/LTplus-AG/ifc-lite/pull/14482) | `afb9c14653` |
| The same in collaboration documents and MCP layers, merged after `a4e2a63887` | [#14514](https://github.com/LTplus-AG/ifc-lite/pull/14514) | `fd9c8d7238` |
