# Changelog

## 0.1.0

First release, at the M0 exit.

- `expr`: lexer, parser, lowering and printer for expression text (`spec/grammar-and-lowering.md`);
  units, compound units and type rules (`spec/types-numerics.md`, `spec/builtins.md`); error
  codes mapped to the spec's registry (`spec/error-codes.md`).
- `jcs`: the RFC 8785 canonicaliser every hash is taken over, with the spec's JSON nesting limit.
- `math`: the fdlibm reference math library of ADR 0004 (`sin`, `cos`, `tan`, `atan2`).
- `conformance`: the runner for the vector files of `spec/vectors`. It runs the cases this crate
  decides (lowering, typing, literal values, load errors) and reports the rest as not yet
  decidable, with what each waits for.
