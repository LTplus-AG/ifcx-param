# What was run

No person or organisation outside the project has reviewed this work.

## Checks anyone can rerun from this folder

The scripts and commands are in [examples/tools/](examples/tools/README.md), and each step with
its outputs is in [What was run](examples/README.md#what-was-run). One step needs a checkout of
the public IFC5 reference validator (buildingSMART/IFC5-development).

The build and the check script share code, so a passing check shows that the files are
self-consistent, not that they follow the sketch. Every digest is illustrative and will change.

## Checks that ran but whose code is not in this folder

The code and outputs of these runs are not published, and none is an outside review.

- **A second program written from the spec sketch.** Its author did not read the example tools.
  It reproduced the embedded documents, pins, hashes, baked paths and the v1.0 flex cases. It
  reproduced the meshes only where the sketch gives a rule; those rules describe what the example
  scripts write, so mesh agreement is weak evidence. It used the platform maths library, so
  trigonometry is not pinned. Agreement with illustrative values is not conformance: no
  specification or suite exists to conform to.
- **IFC export.** A script following the [export mapping](export-ifc4.md) exported the catalog
  example as IFC4 and IFC4X3_ADD2; IfcOpenShell 0.8.2 validation reported 0 issues for both. The
  run covers one file and predates the check of the mapping.
- **Check of the export mapping, 2026-12-22.** Every v1.0 row was read against the published EXPRESS files and
  documentation of IFC4 ADD2 TC1 and IFC4.3 ADD2 and against `ifc-gherkin-rules` at commit `981a2066`. The
  [reference exporter](examples/tools/export-ifc.mjs) then wrote 136 files: the catalog example, 66 edits of it for rows it
  does not reach, and the casement example without its opening, each in both schemas. `validate-ifc.py` at the
  [pinned versions](export-acceptance.md#validation-pin) gave no error and no unlisted warning on any. Eight files broken by
  hand each failed. What each schema deprecates was read from the pages of all 134 settable classes, their types and their
  enumerations. Rule PSE001 cannot check `Pset_ElectricalDeviceCommon` in IFC4. A tread of the stair example, an `IfcMember`
  directly below an `IfcStair`, gives a warning of rule BLT003 that is not on the list; this is open until M2 bakes that
  definition. The products in `reference/` were exported in a run of their own, below.
- **IDS and script, 2026-12-22.** [make-ids.mjs](examples/tools/make-ids.mjs) wrote an IDS for 61 inputs: the
  54 that export without an error in both schemas or one, and seven with a part that must not be exported.
  buildingSMART's `ids-tool` 1.0.126 found no fault in them, and ifctester 0.9.0 passed the exports of each. Of the 51
  faults of [broken-exports.mjs](examples/tools/broken-exports.mjs), in both schemas, the script found all, and
  ifctester the 25 that the IDS states. The script also noticed each of about 3,500 changes of one parameter of the two expected files.
- **Expected files checked again, 2026-12-22.** The basins' meshes in [expected/](examples/expected) changed after the two
  runs above, so both IFC files were run again, with the files of commit `758a2d92`. `validate-ifc.py` at the same pinned
  versions, with Python 3.12.13: 106 rules on each file, no error, 3 warnings for IFC4 (GRF003 once, IFC106 twice) and 7 for IFC4.3 (the
  same and IFC430 four times), all listed. ifctester 0.9.0 with ifcopenshell 0.9.0.post1: all 28 specifications with 208
  requirements pass for each file. `ids-tool` 1.0.126 found no fault in the IDS. This is no run of the validation service itself.
- **Reference products exported, 2026-12-22.** The reference exporter wrote 8 files, IFC4 and IFC4.3 for each of four baked
  files: the charging device, the duct valve and the expansion vessel of [reference/](../reference/README.md), ten rows
  each, and the wall basin, three rows. The baked files come from the batch command of ifc-lite's importer, with ifc-lite's
  kernel and a build of `ifcx-param` 0.5.0 from before its release. That command is not released, and neither its files nor
  the exports are in this repository.
  With the tools of commit `758a2d92`:
  - The export gave no error. The definition of the vessel names one standard property for the volume in each schema. The nine
    vessels with a volume have the one of the target schema, and the export reported the other one as not in it.
  - `verify.mjs` found no fault in the four IFCX files, and `check-ifc.mjs` none in the eight exports.
  - `validate-ifc.py` at the same pinned versions: 106 rules on each file, no error and no unlisted warning. Rule PSE001 did
    not check `Pset_ElectricalDeviceCommon` in the IFC4 file of the charging device.
  - `ids-tool` 1.0.126 found no fault in the four IDS files, and ifctester 0.9.0 passed the eight exports.

  Not run: the validation service itself, and an export with an evaluator.
- **From an ETIM file to IFC, 2027-01-01.** `make-xchange.mjs` wrote an ETIM xChange V2.0 file of the ten invented products of
  each [reference catalogue](../reference/README.md#expected-files). Released tools did the rest: `@ifc-lite/cli`
  0.60.0 with `ifcx-param` 0.6.0. `param import-etim` and `param batch` turned all 30 products into baked IFCX, and
  `convert` wrote IFC4 and IFC4.3 from the stored geometry and, with the evaluator, as solids. The same exports were made of the
  catalog example.
  - The ETIM files are valid against the schema V2.0 of ETIM International, without its checks of text formats.
  - `verify.mjs` found no fault in the three baked files. Their rows are those of the catalogues, but for the two
    values that the ETIM class of the charging device lacks.
  - `check-ifc.mjs` found no fault in the 16 exports of ifc-lite, with `--any-geometry` for the 8 with solids.
    Two exports of one file had the same GlobalIds.
  - `validate-ifc.py` at the pinned versions, on Linux, over these 16 and the 6 of the reference exporter: 106
    rules on each file, no error and no unlisted warning. Rule PSE001 did not check
    `Pset_ElectricalDeviceCommon` in the IFC4 files of the charging device.
  - ifctester 0.9.0 passed all 22 files against their IDS.

  These files were not uploaded to the validation service itself.
- **ifc-lite parser.** Beyond the `check-ifclite.mjs` run in
  [examples/README.md](examples/README.md), a further run of ifc-lite's IFCX parser read both
  files with no warnings and gave the same result with the two files loaded in either order.
  That run predates the move to the `ifcxparam::` prefix, when the parser skipped the keys as
  `ifclite::` keys. With `ifcxparam::` keys it turns them into property sets
  ([implementation plan](implementation.md#type-nodes-and-properties-in-ifc-lite)).

## Not run

- No evaluator from outside has run the [conformance suite](../npm/README.md#conformance-suite). The
  [reference evaluator](../rust/param/README.md) has, and [`param-ts`](../ts/README.md), written by the same
  maintainer's tools, runs the vectors it can without a kernel.
- wasm32: no cut by a real kernel has run there from this repository. CI runs every test of the crate on
  `wasm32-wasip1`, and the wall basin, the lever handle and the catalog products bake there to their stored
  meshes. The tests of `difference` and `union` have a stand-in for the kernel. ifc-lite's geometry calls ran on
  fixed cases in
  [ifc-lite#13003](https://github.com/LTplus-AG/ifc-lite/pull/13003).
- The opening of the casement example has not been exported to IFC: openings are v1.1.
- The files of the reference exporter have not been run in the buildingSMART validation service itself, the website:
  only its checks were, locally. Files of ifc-lite have: on 2026-12-30 the service passed 16 of them, the catalog
  example and the three reference products in both schemas, each with stored geometry and as solids, for syntax,
  schema and normative rules. The twelve of the reference products came from a build before the release 0.60.0, not from
  the files published here. It gave warnings on industry practice
  ([ifc-lite's record](https://github.com/LTplus-AG/ifc-lite/blob/main/docs/guide/parametric-products.md#download-reference-files), with a list of the files by SHA-256).
