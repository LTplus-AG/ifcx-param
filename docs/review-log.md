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
  documentation of IFC4 ADD2 TC1 and IFC4.3 ADD2 and against `ifc-gherkin-rules` at commit `981a2066`. A new
  exporter that follows the corrected rows wrote the catalog example in both schemas. The checks of
  the validation service, run locally, gave no error: schema and EXPRESS rules, header policy, and the rules
  with IfcOpenShell 0.8.6 (build `8b5b400`, the one the service uses). The rules gave 3 warnings in IFC4 and 7 in
  IFC4.3, all expected. The elbow and the reference definitions were not exported.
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
- The casement example has not been exported to IFC.
- The buildingSMART validation service itself, the website, has not been run on any export: only its checks were, locally.
