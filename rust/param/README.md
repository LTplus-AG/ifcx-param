# ifcx-param

Reference evaluator for ifcx-param parametric object definitions. It exposes:

- `expr`: expression text and JSON values to the canonical AST and back, as
  `spec/grammar-and-lowering.md` defines. `lower` takes one expression value and a `Scope` (the
  names declared at that position) and returns a `Node`; `Node::to_json` and `Node::from_json`
  convert to and from the wire form; `to_text` prints a node as text that lowers to the same
  node. Errors carry a stable code and, for text, a byte offset. Typing comes next.
- `jcs`, the RFC 8785 canonicaliser that every ifcx-param hash is taken over.
- `math`, the reference math library of ADR 0004 (`sin`, `cos`, `tan`, `atan2`).
- `VERSION`.

`tests/expr.rs` runs every case of `spec/vectors/lowering.json` and round-trips every expression
in `docs/examples` through the printer. It reads both at compile time from the repository.

Dependencies: `unicode-normalization` (pinned, Unicode 17.0) for the NFC that lowering applies to
every string; `libm` as a test oracle only.

Licensed under MPL-2.0; see the repository's LICENSE. `math` is a port of MIT and
Sun fdlibm code; its notices are in `src/math/NOTICE.md`.

Not published to crates.io yet.
