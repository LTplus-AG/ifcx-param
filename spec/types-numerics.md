# Types and numerics

Status: draft, M0 deliverable 4 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is the normative text for expression types, units, operator signatures and number
arithmetic, the reference maths functions included. It replaces the Typing, Numbers and Units
sections of the [spec sketch](../docs/spec-sketch.md#typing). [ADR 0003](../docs/adr/0003-expression-language-units-and-geometric-types.md)
records the decisions on types and units, [ADR 0004](../docs/adr/0004-numeric-determinism.md)
those on arithmetic and the maths library. The builtin functions are in
[Builtin catalogue](builtins.md), lexing and lowering in [Text grammar and lowering](grammar-and-lowering.md).

MUST and MUST NOT are used as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in
capitals. A *load error* and an *evaluation error* are the [error kinds](../docs/spec-sketch.md#error-kinds)
of the sketch. Typing is a load step: every v1.0 type is known at load, and a typing failure is a
load error in untaken branches too. Points the maintainer decided on 2026-12-07 are listed under
[Decisions](#decisions).

## Contents

- [Types](#types)
- [Units](#units)
- [Promotion and unification](#promotion-and-unification)
- [Operators](#operators)
- [Integers](#integers)
- [Binary64 arithmetic](#binary64-arithmetic)
- [Elementary functions](#elementary-functions)
- [Vectors](#vectors)
- [Decisions](#decisions)

## Types

Every v1.0 expression other than a material or slot input read by name has one of these types:

| Type | Values | Written here |
|---|---|---|
| integer | the integers within ±(2^53 − 1) | `integer` |
| quantity of dimension D | finite binary64 numbers, in SI | `Q(D)`; `Q({})` is *dimensionless* |
| boolean | `true`, `false` | `boolean` |
| string | sequences of Unicode code points | `string` |
| enum E | the members of the declared enum E | `enum E` |
| list | a fixed number of values, each with its own type | `[T1, ..., Tn]` |

A *number* is an integer or a quantity. A material or slot input read by name has its input's
type; no operator or builtin takes one, except `isSet`, and the members that accept one are in
[Member kinds](wire-schemas.md#member-kinds). `point`, `vector`, `frame` and `record` values are
lists or member shapes in v1.0 ([lowering rule 9](grammar-and-lowering.md#lowering)); none is
declarable; each is specified with the release that adds it (Annex C item 37).

A **dimension** is a map from base units to non-zero integer exponents. The base units are `m`,
`kg`, `s`, `A`, `K`, `mol`, `cd` and `rad`. The radian is a base unit of its own, so an angle is
not dimensionless and `r * θ` has dimension `{m: 1, rad: 1}`; write `r * θ / 1 rad` for an arc
length. Two dimensions are equal when they are equal maps. Multiplying adds exponents, dividing
subtracts them, and an exponent that becomes zero is dropped. The canonical AST writes a dimension
as a JSON object ([Canonical AST](grammar-and-lowering.md#canonical-ast)).

A **declared type** (of an input, a derived value or a table column) is a row of the
[value-type table](../docs/spec-sketch.md#values-types-and-units): `length` is `Q({m: 1})`,
`angle` is `Q({rad: 1})`, `dimensionless` is `Q({})`, `area`, `volume`, `mass`, `power`,
`temperatureDifference`, `pressure`, `time`, `volumetricFlow`, `voltage` and `current` are the quantities of
the dimensions that table gives, and `integer`, `boolean`, `string` and `{"enum": E}` are the types
of the same names. A derived value whose expression type does not
unify with its declared type, or unifies to another type, is a load error; so a derived
`integer` rejects a dimensionless expression ([T4](#decisions)). A derived `dimensionless` takes an
integer expression, which is [promoted](#promotion-and-unification).

## Units

A unit converts an exact decimal to an SI double and gives it a dimension
([lowering rules 1 and 2](grammar-and-lowering.md#lowering)). There are named units, compound
units and the unit `1`.

### Named units

| Unit | Factor to SI | Dimension |
|---|---|---|
| `m`, `cm`, `mm` | 1, 1/100, 1/1000 | `{m: 1}` |
| `in`, `ft` | 254/10000, 3048/10000 | `{m: 1}` |
| `m2`, `cm2`, `mm2` | 1, 1/10000, 1/1000000 | `{m: 2}` |
| `m3`, `cm3`, `mm3`, `l` | 1, 1/1000000, 1/1000000000, 1/1000 | `{m: 3}` |
| `kg`, `g`, `t` | 1, 1/1000, 1000 | `{kg: 1}` |
| `s`, `min`, `h` | 1, 60, 3600 | `{s: 1}` |
| `Hz` | 1 | `{s: -1}` |
| `A` | 1 | `{A: 1}` |
| `K` | 1 | `{K: 1}` |
| `mol` | 1 | `{mol: 1}` |
| `cd` | 1 | `{cd: 1}` |
| `N`, `kN` | 1, 1000 | `{kg: 1, m: 1, s: -2}` |
| `Pa`, `kPa`, `mbar`, `bar` | 1, 1000, 100, 100000 | `{kg: 1, m: -1, s: -2}` |
| `J`, `kJ`, `Wh`, `kWh` | 1, 1000, 3600, 3600000 | `{kg: 1, m: 2, s: -2}` |
| `W`, `kW` | 1, 1000 | `{kg: 1, m: 2, s: -3}` |
| `V` | 1 | `{kg: 1, m: 2, s: -3, A: -1}` |
| `rad` | 1 | `{rad: 1}` |
| `deg` | none; [The `deg` constant](#the-deg-constant) | `{rad: 1}` |

Every factor but `deg`'s is an exact rational. Every named unit is a `Name` of the
[lexical grammar](grammar-and-lowering.md#lexical-grammar), so expression text can write it after
a numeral (`2.5 kPa`). `min` is also a builtin name: after a numeral it is the unit
([grammar rule 3](grammar-and-lowering.md#syntactic-grammar)), and followed by `(` it is the call, so
`min(5 min, 1 h)` is 300 s. `2 min(1, 2)` is a load error under either reading, since tokens are
left over. The set is decided ([T1](#decisions)).

### Compound units

A compound unit combines named units, as in `kg/m3`, `W/(m2.K)` and `m3/h`:

```ebnf
CompoundUnit ::= Product ("/" (UnitName | "(" Product ")"))?
Product      ::= UnitName ("." UnitName)*
UnitName     ::= a named unit other than deg
```

The string MUST match `CompoundUnit` exactly, with no whitespace. Its factor is the product of the
factors before `/` divided by the product of those after it, an exact rational; its dimension adds
the exponents before `/` and subtracts those after it. `l/s` has factor 1/1000 and dimension
`{m: 3, s: -1}`. A string that is no named unit, no compound unit and not [`1`](#the-unit-1) is not
a unit, and using it is a load error (`kg/furlong`, `m/s/s`, `W/m2.K`, `deg/s`, `kg / m3`).

A compound unit is written where a JSON string names a unit: the `u` of a quantity literal
`{q, u}` and a `displayUnit`, and in expression text after a numeral, with no whitespace inside
it ([lowering rule 6](grammar-and-lowering.md#lowering), amended 2026-12-11): `7850 kg/m3` is
one quantity, and `7850 kg / m3` divides `7850 kg` by the name `m3`. An input's own literals take
[fewer units](#units-of-an-inputs-literals).

### The unit `1`

`1` is the unit of a dimensionless literal: factor 1, dimension `{}`. It is written only as the
whole `u` of a quantity literal or as a whole `displayUnit`. It is no named unit: `1` in a compound
(`1/h`, `m/1`) or after a numeral in expression text (`0.35 1`) is a load error. In text, `0.35`
alone is dimensionless.

`%` is not a unit, and neither is `ppm`. 35 % is written 0.35, and a tool that shows a percentage
multiplies by 100 itself.

### Units of an input's literals

An input's own literals are its `default`, `range`, `step`, `allowed` and `steps`, the cells of a
table's `input` column that names it, its value in a flex case's `values`, and its value in the
`values` of a slot value written in a slot input's `default`, a table cell or a flex case. In each, `u` is one of
the units the input's type lists. Any other unit is a load error, with the code `valueType` in the
`values` of a slot `default`, and the validation error `valueType` in a flex case and in the `values` of a slot
value in a cell, where the expansion of the row finds it and no load does, since the candidate may not be there
([T1 and T5](#decisions); for a cell [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 169):

| Type | Units |
|---|---|
| `length`, `angle`, `area`, `volume`, `mass`, `power`, `temperatureDifference`, `pressure`, `time`, `voltage`, `current` | the [named units](#named-units) of its dimension |
| `volumetricFlow` | `m3/s`, `m3/h`, `l/s` |
| `dimensionless` | `1` |

A cell of a `lookup` or `property` column and any expression position, such as a `use` op's
`values`, an `ifc` value or a property, take every unit of the dimension, compounds included:
`{"q": "1200", "u": "N/mm2"}` is a pressure there.

What a flex case expects of a derived value or property, in `expect.derived` and
`expect.properties`, is a literal of that value's type and takes every unit of the dimension too.

A bare JSON number is an integer, never a quantity, in an input's own literals, in a table cell and
in `expect.derived` and `expect.properties` ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 55). `expect.ports` holds stored values, a
quantity as its SI number.
So for a `dimensionless` input's `default`:

| Written | Result |
|---|---|
| `{"q": "0.35", "u": "1"}` | 0.35 |
| `{"q": "1", "u": "1"}` | 1, a dimensionless number; it does not fit an `integer` input |
| `0.35`, `1` | load error: no typed literal |
| `{"q": "0.35"}`, `{"q": "35", "u": "%"}`, `{"q": "1", "u": "m/m"}` | load error: no unit, or not the unit `1` |

An expression position takes `0.35` as a JSON number or in text (`= 0.35`), and `1` there is an
integer that is promoted. A count is an `integer`; a ratio, a factor or a share is `dimensionless`,
and [`round`](builtins.md#rounding) or `floor` makes an integer of it. Values stored on a node are
SI numbers for these types as for every quantity
([Stored values](../docs/spec-sketch.md#stored-values)), so 0.35 is stored as `0.35`.

### The unit a value is shown in

A `displayUnit` names the unit in which an editor or a schedule shows a value. It changes no value and no
[evaluation digest](hashes-records.md#document-digests); the document digest covers it, as it covers every byte. It
stands on an input, on a property written as an object, and on a `property` column of an inline table or a data
package. The value MUST be a quantity, and the unit, named, compound or `1`, MUST have its dimension: that of
the type of the input or column, or of the property's expression. A `dimensionless` value takes a unit of
dimension `{}`: `1`, or a compound that cancels out, such as `mm/m`. Anything else is a load error at the
`displayUnit`. An `integer` is a count and takes none, not even `1`, and neither does a string, a boolean, an enum
member, a material or a slot value ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 198).

A `displayUnit` need not be one of the [units its input's literals take](#units-of-an-inputs-literals).

### Temperatures

`K` is the only temperature unit, and a `K` value is a temperature difference. There is no unit
with an offset: `degC` and `degF` are not units. `temperatureDifference` is the declared type.

### The `deg` constant

`deg` has no rational factor. A `deg` literal is the binary64 nearest its signed decimal,
multiplied once in binary64 by the fixed double 0.017453292519943295 (bits `3f91df46a2529d39`),
which is the binary64 nearest π/180 ([lowering rule 2](grammar-and-lowering.md#lowering)). So
`180 deg` is 3.141592653589793, the double nearest π, and `0.1 deg` is
0.0017453292519943296. The [step test](../docs/spec-sketch.md#inputs) converts a sum in degrees
the same way. A `deg` value is a radian value: nothing remembers that it was written in degrees.
There is no `pi`; write `180 deg`.

## Promotion and unification

**Promotion.** Where an operator or builtin takes a quantity and gets an integer, the integer
becomes the dimensionless quantity of the same value. The conversion is exact, since every integer
in range is a binary64.

**Unification** gives the one type two types share:

* Two equal types unify to that type.
* `integer` and `Q({})` unify to `Q({})`.
* Two lists of the same length unify element by element, to the list of the unified element
  types ([T2](#decisions)).
* Any other pair does not unify; that is a load error where unification is required. In
  particular `integer` and `Q(D)` with D not empty do not unify, nor do two different enums, two lists of
  different lengths, or a list and a value that is not one.

More than two types unify left to right. The branches of `if` and of the `switch` builtin (1.1)
unify this way. Signatures here and in the
[catalogue](builtins.md#catalogue) say where types unify. When a value
of type `integer` is used at a unified type `Q({})`, it is promoted.

## Operators

The operators are those of [Text grammar and lowering](grammar-and-lowering.md#operators). Their
operands are evaluated left to right, and an error in an operand is the error of the operator,
except that `&&` and `||` evaluate their right operand only when the left one does not decide the
result. The signatures, after promotion:

| Operator | Operands | Result | Value |
|---|---|---|---|
| `+`, `-` | `integer`, `integer` | `integer` | exact, then the [range check](#integers) |
| | `Q(D)`, `Q(D)` | `Q(D)` | binary64 |
| `*` | `integer`, `integer` | `integer` | exact, then the range check |
| | two numbers, otherwise | `Q(D1 + D2)` | binary64 |
| `/` | two numbers | `Q(D1 − D2)`, an integer operand counted as `Q({})` | binary64; a zero divisor is an evaluation error |
| unary `-` (`neg`) | a number | the same type | the negated value; never `-0` |
| `<`, `<=`, `>`, `>=` | `Q(D)`, `Q(D)`, or two integers | `boolean` | exact comparison |
| `==`, `!=` | two numbers that unify, two booleans, two strings, or two members of one enum | `boolean` | equal values; strings equal code point by code point; members equal when they are the same member |
| `&&`, `\|\|` | two booleans | `boolean` | left to right, the right operand only when needed |
| `!` | a boolean | `boolean` | negation |

So `integer / integer` is a dimensionless quantity even when exact (`6 / 3` is `2.0`), a quantity
divided by a dimensionless value keeps its dimension, and `length / length` is dimensionless. Any
other operand combination is a load error: `1 + 1 m`, `1 m + 1 rad`, `2 * true`, `name == 1`,
`!1`. Lists, materials and slot values take no operator, and enum members are unordered.

## Integers

An integer result, that is the result of every operation whose result type is `integer`
([Operators](#operators), [catalogue](builtins.md#catalogue)), is computed exactly. A result
outside ±(2^53 − 1), that is beyond 9007199254740991 in magnitude, is an evaluation error (integer
overflow). Since the operands lie in range, computing `+`, `-` or `*` in binary64 and then
testing the magnitude gives the same answer: an exact result of magnitude 2^53 or more rounds to
a double of magnitude 2^53 or more. An integer literal outside the range is a load error
([lowering rule 3](grammar-and-lowering.md#lowering)).

A quantity result is never range-checked: `big + 1.0` is the dimensionless quantity
9007199254740992 where `big + 1` fails.

### Floor division

`div(a, b)` and `mod(a, b)` take two integers; a dimensionless argument is a load error even when
its value is whole. `div(a, b)` is the floor of the exact quotient a / b. `mod(a, b)` is
`a - b * div(a, b)`, computed exactly, so it is zero or has the sign of `b`. A zero `b` is an
evaluation error (division by zero). Both results lie in range for operands in range.

| a, b | `div(a, b)` | `mod(a, b)` |
|---|---|---|
| 7, 2 | 3 | 1 |
| −7, 2 | −4 | 1 |
| 7, −2 | −4 | −1 |
| −7, −2 | 3 | −1 |
| 6, −3 | −2 | 0 |

## Binary64 arithmetic

An implementation MUST compute quantity arithmetic, promotion and `sqrt` bit-exact in IEEE 754
binary64: round to nearest, ties to even, each operation rounded once, no fused multiply-add, no
extended precision, and subnormal results kept, never flushed to zero. `sqrt` is the IEEE 754
square root. A builtin computes in the order its row in the [catalogue](builtins.md) gives.

**Non-finite results.** A result that is infinite or NaN is an evaluation error. No value is ever
infinite or NaN, and division by zero is an error of its own, so the only way to such a result is
overflow, as in `huge * 10` or `huge + huge`. Underflow to a subnormal or to zero is not an error.

### Signed zero

No value is `-0`. A literal is never `-0` ([Canonical AST](grammar-and-lowering.md#canonical-ast)),
every result that would be `-0` is `+0`, and a `-0` anywhere in a stored value, a table cell or a context
binding (1.1) reads as `+0` ([T3](#decisions)). So `0.0 * -1.0` is `0`, `ceil(-0.5)` is the integer 0,
`atan2(0 m * -1, -1 m)` is π and never −π, and `1 m / (-tiny * 0.000000000000000000001)`, whose
divisor underflows, is a division by zero.

### Rounding to an integral value

`floor`, `ceil` and `round` take one number and round its SI double to an integral value: down,
up, or to the nearest with ties to even. An integer argument gives itself. A dimensionless
argument gives an integer, range-checked: `floor(big + 1.0)` is an integer overflow. Any other
dimension keeps its dimension and gives a quantity, which is not range-checked: `floor(2500 mm)` is
2 m, since 2500 mm is 2.5 m.

### `pow`

`pow(x, n)` is computed as `1 * x * x ...`, with `n` multiplications from the left, each rounded
to binary64 ([lowering rule 7](grammar-and-lowering.md#lowering)). It is not computed by squaring:
`pow(1.000003, 4)` is 1.000012000054, while `(x * x) * (x * x)` is 1.0000120000539998. `pow(x, 0)`
is the dimensionless 1. The signature is in the [catalogue](builtins.md#catalogue).

## Elementary functions

The signatures of `sin`, `cos`, `tan` and `atan2` are in the [catalogue](builtins.md#catalogue);
an angle argument is its SI double in radians, and `atan2` gives an angle in (−π, π].

**Definition.** For every finite argument, an implementation MUST return the same binary64 bit
pattern as the functions `sin`, `cos`, `tan` and `atan2` of the module `rust/param/src/math` of
this repository at commit `1924caf8b4bb9b774ef50cd2f8decc1c41469aab`, and then read a `-0` result
as `+0` ([Signed zero](#signed-zero)), as when `atan2`'s `y / x` underflows below zero. That module is a port of
fdlibm through the Rust crate `libm` 0.2.16, and its results equal that crate's bit for bit
([ADR 0004](../docs/adr/0004-numeric-determinism.md)). It uses only binary64 `+ - * /`,
comparisons, conversions, and integer and bit operations, in source order, so a transcription that
performs the same operations in the same order gives the same bits on any platform whose binary64
arithmetic follows IEEE 754. A self-contained prose transcription of the module is pending
([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 13); until it exists, the module is the
definition.

For a finite argument each of the four gives a finite result, so none raises an evaluation error.
Since no argument is `-0`, `atan2(0, x)` is π for every negative x, and `atan2(0, 0)` is 0.

**Conformance.** [vectors/math.txt](vectors/math.txt) holds
the cases drawn from the corpus of
[research note 09](../docs/research/09-maths-library-experiment.md): edge values, multiples of π/2
within 2 ulp, the hard reduction case 6381956970095103·2^797, and random draws. Each data line gives the function, its
arguments (`y`, then `x` for `atan2`) and the result. Each number is a binary64 bit pattern in hex,
except that a NaN result is written `nan` with no specified sign or payload. The cases are necessary, not sufficient:
conformance is bit identity with the module for every finite argument, and the experiment found
coefficients that can move by one ulp without changing any case. Cases with an infinite or NaN argument test the port and are outside
the language. The repository's CI runs the cases on x86_64, aarch64 and wasm32.

**Not promised.** The results are not correctly rounded: the experiment measured up to 0.75 ulp for
`sin`, `cos` and `tan` and 1.2 ulp for `atan2`, as maxima over its inputs, not proven bounds.
Exact angles are not promised either: `sin(180 deg)` is about 1.2e-16, not 0.

## Vectors

[vectors/numerics.json](vectors/numerics.json) holds the boundary vectors of this file and
[vectors/builtins.json](vectors/builtins.json) those of the [catalogue](builtins.md#vectors). Both
are strict JSON. Each holds a `scope` and `cases`:

* `scope` declares, as in a source definition, `inputs` (input id to its declaration, with its
  `default` or `optional`), `enums` and `tables` (inline tables), and may give `values`, the
  stored values of an instance (input id to a value as a node holds it, in SI). A case's own
  `scope` members replace the file's.
* A case has an `id`, the `section` it exercises, and either `text` (expression text, with its
  `=`) or `value` (a JSON expression value, such as a quantity literal), evaluated as
  an expression of a source definition that declares the scope, in a position that imposes no
  type on it: the runner takes the expression's own type, so a non-boolean result is no error. It has either `result` or `error`, and may have a
  `note`.
* `result` is `{type, value}`. `type` is `"integer"`, `"boolean"`, `"string"`, `{"enum": E}`, a
  dimension object for a quantity (`{}` for dimensionless), or a list of these for a list. `value`
  is, for an integer, its decimal digits as a string; for a quantity, a decimal string in JSON
  number syntax that rounds to nearest, ties to even, to exactly the expected binary64 (`"0"` is
  `+0`); for a boolean or a string, the JSON value; for an enum member, its id; for a list, an
  array of these.
* `error` is `"load"` or `"evaluation"`, with `why` naming the rule. Error codes are in the
  [registry](error-codes.md); a case does not pin a code. `typing: true` marks a load error that
  only typechecking finds: the expression lowers. An error without the mark, such as one of the
  `lookup` rules or an enum member under `<`, may come from lowering or from typechecking.

An implementation conforms on a case when it lowers, typechecks and evaluates the expression with
the scope's values and gives the result's type and the exact bits of its value, or fails with the
error kind. The CI job "Docs and examples" runs `docs/examples/tools/check-numerics.mjs`, which
places each case in a check's `expr` and checks the example lowering, typing and evaluator against
both files, `type` included. The example lowering typechecks `ifc` attributes only, so a case
marked `typing` must lower and then fail typing.

## Decisions

The maintainer decided T1 to T4 on 2026-12-07. They are in
[Annex C](../docs/spec-sketch.md#annex-c-open-items) as items 100 to 102 and 105. T5 belongs to item
65 and awaits the maintainer's confirmation. The vectors follow each item.

* **T1.** The named unit set and the compound-unit grammar. Decided: the table under
  [Named units](#named-units), `min` included although it is also a builtin name; compounds with at most one `/`, a parenthesised denominator of
  several units, no exponents, and no `deg`; named units only in an input's `default`, `range`,
  `step`, `allowed` and `steps`, where the [wire schemas](wire-schemas.md#identifiers-and-literals)
  list the units of each declared type. T5 adds to the units of those literals.
* **T2.** List types. Decided: a list's type is the sequence of its element types, so two lists
  unify only when they have the same length; `lookup`'s keys argument is a `list` node. An empty
  list literal has no element type; an empty list takes one from its declaration (an input, derived
  value or property), and an operation that needs it with none declared, such as `sum`, is a type
  error (Annex C item 6). No declaration can carry a list type before the release that adds
  declared `list` types (item 37), so until then every empty list lacks one.
* **T3.** A `-0` anywhere in a stored value, a table cell or a context binding. Decided: it reads as `+0`.
* **T4.** A derived value whose expression type unifies to a type other than its declared type,
  as a dimensionless expression for a derived `integer` does. Decided: a load error.
* **T5.** Decided 2026-12-22 (maintainer): units for the types of
  Annex C item 65, and which literals are held to an input's units. T1 leaves two of them without a
  unit an input's literal can take: no named unit has the dimension of `dimensionless` or
  `volumetricFlow`. A dimensionless literal has the unit [`1`](#the-unit-1), so every quantity
  literal keeps the shape `{q, u}` and a bare number stays an integer. A volumetric flow literal
  takes `m3/s`, `m3/h` or `l/s`, the SI unit and the two that product data uses; the list is closed,
  so a schema and an editor can offer it. `l/min` stays a compound unit for `lookup` and `property`
  cells and expressions. No percent. T1 names five members. A cell of an `input` column, a flex
  case's value and a slot value's `values` give the same input its value, so they take the same
  [units](#units-of-an-inputs-literals), for every type. This is the stricter form; allowing more
  units later breaks no document.
