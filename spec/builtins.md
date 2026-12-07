# Builtin catalogue

Status: draft, M0 deliverable 5 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is the normative text for the builtin functions: their releases, overloads, load-time
argument rules and results. It replaces the Builtins section of the
[spec sketch](../docs/spec-sketch.md#builtins) and owns `format`, which
[lowering rule 8](grammar-and-lowering.md#lowering) introduces; `pow`'s multiplication order is in
[Types and numerics](types-numerics.md#pow).
[ADR 0003](../docs/adr/0003-expression-language-units-and-geometric-types.md) records the
decisions.

MUST and MUST NOT are used as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in
capitals. Types, promotion, unification and arithmetic are those of
[Types and numerics](types-numerics.md); its notation is used here (`Q(D)`, `integer`, a
*number*). Points the maintainer decided on 2026-12-07 are listed under
[Decisions](#decisions).

## Contents

- [Calls](#calls)
- [Catalogue](#catalogue)
- [Rounding](#rounding)
- [`isSet`](#isset)
- [`lookup`](#lookup)
- [Strings](#strings)
- [`format`](#format)
- [Vectors](#vectors)
- [Decisions](#decisions)

## Calls

[Lowering rule 10](grammar-and-lowering.md#lowering) says which calls load: a builtin of this
catalogue, with its release, arity, literal arguments and argument types checked at load, in
untaken branches too. Arguments are evaluated left to right, and an error in an argument is the
error of the call, except that `if` and the `switch` builtin (1.1) evaluate only the branch they select. A literal argument is a
`lit` node; a negative integer literal is one `lit` after minus folding
([lowering rule 4](grammar-and-lowering.md#lowering)). A builtin that takes a quantity accepts an
integer, promoted to dimensionless, so `sqrt(2)` and `pow(2, 3)` type.

## Catalogue

| Function | Release | Arguments | Result | Value and errors |
|---|---|---|---|---|
| operators other than `=>` and `.` | 1.0 | [Operators](types-numerics.md#operators) | | |
| `if(c, a, b)` | 1.0 | `c` boolean; `a`, `b` unify | the unified type | evaluates `c`, then only the branch it selects |
| `min(a, b, ...)`, `max(a, b, ...)` | 1.0 | two or more numbers that unify | the unified type; `integer` when all are integers | the least or greatest value |
| `abs(x)` | 1.0 | a number | the same type | the magnitude |
| `floor(x)`, `ceil(x)`, `round(x)` | 1.0 | a number | `integer` for an integer or dimensionless `x`, otherwise `Q(D)` | [Rounding to an integral value](types-numerics.md#rounding-to-an-integral-value); `round` ties to even |
| `roundTo(x, step)` | 1.0 | two numbers that unify | the unified type | [Rounding](#rounding) |
| `approx(a, b, tol)` | 1.0 | three numbers that unify | `boolean` | `abs(a - b) <= tol` at the unified type, with the errors of `-` (an integer range check only when all three are integers), so a range error in `a - b` wins over a negative `tol`; a negative `tol` gives `false` |
| `sqrt(x)` | 1.0 | a number whose exponents are all even | exponents halved; an integer `x` gives `Q({})` | the IEEE 754 square root; a negative `x` is an evaluation error |
| `pow(x, n)` | 1.0 | a number; `n` an integer literal from 0 to the `pow` exponent limit ([Limits](limits.md#the-table)) | exponents times `n`; an integer `x` gives `Q({})` | [`pow`](types-numerics.md#pow) |
| `div(a, b)`, `mod(a, b)` | 1.0 | two integers | `integer` | [Floor division](types-numerics.md#floor-division) |
| `sin(x)`, `cos(x)`, `tan(x)` | 1.0 | one `Q({rad: 1})` | `Q({})` | [Elementary functions](types-numerics.md#elementary-functions) |
| `atan2(y, x)` | 1.0 | two numbers that unify | `Q({rad: 1})` | [Elementary functions](types-numerics.md#elementary-functions) |
| `isSet(name)` | 1.0 | the bare name of an input | `boolean` | [`isSet`](#isset) |
| `lookup(table, keys, column, mode)` | 1.0 | a table name, a `list` node, a string literal, a string literal | the column's type | [`lookup`](#lookup) |
| `concat(a, b, ...)` | 1.0 | two or more strings | `string` | [Strings](#strings) |
| `format(x, pattern)` | 1.0 | an integer or `Q({})`; a pattern string literal | `string` | [`format`](#format) |
| field path `a.b` ([rule 5](grammar-and-lowering.md#lowering)) | 1.1 | a context name and one of its fields ([Context](../docs/spec-sketch.md#context)); on other names a load error or pending, as rule 5 says | the field's type | |
| `isBound(name)` | 1.1 | a context name | `boolean` | |
| `switch`, `len`, `at`, `sum`, `flatten` | 1.1 | signatures specified in M2; `sum` of an empty list is the zero of its element type, taken from its declaration; with none it is a load error, checked once M2 specifies the signatures; no declaration can carry a list type before declared `list` types arrive (item 37) ([T2](types-numerics.md#decisions), [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 6); `switch` branches [unify](types-numerics.md#promotion-and-unification) | | |
| `get`: a field after a value that is not a name, `(v).field` ([rule 5](grammar-and-lowering.md#lowering); no call form, [rule 10](grammar-and-lowering.md#lowering), [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 84) | 1.2 | a value that is not a name, a field name | the field's type | |
| `x => body` (`lambda`; no call form, [rule 10](grammar-and-lowering.md#lowering)) | 1.2 | one name, an expression; in the body the name shadows every other name, an enum name, an input, a repeat index and `handedness` included | a function, allowed only as a direct argument of `map`; a lambda as a lambda's body is specified with the release that adds it ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 37) | |
| `range`, `map` | 1.2 | signature specified in M3 ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 37) | a list | |
| `length`, `pointAt`, `tangentAt`, `frameAt`, `offsetPath` | 1.2 | a path; signature specified in M3 ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 37) | | |

Every result follows [Types and numerics](types-numerics.md): an integer result is range-checked,
a quantity result that is not finite is an evaluation error, and no result is `-0`. `min` and
`max` of `integer` and `Q({})` arguments give `Q({})`: `min(2, 1.5, 3)` is 1.5 and `max(2, 7, -3)`
the integer 7. `pow(2, 3)` is the dimensionless 8, not an integer.

## Rounding

`roundTo(x, step)` evaluates `x`, then `step`. A `step` that is not positive is an evaluation
error, a literal one included, since the test is on the value. When both arguments are integers,
the result is computed exactly, like every integer result: the exact quotient `x / step` rounded
to the nearest integer with ties to even, times `step`, then range-checked. Otherwise, in binary64:
the quotient `x / step` (both promoted), rounded to an integral double with ties to even, times
`step`. The integral quotient is not an integer result and is not range-checked
([B1](#decisions)): `roundTo(far, 1 mm)` with `far` = 1e20 m is 1e20 m though the
quotient is 1e23. With integers, `roundTo(7, 2)` is 8, `roundTo(5, 2)` is 4,
`roundTo(6755399441055748, 3)` is 6755399441055747 (a binary64 quotient would round to a tie and
give 6755399441055750), and `roundTo(9007199254740991, 2)` is an integer overflow.

## `isSet`

`isSet(name)` takes the bare name of an input, as one `ref` with one segment; any other argument
is a load error. It does not read the value, so it raises no error. It is `false` exactly when the
input is unset and has no default ([Unset and optional inputs](value-resolution.md#unset-and-optional-inputs)), and `true` otherwise: an
input with a default, optional or not, is always set. `isSet(opt) && opt > 0 m` reads `opt` only
when it is set.

## `lookup`

`lookup(table, keys, column, mode)` reads one cell of a table.

**At load.** `table` is the bare name of a table declared inline or with a lookup `package`; a
name that is not a table, or names a catalog table, is a load error. `keys` is a `list` node with
one element per entry of the table's `keys`, in that order ([T2](types-numerics.md#decisions)).
Each element's type MUST unify with its key column's declared type, so
`lookup(valve, [16, DN.dn25], ...)` on a table keyed `[dn, pn]` is a load error. `column` is a
string literal naming a column whose `role` is `lookup`, a key column included; another role is a
load error ([Tables](../docs/spec-sketch.md#tables-and-data-packages)). `mode` is the string
literal `exact`, `nearest` or `range`. `nearest` and `range` require exactly one key column, of
type `integer` or a quantity. The result type is the declared type of `column`.

**Rows.** Evaluation evaluates the elements of `keys` left to right, then considers the rows whose
key cells are all set; a row with a `null` key cell takes no part. A quantity cell reads as its SI
double ([lowering rules 1 and 2](grammar-and-lowering.md#lowering)), an enum cell as its member.
Key tuples are unique among these rows ([Tables](../docs/spec-sketch.md#tables-and-data-packages)),
so each mode below selects at most one row, and the order of `rows` never changes the result.

* **`exact`** selects the row whose key cells equal the key values, each pair compared with `==`
  after unification: keys compare as SI doubles, so `[0.6 m]` matches a cell of `600 mm`, and an
  integer cell matches a dimensionless key of the same value. No such row is an evaluation error.
* **`nearest`** selects the row whose key cell c has the least distance `abs(c - k)` to the key
  value k, computed on the SI doubles (integers promoted), the subtraction rounded once in binary64
  with no integer range check. An infinite distance is larger than every finite one and is not an
  error. Two rows at the same rounded distance, two infinite distances included, tie even when
  their exact distances differ, and the one with the smaller key cell is selected
  ([B1](#decisions)). With cells 300, 600 and 900 mm, 750 mm selects 600 mm (both distances are
  0.15000000000000002), and 450 mm selects 600 mm too (0.14999999999999997 against
  0.15000000000000002).
* **`range`** selects the row with the greatest key cell `<= k`. No such row is an evaluation
  error.

A `nearest` or `range` lookup on a table with no row whose key cell is set is an evaluation error,
as an `exact` miss is ([B1](#decisions)). The result is the selected row's cell in
`column`. A `null` cell there gives an unset value. [`isSet`](#isset) takes only an input name, so an
expression cannot test that value in v1.0; using it is an evaluation error at that field path, whose code is not yet in the registry ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 60); vectors for it follow in M1b. Lookup work is metered ([Limits](limits.md#the-table)).

## Strings

Strings compare and count by code point. `concat` joins its arguments in order and normalises the
result to NFC ([B2](#decisions)), so `concat("e", "́")` is `"é"` (U+00E9), one
code point. Lowering writes every string literal in NFC
([Lowering](../docs/spec-sketch.md#lowering)), so that result is `==` to the literal `"é"`. A result longer than the string cap
([Limits](limits.md#the-table)) is an evaluation error.

## `format`

`format(x, pattern)` writes a number as decimal text. `x` is an integer or a dimensionless
quantity; divide a length by a unit first (`format(len / 1 mm, "0")`). `pattern` is a string
literal matching

```ebnf
Pattern ::= "0"+ ("." "0"+)?
```

and any other pattern, or a pattern that is not a literal, is a load error. Let I be the number of
zeros before the point and F the number after it, 0 without a point. The result is:

1. N, the exact value of `x` times 10^F rounded to an integer with ties to even. The exact value
   of a binary64 is a finite decimal, so the rounding is on that decimal, not on a shortest
   representation: 2.675 is the double 2.67499999999999982236431605997495353221893310546875, and
   `format(2.675, "0.00")` is `"2.67"`.
2. The decimal digits of |N|, with leading zeros added to make at least I + F digits. Integer
   digits beyond the pattern are kept: `format(12345, "00")` is `"12345"`.
3. When F > 0, a `.` before the last F digits.
4. A leading `-` when `x` is negative and N is not zero, so a value that rounds to zero has no
   sign: `format(-0.004, "0.00")` is `"0.00"`, `format(-0.5, "0")` is `"0"`.

The result is ASCII with no exponent and no grouping. Its length is known before it is written;
a result longer than the string cap is an evaluation error, metered before allocation.

| `x`, pattern | Result |
|---|---|
| 7, `"000"` | `"007"` |
| 2.5, `"0"`; 3.5, `"0"`; −2.5, `"0"` | `"2"`, `"4"`, `"-2"` |
| 0.125, `"0.00"` | `"0.12"` (a tie, to even) |
| −0.005, `"0.00"` | `"-0.01"` (the double is beyond −0.005) |
| 0.1, `"0.00000000000000000000"` | `"0.10000000000000000555"` |
| 1e21, `"0"` | `"1000000000000000000000"` |

## Vectors

[vectors/builtins.json](vectors/builtins.json) holds the golden boundary vectors of this file, in
the format of [Types and numerics](types-numerics.md#vectors). The values of `sin`, `cos`, `tan` and `atan2` are in
[the maths vectors](types-numerics.md#elementary-functions).

## Decisions

The maintainer decided each item on 2026-12-07. They are in
[Annex C](../docs/spec-sketch.md#annex-c-open-items) as items 103 and 104, and the vectors follow
each decision.

* **B1.** Edge cases the sketch's Builtins and Tables sections left open. Decided:
  `roundTo` of two integers is exact and its binary64 integral quotient otherwise is not
  range-checked; `nearest` compares rounded binary64 distances, so a rounded tie picks the smaller
  key cell; a `nearest` or `range` lookup on a table with no row whose key cell is set is an
  evaluation error.
* **B2.** Whether `concat` normalises its result to NFC. Decided: it does. A `concat` result
  is NFC like every string literal, so it is `==` to a literal of the same text however that
  literal is composed.
