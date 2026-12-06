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
| 12. Expression and structure limits | [limits.md](limits.md), [vectors/limits.json](vectors/limits.json), [tools/limits.mjs](tools/limits.mjs) |
| 15. Settable-attribute allowlist | [settable-attributes.md](settable-attributes.md), [settable-attributes.json](settable-attributes.json), [tools/settable-attributes.mjs](tools/settable-attributes.mjs) |

## Checks

`docs/examples/tools/check-lowering.mjs` checks the lowering vectors
([Test vectors](grammar-and-lowering.md#test-vectors)); from `docs/examples`, run
`node tools/check-lowering.mjs ../../spec/vectors/lowering.json .`.

`docs/examples/tools/check-numerics.mjs` checks the numeric and builtin vectors
([Vectors](types-numerics.md#vectors)); from `docs/examples`, run
`node tools/check-numerics.mjs ../../spec/vectors/numerics.json ../../spec/vectors/builtins.json`.

`tools/check.mjs` validates every example document, the canonical form the example lowering gives
each source example, and every document embedded in an example IFCX file; compares each inline
`ifcxparam::` descriptor in those files, and the example tools' tables, with the core schema and
the generated-schema projection; checks that the canonical schema is current; and runs mutation
cases that must be rejected. Its one dependency is Ajv, pinned with its lockfile. Node 22 or
later, from this directory:

```sh
npm ci --ignore-scripts
node tools/check.mjs ../docs/examples   # validates the examples against the schemas
node tools/schemas.mjs                  # regenerates the canonical definition schema
```

`tools/vectors.mjs` checks that the files in [vectors/](vectors/) match what `tools/geometry.mjs`,
the reference computation of the mesh, frame and identity rules, gives; with `--write` it
regenerates them. It also checks that the example elbow, basin bowl and handle `Body` meshes follow
the mesh rules, that a `block` keeps its bounds, and that every profile kind, extruded and
revolved, gives a closed, outward mesh with V8's trig. It needs no dependencies:

```sh
node tools/vectors.mjs           # checks
node tools/vectors.mjs --write   # regenerates spec/vectors/
```

`tools/settable-attributes.mjs` regenerates `settable-attributes.json` from the two pinned EXPRESS
files, which are not committed, so CI does not run it ([Regenerating](settable-attributes.md#regenerating)).

`tools/check-resolution.mjs` runs the [resolution vectors](evaluation.md#vectors). From this
directory, after `npm ci`:

```sh
node tools/check-resolution.mjs ../docs/examples vectors/resolution.json
```

`tools/limits.mjs` checks that [vectors/limits.json](vectors/limits.json) is what it generates from
the limit table, that the table matches [limits.md](limits.md#the-table), and runs every case through
the schemas and the example tools ([Vectors](limits.md#vectors)). From this directory, after `npm ci`:

```sh
node tools/limits.mjs           # checks
node tools/limits.mjs --write   # regenerates vectors/limits.json
```
