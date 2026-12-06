# Changelog

## 0.1.0

First release, an intermediate M0 release. It covers the load side of the expression language:
lowering, typing, printing, load errors and the values lowering alone decides. The expression
evaluator, which the M0 exit needs, follows in a later M0 release; until then 172 of the 271
expression suite cases (`numerics.json`, `builtins.json`) are not yet decidable.

- `expr`: lexer, parser, lowering and printer for expression text (`spec/grammar-and-lowering.md`);
  units, compound units and type rules (`spec/types-numerics.md`, `spec/builtins.md`); error
  codes mapped to the spec's registry (`spec/error-codes.md`).
- `jcs`: the RFC 8785 canonicaliser every hash is taken over, with the spec's JSON nesting limit.
- `math`: the fdlibm reference math library of ADR 0004 (`sin`, `cos`, `tan`, `atan2`).
- `conformance`, behind the unstable `conformance` feature: the runner for the vector files of
  `spec/vectors`. It runs the cases this crate decides and reports the rest as not yet decidable,
  with what each waits for.
