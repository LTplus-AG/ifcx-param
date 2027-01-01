# What the specification left open to its second reader

`param-ts` was written from the text of [spec/](../spec/README.md) and [docs/](../docs/README.md), with the
vectors as a check. This is every place where that text did not settle what to build: where it can be read two
ways, says something else than a vector, or leaves out what a reader needs. "Followed" is what the evaluator
does now.

## Text and vector read differently

| # | Where | One reading | The other | The vector | Followed | Proposed wording |
|---|---|---|---|---|---|---|
| 1 | [Material partition](../spec/hashes-records.md#material-partition), last paragraph | A drawn boolean that turns out empty counts for the split: without a material beside a split solid it makes the key `mixedPartition` | It is tested for `partMaterial` only. The split is decided by records, and it has none | `file-limits.json` `held-record-text-at-instance-limit`: an empty `difference` without a material beside split blocks evaluates | the vector | "A drawn boolean is tested for `partMaterial` where it stands, also when it turns out empty. An empty one has no record, so it makes no key mixed." |
| 2 | [Nodes in step 4](../spec/limits.md#nodes-in-step-4), "the instance's slot input whose value holds the slot value that selects it" | A `default` of the root definition is the value of that input too | Only a value the instance gives | `slot-nodes-at-instance-limit`, `slot-node-ops-at-instance-limit`: root defaults share nodes | the vector | Add "a value it gives itself; a `default` of the root definition does not count here" |
| 3 | [Nodes in step 4](../spec/limits.md#nodes-in-step-4), "has no nodes to count" | A nested definition that reaches no slot input is no node | The exception is for the whole instance only, so in any other instance it is a node | `slot-key-past-bound` counts a chain of such definitions | the vector | "The exception is for the instance as a whole: in any other, a nested definition without slots is a node too." |
| 4 | [Tables that check themselves](../spec/value-resolution.md#tables-that-check-themselves), rule 5 | After `rowNoMatch` on the type node the same table does not check the occurrence, as "one mistake then gives one message" | It does | `resolution.json` `table-occurrence-and-type`: both are reported | the vector | Add "A `rowNoMatch` of the type node does not keep the same table from checking the occurrence." |
| 5 | [Expanding a type node](../docs/spec-sketch.md#expanding-a-type-node), step 3 | A value given beside the row for an instance-scoped input goes over the cell on the type node | It is an occurrence's: the type node keeps the cell, and the tables are checked with the value | `written-row-values`, `written-row-occurrence-no-match` | the vector | "A value of an instance-scoped input is not written on the type node. It is checked against the tables as an occurrence's own value." |
| 6 | [Diagnostics](../spec/evaluation.md#diagnostics), `at`: "the vertex that read the derived value" | For a derived value read through another derived value, `at` is that other one | `at` is the reader outside the derived values | `order-derived-sink`: the op's member | the vector | "the member outside `derived` whose evaluation read it, directly or through other derived values" |
| 7 | [Literals that are objects](../spec/evaluation.md#literals-that-are-objects) | `{"uri": "http://example.org/oak"}` in the cell of a material input has a malformed member, so the error is at `/uri` | It is at the cell | `load.json` `catalog-cells`: at the cell. The schema takes this cell as a localised text, whose language is `uri`, so only the input's type refuses it | the vector | Add "A cell its schema takes, but its input does not, is an error at the cell." |
| 8 | [Operators](../spec/grammar-and-lowering.md#lowering), rule 11 | A lambda in a lambda's body is not specified yet, so no lowering is fixed | It lowers, and is refused later | `lowering.json` `lambda-right-assoc` fixes the lowering | the vector | "It lowers as shown; what it means is specified with the release that adds it." |
| 9 | [Release](../docs/spec-sketch.md#definition-documents): a loader of release N MUST reject a document of a later release | A 1.0 loader reports the release and nothing else | It goes on, and reports the other errors | `load.json` `frame-expression-1-1`, a 1.1 document, expects two frame errors and none for the release | the vector: this loader checks the rules of 1.0 in a 1.1 document | In [Load vectors](../spec/evaluation.md#load-vectors): "A case whose document declares a later release is for a loader of that release." |

## What the vector files do not say of themselves

| # | Where | Missing | Followed | Proposed |
|---|---|---|---|---|
| 10 | `meshes.json`, `transforms.json`, `identity.json`: `errors` | The `error` is free text ("profile on the axis"), with no code of the [registry](../spec/error-codes.md) | a table of the codes in [conformance/evaluating.ts](conformance/evaluating.ts); a wrong entry there would not be noticed by another evaluator | Give each case a `code` |
| 11 | [Load vectors](../spec/evaluation.md#load-vectors) | That a definition pin whose digest is all zeros stands for the document of that `id@version`, whatever its digest, while every other pin is compared | that | Say it where `bundle` is described |
| 12 | [Vectors](../spec/hashes-records.md#vectors) of `hashes.json` | Where the `definition` of a case is found: some documents are in `documents`, some only in `evaluation`, and three only embedded in `docs/examples/*.ifcx` | all three places | List them, or put the three documents into `documents` |

## What a second reader cannot find in `spec/`

| # | Where | What |
|---|---|---|
| 13 | [Elementary functions](../spec/types-numerics.md#elementary-functions) | `sin`, `cos`, `tan` and `atan2` are defined by a Rust module, so an evaluator cannot be written from the text alone ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 13). `param-ts` transcribes the published fdlibm algorithms, as the text names them. Whether each bit agrees with the module for every argument is not shown |
| 14 | The same section, Conformance | The cases that test them stand in `rust/param/tests/vectors/math.txt`, beside the code an independent author keeps away from. `spec/vectors/` holds four trig values, and those passed here with one coefficient of `tan` mistyped. Proposal: move the file to `spec/vectors/` |
| 15 | [implementation.md](../docs/implementation.md), ADR 0013 | Both planned that `param-ts` loads the maths library of the crate. It has its own transcription instead, which makes the comparison worth more and the risk of item 13 real. Both now say so |

## Open, with no vector

Each of these needs a decision or a vector. "Followed" is a choice and not a finding of what is right.

| # | Where | Question | Followed |
|---|---|---|---|
| 16 | [The static recurrence](../spec/limits.md), `slotCycle` | No vector holds a `slotCycle`. The text settles what a cycle is, a chain of uses that reaches a definition already on it, whatever candidates are in effect. `param-ts` first compared nodes and missed such cycles, and only the comparison with the other evaluator showed it. Which key is named when several slots lie on one cycle stays open | the text; of several keys the first in the order step 4 walks them |
| 17 | [Value resolution](../spec/value-resolution.md) | Whether an optional material input without a key is `missingMaterial`. The rule names every material input; decision V5 speaks of an unset one where there is no node | the rule as written: it is an error |
| 18 | [The table](../spec/limits.md#the-table), `limitListBytes`: "before the list is built" | Whether the charge comes before or after the elements are evaluated, which decides which of two errors is reported | before |
| 19 | [Counting frames](../spec/limits.md#counting-frames) | Whether the 64 frames of a record are tested before or after the validity test of the frame that passes the limit | before |
| 20 | [Hashes](../spec/hashes-records.md), `context` of `sourceHash` | Whether `handedness` counts as named when only a nested definition of a non-shared `use` names it | it does not: the members of the nested definition are not the root's |
| 21 | [Body key](../spec/hashes-records.md#body-key) | The path in `slots` of a slot value that a candidate leaves unset and its own `default` fills (Annex C item 120) | listed where a `use` with `ref` reaches it |
| 22 | [Evaluation](../spec/evaluation.md#decisions), E1 | Which failure is reported where a limit metered per instance is passed in step 6 by an op that also has another error | the first in canonical order |
| 23 | [Load report](../spec/evaluation.md#load-report) | Which errors of a broken source document are the loader's, reported together, and which are the schema's, found only "once the loader has passed it"; and where a failed union or an error that follows from another is. A table with neither rows, package nor catalog can be at `#/tables/<table>` or at its `package`; an enum member without an `id` may or may not also break the default that names it | `package`, and both errors |
| 24 | [Flex subject](../spec/evaluation.md#vectors), `valueType`, and [`nullValue`](../spec/value-resolution.md) | The code of `null` in the `values` of a flex case. It is no typed literal, which is `valueType` by the words on flex subjects; `nullValue` is for a key that holds `null`, and a flex case has no key | `valueType` |
