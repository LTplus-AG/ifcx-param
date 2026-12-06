# Expression and structure limits

M0 deliverable 12 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
Normative for v1.0 in the sense the [spec sketch](../docs/spec-sketch.md) gives Part 1. This file
holds the resource profile of [ADR 0017](../docs/adr/0017-resource-limits.md): the counting rule of
every limit, the static recurrence that bounds a definition's work, and boundary vectors generated
from the table. Every number is provisional until it is calibrated on real content (Annex C item
16). Kernel weights and watchdog values follow in M1a. Undecided points are listed under
[Open items](#open-items) with the provisional choice this file and its vectors follow.

## Contents

* [Rules](#rules)
* [The table](#the-table)
* [Watchdogs and per-file limits](#watchdogs-and-per-file-limits)
* [The static recurrence](#the-static-recurrence)
* [Units, exponents and digits](#units-exponents-and-digits)
* [Vectors](#vectors)
* [Open items](#open-items)

## Rules

* A limit of N allows N and is exceeded at N + 1. Counts are exact integers; a counter may stop
  as soon as it passes the limit.
* The Checked column says when a limit is checked and what exceeding it is:
  * **intake**: before parsing materialises anything ([step 1](../docs/spec-sketch.md#steps)); a
    validation error of the file, which is not rendered;
  * **load**: while the document loads ([step 3](../docs/spec-sketch.md#steps)); a load error of
    the document;
  * **evaluation, step 4**: the same count again with the slot candidates the instance's values
    select ([step 4](../docs/spec-sketch.md#steps)); an evaluation error of the instance, charged in
    the order `limitUseDepth`, `limitUseCount`, `limitCost`
    ([canonical order](evaluation.md#canonical-order) item 1);
  * **evaluation**: while the instance evaluates; an evaluation error of the instance. A meter
    "per instance" sums over everything the instance evaluates, its checks and expanded nested
    uses included. Which failure an instance reports when a meter trips is provisional
    ([E1](evaluation.md#open-items)).
* JSON nesting is found while parsing, before any other rule. Which of several other load errors
  a loader reports is not fixed ([E2](evaluation.md#open-items)).
* Each code is in the [registry](error-codes.md#resource-limits). The same condition on a type
  node is a validation error with the same code.

## The table

| Limit | Code | Checked | Number | Counting rule |
|---|---|---|---|---|
| File bytes | `limitFileBytes` | intake | 536,870,912 bytes (512 MiB) | The bytes of the IFCX file as read, before any decoding. |
| Embedded document | `limitEmbedded` | intake | 4,194,304 bytes (4 MiB) each; 67,108,864 (64 MiB) per file | The UTF-8 bytes of each document a node embeds as a string ([IFCX carrier](../docs/spec-sketch.md#ifcx-carrier)), after JSON unescaping, counted before the string is allocated; the per-file number sums them. |
| Baked mesh or curve | `limitMesh` | intake | 1,000,000 per node; 50,000,000 per file | The points of each baked mesh or curve and each embedded supplied mesh: the length of its points list. The per-file number sums them over all nodes. |
| IFCX structure | `limitStructure` | intake | 1,000,000 entries; 10,000,000 attributes; depth 64 | Entries: the members of the file's `data` list. Attributes: the members of every entry's `attributes`, summed. Depth: the JSON nesting depth of the file, counted as for `limitJsonDepth`. |
| JSON nesting | `limitJsonDepth` | load | 600 | Each definition and package document: a scalar has depth 0, an array or object one more than its deepest element or member value. |
| AST depth | `limitAstDepth` | load | 256 | Each expression after lowering: the nodes on its longest root-to-leaf path, the root counting 1. A `lit`'s arguments add none, nor do the strings that `ref`, `lambda` and `get` take. Lowering stops at 257, so expression text, where parentheses add no node, and JSON reach the same verdict. |
| AST nodes | `limitAstNodes` | load | 100,000 | Each definition document: the nodes of all its expressions after lowering, summed; a `lit` is one node. A nested definition counts in its own document. |
| `pow` exponent | `limitPow` | load | 16 | The integer literal `n` of each `pow(x, n)` ([lowering rule 7](grammar-and-lowering.md#lowering)). |
| Digits | `limitDigits` | load | 400 | Each numeral in expression text and each `q` of a quantity literal: its decimal digits before and after the point, leading and trailing zeros included. The sign and the point do not count. |
| Unit names | `limitUnitNames` | load | 64 | Each unit string, the `u` of a quantity literal or a `displayUnit`: the unit names it holds, on both sides of the `/` ([Compound units](types-numerics.md#compound-units)). A named unit has one. |
| Dimension exponent | `limitExponent` | load | 2,147,483,647 | The magnitude of every exponent of every dimension the load step reads or computes: a unit's dimension, a `lit` node's dimension object, and the dimension typing gives each expression and subexpression ([Types](types-numerics.md#types)). |
| Polygon points | `limitPoints` | load | 10,000 | The points of each `polygon` op: the length of its `points` list ([Profiles](ops.md#profiles)), fixed at load since a list's length is part of its type. |
| `repeat` max | `limitRepeat` | load | 10,000 | The `max` of each `repeat` op. |
| Table size | `limitTable` | load | 10,000 rows; 1,000,000 cells | Each table, inline or in a data package, when the document that holds it loads. Rows: the members of `rows`. Cells: rows times the members of `columns`. |
| `use` depth | `limitUseDepth` | load; evaluation, step 4 | 8 | Depth of the root definition ([recurrence](#the-static-recurrence)). |
| `use` occurrences | `limitUseCount` | load; evaluation, step 4 | 4,096 | Uses of the root definition ([recurrence](#the-static-recurrence)). |
| Weighted cost | `limitCost` | load; evaluation, step 4 | 10,000,000 units | Cost of the root definition ([recurrence](#the-static-recurrence)); the op weights come with the kernel weights in M1a. |
| String length | `limitString` | evaluation | 4,096 code points | Each result of `concat` and `format`, in code points, `concat`'s after NFC ([Strings](builtins.md#strings)). `format` knows its length before it writes. A string literal or a stored string is bounded only by the intake and load limits. |
| `lookup` units | `limitLookup` | evaluation | 10,000,000 units per instance | Each `lookup` the instance evaluates charges R × (K + L) before it scans: R rows in the table, K key columns, and L the code points of the string key values the call passes, summed. |
| List bytes | `limitListBytes` | evaluation | 16,777,216 bytes (16 MiB) per instance | Each evaluation of a `list` node charges 8 bytes per element before the list is built. |
| List length | `limitListLength` | evaluation | 10,000 | The elements of a list whose length is known only at evaluation, as the 1.2 builtins `range` and `map` build. No v1.0 list is one: a `list` node's length is fixed at load and counts towards `limitAstNodes`. |
| Emitted records | `limitRecords` | evaluation | 100,000 per instance | The procedural records step 6 emits for the instance, over every representation of the effective profile and every expanded nested use. |
| Baked output | `limitOutput` | evaluation | 1,000,000 vertices; 67,108,864 bytes (64 MiB) per instance | Vertices: the points of every mesh step 7 makes for the instance, placed supplied meshes included. Bytes: the RFC 8785 bytes of those meshes as the baked nodes store them. |

A table that breaks `limitTable` is split into several data packages
([Splitting](../docs/spec-sketch.md#tables-and-data-packages)). Which ops a record count includes
depends on whether an op named in an `of` is also drawn ([Annex C](../docs/spec-sketch.md#annex-c-open-items)
item 4).

## Watchdogs and per-file limits

These have no code and are not errors. A watchdog is an implementation limit and is not
conformance-tested ([ADR 0017](../docs/adr/0017-resource-limits.md)); its values follow in M1a. When
a per-file limit or the per-file wall time is exceeded the evaluator stops and reports a
diagnostic: instances already evaluated keep their results; the instance being evaluated loses its
partial results and, like the remaining ones, keeps its stored geometry and is
[pending](../docs/spec-sketch.md#instance-status). Which instances remain depends on evaluation
order, which is not fixed ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 64). When one
charge exceeds both an instance limit and a per-file limit, the per-file limit applies.

| Kind | Limit | Placeholder | On exceed |
|---|---|---|---|
| Watchdog | Peak memory of the geometry job, cancellable | 1 GiB | the instance is pending |
| Watchdog | Kernel steps, cancellable | 10,000,000 steps per instance | the instance is pending |
| Watchdog | Wall time per file | 120 s | evaluation stops (above) |
| Per file | Instances evaluated, vertices baked | 100,000 / 50,000,000 | evaluation stops (above) |
| Per file | Weighted cost and `lookup` units over all instances and flex cases | 1,000,000,000 units each | evaluation stops (above) |

## The static recurrence

Three functions of a definition document d bound its expansion before anything is evaluated:
Depth(d), the deepest chain of nested uses; Uses(d), the use occurrences its expansion can reach;
and Cost(d), the weighted work. Each walks every representation entry of d, whatever the bake
profile, and counts every op regardless of `when`. For an op list L, X(L) is the sum of X(o) over
its ops.

| Op o | Uses(o) | Cost(o) |
|---|---|---|
| `use` with `ref` naming d′ | 1 + Uses(d′) | w(o) + N(o) + Cost(d′) |
| `use` with `slot`, at load | 0 | w(o) + N(o) |
| `use` with `slot`, in step 4, candidate c | 1 + Uses(c) | w(o) + N(o) + Cost(c) |
| `repeat` | `max` × Uses(`body`) | w(o) + N(`count`) + `max` × (N(`key`) + Cost(`body`)) |
| `switch` | the greatest Uses(case) | w(o) + N(`on`) + the greatest Cost(case) |
| `group` | Uses(`ops`) | w(o) + N(o) + Cost(`ops`) |
| `extrude`, `revolve` | 0 | w(o) + N(o) + Cost(`profile`) |
| any other op | 0 | w(o) + N(o) |

* Uses(d) is Uses(L) over the op lists of d's representation entries.
* Depth(d) is 0 when d holds no `use`, and otherwise the greatest 1 + Depth(d′) over its uses at any
  depth of `group`, `repeat` and `switch`, d′ being the definition a `ref` names, or in step 4 the
  slot's candidate; a slot use adds nothing at load.
* Cost(d) is the AST nodes of d's expressions outside its representations (derived values,
  checks, ports, properties, `ifc` attributes, envelopes) plus, for each representation entry, the
  nodes of its `when` and Cost of its ops.
* N(o) is the AST nodes of the op's own expression members: `when`, `at`, a `use`'s `values` and
  every other member that is not `body`, `ops`, `cases` or `profile`. An operand an `of` names is
  counted where it is defined, not again.
* w(o) is the weight of the op's kind. The weights are published with the kernel weights in M1a
  ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 22). Until then `limitCost` has no
  conformance case.

In step 4 a slot use whose slot the instance's resolved values set counts as the step 4 row with
that candidate; an unset slot counts as at load. A walk keeps a visited set per path: a definition
that reaches itself through `ref` is a load error, and through a slot value the evaluation error
`slotCycle`. The walk stops once Depth passes 8 or a sum passes its limit, so it ends on hostile
input. The functions take each document once per path, so an implementation may cache Uses and
Cost per document.

Example: the vector `use-count-4096` holds one `repeat` with `max` 4096 whose body is a `use` of a
definition without uses, so Uses is 4096 × (1 + 0) = 4096 and Depth is 1.

## Units, exponents and digits

Three limits close gaps the reference evaluator `rust/param` meets
([Open items](#open-items) L1 to L3):

* **Exponents.** The grammar and the wire schemas allow any non-zero integer exponent, and nested
  `pow` multiplies exponents by up to 16 at each level, so `pow` nested eight deep reaches 16^8.
  The limit is the crate's own bound, the 32-bit signed range, which no unit comes near.
* **Unit names.** A compound unit may hold any number of names. The crate bounds only the names
  whose factor is not a power of ten, at 64 on each side of the `/`, since only those grow the exact
  factor. This file counts every name, at 64 in all: the count no longer depends on which units in
  the table have such a factor, and it still bounds the factor. The crate accepts some unit strings
  this rule rejects; it follows in its next change.
* **Digits.** A numeral or a `q` is converted exactly, at a cost that grows with its digits, and
  the crate bounds none. The shortest decimal of any finite binary64, written without an exponent
  as both forms require, has at most 325 digits (one integer digit and 324 fraction digits near the
  smallest normal number), so 400 leaves room for a unit with a larger factor.

## Vectors

[vectors/limits.json](vectors/limits.json) holds the boundary vectors, in strict JSON with one case
per line. `tools/limits.mjs` generates it from its copy of the table and, in CI, checks that the
file is what it generates, that its table matches the one above, that every code has a
[registry](error-codes.md) row, and that each case counts what its `count` says under the rules
above. It also validates each document against the [wire schemas](wire-schemas.md) and runs each
case through the example lowering and evaluator: a case of a limit those tools enforce
(`limitJsonDepth`, `limitAstDepth`, `limitPow`, `limitString`) must give its outcome, and any other
case must load and evaluate there, which shows it breaks no rule but its own.

The file holds `format`, `limits` (each tested code to its number) and `cases`. A case has an
`id`, the `code` it tests, the `count` it reaches under that code's rule, and one of:

* `text` or `value`: an expression, with an optional `scope`, evaluated as the
  [numeric vectors](types-numerics.md#vectors) evaluate one, in a position that imposes no type;
* `document`: a source definition, loaded, with `bundle`, a map from `<id>@<version>` to the
  definitions its uses name. Every digest is `sha256-` and 64 zeros; step 2 is outside these
  vectors.

`outcome` is `"ok"`, or `{kind, code}` for the error the case must raise. A case at the limit is
`"ok"`, except `json-depth-600`, whose arrays also break the AST depth limit, the rule after
JSON nesting; a case past the limit raises its own code. `typing: true` marks a load error that
only typechecking finds. The two `exponent-pow` cases reach 16^7 and 16^8, the counts nested `pow`
can reach on either side of the limit.

No vectors exist yet for the limits below; their cases follow in M1a:

* the intake limits, whose smallest cases are files of hundreds of megabytes;
* `limitTable` cells, whose smallest case is a table of over 6 MB;
* `limitCost`, whose weights are M1a's;
* `limitListBytes`, `limitRecords` and `limitOutput`, which trip during geometry, where the order
  of evaluation is provisional ([E1](evaluation.md#open-items)) and the record count depends on
  Annex C item 4;
* `limitListLength`, which no v1.0 construct reaches.

From this directory, after `npm ci --ignore-scripts`:

```sh
node tools/limits.mjs           # checks
node tools/limits.mjs --write   # regenerates vectors/limits.json
```

## Open items

Each item is in [Annex C](../docs/spec-sketch.md#annex-c-open-items) with the number given.

| Id | Annex C | Open point | Provisional choice |
|---|---|---|---|
| L1 | 111 | A bound on dimension exponents, which the grammar and the wire schemas leave unbounded | `limitExponent`: magnitude at most 2,147,483,647, on every dimension load reads or typing computes, as `rust/param` bounds them |
| L2 | 112 | A bound on the names in one compound unit | `limitUnitNames`: at most 64 names in all; `rust/param` counts only names whose factor is not a power of ten, 64 per side |
| L3 | 113 | A bound on the digits of a numeral or a `q` | `limitDigits`: at most 400 digits, leading and trailing zeros included; `rust/param` bounds none |
| L4 | 114 | The shape of the static recurrence and a bound on `repeat` `max` | the [recurrence](#the-static-recurrence) above: every representation entry whatever the bake profile, `when` ignored, a `switch` charged its costliest case, a slot use charged zero at load; `limitRepeat` at 10,000 |
| L5 | 115 | Rows of the sketch's table whose scope or number this file sets | `limitPoints` counts the points of one polygon, at 10,000, since a 2D point is three AST nodes and the sketch's 100,000 points could not load under `limitAstNodes`; `limitListLength` only for lists built at evaluation (1.2); `limitString` only for `concat` and `format` results; `lookup` units R × (K + L); 8 list bytes per element; the IFCX nesting depth read as the file's JSON nesting; the sketch's 50,000,000 mesh elements per file read as points; baked bytes as RFC 8785 bytes |
