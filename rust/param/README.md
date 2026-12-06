# ifcx-param

Reference evaluator for ifcx-param parametric object definitions. It exposes:

- `expr`: expression text and JSON values to the canonical AST and back, as
  `spec/grammar-and-lowering.md` defines. `lower` takes one expression value and a `Scope` (the
  names declared at that position) and returns a `Node`; `Node::to_json` and `Node::from_json`
  convert to and from the wire form; `to_text` prints a node as text that lowers to the same
  node. `typecheck` types a node against a `TypeEnv` (the types of the names in scope) and
  returns a `Typed` tree, every node with its type, for the evaluator to come. Units, compound
  units included, follow `spec/types-numerics.md`. Errors carry a stable code, mapped to the
  spec's error-code registry by `ErrorCode::registry_code` except the printer's `NoTextForm`,
  and for text a byte offset.
- `jcs`, the RFC 8785 canonicaliser that every ifcx-param hash is taken over. `parse_document`
  applies the spec's JSON nesting limit of 600, and `JcsError::registry_code` gives
  `limitJsonDepth` for nesting and `load` otherwise.
- `math`, the reference math library of ADR 0004 (`sin`, `cos`, `tan`, `atan2`).
- `VERSION`.

`tests/expr.rs` runs every case of `spec/vectors/lowering.json` and round-trips every expression
in `docs/examples` through the printer. `tests/types.rs` lowers and types every case of
`spec/vectors/numerics.json` and `spec/vectors/builtins.json`, checking each result type, each
load error, and each value lowering alone decides. Both read their files at compile time from the
repository.

Dependencies: `unicode-normalization` (pinned, Unicode 17.0) for the NFC that lowering applies to
every string; `libm` as a test oracle only.

Licensed under MPL-2.0; see the repository's LICENSE. `math` is a port of MIT and
Sun fdlibm code; its notices are in `src/math/NOTICE.md`.

Not published to crates.io yet.
