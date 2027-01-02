# ifcx-param specification

Normative text written for the M0 [specification deliverables](../docs/implementation.md#m0-specification-deliverables),
one file per deliverable. The [spec sketch](../docs/spec-sketch.md) links to each file and drops
the text that moved here.

| Deliverable | File |
|---|---|
| 2. Wire schemas | [wire-schemas.md](wire-schemas.md), [schemas/](schemas/) |
| 3. Text grammar and lowering | [grammar-and-lowering.md](grammar-and-lowering.md), [vectors/lowering.json](vectors/lowering.json) |
| 4. Type and numeric annex | [types-numerics.md](types-numerics.md), [vectors/numerics.json](vectors/numerics.json) |
| 5. Builtin catalogue | [builtins.md](builtins.md), [vectors/builtins.json](vectors/builtins.json) |
| 6. Value resolution table | [value-resolution.md](value-resolution.md), [vectors/resolution.json](vectors/resolution.json) |
| 7. Evaluation order and diagnostics | [evaluation.md](evaluation.md), [error-codes.md](error-codes.md), [vectors/resolution.json](vectors/resolution.json) |
| 8. Op catalogue | [ops.md](ops.md), [vectors/meshes.json](vectors/meshes.json) |
| 9. Transform equations, identity fixtures and use-site addresses | [transforms-identity.md](transforms-identity.md), [vectors/transforms.json](vectors/transforms.json), [vectors/identity.json](vectors/identity.json) |
| 10. Hash preimages and record schema | [hashes-records.md](hashes-records.md), [schemas/record-1.schema.json](schemas/record-1.schema.json), [vectors/hashes.json](vectors/hashes.json) |
| 11. Worked example vectors | [hashes-records.md](hashes-records.md#worked-examples), [vectors/records.json](vectors/records.json) |
| 12. Expression and structure limits | [limits.md](limits.md), [vectors/limits.json](vectors/limits.json), [vectors/file-limits.json](vectors/file-limits.json), [tools/limits.mjs](tools/limits.mjs), [tools/file-limits.mjs](tools/file-limits.mjs) |
| 15. Settable-attribute allowlist | [settable-attributes.md](settable-attributes.md), [settable-attributes.json](settable-attributes.json), [tools/settable-attributes.mjs](tools/settable-attributes.mjs) |

Normative for v1.1: [datums.md](datums.md) and [context.md](context.md), with cases in [vectors/load.json](vectors/load.json) and
[vectors/resolution.json](vectors/resolution.json), and [cuts.md](cuts.md), with cases in [vectors/cuts.json](vectors/cuts.json) that
[tools/cuts.mjs](tools/cuts.mjs) generates and checks. The other constructs of v1.1 are in the files above, marked with their release.

## Checks

`docs/examples/tools/check-lowering.mjs` checks the lowering vectors
([Test vectors](grammar-and-lowering.md#test-vectors)); from `docs/examples`, run
`node tools/check-lowering.mjs ../../spec/vectors/lowering.json .`.

`docs/examples/tools/check-numerics.mjs` checks the numeric and builtin vectors
([Vectors](types-numerics.md#vectors)); from `docs/examples`, run
`node tools/check-numerics.mjs ../../spec/vectors/numerics.json ../../spec/vectors/builtins.json`.

`tools/check.mjs` validates every example document and
[reference definition](../reference/README.md), the canonical form the example lowering gives each
source document, every document embedded in an example IFCX file, every derived record in those
files and every record set in [vectors/records.json](vectors/records.json); compares each inline
`ifcxparam::` descriptor in those files with every [published version](wire-schemas.md#schema-versions)
of the core schema and of the generated-schema projection, and the example tools' tables with the
newest; checks that the canonical schema is current; validates the draft importer profiles of the
reference definitions against [their schema](../reference/profiles/schema/etim-profile-0.schema.json); checks the two
example messages of the draft [host exchange contract](../docs/host-exchange.md); and runs mutation
cases that must be rejected. Its one dependency is Ajv, pinned with its lockfile. Node 22 or
later, from this directory:

```sh
npm ci --ignore-scripts
node tools/check.mjs ../docs/examples ../reference   # validates the examples and the reference definitions
node tools/schemas.mjs                  # regenerates the canonical definition schema
```

`tools/check-load.mjs` checks the shape of the load error vectors
([Load vectors](evaluation.md#load-vectors)); from this directory, run
`node tools/check-load.mjs vectors/load.json`.

`tools/vectors.mjs` checks that the files in [vectors/](vectors/) match what `tools/geometry.mjs`,
the reference computation of the mesh, frame and identity rules, gives; with `--write` it
regenerates them. It also checks that the example elbow, basin bowl and tail, and handle `Body` meshes
follow the mesh rules, that a `block` keeps its bounds, and that every profile kind, extruded and
revolved, gives a closed, outward mesh. Its `sin` and `cos` are `tools/trig.mjs`, a port of the
pinned functions that it checks against [vectors/math.txt](vectors/math.txt). It runs a tenth of
`tools/frame-axes.mjs`, the search for the worst frame axes that rounding makes; run that file alone
for the whole search. It needs no dependencies:

```sh
node tools/vectors.mjs           # checks
node tools/vectors.mjs --write   # regenerates spec/vectors/
```

The `error` strings in these vectors correspond to the following [registry codes](error-codes.md).
The descriptions below group cases by the rule they break.

| File | Failure | Code |
|---|---|---|
| `identity.json` | Invalid key | `malformedKey` |
| `transforms.json` | Only one direction supplied | `load` |
| `transforms.json` | Axis length or orthogonality | `frameAxis` |
| `meshes.json` | Bounds out of order | `interval` |
| `meshes.json` | Non-positive depth or profile size | `nonPositiveSize` |
| `meshes.json` | Wall thickness | `hollowWall` |
| `meshes.json` | Sweep angle (`segmentErrors`) | `revolveAngle` |
| `meshes.json` | Profile on or across the axis | `revolveProfile` |
| `meshes.json` | Profile frame outside its plane | `profileFrame` |
| `meshes.json` | Non-finite point, extent or signed area | `nonFinite` |
| `meshes.json` | No ear in a placed cap, a block or a non-polygon profile | `capTriangulation` |
| `meshes.json` | Too few or repeated points, zero area, self-intersection or no ear in the input polygon | `polygon` |

`tools/settable-attributes.mjs` regenerates `settable-attributes.json` from the two pinned EXPRESS
files, which are not committed, so CI does not run it ([Regenerating](settable-attributes.md#regenerating)).

`tools/hashes.mjs` checks the [hash and record vectors](hashes-records.md#vectors): every
preimage's bytes and digest from the files alone, the scenarios, that the files equal what the
example tools and `tools/emit.mjs` build and that the stamps equal the example carriers', and
mutation cases. From this directory, after `npm ci`:

```sh
node tools/hashes.mjs           # checks
node tools/hashes.mjs --write   # regenerates vectors/hashes.json and vectors/records.json
```

`tools/check-resolution.mjs` runs the [resolution vectors](evaluation.md#vectors), and builds the
lists of supplied meshes in `vectors/hashes.json` with the same resolver. From this directory, after
`npm ci`:

```sh
node tools/check-resolution.mjs ../docs/examples vectors/resolution.json
```

`tools/limits.mjs` generates and checks [vectors/limits.json](vectors/limits.json)
([Vectors](limits.md#vectors)). From this directory, after `npm ci --ignore-scripts`:

```sh
node tools/limits.mjs           # checks
node tools/limits.mjs --write   # regenerates vectors/limits.json
```

`tools/file-limits.mjs` does the same for [vectors/file-limits.json](vectors/file-limits.json)
([File vectors](limits.md#file-vectors)), with the same options, and `tools/intake.mjs` for
[vectors/intake.json](vectors/intake.json) ([Intake vectors](limits.md#intake-vectors)).
`tools/intake-count.mjs` prints what the intake limits count in an IFCX file.
