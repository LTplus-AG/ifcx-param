# M1d exit record

The [M1d exit criterion](../implementation.md#milestones) as first checked on 2026-12-22, and checked again on 2027-01-01
with the released `@ifc-lite/cli` 0.60.0 and with ifc-lite's `main` at `5015ecc04499`, both with `ifcx-param` 0.6.0.
Trackers: [#95](https://github.com/LTplus-AG/ifcx-param/issues/95) and the pull requests
[below](#m1d-pull-requests).

M1d has one criterion: the [export acceptance bar](../implementation.md#export-acceptance-bar) holds for the
v1.0 reference definitions, which are the basin, the elbow and the three ETIM MC classes. v1.0 is announced
at this exit, after M1a and M1b.

**The bar is met.** M1d is open on two points, both with the maintainer:

- the Python wheel is not released;
- [M1a](m1a-exit.md) and [M1b](m1b-exit.md) are open.

## The acceptance bar

The bar is [export acceptance](../adr/0012-ifc4-export.md#export-acceptance) in ADR 0012 and one check in
ifc-lite. The catalog example, `catalog-products.ifcx`, holds the basin and the elbow. Two programs write the exports: the
[reference exporter](../examples/tools/export-ifc.mjs) in this repository, from baked data alone, and ifc-lite's
`convert`, from baked data or with its evaluator.

| Part of the bar | Basin and elbow | Three ETIM MC classes |
|---|---|---|
| IFC4 and IFC4.3 exports from baked data exist | Met: [expected files](../examples/expected), which `check-export.mjs` writes again and compares in CI, and ifc-lite's | Met: the baked files of 30 products and their exports are published and compared in CI ([#165](https://github.com/LTplus-AG/ifcx-param/pull/165)), and ifc-lite's |
| The same with an evaluator | Met: ifc-lite, `convert --ifcx-geometry solids` | Met, in the same way |
| The checks of the validation service, at the [pinned versions](../export-acceptance.md#validation-pin), give no error | Met, run locally: 106 rules on each file, no error, all warnings on the list | Met, in the same way. One property set was [not checked](#known-limitations) |
| The files pass in the validation service itself | Met for ifc-lite's four files, 2026-12-30: STEP syntax, schema and normative rules valid, [warnings](#known-limitations) on industry practice ([ifc-lite's record](https://github.com/LTplus-AG/ifc-lite/blob/main/docs/guide/parametric-products.md#download-reference-files)). The released 0.60.0 writes the same four files, byte for byte. The two of the reference exporter were not uploaded | Met for twelve files of ifc-lite, in the same way, but [not of the files published here](#known-limitations) |
| The IDS | Met: [catalog-products.ids](../examples/expected/catalog-products.ids). ifctester 0.9.0 passes the exports of both programs, not in CI | Met: published with the exports ([#165](https://github.com/LTplus-AG/ifcx-param/pull/165)), passed in the same way |
| The scripted checks | Met: `check-ifc.mjs` finds no fault in the exports of both programs; in CI for ours | Met, in the same way |
| Two exports of one model give identical GlobalIds, in ifc-lite | Met | Met |

## Runs of 2027-01-01

Each of the four files was exported by ifc-lite eight times: IFC4 and IFC4.3, stored geometry and solids, each twice. Of each pair one was
checked with `check-ifc.mjs`, `validate-ifc.py` and ifctester, and the GlobalIds of both were compared.

| What | Result |
|---|---|
| `check-ifc.mjs` on the 16 files | 0 problems |
| `validate-ifc.py` at the pinned versions | 106 rules on each file, no error, no unlisted warning |
| ifctester 0.9.0 with the IDS of each product | all pass |
| GlobalIds of two exports of one file | the same in all 16 pairs |
| `convert` of 0.60.0 and of `main` | the same files, but for the time stamp of the header in those baked anew. `validate-ifc.py` and ifctester ran on those of 0.60.0 |
| Tests of the export, without the two that need IfcOpenShell | 149 of 149 pass |
| Viewer: parameter panel, private drafts, slice | 105 of 105 pass |
| MCP server: parametric drafts and documents | 50 of 50 pass |

With 0.6.0, in `docs/examples`:

| Command | Result |
|---|---|
| `node tools/check-export.mjs .` | 663 checks, 0 failures |
| `node tools/check-acceptance.mjs .` | 4020 checks, 0 failures |

Both are from the CI job "Docs and examples" of the run with the
[counts of M1a](m1a-exit.md#conformance-counts).

## The scope of M1d

| Item | Status | Evidence |
|---|---|---|
| Export mapping confirmed | Met for v1.0 | [Export mapping](../export-ifc4.md), read against both schemas and the rules of the service. The maintainer decided Annex C items 178, 182, 184 and 186 on 2026-12-22. The rows for hosted openings stay draft until v1.1. |
| Expected export of the catalog example, published with its IDS | Met | [expected/](../examples/expected), both schemas and the IDS |
| Version of the validation rules pinned | Met | [Validation pin](../export-acceptance.md#validation-pin). Decided 2026-12-22 (Annex C item 183). |
| Export in ifc-lite, IFC4 and IFC4.3, beside `IfcCreator`, with the settable attributes and the encoding of ISO 10303-21 | Met | `packages/create/src/ifcx-export` and `convert` in the CLI, released in 0.60.0 ([runs](#runs-of-2027-01-01)) |
| Export checked against the EN 17549-2 subset | Met | [Requirements E1 to E8](../export-acceptance.md#the-en-17549-2-subset) rest on public sources, since we have not read the standard. `check-ifc.mjs` checks them on the expected files and found no fault in ifc-lite's exports. |
| Flex panel in the viewer | Met | Inputs of a selected object with their units and limits, a preview of a change, and the change applied to a private draft ([#15902](https://github.com/LTplus-AG/ifc-lite/pull/15902), [#15913](https://github.com/LTplus-AG/ifc-lite/pull/15913)). `ParamPanel*.test.tsx`, run on 2027-01-01. |
| Placement tools through draft layers | Met | The MCP server of ifc-lite opens a private draft and places, moves, resizes and deletes parametric objects in it, never publishing ([#15904](https://github.com/LTplus-AG/ifc-lite/pull/15904), [#15905](https://github.com/LTplus-AG/ifc-lite/pull/15905), [#15912](https://github.com/LTplus-AG/ifc-lite/pull/15912)). `param-draft.test.ts` and `draft-ops.test.ts`, run on 2027-01-01. |
| Python wheel with a writer of baked layers | Met in the repository, not released | The [wheel](../../python/README.md) over the crate has `bake` and `write_layer`, and its tests run in CI on Linux, macOS and Windows. The verifier of the examples, which shares no code with the crate, reads the layers that the tests of the crate write. |
| Conformance suite in the wheel and in the npm package | Met; released on npm with 0.6.0, the wheel not released | `python -m ifcx_param.conformance` and `ifcx-param conformance` run the vector files against their own evaluator or another program ([wheel](../../python/README.md#conformance-suite)). Cases that need the two IFCX example files count as not yet run there. |
| `Kernel` and the wheel, checked again at this exit ([ADR 0022](../adr/implementation/0022-python-exposure.md)) | Met: checked | `Kernel` has `difference` and `union` only. The wheel has no kernel: an instance that needs one is pending and has no mesh. The first release ships so and says it in its [README](../../python/README.md) (the maintainer, 2026-12-22). How a later one gets a kernel is follow-up work and does not hold up v1.0. |

## Known limitations

- **The expected facts are one reading.** Those behind the IDS and the script come from the author of the
  reference exporter, and the two share some code ([what they share](../export-acceptance.md#the-ids-and-the-script)).
  ifc-lite's export is another program that agrees with them.
- **The service warns of more than our list has.** For the IFC4 files it also gave IFC400, entities outside the declared
  Reference View, which the [local run](../export-acceptance.md#validation-pin) does not report. We have not looked into why.
- **The service did not see the exports of the three published ETIM MC files.** The twelve files it passed came from a build of
  ifc-lite before 0.60.0, which baked them straight from our catalogue packages. The files published in
  [reference/expected](../../reference/README.md) went through the ETIM importer first, and their exports differ, those of the charger
  by a property set too. They pass the same rules in the local run, and were not uploaded.
- **One property set of IFC4 is not checked.** A rule of the service cannot read its own table for
  `Pset_ElectricalDeviceCommon` ([gap in the pin](../export-acceptance.md#validation-pin)). The vehicle charger
  uses that set.
- **No claim on EN 17549-2.** The export is not a file of that standard.

## Open M1d items

| Item | Owner |
|---|---|
| First release of the wheel on PyPI, with 0.6.1 | the maintainer |
| Announcement of v1.0, after M1a and M1b | the maintainer |

After v1.0: a kernel for the booleans in the wheel, by this repository and ifc-lite.

## M1d pull requests

In this repository. The rules on materials and swept solids in an export came with the authoring tasks in the
[M1b record](m1b-exit.md#m1b-pull-requests).

| Scope | Pull requests |
|---|---|
| Export mapping confirmed | #131 |
| Validation pin and EN 17549-2 subset | #132 |
| Reference exporter, expected files, IDS and scripts | #133 |
| First storey and building, a node in two places | #139, #141, #142 |
| Baked files of the three reference products, their exports and IDS | #165 |
| Layer writer, hashes of generated children by their use site | #118 |
| Python wheel, suite in both packages, workflow for PyPI | #121 |

In ifc-lite:

| Scope | Pull requests |
|---|---|
| Export of structure, types, geometry, properties, ports and materials | [#14551](https://github.com/LTplus-AG/ifc-lite/pull/14551), [#15693](https://github.com/LTplus-AG/ifc-lite/pull/15693), [#15711](https://github.com/LTplus-AG/ifc-lite/pull/15711), [#15727](https://github.com/LTplus-AG/ifc-lite/pull/15727) |
| `convert` in the CLI, checks before it, solids from the evaluator | [#15844](https://github.com/LTplus-AG/ifc-lite/pull/15844), [#15852](https://github.com/LTplus-AG/ifc-lite/pull/15852), [#15867](https://github.com/LTplus-AG/ifc-lite/pull/15867) |
| Move to 0.6.0 | [#15934](https://github.com/LTplus-AG/ifc-lite/pull/15934) |
| Parameter panel, private drafts, placement | [#15902](https://github.com/LTplus-AG/ifc-lite/pull/15902), [#15904](https://github.com/LTplus-AG/ifc-lite/pull/15904), [#15905](https://github.com/LTplus-AG/ifc-lite/pull/15905), [#15912](https://github.com/LTplus-AG/ifc-lite/pull/15912), [#15913](https://github.com/LTplus-AG/ifc-lite/pull/15913) |
