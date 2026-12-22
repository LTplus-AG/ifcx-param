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
  definition. The products in `reference/` were
  not exported, since no baked file of them exists yet.
- **IDS and script, 2026-12-22.** [make-ids.mjs](examples/tools/make-ids.mjs) wrote an IDS for 61 inputs: the
  54 that export without an error in both schemas or one, and seven with a part that must not be exported.
  buildingSMART's `ids-tool` 1.0.126 found no fault in them, and ifctester 0.9.0 passed the exports of each. Of the 51
  faults of [broken-exports.mjs](examples/tools/broken-exports.mjs), in both schemas, the script found all, and
  ifctester the 25 that the IDS states. The script also noticed each of about 3,500 changes of one parameter of the two expected files.
- **ifc-lite parser.** Beyond the `check-ifclite.mjs` run in
  [examples/README.md](examples/README.md), a further run of ifc-lite's IFCX parser read both
  files with no warnings and gave the same result with the two files loaded in either order.
  That run predates the move to the `ifcxparam::` prefix, when the parser skipped the keys as
  `ifclite::` keys. With `ifcxparam::` keys it turns them into property sets
  ([implementation plan](implementation.md#type-nodes-and-properties-in-ifc-lite)).

## Not run

- No conforming evaluator or conformance suite exists, so nothing has been checked against one.
- wasm32: no geometry bake has run there. The reference math library has (the M0 experiment,
  [research note 09](research/09-maths-library-experiment.md), and its tests in CI), and ifc-lite's
  geometry calls ran on fixed cases in
  [ifc-lite#13003](https://github.com/LTplus-AG/ifc-lite/pull/13003).
- The opening of the casement example has not been exported to IFC: openings are v1.1.
- The buildingSMART validation service itself, the website, has not been run on any export: only its checks were, locally.
