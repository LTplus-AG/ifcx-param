# M1b exit record

The [M1b exit criteria](../implementation.md#milestones) as checked on 2026-12-22, with ifc-lite at
`833050bb27`. Trackers: [#94](https://github.com/LTplus-AG/ifcx-param/issues/94) and the pull requests
[below](#m1b-pull-requests).

**M1b is open** on five points:

- ifc-lite's side of the catalogue is written but not merged: products checked against their data
  packages, the ETIM MC importer and the batch CLI. ifc-lite's `main` uses `ifcx-param` 0.4.0 and has still to
  move to 0.5.0, which is on crates.io and npm;
- the authoring evals have one attempt for each of the three tasks that write a whole product, a basin, an
  elbow and a silencer. All three passed, but three attempts of each are planned;
- the output grant has had no legal review;
- the three ETIM MC classes are provisional: no third party has picked them;
- the cells that say **Pending** wait for a merge and hold no result yet.

The [open M1b items](#open-m1b-items) name the owners. This record describes `main` with the pull
requests below merged. "Written, not merged" says that the code and its tests were read on a branch of
ifc-lite. It is no result.

| Criterion | Status | Evidence |
|---|---|---|
| `catalog-products.ifcx` evaluates and its stamps match | Met in the crate. **Pending** in ifc-lite | [Below](#catalog-products-evaluated). |
| A package change (article, GTIN, status) repins type nodes and changes no definition pin and no `sourceHash` | Met | Scenario "a new article number, GTIN and status in a catalog package" in [hashes.json](../../spec/vectors/hashes.json): the two packages have different digests, so the pin on the type node changes, and `inputsHash` and `sourceHash` of the basin stay the same. A definition names the [family](../spec-sketch.md#annex-c-open-items) of its packages (item 9) and no digest of one, so its own digest cannot change. |
| The basin and its package render in the viewer | **Pending** | Missing: ifc-lite's check of catalogue products against their data packages. Written, not merged: a test of the viewer opens `catalog-products.ifcx`, finds the three basins and the elbow at their sizes from their stored geometry, and evaluates each to the source hash of its record. |
| Three ETIM MC definitions pass their flex cases | Met | [Below](#the-three-reference-definitions). |
| The importer and the batch CLI produce them from MC data | **Pending** | Missing: `param import-etim` and `param batch` in ifc-lite's CLI. Written, not merged: a test for each of the three definitions imports invented products from an ETIM xChange V2.0 file, and one writes them as an IFCX file and reads it back. No real manufacturer file was tried. |
| Contract draft published | Met | [Host exchange contract](../host-exchange.md), draft 0, with its [schema](../../spec/schemas/host-exchange-0.schema.json) and an example of each message, checked by `spec/tools/check.mjs` ([#102](https://github.com/LTplus-AG/ifcx-param/pull/102)). No loader and no host adapter reads it yet. |

## Conformance counts

The tests of the crate named here run with the suite, so their run and the counts of each vector file are
in the [M1a record](m1a-exit.md#conformance-counts).

These run in the job "Docs and examples" of the same run:

| Command | Result |
|---|---|
| `node tools/check-reference.mjs ../../reference` in `docs/examples` | 637 checks, 0 failures |
| `node tools/verify.mjs catalog-products.ifcx` in `docs/examples` | 0 failures |
| `node tools/hashes.mjs` in `spec` | 190 hash cases, 17 record examples, 0 failures |

## catalog-products evaluated

The file has three basins of two types, whose type nodes name a row of a catalogue package, and one
elbow, whose definition looks its sizes up in a data package.

| What | Where |
|---|---|
| `inputsHash` of a B600 basin, a B500 basin and the elbow, equal to the file | [hashes.json](../../spec/vectors/hashes.json) |
| `sourceHash`, `dependencies` and `portsDigest` of B600 and of the elbow, `sourceHash` of B500 | the same |
| Three basins and the elbow evaluated from their stored values and baked again: each `sourceHash`, and the path, mesh, digest and material of each baked child | `the_catalog_products_bake_as_stored` in [bake.rs](../../rust/param/tests/bake.rs) |
| The derived record of B600 but for the version of the evaluator: ports, `dependencies`, `sourceHash`, `portsDigest` and every `outputDigest` | `the_basin_bakes_as_the_example`, the same file |
| The whole file written again from its inputs, equal but for the evaluator it names | `the_example_is_written_again` in [layer.rs](../../rust/param/tests/layer.rs) |
| The type nodes of B600 and B500, written from their rows | `the_rows_of_the_example_give_its_type_nodes` in [type_node.rs](../../rust/param/tests/type_node.rs) |

## The three reference definitions

[reference/](../../reference/README.md) holds a definition, a catalogue package and an importer profile for
each class. The products are invented, and none of it was tested on real manufacturer data.

| Product | ETIM MC class | Test in [package.rs](../../rust/param/tests/package.rs) |
|---|---|---|
| Vehicle charger | MC000481 version 1 | `the_reference_charging_device_takes_its_package` |
| Expansion vessel | MC000037 version 2 | `the_reference_expansion_vessel_takes_its_package` |
| Non-return valve for a round duct | MC000092 version 3 | `the_reference_duct_valve_takes_its_package` |

Each test runs all flex cases of the definition in the crate and checks that the package fits it.
`check-reference.mjs` runs the flex cases again in the example tools, evaluates every row and compares
where the solids are with the sizes it expects.

## Known limitations

- **The axes of ETIM's drawings are our reading.** Their sources disagree
  ([research note 11](../research/11-etim-mc-classes-and-xchange.md)). A profile marks each reading that
  is not confirmed, and the importer asks before it uses one that could move a point to the wrong place.
- **A material or a slot of an occurrence that no row has** is valid and gets no warning (provisional,
  Annex C item 153).
- **An accessory is chosen by a type-scoped input only** (Annex C item 69).

## Open M1b items

| Item | Owner |
|---|---|
| Products of a catalogue checked against their packages, in the viewer too. An occurrence that matches no row is an error and keeps its last valid geometry. Written, not merged | ifc-lite, after its move to 0.5.0 |
| The ports of an object that is only read, checked against `portsDigest`. Written, not merged | ifc-lite, after its move to 0.5.0 |
| ETIM MC importer, which can also split a catalogue into several packages. Written, not merged | ifc-lite, after its move to 0.5.0 |
| Batch CLI. Written, not merged. It does not take definitions with nested products, slots, supplied meshes, lookup packages, a context or inputs that each occurrence sets | ifc-lite, after its move to 0.5.0 |
| Authoring evals over the v1.0 examples. The [results of 2026-12-18](../../evals/results/2026-12-18.md) cover the lever handle, an upstand added to the basin, repairs and explanations. Those of [2026-12-22](../../evals/results/2026-12-22.md) cover a basin, an elbow and a silencer written from their data sheets, with one attempt each, all passed. Missing: the three attempts of each that the [tasks](../../evals/README.md) plan | this repository |
| Legal review of the output grant ([ADR 0018](../adr/0018-licence-and-output-grant.md)), before the first definitions are published. Until then the reference products stay marked as examples | the maintainer |
| Three ETIM MC classes picked by ETIM or another third party, before v1.0 is announced | the maintainer |

## M1b pull requests

In this repository, in groups. #107, #109 and #111 also hold work of M1a. The ETIM codes of the example
basin and the new bake of the basins are in the [M1a record](m1a-exit.md#m1a-pull-requests).

| Scope | Pull requests |
|---|---|
| ETIM MC classes and exchange format | #96 |
| Draft host exchange contract | #102 |
| Data packages, rows as type nodes, tables that check themselves | #106, #111, #112, #124, #125 |
| `Clearance` envelopes with `cutOut`, lint of `frameConvention` | #107 |
| Ports: closed sets, cable fields, alternating or direct current, digest | #109, #122 |
| Three reference definitions | #113 |
| Authoring tasks for whole products, rules on materials and swept solids in an export | #137 |

In ifc-lite: **Pending**, none is merged.
