# M1d exit record

The [M1d exit criterion](../implementation.md#milestones) as checked on 2026-12-22, with ifc-lite at
`833050bb27`. Trackers: [#95](https://github.com/LTplus-AG/ifcx-param/issues/95) and the pull requests
[below](#m1d-pull-requests).

M1d has one criterion: the [export acceptance bar](../implementation.md#export-acceptance-bar) holds for the
v1.0 reference definitions, which are the basin, the elbow and the three ETIM MC classes. v1.0 is announced
at this exit, after M1a and M1b.

**M1d is open** on five points:

- ifc-lite's IFC export is written but not merged, and none of its files has been through all checks of
  the bar;
- the three ETIM MC products are exported from baked files that are not published, since the command that
  bakes them is not merged;
- no file has been uploaded to buildingSMART's validation service itself;
- the viewer has no released flex panel, the placement tools are open, and the Python wheel is not
  released;
- [M1a](m1a-exit.md) and [M1b](m1b-exit.md) are open.

The [open M1d items](#open-m1d-items) name the owners. "Written, not merged" says that the code and its
tests were read on a branch. It is no result.

## The acceptance bar

The bar is [export acceptance](../adr/0012-ifc4-export.md#export-acceptance) in ADR 0012 and one check in
ifc-lite. The catalog example, `catalog-products.ifcx`, holds the basin and the elbow. The export
checked here is that of the [reference exporter](../examples/tools/export-ifc.mjs) in this repository,
which writes from baked data alone.

| Part of the bar | Basin and elbow | Three ETIM MC classes |
|---|---|---|
| IFC4 and IFC4.3 exports from baked data exist | Met: [expected files](../examples/expected), which `check-export.mjs` writes again and compares in CI | Partly: 30 rows exported on 2026-12-22 with the files of `758a2d92` ([review log](../review-log.md)). The baked files come from ifc-lite's batch command, which is written, not merged. Neither they nor the exports are published |
| The same with an evaluator | **Pending**: the reference exporter does not evaluate, and ifc-lite's export is not merged | **Pending** |
| The checks of the validation service, at the [pinned versions](../export-acceptance.md#validation-pin), give no error | Met, run locally on 2026-12-22 on the files of `758a2d92`: 106 rules on each file, 0 errors, and 3 warnings for IFC4 and 7 for IFC4.3, all on the [list](../export-acceptance.md#validation-pin) ([review log](../review-log.md)) | Partly: run locally on these exports, 106 rules on each file, 0 errors, all warnings on the list. One property set was [not checked](#known-limitations) |
| The files pass in the validation service itself | **Pending**: not uploaded | **Pending** |
| The IDS | Met: [catalog-products.ids](../examples/expected/catalog-products.ids), run with ifctester 0.9.0 on the same files, not in CI: all 28 specifications pass for each file | Partly: written for each product and passed by ifctester 0.9.0, not published |
| The scripted checks | Met: `check-ifc.mjs`, run in CI by `check-acceptance.mjs` | Partly: `check-ifc.mjs` finds no fault in these exports, not in CI |
| Two exports of one model give identical GlobalIds, in ifc-lite | **Pending**. The reference exporter does it: `check-export.mjs`, "two exports differ". ifc-lite's test is written, not merged | **Pending** |

On 2026-12-22, in `docs/examples`:

| Command | Result |
|---|---|
| `node tools/check-export.mjs .` | 425 checks, 0 failures |
| `node tools/check-acceptance.mjs .` | 3948 checks, 0 failures |

Both are from the CI job "Docs and examples" of the run with the
[counts of M1a](m1a-exit.md#conformance-counts).

## The scope of M1d

| Item | Status | Evidence |
|---|---|---|
| Export mapping confirmed | Met for v1.0 | [Export mapping](../export-ifc4.md), read against both schemas and the rules of the service. The maintainer decided Annex C items 178, 182 and 184 on 2026-12-22; item 186 is open. The rows for hosted openings stay draft until v1.1. |
| Expected export of the catalog example, published with its IDS | Met | [expected/](../examples/expected), both schemas and the IDS |
| Version of the validation rules pinned | Met | [Validation pin](../export-acceptance.md#validation-pin). Decided 2026-12-22 (Annex C item 183). |
| Export in ifc-lite, IFC4 and IFC4.3, beside `IfcCreator`, with the settable attributes and the encoding of ISO 10303-21 | **Pending** | Missing: the export modules and the `convert` command of ifc-lite's CLI. Written, not merged, with a test for each and a check of the exports with IfcOpenShell. |
| Export checked against the EN 17549-2 subset | Partly | [Requirements E1 to E8](../export-acceptance.md#the-en-17549-2-subset) rest on public sources, since we have not read the standard. `check-ifc.mjs` checks them on the expected files. **Pending** for the export of ifc-lite. |
| Flex panel in the viewer | **Pending** | Written, not merged: the inputs of a selected object with their units and limits, and a preview of a change. It does not write the change to the file. |
| Placement tools through draft layers | Open | Nothing to show yet. |
| Python wheel with a writer of baked layers | Met in the repository, not released | The [wheel](../../python/README.md) over the crate has `bake` and `write_layer`, and its tests run in CI on Linux, macOS and Windows. The verifier of the examples, which shares no code with the crate, reads the layers that the tests of the crate write. |
| Conformance suite in the wheel and in the npm package | Met in the repository, not released | `python -m ifcx_param.conformance` and `ifcx-param conformance` run the vector files against their own evaluator or another program ([wheel](../../python/README.md#conformance-suite)). Cases that need the two IFCX example files count as not yet run there. |
| `Kernel` and the wheel, checked again at this exit ([ADR 0022](../adr/implementation/0022-python-exposure.md)) | **Pending** | `Kernel` has `difference` and `union` only. The wheel has no kernel: an instance that needs one is pending and has no mesh. The first release ships so and says it in its [README](../../python/README.md) (the maintainer, 2026-12-22). How a later one gets a kernel is open. |

## Known limitations

- **One reading of the mapping.** The expected facts behind the IDS and the script come from the author of the
  reference exporter, and the two share some code
  ([what they share](../export-acceptance.md#the-ids-and-the-script)). ifc-lite's export will be the first by
  another program.
- **One property set of IFC4 is not checked.** A rule of the service cannot read its own table for
  `Pset_ElectricalDeviceCommon` ([gap in the pin](../export-acceptance.md#validation-pin)). The vehicle charger
  uses that set.
- **No claim on EN 17549-2.** The export is not a file of that standard.

## Open M1d items

| Item | Owner |
|---|---|
| IFC4 and IFC4.3 export, `convert` in the CLI, and the same GlobalIds in two exports. Written, not merged | ifc-lite, after its move to 0.5.0 |
| The export of ifc-lite run through the pinned checks, the IDS and `check-ifc.mjs`, from baked data and with the evaluator | ifc-lite, with the tools of this repository |
| Baked files of the three ETIM MC products from a released command, published with their expected exports and IDS | the files: ifc-lite's batch CLI ([M1b](m1b-exit.md#open-m1b-items)); the exports: this repository |
| Upload of the exports to the buildingSMART validation service | the maintainer |
| Flex panel. Written, not merged | ifc-lite |
| Placement tools | ifc-lite |
| First release of the wheel on PyPI, with 0.6.0. It waits for the [licence of the stock schemas](../../python/THIRD-PARTY.md#stock-schemas) | the maintainer |
| A kernel for the booleans in the wheel, after its first release | this repository and ifc-lite |
| Annex C item 186, the first storey and building of a file | the maintainer |
| Announcement of v1.0, after M1a and M1b | the maintainer |

## M1d pull requests

In this repository. The rules on materials and swept solids in an export came with the authoring tasks in the
[M1b record](m1b-exit.md#m1b-pull-requests).

| Scope | Pull requests |
|---|---|
| Export mapping confirmed | #131 |
| Validation pin and EN 17549-2 subset | #132 |
| Reference exporter, expected files, IDS and scripts | #133 |
| Layer writer, hashes of generated children by their use site | #118 |
| Python wheel, suite in both packages, workflow for PyPI | #121 |

In ifc-lite: **Pending**, none is merged.
