# Changelog

## Unreleased

- `expr`: `evaluate`, the expression evaluator. It takes a `Typed` tree and `Values`, the values
  of the names in scope (inputs, unset ones included, other names and tables), and gives a `Val`
  or an `EvalError` whose `EvalErrorCode` is a registry code of kind evaluation (`nonFinite`,
  `divisionByZero`, `sqrtNegative`, `integerOverflow`, `roundToStep`, `unsetInput`,
  `lookupMiss`, `limitString`), with a field path the caller sets. `limitString` caps results
  of `concat` and `format`, and strings read from inputs and other values or returned by
  `lookup`. Integer results are exact and range-checked; quantity results are binary64 with no
  `-0`; `sin`, `cos`, `tan` and `atan2` come from `math`; `format` rounds the exact decimal of
  its argument. At the depth limit, `evaluate` itself fits in a 1 MiB stack in a debug build.
  `format` may build a result two code points over the string cap before it rejects it.
- `expr`: `evaluate_metered` and `LookupMeter` meter `limitLookup`: each `lookup` charges
  R × (K + L) units before it scans, and a charge past what is left is
  `EvalErrorCode::LimitLookup`. The limit is per instance, so the caller keeps one meter for an
  instance's expressions; `evaluate` meters nothing.
- `conformance`: the runner evaluates every case of `numerics.json` and `builtins.json`; all 271
  pass, up from 99, and none is left not yet decidable. It also evaluates the `Limits` expression
  cases of `limitString` and `limitLookup`, the latter in their scope with a `limitLookup` meter.
  A `Limits` case's `scope` is shape-checked, and a case expecting an error this crate does not
  raise waits once its expression lowers and types. When its own `scope` fails to declare, a
  load case waits and an evaluation or validation case fails. `NotYet::Evaluator` is removed.
- `expr`: lowering and typing report the last three expression limits under their own codes,
  new `ErrorCode` variants: `DigitsLimit` (`limitDigits`) for a numeral or `q` of more than 400
  digits, `UnitNamesLimit` (`limitUnitNames`) for a unit string of more than 64 unit names on
  both sides of its `/` together, and `ExponentLimit` (`limitExponent`) for a dimension exponent
  outside ±(2^31 − 1) in a `lit` node or a typing result. These were `InvalidValue`,
  `MalformedNode` or `Type`, or not bounded. The old bound of 64 names whose factor is not a
  power of ten on each side of the `/` is gone; the new count is stricter.
- `conformance`: every `Limits` expression case passes, 23 up from 18. The four subnormal
  `rule-1` cases of `lowering.json` are now `limitDigits` load errors, since an exact subnormal
  midpoint cannot be written in 400 digits. `subnormal-near-tie`, 400 digits just below a
  subnormal midpoint, keeps a double-rounding case, and `tie-even-down` and `tie-even-up` add
  ties to even among normal numbers.

## 0.1.0

First release. It covers the load side of the expression language: lowering, typing, printing,
load errors and the values lowering alone decides. Expression evaluation follows in a later
release; until then 172 of the 271 expression suite cases (`numerics.json`, `builtins.json`) are
not yet decidable.

- `expr`: lexer, parser, lowering and printer for expression text (`spec/grammar-and-lowering.md`);
  units, compound units and type rules (`spec/types-numerics.md`, `spec/builtins.md`); error
  codes mapped to the spec's registry (`spec/error-codes.md`).
- `jcs`: the RFC 8785 canonicaliser every hash is taken over, with the spec's JSON nesting limit.
- `math`: the fdlibm reference math library of ADR 0004 (`sin`, `cos`, `tan`, `atan2`).
- `conformance`, behind the unstable `conformance` feature: the runner for the vector files of
  `spec/vectors`. It runs the cases this crate decides and reports the rest as not yet decidable,
  with what each waits for.
