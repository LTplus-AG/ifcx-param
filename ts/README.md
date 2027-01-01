# param-ts

A second evaluator for ifcx-param v1.0, in TypeScript, written from the specification text
([ADR 0013](../docs/adr/0013-conformance-and-second-implementation.md)). It exists to test the text: where two
evaluators written from one text disagree, the text or one of them is wrong. It is not published.

**How independent it is.** Its author, an AI agent, did not read `rust/`, the compiled evaluator of the npm
package or the scripts of this repository that implement the rules. But the maintainer's own tools wrote both
evaluators, and both use the same kind of model. So this is a second implementation and not an outside one, and
both can share a misreading. A formal submission still needs an implementer outside this project.

**What it covers.** Canonical JSON and every hash, the expression language, numerics and units, the load rules and
limits, value resolution, identity and transforms, the op graph, records, stamps, the intake checks, and the
meshes of every solid that needs no boolean.

**What it does not.**

- It has no geometry kernel. A representation whose boolean needs one gives its records and hashes, and its meshes
  stay pending.
- It gives no lint warnings and runs no flex case of a definition by itself.
- It reads no IFCX file: it has no composition of layers and writes none. The intake checks are there.
- It knows nothing of v1.1 and later.

## Conformance

```sh
npm ci
npm run typecheck
npm test
npm run conformance                         # all files, compared with conformance/expected.json
npm run conformance -- load.json --verbose  # one file, with each case that does not pass
npm run conformance -- --large              # also the intake files above 134 MB
```

For each file of `spec/vectors/` the runner counts the cases that pass, fail and are not yet decided here. It
exits with 1 when a count differs from [conformance/expected.json](conformance/expected.json), also when it is
better, and on any failure. A case passes only when this evaluator computed the expected value from the case's own
input. "Not yet" is a case whose boolean needs a kernel, or a large intake file left out.

[FINDINGS.md](FINDINGS.md) lists where the specification was unclear, silent or at odds with a vector.

## Layout

| Files in `src/` | What |
|---|---|
| `json.ts`, `hash.ts`, `identity.ts`, `projection.ts`, `derived-record.ts` | RFC 8785, SHA-256, UUIDv5, GlobalIds and the preimages |
| `text.ts`, `lower.ts`, `lower-document.ts`, `scope.ts`, `check-ast.ts` | expression text to AST |
| `exact.ts`, `units.ts`, `types.ts`, `math.ts`, `expression.ts` | exact rationals, units, typing, evaluation |
| `schema.ts`, `literal.ts`, `table.ts`, `bounds.ts`, `package.ts`, `load.ts`, `model.ts` | load rules and the static limits |
| `slots.ts`, `resolve.ts`, `evaluate.ts`, `instance.ts` | value resolution, step 4, checks, op graph, outputs |
| `frames.ts`, `geometry.ts`, `bake.ts`, `supplied.ts` | frames and meshes |
| `stamp.ts`, `intake.ts` | stamps, body keys, generated children, and the checks before a file is parsed |
