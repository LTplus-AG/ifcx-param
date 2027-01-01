---
status: accepted
date: 2026-12-23
decision-makers: Louis Trümpler
---

# Typed expression language with units, load-time cost checks and geometric types

**Release:** v1.0. The release of each type and builtin is in the Release columns of the spec
sketch's [value-type](../spec-sketch.md#values-types-and-units) table and the
[builtin catalogue](../../spec/builtins.md#catalogue); `path` and the path functions are v1.2.


## Context and Problem Statement

Formulas drive derived values, checks, geometry arguments and visibility. Revit's formula
language lacks strings, lists, `<=` and safe units, and authors write "multiply by 1 mm" to
coerce units ([01](../research/01-revit-families.md)). JSONLogic and JSONata are defined by
their JS reference implementations and drift between ports
([07](../research/07-ecosystem-runtime.md)). IFCX has no units yet
([05](../research/05-ifcx-ifc-parametrics.md)). Hinge sides, handing, pipe elbows and
railing posts need rotation, frames and mirroring as well as translation.

## Decision Drivers

* Specifiable precisely, implementable twice.
* Load-time checks reject cycles and evaluation beyond the cost model.
* Familiar to people who write Revit or Excel formulas.
* Unit errors fail at load, not on site.

## Considered Options

* New language with CEL-like semantics, a canonical JSON AST, formula-style text, dimensioned
  quantities and geometric value types
* CEL as-is
* JSONLogic or JSONata
* Revit formula grammar with lengths stored in metres and units as display metadata

## Decision Outcome

Chosen option: "CEL-like semantics, canonical JSON AST, units and geometric types in the type
system". Types: boolean, integer, quantity, string, enum, list, record, `point`, `vector`, `frame`
and `path`; a quantity input or value is typed by its kind (`length`, `angle`, `area`, `power` and
the others in the [value-type table](../spec-sketch.md#values-types-and-units)). `point`, `vector`,
`frame`, `list` and `record` are types of expressions only: no input, derived value or column
declares one, and whether a later release allows that is
[pending](../spec-sketch.md#annex-c-open-items), except that lists of scalars as inputs are settled for v1.3 (decided by the
maintainer on 1 January 2027, [0024](0024-repeated-elements-and-assemblies.md#decisions)). No user-defined functions (lambdas, v1.2, appear
only as [`map` arguments](../../spec/builtins.md#catalogue); `=>` is the one right-associative operator),
no recursion, no unbounded loops; list operations take a declared maximum
length. `derived` expressions form a DAG; cycles are a load error.

* **Two forms** ([spec sketch](../spec-sketch.md#expression-forms)). In `form: "source"`
  a string beginning with `=` in an expression position is text in the normative grammar.
  In `form: "canonical"`, used for publishing, pins and every digest, an expression position
  holds an AST node (`{op, args}`) or an object of a shape the sketch's
  [member kinds](../spec-sketch.md#member-kinds) allow there (a frame, a mirror plane), never
  text or a typed literal; typed literals appear only in literal-only members. Tools lower source to canonical by fixed rules
  ([lowering](../../spec/grammar-and-lowering.md#lowering)): a literal becomes `lit` with its SI double and
  dimension, unary minus on a literal folds into it, enum members (`DN.dn25`) become typed `lit`,
  input, derived and table names, a `repeat` index and `handedness` become `ref` (context and
  datum names too from v1.1), a field path is allowed only on a context name, a JSON
  array or `[a, b]` becomes one `list` node, and unit
  names follow [lowering rule 6](../../spec/grammar-and-lowering.md#lowering).
* **Units** ([unit table](../../spec/types-numerics.md#units)). A quantity has integer exponents over
  the SI base units plus a separate angle base, the radian. Catalog units such as `kPa` and `kWh`
  are named units; `kg/m3` and `W/(m2.K)` are compound units, written only in a quantity literal's
  `u` and in `displayUnit`, never after a numeral in expression text (superseded by the
  amendment that follows). Amended 2026-12-11
  ([ADR 0020](implementation/0020-authoring-surfaces.md#decisions-d1-to-d17) D15): expression
  text writes a compound unit after a numeral with no whitespace inside it, so `1 l/s` is one
  litre per second and `1 l / s` divides by the name `s`
  ([lowering rule 6](../../spec/grammar-and-lowering.md#lowering)). The change is not only an
  addition: with an input `s`, `1 l/s` divided by `s` before the amendment and is one quantity
  after it, as is any declared name that is also a unit, enums and lambda variables included.
  Implementations on either side of it give different ASTs and digests for that text. `sqrt`
  needs even exponents.
  Affine units are banned; temperature differences only. A literal's value is the binary64
  nearest the exact `decimal × factor` for rational factors (`mm`, `in`, `ft`); a `deg`
  literal is `double(decimal) × 0.017453292519943295`, one multiplication. IFCX stores SI
  numbers, angles in radians.
* **Errors.** An error propagates strictly; `if`, `switch` (1.1), `&&` and `||` evaluate lazily,
  left to right. When an error in a derived value takes effect is in the
  [evaluation order](../../spec/evaluation.md#evaluation-order).
* **Numbers.** Integers are 53-bit; overflow is an error. `/` subtracts dimension
  exponents: a quantity divided by a dimensionless value keeps its dimension (`depth / 4` is
  a length, `angle / 2` an angle), and a quotient whose exponents cancel is dimensionless.
  `div` floors. Every result normalises `-0` to `+0`. `==` is exact;
  `approx(a, b, tol)` is the tolerant form. Enum members are unordered
  ([operators](../../spec/types-numerics.md#operators)).
* **Functions.** A fixed builtin set, listed with arity and types in the
  [builtin catalogue](../../spec/builtins.md#catalogue), each with its release; a call to any other name is
  a load error.
  `pow` takes an integer literal exponent within a load limit, with a fixed multiplication order;
  `format` has a pinned pattern grammar and rounds half to even.
* **Frames** (v1.0 for `at`; `mirror` v1.1). `at` is a rigid frame: `origin` (three lengths; two for a 2D op, v1.1), `axis`
  (local z) and `refDirection` (local x), each three dimensionless numbers, or (v1.3, the stair
  draft's pitch frame) `origin` plus `rotate`. A zero-length `axis` or `refDirection`, or the two
  not orthogonal, is an evaluation error ([frames](../../spec/transforms-identity.md#frames)).
  Amended 2026-12-07 (maintainer): orthogonal within a fixed bound in ulps, not exactly.
  Decided 2026-12-22 (maintainer): the bound is 2^-44 of the product of their lengths (Annex C item 35,
  [note 12](../research/12-frame-axis-bound.md)).
  `mirror` is an op; its output keeps outward normals and placements keep determinant +1. Mirroring
  a `use` passes the reserved context `handedness: mirrored`, and a second plane around it `normal` again. Its plane is an object with one of `x`, `y` and
  `z`, and no expression of v1.1 gives one ([mirror planes](../../spec/transforms-identity.md#mirror-planes), provisional, Annex C item 4).
* **Cost.** The static cost bound and runtime counters are in
  [0017](0017-resource-limits.md).

The text grammar and lowering rules, with test vectors, are in
[Text grammar and lowering](../../spec/grammar-and-lowering.md). It writes out the decisions above;
its own choices are Annex C items 84 to 87. Types, the full unit table, operator
signatures and arithmetic are in [Types and numerics](../../spec/types-numerics.md), and the v1.0
builtin signatures in the [Builtin catalogue](../../spec/builtins.md), each with golden vectors;
their choices are Annex C items 100 to 105. The
signatures of the five 1.1 builtins (`switch`, `len`, `at`, `sum`, `flatten`) are in the
[catalogue](../../spec/builtins.md#switch) too, their open points provisional since 2027-01-01 (B3
there); an empty `sum` is zero of the list's element type, taken from its declaration; with none it
is a type error (item 6). Amended 2026-12-07 (maintainer):
M1b adds declarable value types and typed literals for a dimensionless number, pressure, time,
volumetric flow and voltage (Annex C item 65). Confirmed 2026-12-22 (maintainer):
the types are `dimensionless`, `pressure`, `time`, `volumetricFlow` and `voltage`; a dimensionless
literal has the unit `1`, as in `{"q": "0.35", "u": "1"}`, and a volumetric flow input's literals
take `m3/s`, `m3/h` or `l/s`
([Units of an input's literals](../../spec/types-numerics.md#units-of-an-inputs-literals)).
Added 2026-12-22 (maintainer, Annex C item 167): the type `current`, in `A`.

### Consequences

* Cycles and cost-model violations are rejected before evaluation.
* Diffs, hashes and conformance cases use the AST while people write text.
* ETIM MC values in mm and inch map without conversion code in definitions.
* It is a new language: we own its spec, parser and suite. CEL's spec is the
  starting text.
* `sin(180 deg)` is about 1.2e-16, not 0; exact quarter turns are not promised.
* Mirrored components cannot share a mapped representation with unmirrored
  ones; they bake their own body.
