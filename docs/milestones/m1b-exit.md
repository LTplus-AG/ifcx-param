# M1b exit record

The [M1b exit criteria](../implementation.md#milestones) were first checked on 2026-12-22, with
ifc-lite at `833050bb27`. On 2026-12-29 we compared ifcx-param at `8b852812` with the merged code,
tests and examples in ifc-lite at `61e204b44e5`, which uses `ifcx-param` 0.5.0. We did not rerun the tests.
Trackers: [#94](https://github.com/LTplus-AG/ifcx-param/issues/94) and the pull requests
[below](#m1b-pull-requests).

**M1b is open** on the catalogue checks and viewer, ETIM MC import, the full authoring evals
and the output grant. The [open M1b items](#open-m1b-items) name the owners.

| Criterion | Status | Evidence |
|---|---|---|
| `catalog-products.ifcx` evaluates and its stamps match | Met in the crate. Partly met in ifc-lite | [Below](#catalog-products-evaluated). |
| A package change (article, GTIN, status) repins type nodes and changes no definition pin and no `sourceHash` | Met | Scenario "a new article number, GTIN and status in a catalog package" in [hashes.json](../../spec/vectors/hashes.json): the two packages have different digests, so the pin on the type node changes, and `inputsHash` and `sourceHash` of the basin stay the same. A definition names the [family](../spec-sketch.md#annex-c-open-items) of its packages (item 9) and no digest of one, so its own digest cannot change. |
| The basin and its package render in the viewer | **Pending** | The [reader test](https://github.com/LTplus-AG/ifc-lite/blob/61e204b44e5/packages/ifcx/src/param/evaluation-nodes.test.ts#L18-L70) collects requests for two basins with a stub evaluator. A viewer test still needs to show the three basins and elbow at their expected sizes and check evaluation against their packages. |
| Three ETIM MC definitions pass their flex cases | Met | [Below](#the-three-reference-definitions). |
| The importer and the batch CLI produce them from MC data | Partly met | [Batch tests](https://github.com/LTplus-AG/ifc-lite/blob/61e204b44e5/packages/cli/src/param-batch/batch.test.ts#L51-L78) write two rows per reference definition from test packages and read back the types, occurrences, meshes and port digests. The [CLI](https://github.com/LTplus-AG/ifc-lite/blob/61e204b44e5/packages/cli/src/commands/param.ts#L11-L25) offers only `param batch`. |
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

In ifc-lite the [file test](https://github.com/LTplus-AG/ifc-lite/blob/61e204b44e5/rust/wasm-bindings/tests/ifcx_param_file.rs#L84-L108)
evaluates all four occurrences against their packages. It compares each `sourceHash`, the child names
and every output digest except `Body`. The [ifc-lite copy](https://github.com/LTplus-AG/ifc-lite/blob/61e204b44e5/tests/vectors/ifcx-param/catalog-products.ifcx)
and [our example](../examples/catalog-products.ifcx) agree on all four source hashes. The three basin
`Body` digests differ. Our example has `bakeProfileDigest` on all four records. The ifc-lite
copy omits it on all four, and the [reader rejects that member](m1a-exit.md#open-m1a-items).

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

## Known limitations

- **The axes of ETIM's drawings are our reading.** Their sources disagree
  ([research note 11](../research/11-etim-mc-classes-and-xchange.md)). A profile marks each reading that
  is not confirmed, and the importer asks before it uses one that could move a point to the wrong place.
- **A material or a slot of an occurrence that no row has** is valid and gets no warning (Annex C
  item 153). A warning can come later.
- **An accessory is chosen by a type-scoped input only** (Annex C item 69).

## Open M1b items

| Item | Owner |
|---|---|
| Check the 0.6.0 example including `bakeProfileDigest` and the `Body` digests, and show the products in the viewer. | ifc-lite |
| Show that an occurrence whose own values match no row reports an error and keeps its last valid geometry. The [row test](https://github.com/LTplus-AG/ifc-lite/blob/61e204b44e5/rust/wasm-bindings/tests/ifcx_param_file.rs#L110-L124) changes a type. The [viewer test](https://github.com/LTplus-AG/ifc-lite/blob/61e204b44e5/apps/viewer/src/hooks/useIfcFederation.paramSlice.test.tsx#L185-L205) simulates a failed evaluation of a lever handle. | ifc-lite |
| Import invented ETIM xChange V2.0 products for all three classes, split a catalogue into packages and pass the imported data to `param batch`. | ifc-lite |
| Run the full [authoring evals](../../evals/README.md) with 0.6.0. The [2026-12-18 results](../../evals/results/2026-12-18.md) cover the lever handle, basin upstand, repairs and explanations. On [2026-12-22](../../evals/results/2026-12-22.md) the basin, elbow and silencer each passed one attempt with 0.5.0. The plan calls for three each. | this repository |
| Draft the output grant and questions for legal review ([ADR 0018](../adr/0018-licence-and-output-grant.md)). Complete the review before the first definitions are published. Until then the reference products stay marked as examples. | the maintainer |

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

In ifc-lite, [#15534](https://github.com/LTplus-AG/ifc-lite/pull/15534) (`6e6843bccb`) added file
evaluation and stored record checks. [#15522](https://github.com/LTplus-AG/ifc-lite/pull/15522)
(`357763c4fe`) added `param batch`. It excludes nested products, slots, supplied meshes, lookup
packages, a context and inputs set by each occurrence.
