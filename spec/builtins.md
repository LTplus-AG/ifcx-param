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
- [`switch`](#switch)
- [Lists](#lists)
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
| `switch(on, key, value, ..., default)` | 1.1 | a value `==` takes; one or more pairs of a literal comparable with it and a value; optionally a default; the values and the default unify | the unified type | [`switch`](#switch) |
| `len(list)` | 1.1 | a list | `integer` | the number of its elements |
| `at(list, i)` | 1.1 | a list whose elements unify, not empty; an `integer` | the unified type of the elements | [Lists](#lists) |
| `sum(list)` | 1.1 | a list of numbers that unify, not empty | the unified type; `integer` when all are integers | [Lists](#lists) |
| `flatten(lists)` | 1.1 | a list of lists | the list of their elements, each of its own type | [Lists](#lists) |
| `get`: a field after a value that is not a name, `(v).field` ([rule 5](grammar-and-lowering.md#lowering); no call form, [rule 10](grammar-and-lowering.md#lowering), [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 84) | 1.2 | a value that is not a name, a field name | the field's type | |
| `x => body` (`lambda`; no call form, [rule 10](grammar-and-lowering.md#lowering)) | 1.2 | one name, an expression; in the body the name shadows every other name, an enum name, an input, a repeat index and `handedness` included | a function, allowed only as a direct argument of `map` or as the whole body of another lambda; the meaning of the latter is specified with the release that adds it ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 37) | |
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
expression cannot test that value in v1.0; using it is the evaluation error `unsetCell` at that field path ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 60). Lookup work is metered ([Limits](limits.md#the-table)).

## `switch`

`switch(on, key1, value1, key2, value2, ...)` (1.1) gives the value after the key that equals `on`. With
an even number of arguments the last one is the default, the result when no key does. It is the
expression form of the [`switch` op](ops.md#structure).

**At load.** There are three arguments or more. Each key is a [literal](#calls), whose type MUST
unify with that of `on`, and `on` is of a type `==` takes: a number, a boolean, a string or an enum.
Two keys that are `==` are a load error, so `1` and `1.0`, or `1 m` and `1000 mm`, cannot both be keys. The
values and the default unify left to right, in the order written, and the result has the unified type.

**Value.** Evaluation evaluates `on`, then only the value it selects, which is promoted to the unified type. Without a default,
an `on` that equals no key is the evaluation error `switchMiss`. An enum member without a key is no load
error, since the `allowed` of an input can exclude it ([B3](#decisions)).

## Lists

A list is a value of an expression only: no input, derived value or property can declare one before
declared `list` types arrive ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 37). Its
type is the sequence of its element types ([T2](types-numerics.md#decisions)), so its length is known at
load. `len`, `at`, `sum` and `flatten` (1.1) evaluate every element of their list, so an error in an element is
the error of the call, in `len` too.

* **`at(list, i)`** gives the element at index `i`, the first being 0. The elements MUST unify, left to
  right, also when `i` is a literal, and the element is promoted to the unified type. An `i` below 0 or not
  below the length is the evaluation error `listIndex`, a literal one included, since the test is on the value.
* **`sum(list)`** adds the elements left to right, as `+` does: `sum([a, b, c])` is `a + b + c` at the
  unified type of the elements. When all are integers each addition is exact and range-checked; otherwise
  each element is promoted before it is added and each addition is rounded once in binary64. The sum of one
  element is that element.
* **`flatten(lists)`** gives the elements of each list in turn, one level down: `flatten([[1, 2], [3]])` is
  `[1, 2, 3]`. An element that is not a list is a load error, found before the elements are counted towards
  `limitListLength`. The elements of the result need not unify, and it can be empty.

An empty list has no element type, so `at` and `sum` of one are load errors ([Annex C](../docs/spec-sketch.md#annex-c-open-items)
item 6). Once a declaration can carry a list type, `sum` of an empty list is the zero of the element type it
declares. The elements that the `flatten` calls of one expression give are limited at load, and the lists an instance
builds are metered ([Limits](limits.md#the-table), `limitListLength` and `limitListBytes`). Cost counts them too, in a
branch that is not taken as well ([recurrence](limits.md#the-static-recurrence)).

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

The maintainer decided B1 and B2 on 2026-12-07. They are in
[Annex C](../docs/spec-sketch.md#annex-c-open-items) as items 103 and 104. B3 is provisional, in item 6. The vectors
follow each.

* **B1.** Edge cases the sketch's Builtins and Tables sections left open. Decided:
  `roundTo` of two integers is exact and its binary64 integral quotient otherwise is not
  range-checked; `nearest` compares rounded binary64 distances, so a rounded tie picks the smaller
  key cell; a `nearest` or `range` lookup on a table with no row whose key cell is set is an
  evaluation error.
* **B2.** Whether `concat` normalises its result to NFC. Decided: it does. A `concat` result
  is NFC like every string literal, so it is `==` to a literal of the same text however that
  literal is composed.
* **B3.** What item 6 leaves open in the signatures of the 1.1 builtins. Provisional 2027-01-01: the keys of
  `switch` are literals and no two are equal; the default is optional, and no match without one is
  an evaluation error rather than a load error for a missing enum member; `at` counts from 0 and its
  elements unify also under a literal index; `sum` adds left to right; `flatten` takes off one level;
  `limitListLength` bounds at load what the `flatten` calls of one expression give, as their
  types hold each element, and Cost counts each element that one gives as a node, as an evaluator may type an
  expression at each evaluation.
