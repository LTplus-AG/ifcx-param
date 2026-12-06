# ifcx-param specification

Normative text written for the M0 [specification deliverables](../docs/implementation.md#m0-specification-deliverables),
one file per deliverable. The [spec sketch](../docs/spec-sketch.md) links to each file and drops
the text that moved here.

| Deliverable | File |
|---|---|
| 2. Wire schemas | [wire-schemas.md](wire-schemas.md), [schemas/](schemas/) |

## Checks

Node 22 or later, from this directory:

```sh
npm ci --ignore-scripts
node tools/check.mjs ../docs/examples   # validates the examples against the schemas
node tools/schemas.mjs                  # regenerates the canonical definition schema
```
