# M1b exit record

The [M1b exit criteria](../implementation.md#milestones) were first checked on 2026-12-22, with
ifc-lite at `833050bb27`. On 2026-12-29 we compared ifcx-param at `8b852812` with the merged code,
tests and examples in ifc-lite at `61e204b44e5`, which uses `ifcx-param` 0.5.0. On 2027-01-01 we ran the open items on
ifc-lite's `main` at `5015ecc04499`, which uses 0.6.0 ([runs](#runs-of-2027-01-01)).
Trackers: [#94](https://github.com/LTplus-AG/ifcx-param/issues/94) and the pull requests
[below](#m1b-pull-requests).

**M1b is open** on one point: the legal review of the output grant, which is the maintainer's
([open M1b items](#open-m1b-items)).

| Criterion | Status | Evidence |
|---|---|---|
| `catalog-products.ifcx` evaluates and its stamps match | Met in the crate and in ifc-lite | [Below](#catalog-products-evaluated). |
| A package change (article, GTIN, status) repins type nodes and changes no definition pin and no `sourceHash` | Met | Scenario "a new article number, GTIN and status in a catalog package" in [hashes.json](../../spec/vectors/hashes.json): the two packages have different digests, so the pin on the type node changes, and `inputsHash` and `sourceHash` of the basin stay the same. A definition names the [family](../spec-sketch.md#annex-c-open-items) of its packages (item 9) and no digest of one, so its own digest cannot change. |
| The basin and its package render in the viewer | Met | `useIfcFederation.paramCatalog.test.tsx` in ifc-lite, run on 2027-01-01 with the real loader, worker client and wasm, the worker body in process: the three basins and the elbow appear at their sizes, each evaluates to the source hash of its record, and a type that takes another row gives its basins the new size. |
| Three ETIM MC definitions pass their flex cases | Met | [Below](#the-three-reference-definitions). |
| The importer and the batch CLI produce them from MC data | Met | `param import-etim` and `param batch` turned an invented ETIM xChange V2.0 file of each class into baked files, ten products each, with the released `@ifc-lite/cli` 0.60.0 and with `main` ([runs](#runs-of-2027-01-01)). The files and the exports are published ([#165](https://github.com/LTplus-AG/ifcx-param/pull/165)). |
| Contract draft published | Met | [Host exchange contract](../host-exchange.md), draft 0, with its [schema](../../spec/schemas/host-exchange-0.schema.json) and an example of each message, checked by `spec/tools/check.mjs` ([#102](https://github.com/LTplus-AG/ifcx-param/pull/102)). No loader and no host adapter reads it yet. |

## Conformance counts

The tests of the crate named here run with the suite, so their run and the counts of each vector file are
in the [M1a record](m1a-exit.md#conformance-counts).

These run in the job "Docs and examples" of the same run:

| Command | Result |
|---|---|
| `node tools/check-reference.mjs ../../reference` in `docs/examples` | 637 checks, 0 failures |
| `node tools/verify.mjs catalog-products.ifcx` in `docs/examples` | 0 failures |
| `node tools/hashes.mjs` in `spec` | 247 hash cases, 17 record examples, 0 failures |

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

In ifc-lite the copy of the example is ours, byte for byte, with `bakeProfileDigest` on all four records. Its
[file test](https://github.com/LTplus-AG/ifc-lite/blob/5015ecc04499/rust/wasm-bindings/tests/ifcx_param_file.rs) evaluates all four occurrences against their
packages, and its viewer test evaluates and renders them ([runs](#runs-of-2027-01-01)).

The [baked-only reader tests](https://github.com/LTplus-AG/ifc-lite/blob/61e204b44e5/packages/ifcx/src/param/baked-nodes.test.ts#L315-L333)
check stored ports against `portsDigest` even when the definition is missing. A port fault leaves the
geometry visible.

## The three reference definitions

[reference/](../../reference/README.md) holds a definition, a catalogue package and an importer profile for
each class. This project chose the classes, and the products are its own examples: they are invented, and none of
it was tested on real manufacturer data. That a third party picks the classes is no condition of v1.0 any more
(the maintainer, 2026-12-22).

| Product | ETIM MC class | Test in [package.rs](../../rust/param/tests/package.rs) |
|---|---|---|
| Vehicle charger | MC000481 version 1 | `the_reference_charging_device_takes_its_package` |
| Expansion vessel | MC000037 version 2 | `the_reference_expansion_vessel_takes_its_package` |
| Non-return valve for a round duct | MC000092 version 3 | `the_reference_duct_valve_takes_its_package` |

Each test runs all flex cases of the definition in the crate and checks that the package fits it.
`check-reference.mjs` runs the flex cases again in the example tools, evaluates every row and compares
where the solids are with the sizes it expects.

## Runs of 2027-01-01

In ifc-lite at `5015ecc04499`, built from source on Linux and run on macOS with Node 22:

| What | Result |
|---|---|
| Invented ETIM xChange V2.0 files of the three classes through `param import-etim` and `param batch` | 30 of 30 products. The baked data equals the published files, made with the release, but for the time stamp |
| `useIfcFederation.paramCatalog.test.tsx` in the viewer | 4 of 4 pass: stored bakes match their stamps; each object evaluates to the source hash of its record; an object whose value matches no row reports it and keeps its last geometry; a type that takes another row resizes its basins |
| Tests of the importer and the batch command in the CLI | 296 of 296 pass |

The full [authoring evals](../../evals/README.md) ran with the released 0.6.0: 64 of 66 attempts passed, the basin, elbow
and silencer three times each ([results](../../evals/results/2027-01-01.md)). Two repairs had the right definition and named the error wrongly.
Replies are kept for failed attempts only, so the 64 passes cannot be scored again.

## Known limitations

- **`param batch` bakes a part of the format.** It refuses nested products, slots, supplied meshes, lookup packages, a context
  and inputs set by each occurrence. The three reference definitions need none of them.

- **The axes of ETIM's drawings are our reading.** Their sources disagree
  ([research note 11](../research/11-etim-mc-classes-and-xchange.md)). A profile marks each reading that
  is not confirmed, and the importer asks before it uses one that could move a point to the wrong place.
- **A material or a slot of an occurrence that no row has** is valid and gets no warning (Annex C
  item 153). A warning can come later.
- **An accessory is chosen by a type-scoped input only** (Annex C item 69).

## Open M1b items

| Item | Owner |
|---|---|
| Legal review of the output grant ([ADR 0018](../adr/0018-licence-and-output-grant.md)), before the first definitions are published. A draft text and the questions for a lawyer are written and kept out of this repository. Until the review is done the reference products stay marked as examples. | the maintainer |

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
| Results of the authoring evals | #143, #166 |

In ifc-lite, [#15534](https://github.com/LTplus-AG/ifc-lite/pull/15534) (`6e6843bccb`) added file
evaluation and stored record checks. [#15522](https://github.com/LTplus-AG/ifc-lite/pull/15522)
(`357763c4fe`) added `param batch`, [#15851](https://github.com/LTplus-AG/ifc-lite/pull/15851), [#15883](https://github.com/LTplus-AG/ifc-lite/pull/15883), [#15895](https://github.com/LTplus-AG/ifc-lite/pull/15895) the ETIM importer, and
[#15934](https://github.com/LTplus-AG/ifc-lite/pull/15934) the move to 0.6.0.
