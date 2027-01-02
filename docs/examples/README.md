# ifcx-param examples

Definitions, data packages and two IFCX files that follow the
[spec sketch](../spec-sketch.md). Start with the basin: [wall-basin.json](wall-basin.json) is
its definition and [catalog-products.ifcx](catalog-products.ifcx) the file that carries it. A
manufacturer would write the source documents and export catalog rows from its product data. A
tool produces the canonical bytes, the digests and the exact numbers in test expectations, such
as `-0.45999999999999996`, the double that `-(0.16 + 0.3)` gives.

| File | Release | Form | Notes |
|---|---|---|---|
| [wall-basin.json](wall-basin.json) | v1.0 | source | Worked example: ETIM MC000287 classification and frame, catalog table, optional input, ports with `code`, two envelopes, no host. |
| [wall-basin-catalog.json](wall-basin-catalog.json) | v1.0 | canonical | Catalog package: `input` columns, a null cell, `article`, `gtin`, `gln`, `status`, `successor`, `validFrom`, `validTo` and `text` roles, and a `property` column. |
| [pipe-elbow.json](pipe-elbow.json) | v1.0 | source | Pinned lookup package, revolve, origin at the centreline intersection, two ports, nominal diameter under the publisher key `org.example::prop::NominalDiameter`. |
| [pipe-elbow-dims.json](pipe-elbow-dims.json) | v1.0 | canonical | Lookup package with `keys` and `lookup` columns, read by the elbow. |
| [lever-handle.json](lever-handle.json) | v1.0 | canonical | Nested hardware. Pinned by the window and the door. |
| [splitter-silencer.json](splitter-silencer.json) | v1.0 | source | Synthetic rectangular splitter silencer with the structure of a VDI 3805 Part 14 product, for the [ISO 16757 comparison](../research/10-iso-16757-comparison.md); all names and values are invented. Shows a size list as checks, `repeat` of splitters, rectangular duct ports, computed article number and weight. Size lists are checks until the tools load `steps` and `allowed`; a port's `size` and `height` carry its width and height (spec Annex C item 78). Not baked into an IFCX file. |
| [catalog-products.ifcx](catalog-products.ifcx) | v1.0 | | Three basins (two rows, one shared baked `Body`) and one elbow, with type nodes, classification, catalog fields, ports, `Clearance` envelopes, embedded definitions and both packages. No imports. |
| [expected/](expected) | v1.0 | | The IFC4 and IFC4X3_ADD2 files that the [reference exporter](tools/export-ifc.mjs) writes from `catalog-products.ifcx`, and the [IDS](../export-acceptance.md#the-ids-and-the-script) for them. |
| [casement-window.json](casement-window.json) | v1.1 preview | source | Hosted window: datums, slot, keyed handles, `Void`, plan symbols. |
| [casement-in-wall.ifcx](casement-in-wall.ifcx) | v1.1 preview | | Window in a plain wall: `BodyBase`, cut `Body`, `Void`, generated handles, embedded window and handle definitions. No imports. |
| [interior-door.json](interior-door.json) | v1.1 preview | source | Hosted door with handing, two shared handles, plan symbols and a catalog package. |
| [interior-door-catalog.json](interior-door-catalog.json) | v1.0 (used by the v1.1 preview) | canonical | Catalog package with `input` and `article` columns. |
| [wall.json](wall.json) | v1.2 draft | source | Path input, layer set, levels, join clips, interface output. |
| [railing.json](railing.json) | v1.3 draft | source | Path functions, nested `repeat` over `element`. |
| [stair.json](stair.json) | v1.3 draft | source | Derived pitch frame, nested elements. |

[host-exchange/](host-exchange/from-host.json) holds one example of each message of the draft
[host exchange contract](../host-exchange.md), which is not part of v1.0.

[sheets/](sheets/lever-handle.md) holds spec sheets for the [authoring evals](../../evals/README.md): a
paragraph that fixes a product's ids, sizes and frame without its definition. The lever handle has one.

Each document declares `form` and `kind` and is identified by `id` and `version`. Source
documents write expressions as text with a leading `=`
([Expression forms](../spec-sketch.md#expression-forms)). Canonical documents are RFC 8785 bytes
and must not be reformatted, since their digests are over exactly those bytes. The IFCX files
embed the canonical form of every definition and package they use.

Each document's `language` names the lowest release whose constructs it uses
([Release](../spec-sketch.md#definition-documents)); a later one would load with a lint warning.
The basin, elbow, handle and the three packages declare `ifcx-param/1.0`, the window and door
`ifcx-param/1.1`, the wall `ifcx-param/1.2`, and the railing and stair `ifcx-param/1.3`. A derived
record's `language` is its definition's.

The scripts that generate and check these files are in [tools/](tools/README.md).

## Licence

The example files in this folder are [CC0 1.0](../../LICENSE-CC0-1.0.txt): copy and change them as you like. Where a definition
still says `Apache-2.0` in `licence`, CC0 applies all the same. The scripts in `tools/` are MPL-2.0. Not covered are the
ETIM codes in the basin, the elbow and the files made from them, and the stock schema entries in the two IFCX files
([details](../README.md#licence)).

## Plan symbols

The [door](plans/door.svg) and [window](plans/window.svg) show the baked line strips,
including the eight straight segments of each quarter turn. The wall is shaded for context.
Run `node tools/check-plans.mjs` here to compare the two JavaScript evaluators and check
the drawings. Add `--write` to refresh both SVGs. CI gives the same checker the layers
written by the [Rust acceptance cases](../../rust/param/tests/layer/openings.rs).

The door uses row `T0921` and the window uses `W09H12`. Both stand in one 5 m by 3 m
wall, 300 mm thick. The openings leave 4.5 − 0.3 × (0.985 × 2.11 + 0.9 × 1.2) = 3.552495 m³.
The extra 10 mm of each cutter beyond the wall faces removes nothing. The door opens along its
local +Y; opening to the other side of the wall places the same product turned 180° about Z.
Door cuts at 4, 1400, 2080 and 2200 mm pass through the undercut below the leaf (jambs only),
through the leaf, through the solid head (full frame depth across the opening) and above the head.
The window starts 900 mm above the floor. Cuts at 800, 930, 1300 and 2200 mm pass below the sill,
through the sill, through the glazing and above the head. At 930 mm the cut crosses only the sill,
but the swing still shows the sash projected from above. Changing the cut leaves the body key alone.

## What was run

Steps 2 to 5 ran again on 2026-12-22 on the current files, and the results below are from that run.
The commands print how many checks or cases they ran.
All five steps ran on 2026-12-04, in a standalone copy of this folder,
following [tools/README.md](tools/README.md). Every step ran offline after the stock schemas
(`ifc@v5a`, `prop@v5a`, `usd@v1`) were fetched once from ifcx.dev; the build copies them
inline and the files carry no imports.

1. **Generation.** `node tools/build.mjs . "$EXT/schemas" "$EXT/build.log"`. All 7 source
   definitions lower without error (wall 22, railing 33, stair 47, window 159, door 97, basin
   29, elbow 25 expressions). The 24 flex cases of the basin, elbow, window and door pass
   bit-exact with the example evaluator, the window's and door's with the host
   context each case states. The self-test runs those of the stair and the silencer. The tools do
   not run the flex cases of the wall and the railing, which use functions they lack.
   A second run matched the committed files byte for byte.
2. **Recomputation from the file alone.** `node tools/verify.mjs <file.ifcx>`
   ([what it checks](tools/README.md#what-verifymjs-checks)):

   ```
   catalog-products.ifcx: 0 failures
   casement-in-wall.ifcx: 0 failures
     generated child handle:sash1 -> c79d1f0d-8531-5a03-ac5b-b70f4e291478, GlobalId 37dHyDXJ5Q0wnRjmzEAHHu
   ```

   `node tools/selftest.mjs .` ([cases](tools/selftest.mjs)): every case
   is caught or correctly ignored as stated, `0 disagreements`, exit 0. The
   [lowering vectors](../../spec/vectors/lowering.json) check the lowering besides. `build.mjs` and `verify.mjs` share
   code, so a pass shows that the files are consistent with that code, not that the code follows
   the sketch. A separate program written from the sketch alone is the cross-check.
3. **ifc-lite parser.** ifc-lite is an open-source IFC toolkit.
   `IFCX_DIST=<dist> node tools/check-ifclite.mjs <file.ifcx>` with `parseIfcx` from a
   `packages/ifcx/dist` built from ifc-lite's `packages/ifcx` prints entity counts, the
   DefinesByType link and the meshes:

   ```
   catalog-products.ifcx
   entities 11 {"IfcSanitaryTerminalType":2,"IfcSanitaryTerminal":3,"IfcPipeFittingType":1,"IfcPipeFitting":1,"IfcBuildingStorey":1,"IfcProject":1,"IfcMaterial":2}
   type IfcSanitaryTerminalType B600 -> DefinesByType ["IfcSanitaryTerminal 039e09fd-5c07-5fb4-887b-a3f57836d52d","IfcSanitaryTerminal 74f8b4d8-c6df-507c-9b9f-9762d242e4b4"]
   type IfcSanitaryTerminalType B500 -> DefinesByType ["IfcSanitaryTerminal 2a59e2e1-d450-51d9-900d-6e0577513701"]
   type IfcPipeFittingType DN25-90 -> DefinesByType ["IfcPipeFitting 49944fa3-d8dd-5288-9999-470987ca4985"]
   meshes 4   (3 basins: 74 vertices, 140 triangles each; elbow: 576 vertices, 1152 triangles)

   casement-in-wall.ifcx
   entities 10 {"IfcWindowType":1,"IfcDiscreteAccessory":2,"IfcWindow":1,"IfcWall":1,"IfcProject":1,"IfcMaterial":4}
   type IfcWindowType W15H12 -> DefinesByType ["IfcWindow aad3cf1a-bd58-4c55-825a-21ebfacaa264"]
   meshes 5   (wall 32/48, window 104/156 and 16/24, handles 24/36 twice)
   ```

   `Clearance` children carry `usd::usdgeom::visibility` set to `invisible` and produce no render mesh.
4. **bSI reference validator**, buildingSMART/IFC5-development at 1a63082:
   `tools/check-bsi.mts` on each file and `tools/check-bsi-federate.mts` on both.

   ```
   catalog-products.ifcx: validator errors: 0, exit 0
   casement-in-wall.ifcx: validator errors: 0, exit 0
   example-catalog-products then example-casement-in-wall: loaded, roots 2
   example-casement-in-wall then example-catalog-products: loaded, roots 2
   ```

   The validator checks attribute values against their schemas (types and array items); it
   checks nothing about parametric meaning. The two files carry identical descriptors for the 15 schema keys they share. With the
   inline `ifcxparam::derived` or `usd::usdgeom::mesh` schema removed, each file's check
   exits 1.
5. `python3 -m json.tool` on all 19 files: all parse.
6. **IFC export**, on 2026-12-22. `node tools/check-export.mjs .` writes the catalog file and 72 edits of it in both
   schemas and compares the first two with [expected/](expected): `605 checks, 0 failures`. The checks of the
   buildingSMART validation service on these files are in the [review log](../review-log.md).
   `node tools/check-acceptance.mjs .` checks them against the IFCX file, and that it finds faults: `3984 checks, 0 failures`.

Mesh checks against the hand numbers, from the `mesh … volume` lines that step 1 writes to
`$EXT/build.log` (signed volume of the baked triangles): basin `B600` 0.043440 m³
(analytic 0.043441, the tail is a 32-gon); elbow 6.580e-6 m³ (Pappus 6.666e-6, 8 × 32 segments);
window frame 0.04704 m³ and glass 0.0244224 m³, both exact; wall 4.5 m³ uncut, 3.96 m³ cut.

## Open points

M0 and M1a are [milestones](../implementation.md#milestones) of the implementation plan; neither
has a date.

1. **Closed in ifc-lite: type links and type geometry.** ifc-lite reads the basin and elbow type
   nodes as types, shows stored parameter values as properties
   ([#14254](https://github.com/LTplus-AG/ifc-lite/pull/14254)) and draws type geometry at
   occurrences only ([#14261](https://github.com/LTplus-AG/ifc-lite/pull/14261)).
2. **Closed in ifc-lite: the elbow's data package.** ifc-lite resolves the package `copper-elbow-dims` that the stamp names and
   evaluates the elbow to the source hash of its record.
3. **Illustrative values.** Every value was computed with V8's `Math.sin`, `Math.cos` and
   `Math.tan`, not the reference math library ([ADR 0004](../adr/0004-numeric-determinism.md)), and with a lowering
   that M0 will fix.
   Digests, the elbow's 45° setback and the meshes will change. Meshes are rounded to 1 µm
   with the [segment-count rule](../../spec/ops.md#tessellation)'s 32 and 8 × 32 counts; the
   [mesh rules](../../spec/ops.md#status-of-the-meshes) say which example meshes follow them.
4. **2D bake carrier.** Curves of several styles go into one child per style (Annex C item 28);
   the carrier is written in M2, so the v1.1 preview bakes `Body` only; `FootPrint@PLAN_VIEW` is not in the file.
5. **Properties `prop@v5a` lacks.** The elbow's nominal diameter uses the publisher key
   `org.example::prop::NominalDiameter`, declared inline (Real, Length), until a standard key
   exists. `Elevation`, `NumberOfRiser`, `NumberOfTreads`, `RiserHeight` and `TreadLength` in
   the v1.2 and v1.3 drafts are also absent from `prop@v5a` and use `org.example::prop::` keys;
   no IFCX file carries those drafts, so no schema for them is declared.
6. **ETIM choices not verified against MC data.** The elbow's connection type `CT000017`
   (pipe sleeve), every `nominalSize` string and the basin's port codes are plausible
   readings, not checked against a manufacturer's MC export. The basin's waste port names no
   connection type, since ETIM links none to MC000287. The bSDD `etim-mc/2025` list has no
   copper pipe elbow class, so the elbow has no `classification`. The basin is a solid box
   with example data; it shows the carrier, not MC conformance.
7. **URIs.** `example.org/*` URIs resolve nowhere. The material class URIs for CERAMIC and
   COPPER are unchecked. GTIN and GLN values use the GS1 demonstration prefix 952.
8. **Hand conventions.** The door opens along its local +Y and maps `hinge` (looking in the
   opening direction) to `IfcDoorTypeOperationEnum` `SINGLE_SWING_LEFT`/`RIGHT`, matching IFC's
   local-axis convention; an opposite swing is placed turned 180° about Z in the wall. The window
   also opens along its local +Y with `opening` naming the hinge side looking in the opening
   direction (from the exterior), but window panel operation (`IfcWindowPanelProperties` /
   `IfcWindowPanelOperationEnum`) is not mapped because IFC stores it per panel rather than on
   `IfcWindowType`. Regional handing standards such as EN 12519 (viewed from the pull side) are
   not mapped.
9. **v1.2 and v1.3 drafts.** Findings against `wall.json`, `railing.json` and `stair.json`
   wait until those releases are planned: the wall needs the join seam to supply `joins`
   and an op that outlines a layer band in plan; the stair's tread class and stringer are
   placeholders; the railing assumes `frameAt` clamps `s` within 1e-9 m of the path ends.
10. **Hash cases no example covers.** The `sourceHash` rules for a mirrored child
    (`handedness: mirrored`), a context read by a bare name and a context read only by
    `isBound` have no example and no hash vector. Non-empty slot `values` have vectors only.
11. **Core schema.** The tools' core schema equals the published
    [core-1.ifcx](../../spec/schemas/core-1.ifcx), `ifcxparam::mesh` and catalog `accessories`
    included, but no example writes either.
