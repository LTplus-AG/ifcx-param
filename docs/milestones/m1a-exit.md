# M1a exit record

The [M1a exit criteria](../implementation.md#milestones) as checked on 2026-12-22, with ifc-lite at
`a4e2a63887`. Trackers: [#34](https://github.com/LTplus-AG/ifcx-param/issues/34) and the ifc-lite
pull requests [below](#m1a-pull-requests).

**M1a is open** on four points:

- ifc-lite does not yet apply the limits that a reader checks before it parses an IFCX file. Their
  conformance cases exist; the work comes with ifc-lite's move to `ifcx-param` 0.5.0;
- the op weights of `difference` and `union` and the watchdog values are placeholders;
- the extension shape checks and the removal of a child in ifc-lite are not complete;
- the cells that say **Pending** wait for a run or a merge and hold no result yet.

The [open M1a items](#open-m1a-items) name the owners. This record describes `main` with the pull
requests after #99 merged. Rules marked provisional in
[Annex C](../spec-sketch.md#annex-c-open-items) still wait for the maintainer, among them the measured
op weights (item 22) and the bound of the frame axis test (item 35).

| Criterion | Status | Evidence |
|---|---|---|
| A definition without tables renders as instances via `loadFile` at `models.size` 1 and N | Met | `useIfcFederation.paramSlice.test.tsx` in ifc-lite ([#13285](https://github.com/LTplus-AG/ifc-lite/pull/13285)): the sample loads its stored bake at size 1, and a stale file added after another model is evaluated again at size 2. N is tested as 2. It uses the real loader, worker client and wasm, with the worker body run in process, and skips when the wasm is not built. Taken from the test and the pull request, not run again for this record. |
| Stale detection by `inputsHash` without an evaluator | Met | `evaluator.test.ts`, "compares the stamp when reading baked-only", and `inputs-hash.test.ts` in ifc-lite ([#13188](https://github.com/LTplus-AG/ifc-lite/pull/13188)). Not run again for this record. |
| Rust passes the record suite for M1a scope | **Pending** | [Conformance counts](#conformance-counts). |
| Every M1a semantic limit has a case | Met | Every limit of [the table](../../spec/limits.md#the-table) but `limitListLength`, which belongs to 1.2, has cases at its number and one past it: load and evaluation limits in [limits.json](../../spec/vectors/limits.json) or [file-limits.json](../../spec/vectors/file-limits.json), and the limits before parsing in [intake.json](../../spec/vectors/intake.json). `limitBooleanDepth` has them at load, and in step 4 only a test of the crate. No reader has run the intake cases yet: this repository generates their files and counts them again, and the crate reads no IFCX file. |
| `catalog-products.ifcx` read baked-only: `DefinesByType` for its MEP types, verifier passes, zero reference validator errors | Met | [Below](#catalog-products-read-baked-only). |
| Nothing here needs M1b | Met | No criterion above evaluates a data package. `catalog-products.ifcx` names one, and is only read. |

## Conformance counts

`cargo test -p ifcx-param --locked --test conformance -- --nocapture` at the commit of `main` that
holds all pull requests of this milestone.

| | |
|---|---|
| Commit | **Pending** |
| CI run | **Pending** |
| Counts per file | **Pending** |

## catalog-products read baked-only

Run on 2026-12-22 in `docs/examples`, Node 22.14, macOS, with an ifc-lite build whose
`packages/ifcx` equals the one of `a4e2a63887`.

| Command | Result |
|---|---|
| `IFCX_DIST=<dist> node tools/check-ifclite.mjs catalog-products.ifcx` | `IfcSanitaryTerminalType` B600 defines 2 occurrences and B500 one, `IfcPipeFittingType` DN25-90 one; 4 meshes, none on a type node |
| `node tools/verify.mjs catalog-products.ifcx` | 0 failures |
| `IFC5_DEV=<checkout> npx --yes tsx tools/check-bsi.mts catalog-products.ifcx`, buildingSMART/IFC5-development at `1a63082` | validator errors: 0 |

ifc-lite's own check of the stored bodies, `checkBakedNodes`, finds no mismatch. Its reader then
compares each stamp with the pin and the inputs. Without an evaluator it reports all four occurrences
as `unverified`: the three basins because their stored bake matches its stamps and was not evaluated,
the elbow, with the code `unverified`, because its stamp names a data package, which ifc-lite does not
resolve before M1b.

## Demo video

**Pending**, and it needs a person. One take in a released build of the viewer, with the version
visible, that shows:

1. `param-slice.ifcx` opened on its own: the products appear from their stored geometry.
2. The layer `param-slice-lever-length.ifcx` added: the lever grows, and nothing else moves.
3. An ordinary IFC model opened first, then a copy of `param-slice.ifcx` whose lever length was
   changed without a new bake: the longer lever appears beside the model.
4. `catalog-products.ifcx`: B600, B500 and DN25-90 in the type tree, `IfcxParam_Values` on a type and
   on its occurrence, locked and with units, and no geometry at the origin.
5. A copy of `catalog-products.ifcx` with one changed mesh point: a warning, the product still
   visible, and absent from an export.
6. `lever-handle.json` in the definition editor: an error typed inside an expression is marked where
   it stands, and is gone after the fix.
7. An assistant connected to the MCP server that checks and flexes the lever handle.

Booleans are not part of it: ifc-lite bakes them from 0.5.0 on.

## Known limitations

- **A later error can hide behind a broken name.** An independent error inside an expression that
  reads a broken name is reported only once the name is fixed. No wrong result follows. Left for after
  v1.0.
- **A removed child is still drawn in ifc-lite.** When a layer sets a child edge to `null`, the child
  becomes a root and keeps its mesh, though a reader must not show it
  ([Layering](../spec-sketch.md#ifcx-carrier)). `ifclite::deleted` works. Owner: ifc-lite 0.5.0
  ([#14459](https://github.com/LTplus-AG/ifc-lite/issues/14459)).
- **ifc-lite accepts a duplicate member name** in an IFCX file; the last one wins. The rule
  (`duplicateMember`, Annex C item 161) and its cases exist. Owner: ifc-lite 0.5.0.
- **`childValue` has no implementation**, so
  [V5](../../spec/value-resolution.md#decisions) has no vectors yet.

## Open M1a items

| Item | Owner |
|---|---|
| Limits applied before parsing, and duplicate member names, tested with [intake.json](../../spec/vectors/intake.json) | ifc-lite 0.5.0 |
| Children removed with `null` ([#14459](https://github.com/LTplus-AG/ifc-lite/issues/14459)) | ifc-lite 0.5.0 |
| Extension shape checks ([ADR 0001](../adr/0001-ifcx-extension-namespace.md)): **partly met**. The crate checks the stored values, slot values, `ref`, `row` and `catalog` of a node, with cases for `valueType`, `enumMember`, `undeclaredKey` and the others in [resolution.json](../../spec/vectors/resolution.json). ifc-lite checks the pin, undeclared keys, `*Type` edges and the baked bodies when it reads a file. It does not check a stored value's type before an evaluation, nor the members of the derived record beyond those it reads. | ifc-lite 0.5.0 |
| Op weights of `difference` and `union`, a placeholder of 1 until a kernel is measured (Annex C item 22, [Op weights](../../spec/limits.md#op-weights)) | this repository |
| Watchdog values (Annex C item 16): [Limits](../../spec/limits.md#watchdogs-and-per-file-limits) has placeholders. The crate enforces the kernel steps and its own bound on lookup scans, and gives a hook for the rest, which the npm package uses for memory | kernel steps: this repository; memory and wall time: ifc-lite 0.5.0 |
| File vector for `limitBooleanDepth` in step 4, before v1.0 | this repository |

## Open into later work

| Item | Owner |
|---|---|
| `childValue`, with its vectors | the validator that evaluates, before v1.0 |
| Ports of an object read only as baked: the rule, the `portsDigest` (Annex C items 10 and 146) and the crate's check exist; ifc-lite does not run the check yet | ifc-lite, M1b |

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
| `difference` and `union`, value types, nested bounds and the pull requests after #99 | **Pending** |

In ifc-lite:

| Scope | Pull request | Merge commit |
|---|---|---|
| Carrier ownership and stored bake identity | [#13344](https://github.com/LTplus-AG/ifc-lite/pull/13344) | `f5e4ccc449` |
| Move to 0.3.0 | [#13303](https://github.com/LTplus-AG/ifc-lite/pull/13303) | `140a715448` |
| Move to 0.4.0 | [#14209](https://github.com/LTplus-AG/ifc-lite/pull/14209) | `fc285f1268` |
| Authoring tools in `packages/mcp` | [#14250](https://github.com/LTplus-AG/ifc-lite/pull/14250) | `a29662d6fd` |
| Slice tests in CI | [#14253](https://github.com/LTplus-AG/ifc-lite/pull/14253) | `0edd74d2e6` |
| MEP types, parameter values as properties | [#14254](https://github.com/LTplus-AG/ifc-lite/pull/14254) | `52c36b6ed3` |
| Definition checks in the code editor | [#14259](https://github.com/LTplus-AG/ifc-lite/pull/14259) | `a2056ceed2` |
| Type geometry at occurrences, `unverified`, `checkBakedNodes` | [#14261](https://github.com/LTplus-AG/ifc-lite/pull/14261) | `b4492f381a` |
| Relationship classes for IFCX | [#14290](https://github.com/LTplus-AG/ifc-lite/pull/14290) | `40fe077b95` |
| Mismatched bakes visible, out of analysis and export | [#14357](https://github.com/LTplus-AG/ifc-lite/pull/14357) | `18bded39c2` |
| One definition registry, edit locks on derived values only | [#14358](https://github.com/LTplus-AG/ifc-lite/pull/14358) | `9c7ec9b015` |
| Units of IFCX measures | [#14378](https://github.com/LTplus-AG/ifc-lite/pull/14378) | `93ef908ca5` |
