# Expression and structure limits

M0 deliverable 12 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
Normative for v1.0 in the sense the [spec sketch](../docs/spec-sketch.md) gives Part 1. This file
holds the resource profile of [ADR 0017](../docs/adr/0017-resource-limits.md): the counting rule of
every limit, the static recurrence that bounds a definition's work, and boundary vectors generated
from the table. v1.0 is released with the numbers as they stand here (decided 2026-12-22, Annex C item 16). They
are chosen and not calibrated on real content. A later release can raise a limit, a per-file one included, or
lower a price in [Cost](#the-static-recurrence), and never does the reverse, so a file within the limits stays
within them. This does not hold for the three [watchdogs](#watchdogs-and-per-file-limits): each program sets
its own for memory, and the values of the other two are placeholders and can change at any time. The [op
weights](#op-weights) are measured. They leave out the kernel's work, which the kernel-steps watchdog and
`limitOutput` bound. Points decided after the first draft are listed under [Decisions](#decisions); this file
and its vectors follow each.

## Contents

* [Rules](#rules)
* [The table](#the-table)
* [Watchdogs and per-file limits](#watchdogs-and-per-file-limits)
* [The static recurrence](#the-static-recurrence)
* [Names](#names)
* [Units, exponents and digits](#units-exponents-and-digits)
* [Vectors](#vectors)
* [File vectors](#file-vectors)
* [Intake vectors](#intake-vectors)
* [Decisions](#decisions)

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
    the order `limitUseDepth`, `limitUseCount`, `limitSlotBytes`, `limitCost`, `limitBooleanDepth`
    ([canonical order](evaluation.md#canonical-order) item 1). Ahead of them comes what only step 4
    counts, its [nodes](#nodes-in-step-4);
  * **evaluation**: while the instance evaluates; an evaluation error of the instance. A meter
    "per instance" sums over everything the instance evaluates, its checks and expanded nested
    uses included, whether shared or non-shared. Which failure an instance reports when a meter trips is as
    [E1](evaluation.md#decisions) decides.
* JSON nesting is found while parsing, before any other rule; the nesting a source document gains
  in canonical form is found once it is lowered. [Names](#names) are checked next, on the document
  as parsed, and one past `limitName` stops the load too: it reports each such name and nothing
  else, so no rule builds a path from one. Except for checks cut short by [`limitDrawn`](#counting-placed-ops), a loader reports every other load error
  ([Load report](evaluation.md#load-report)).
* Each code is in the [registry](error-codes.md#resource-limits). An evaluation or step 4 limit
  found while a type node is expanded is a validation error of that node with the same code; an
  intake or load limit stays an error of the file or document.

## The table

| Limit | Code | Checked | Number | Counting rule |
|---|---|---|---|---|
| File bytes | `limitFileBytes` | intake | 500,000,000 bytes | The bytes of the IFCX file as read, before any decoding. Below the longest string of Node 22, 536,870,888 characters, so a tool there can decode a file within the limit to one string (Annex C item 16). |
| Embedded document | `limitEmbedded` | intake | 4,194,304 bytes (4 MiB) each; 67,108,864 (64 MiB) per file | The UTF-8 bytes of each document or supplied mesh a node embeds as a string ([IFCX carrier](../docs/spec-sketch.md#ifcx-carrier)), after JSON unescaping, counted before the string is allocated; the per-file number sums them, every occurrence as the file has it, before composition (Annex C item 162). |
| Baked mesh or curve | `limitMesh` | intake | 1,000,000 per node; 50,000,000 per file | The points of each baked mesh or curve and each embedded supplied mesh, by the [rules below](#counting-at-intake). The number per node is on each mesh or curve as the file has it, before composition, and the per-file number sums every occurrence (Annex C item 162). Triangles are bounded by the file and embedded-string byte limits. |
| IFCX structure | `limitStructure` | intake | 1,000,000 entries; 10,000,000 attributes; depth 64 | Entries: the members of the file's `data` list. Attributes: the members of every entry's `attributes`, summed. Both count every occurrence, before composition: two entries of one path are two, and an attribute that both have counts twice (Annex C item 162). Depth: the JSON nesting depth of the file as read, a scalar 0 and an array or object one more than its deepest element or member value. |
| JSON nesting | `limitJsonDepth` | load; intake, on an embedded supplied mesh | 600 | Each definition and package document in canonical form, a source document counted after lowering, and each embedded supplied mesh: a scalar has depth 0, an array or object one more than its deepest element or member value. Lowering adds nesting and removes none, so a loader may reject a source document deeper than the limit while parsing it. |
| Name | `limitName` | load | 256 characters | Each [name](#names) of a definition or package document, in Unicode code points, as `limitString` counts them. |
| AST depth | `limitAstDepth` | load | 256 | Each expression after lowering: the nodes on its longest root-to-leaf path, the root counting 1. A `lit`'s arguments add none, nor do the strings that `ref`, `lambda` and `get` take. Lowering stops at 257, so expression text, where parentheses add no node, and JSON reach the same verdict. |
| AST nodes | `limitAstNodes` | load | 100,000 | Each definition document: the nodes of all its expressions after lowering, summed; a `lit` is one node. The `at` and `by` of a datum (1.1) are two of them; what a [datum](datums.md) computes with them adds none. A nested definition counts in its own document. |
| `pow` exponent | `limitPow` | load | 16 | The integer literal `n` of each `pow(x, n)` ([lowering rule 7](grammar-and-lowering.md#lowering)). |
| Digits | `limitDigits` | load | 400 | Each numeral in expression text and each `q` of a quantity literal: its decimal digits before and after the point, leading and trailing zeros included. The sign and the point do not count. A JSON number is not counted: the JSON parser reads it as the nearest binary64 with no unit factor, and the document limits bound its length. |
| Unit names | `limitUnitNames` | load | 64 | Each unit string, the `u` of a quantity literal, a `displayUnit` or a unit after a numeral in expression text: the unit names it holds, on both sides of the `/` ([Compound units](types-numerics.md#compound-units)). A named unit has one. |
| Dimension exponent | `limitExponent` | load | 2,147,483,647 | The magnitude of every exponent of every dimension the load step reads or computes: a unit's dimension, a `lit` node's dimension object, and the dimension typing gives each expression and subexpression ([Types](types-numerics.md#types)). |
| Polygon points | `limitPoints` | load | 10,000 | The points of each `polygon` or `polyline` op: the length of its `points` list ([Profiles](ops.md#profiles)), fixed at load since a list's length is part of its type. |
| `repeat` max | `limitRepeat` | load | 10,000 | The `max` of each `repeat` op. |
| Table size | `limitTable` | load | 10,000 rows; 1,000,000 cells | Each table, inline or in a data package, when the document that holds it loads. Rows: the members of `rows`. Cells: rows times the members of `columns`. |
| `inherits` depth | `limitInherits` | validation of a node | 8 | `inherits` edges from an occurrence to the farthest node of its [composition](value-resolution.md#composition), over the longest path; a cycle has no end and is past it (Annex C item 188). |
| `use` depth | `limitUseDepth` | load; evaluation, step 4 | 8 | Depth of the root definition ([recurrence](#the-static-recurrence)). |
| `use` occurrences | `limitUseCount` | load; evaluation, step 4 | 4,096 | Uses of the root definition ([recurrence](#the-static-recurrence)). In step 4 also the nodes below the root, counted before each is added ([nodes](#nodes-in-step-4)) (nodes: Annex C item 141). |
| Ops in step 4 | `limitNodeOps` | evaluation, step 4 | 1,000,000 | NodeOps of the instance: the ops, inputs and values that the walks of step 4 go over, on every node, the root too, counted before a node is added ([nodes](#nodes-in-step-4)) (Annex C item 141). |
| Slots by path | `limitSlotBytes` | load; evaluation, step 4 | 16,777,216 bytes (16 MiB) | SlotBytes of the root definition: the slots by path in its body key and in those of the shared children it places, each the bytes of its path and 77 more ([recurrence](#the-static-recurrence)) (Annex C item 141). |
| Weighted cost | `limitCost` | load; evaluation, step 4 | 10,000,000 units | Cost of the root definition ([recurrence](#the-static-recurrence)), with the [op weights](#op-weights). |
| Placed ops | `limitDrawn` | load | 1,000,000 | Per definition in 1.1, the ops reached and boolean operand names in the [walk for each distinct placement target](#counting-placed-ops). |
| Boolean nesting | `limitBooleanDepth` | load; evaluation, step 4 | 256 | Booleans of the root definition ([recurrence](#the-static-recurrence)) (Annex C item 127). |
| String length | `limitString` | evaluation | 4,096 code points | Each result of `concat` and `format`, `concat`'s after NFC ([Strings](builtins.md#strings)), each string an expression reads from an input or slot value or a `lookup` returns, in code points. A material that an op or a binding reads counts by its node path or URI, wherever it comes from (Annex C item 145). `format` knows its length before it writes. A string literal is bounded by the load limits and charged in Cost ([recurrence](#the-static-recurrence)). |
| `lookup` units | `limitLookup` | evaluation | 10,000,000 units per instance | Each `lookup` the instance evaluates charges R × (K + L) before it scans: R rows in the table, K key columns, and L the code points of the string key values the call passes, summed. |
| List bytes | `limitListBytes` | evaluation | 16,777,216 bytes (16 MiB) per instance | Each evaluation of a `list` node charges 8 bytes per element before the list is built, and each `flatten` (1.1) the same for its result, after its argument's own charges. |
| List length | `limitListLength` | load; evaluation | 10,000 | At load, the elements that the `flatten` calls (1.1) of one expression give, summed over the calls, one in an untaken branch or in another's argument included. An array of texts is one expression. At evaluation, the elements of a list whose length is known only then, as the 1.2 builtins `range` and `map` build. No v1.0 list is either: a `list` node's length is fixed at load and counts towards `limitAstNodes`. |
| Emitted records | `limitRecords` | evaluation | 100,000 per instance | The procedural records step 6 emits for the instance, over every representation of the effective profile and every expanded nested use. A record a boolean holds counts too, each copy again, and so does the union a composed operand stands for ([Counting records](#counting-records)). |
| Frames | `limitFrames` | evaluation | 64 on one record or placed shared child; 250,000 per instance | The [frames](hashes-records.md#procedural-records) that place a record or a placed shared child: one for the `at` of its op and of each op around it, enclosing uses included. Per instance: those of all records that `limitRecords` counts, copies included, and of all placed shared children ([Counting frames](#counting-frames)) (Annex C item 158). |
| Text of records | `limitRecordText` | evaluation | 33,554,432 bytes (32 MiB) per instance | For each record that `limitRecords` counts, copies included: the RFC 8785 bytes of the values of its `path`, `material`, `part`, `style` and `class`, as the [record form](hashes-records.md#procedural-records) writes them. A member the record lacks counts nothing ([Counting record text](#counting-record-text)) (Annex C item 159). |
| Values and use sites | `limitValueBytes` | evaluation | 16,777,216 bytes (16 MiB) per instance | What the [`sourceHash`](hashes-records.md#sourcehash) preimages of the instance and of the shared children it places hold as RFC 8785 bytes in two places, plus [context bindings](#counting-values-and-use-sites) from 1.1: the `values` of each shared child, defaults and nested slot values included, and each key of `uses` and `packages` ([Counting values and use sites](#counting-values-and-use-sites)) (Annex C items 144 and 160). |
| Baked output | `limitOutput` | evaluation | 1,000,000 vertices; 67,108,864 bytes (64 MiB) per instance | Vertices: the points of every mesh step 7 makes for the instance, placed supplied meshes, the operands of booleans and the kernel's results included. Bytes: the RFC 8785 bytes of those meshes as the baked nodes store them. Both are counted [mesh by mesh](#counting-a-mesh). The cut of a host (1.1) has the same two bounds for itself: its vertices are the points of the parts and voids, once, of the operands of its calls and of their results, all but the results counted before the first call; its bytes are those of the cut `Body` children ([The cut](cuts.md#the-cut)). |
| Bytes of a cut stamp | `limitCutBytes` | evaluation | 4,194,304 bytes (4 MiB) per host | The canonical UTF-8 bytes of the new `cuts` array (1.1), including brackets, separators, escaping, matrices and each occurrence of a repeated path. Count before copying the paths or building the stamp. |
| Pairs of a cut | `limitCutPairs` | evaluation | 20,000,000 per host | The cut of a host (1.1): the triangles of its parts, summed, times those of its voids, summed, before any is compared ([The cut](cuts.md#the-cut)) (Annex C item 209). |
| Work of a cut | `limitCutWork` | evaluation | 40,000,000 per host | The kernel calls of the cut of a host (1.1): from the triangles and boxes of each, all before the first call ([Counting the work of a cut](#counting-the-work-of-a-cut)) (Annex C item 212). |

A table that breaks `limitTable` is split into several data packages
([Splitting](../docs/spec-sketch.md#tables-and-data-packages)). The cells its rows leave out are not reported,
since they are no text and could be very many. An op named in an `of` is consumed:
it emits no record of its own where it stands, only within its boolean's `operands` or where a `place` or `mirror` draws it
([Placed ops](ops.md#placed-ops), [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 4).

### Counting placed ops

In 1.1, `limitDrawn` bounds the work of finding the [ops drawn together](ops.md#placed-ops) at load.
Start a walk for each distinct op named by a `place` or `mirror` in the definition. Several placements of
the same op give one walk. Sum the walks across all entries and [voids](cuts.md#voids) of the document. A void counts like an entry.

* Visit the named op. Visit the ops of every `group`, every `switch` case and every `repeat` body
  reached, in the same representation entry. Follow no `use` into another definition.
* At each `difference` or `union` reached, visit each operand that stands in the same list as the
  starting op. A name inside a sibling does not bring that sibling along. A `place` or `mirror`
  reached adds no visits for its own `of` in this walk. Its targets have walks of their own.
* Count one for each op visited, once per walk, plus one for each name written in the `of` of
  every boolean visited. Two booleans naming the same operand count both names. Count even
  when a name fails the sibling rule, a `when` is false, `emit` is false or a repeat has `max` zero.

For example, let a union name two blocks beside it. A `place` and a `mirror` both name the union.
The one walk counts five units, three ops and two names. If the `place` also names the first block,
its own walk adds one unit, for six in all.

At 1,000,001 stop the walks and report `limitDrawn` at `#`. Checks that need the unfinished lists
can give fewer errors. In the [load report](evaluation.md#load-report) this code follows
`limitBooleanDepth` at the same path. The other codes keep their order.

### Counting at intake

Annex C items 161 to 164.

* An IFCX file is UTF-8 without a byte order mark. One that is not valid UTF-8, anywhere, or that starts with the
  bytes EF BB BF is the validation error `fileEncoding` of the file, which is not rendered. A reader does not
  repair it: many decoders put U+FFFD for a byte they cannot read or drop the mark, and two readers would then
  have two texts of one file. U+FEFF inside the file is a character like any other. The size of the file is checked
  first, so a file past `limitFileBytes` need not be read. `fileEncoding` comes before every other check and is
  then the only error of the file, also where another fault stands before the byte. A reader that is given
  a decoded text and not the bytes cannot check this, and the rule falls to whoever decoded it.
* An attribute counts by its key as a direct member of an entry's `attributes`: `usd::usdgeom::mesh` for
  a baked mesh, `usd::usdgeom::basiscurves` for a curve, `ifcxparam::definition` and `ifcxparam::mesh` for an embedded document or mesh, a
  string. The same key anywhere else means nothing here.
* The points of a mesh or curve are the elements of the list that is the member `points` of its object, each
  element one, whatever it is.
* The nesting of an embedded mesh counts `[` and `{` up and `]` and `}` down outside strings, a
  backslash in a string escaping the next character, whether or not the text is JSON, as for the
  [vectors](evaluation.md#vectors).
* The points of an embedded mesh count only once its text has ended and is JSON, so a counter does not
  stop at them before that. A text that is not JSON has no points: the reader refuses it when it
  parses it, and `limitEmbedded` bounds its size.
* Intake does not judge the member names in an embedded text. Whoever parses the text refuses a
  repeated name: a definition does not load, and a mesh is not canonical and stays unresolved
  ([Supplied meshes](../docs/spec-sketch.md#supplied-meshes)). Until then every occurrence of `points`
  counts for the mesh.

## Watchdogs and per-file limits

**Memory.** The format prescribes no memory limit. Each program that loads, evaluates or bakes files sets its own, to
suit the machines it runs on. It should set one, since the other limits of this file do not take its place
(decided by the maintainer on 1 January 2027).

These limits have no code and are not errors. A watchdog on memory may also stop a load: the document is
then pending, neither loaded nor refused, and its report holds no error. The limits alone do not
bound memory: names of 256 characters still allow about 11 GB of op paths (150,000 ops under 285
nested ones), and literals and URIs, which are no names, can be copied as often. The npm package measures
the live data a call adds, at most 384 MiB, so a call gives one answer whatever ran before it. What
the caller holds open counts only once all live data passes 3 GiB of the 4 GiB a wasm module can
address, which a call that starts at 2.6 GiB can reach. A watchdog is an implementation limit and is not
conformance-tested ([ADR 0017](../docs/adr/0017-resource-limits.md)); its two numbers below are placeholders,
which the numbers per file are not. A `polygon`'s self-intersection test and its ear clipping ([Outlines](ops.md#outlines)), and the
self-intersection test of an outline its profile's own `at` has placed ([Cap triangulation](ops.md#cap-triangulation)), run in step 6
and are charged to the kernel-steps watchdog, since `limitPoints` bounds their count but not their
work, which grows faster than the points (ruled 2026-12-11). A polygon near `limitPoints` can
therefore load and leave its instance pending: the comb of the `points-10000` vector does under
the reference evaluator, while one of 3,000 points takes under half the budget. What one step is, is the
implementation's; the reference evaluator charges one per point or corner an ear test reads and one
per pair of edges compared. The reference evaluator has a watchdog of its own on tables and text,
1,000,000,000 units per instance: it counts the units of each `lookup` it evaluates and 16 units per code
point of each text that `concat` joins and that is not ASCII.
So one instance can join 62,500,000 such code points, for example 625,000 labels of 100 each. When
a per-file limit or the per-file wall time is exceeded the evaluator stops and reports a
diagnostic: instances already evaluated keep their results; the instance being evaluated loses its
partial results and, like the remaining ones, keeps its stored geometry and is
[pending](../docs/spec-sketch.md#instance-status). Top-level instances evaluate in the order of
their node paths, sorted by code units as [preimage members](hashes-records.md#preimages) are, so
which instances remain is fixed. From v1.1 one that [reads its host](context.md#host) comes after the host: at its turn in that order its host is evaluated first,
where it is an instance that has not been, and before that the host's own where that reads one. Visit the hosts of a shared opening in the same path order, each once. Within a top-level instance, generated children keep their evaluation
order, index order for a `repeat`. A shared child's generated children are evaluated in index
order at its first use site in definition order within each top-level instance; a later use site there
reuses them only when everything the child reads is identical to the first site's: values, slot
values and context bindings, such as the `handedness` from `mirror`; otherwise it evaluates its
own. Reuse covers the evaluation result only: at each use site the shared child takes its path from
its own parent node, and its generated children take theirs from it
([Generated identity](transforms-identity.md#generated-identity)), so two use sites get distinct
identities. Reuse never crosses top-level instances. Generated children count towards the per-file
instances-evaluated limit at every use site that evaluates them and towards the vertices-baked limit at
every one that places them, reused or not, and a flex
case that a per-file limit interrupts gives no result
([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 64). When one
charge exceeds both an instance limit and a per-file limit, the per-file limit applies.

Each use site of a shared child, reused or not, also charges the per-instance limits
`limitLookup`, `limitRecords` and `limitOutput`, as if it were evaluated there, so reuse never shows
in a result (ruled 2026-12-18, maintainer). `limitFrames`, `limitRecordText` and `limitValueBytes`,
added later, are charged in the same way ([Annex C](../docs/spec-sketch.md#annex-c-open-items) items 144 and 158 to 160). So is
`limitListBytes`, since all expanded uses draw from the same per-instance limits
([Evaluation order](evaluation.md#evaluation-order)).

The per-file rows count as follows:

* **Instances evaluated**: one for each top-level instance when its evaluation starts, even if it
  turns out not evaluable, and one for each generated child at each use site that evaluates it,
  reused or not, after the bindings, value tests and table checks of its `use` and the charge of
  `limitValueBytes`, and before its own evaluation. A
  flex case counts none, nor do the children it generates.
* **Vertices baked**: as `limitOutput` counts them, [mesh by mesh](#counting-a-mesh). The cut of a host (1.1) charges its own: the points of its parts and
  voids, of the operands of its calls and of their results ([The cut](cuts.md#the-cut)). A host that it ends is pending, like an instance.
* **Weighted cost**: Cost of each top-level instance's and flex case's root definition with the
  slot candidates in effect, charged where [step 4](evaluation.md#canonical-order) charges
  `limitCost`: the whole Cost, also where it passes `limitCost`. It covers every `use`, so a generated child adds none of its own.
* **`lookup` units**: each charge `limitLookup` counts, when it counts it.
* **Values and use sites**: each charge `limitValueBytes` counts, when it counts it. One that passes
  `limitValueBytes` charges the file one byte more than the instance had left, however long the values
  are, so a tool can stop counting there (Annex C items 144 and 160).
* **Work of cuts** (1.1): as `limitCutWork` [counts it](#counting-the-work-of-a-cut), for each host within that limit, before its first kernel call.

An instance's failure ends its charges. What a tool evaluates past it, such as the checks after a
failed one, charges the file nothing, so it cannot make the instance pending
([Canonical order](evaluation.md#canonical-order)).

Four more points ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 64), decided
2026-12-22 (maintainer):

* an instance that fails or is not evaluable keeps what it charged, the charge that exceeded its
  instance limit included;
* flex cases charge the file in the order the caller evaluates them, before, between or after its
  instances;
* an instance counts as evaluated at the points the first row above gives;
* step 7 counts `limitOutput` and the per-file vertices mesh by mesh, as
  [Counting a mesh](#counting-a-mesh) says.

| Kind | Limit | Number | On exceed |
|---|---|---|---|
| Watchdog | Peak memory of the geometry job, cancellable | set by each program | the instance is pending |
| Watchdog | Kernel steps, cancellable | 10,000,000 steps per instance | the instance is pending |
| Watchdog | Wall time per file | 120 s | evaluation stops (above) |
| Per file | Instances evaluated, vertices baked | 100,000 / 50,000,000 | evaluation stops (above) |
| Per file | Weighted cost and `lookup` units over all instances and flex cases | 1,000,000,000 units each | evaluation stops (above) |
| Per file | Work of the cuts of all hosts (1.1, Annex C item 212) | 80,000,000 units | evaluation stops (above) |
| Per file | Values and use sites over all instances and flex cases (Annex C items 144 and 160) | 1,677,721,600 bytes | evaluation stops (above) |

The kernel-steps watchdog is per instance, so it covers every kernel call for the instance. A host whose
kernel cannot see where an instance starts bounds each call by itself, and a call that passes that bound
leaves the instance pending. All calls of one instance together can then take more steps than the watchdog
allows (Annex C item 16).

### Counting records

A record counts towards `limitRecords` when evaluation makes it, before it is kept: a drawn one, and
one an op named in an `of` gives, once each. When the ops of a scope have evaluated, its booleans are
put together. Then each of these counts too, before it is made: the `union` a composed operand stands
for, 1; a copy of an operand that an earlier boolean of the scope has taken, every record in it; and a
boolean that is not empty, 1.

The ops of a scope count these in document order, each after the ops it holds and then those its `of`
names, in the order of that list. An op whose `when` is false keeps its place in this order, with the ops
it holds and names. So an instance past two of `limitRecords`, `limitFrames` and `limitRecordText` reports the one it
passes first (Annex C items 158 and 159).

All of a scope's are counted before the first is made, so no more records are held than are counted, but for
a boolean's own: one that waits for its scope to close, and one that proves empty, holds its own
record uncounted, at most one at a time for each `difference` and `union` in the document. A
hidden record counts nothing, nor does a hidden boolean, which takes no operands, and an empty
`difference` takes none (Annex C item 125).

### Counting frames

The frames of a record are the evaluated `at` of its op and of each op around it, also of those around
each enclosing `use` that is not shared. The frames of a shared child that is placed are those of its
`use`, and its own records start without any. An `at` that moves nothing is a frame, the plane of a `mirror` (1.1) is one around what it draws, an op without an
`at` adds none, and the own frame of a profile is not counted.

The work an instance causes is bounded before it is done, so both numbers of `limitFrames` are tested
before a frame or a record is added (Annex C item 158):

* **64 on one record or placed shared child**: when an `at` or a plane has evaluated and 64 frames enclose it
  already, whatever the op then gives.
* **250,000 per instance**: each record adds its frames where it counts towards `limitRecords`
  ([Counting records](#counting-records)), after that count, so a record that passes both limits is
  `limitRecords`. The copy of an operand adds the frames of every record in it. A shared child that is placed adds
  its frames after the charge of `limitValueBytes`, before it counts as an instance evaluated.

No per-file limit counts frames. Step 6 makes a frame where it evaluates an `at`, which Cost pays for,
step 7 takes a vertex through at most 64, and both are bounded per file. An evaluator can hold a frame once for all
the records in it. The record form lists it on each, so the second number bounds that form.

### Counting record text

The work an instance causes is bounded before it is done, so each record adds its text where it counts
towards `limitRecords` ([Counting records](#counting-records)), before it is kept. The text comes after that
count and after `limitFrames`: a record that passes several of the three is reported by the first of them
(Annex C item 159).

* The text of a record is the RFC 8785 bytes of the values of `path`, `material`, `part`, `style` and `class`,
  quotes, braces and the member name inside `material` included. The names of the five members are not counted.
* A member the record lacks counts nothing. A solid record without a `material` has no `part`, `style` or
  `class`, so its `path` alone counts; so it is for the `union` that a composed operand stands for. A curve
  record has no `material` or `part`, so its `path`, `style` and `class` count.
* The `path` is the whole one, with the use site before the `#`. A shared child's records have the paths of the
  child's own record set, so a child counts the same wherever it is placed.
* A `difference` or `union` counts once the ops of its scope have evaluated, and its record holds no text until
  then. An empty one adds none.
* The copy of an operand adds the text of every record in it. A hidden record adds none.

No per-file limit counts text. Copying what an instance holds at the limit is work of the order that the Cost
of such an instance stands for, and Cost is bounded per file. A tool can drop the records of an instance
before it evaluates the next.

### Counting values and use sites

`limitValueBytes` counts as an instance evaluates, before what it counts is written:

* **declared contexts (1.1)**: at the root and at each expanded use, before binding, count 32 bytes plus
  the UTF-8 length of each declared context name. For each field count 32 plus the UTF-8 lengths of its
  context and field names, even if missing, since each installs a value or a deferred error. Add the UTF-8
  length of each supplied string or enum member before copying it. A passed field counts only if its type
  matches. The reserved `handedness` has no charge. A writer checks the same budget before gathering the
  host fields. The binding counts once, including when the parent and child share an instance. Each additional
  host binding compared for a shared opening counts separately against the file's value bytes, before copying.
* **a key of `uses`**, the use site in quotes: for each `use` that is expanded, shared or not, hidden or not,
  after its bindings, value tests and [table checks](value-resolution.md#tables-that-check-themselves);
* **the `values` of a shared child**: next, before the child is evaluated;
* **a key of `packages`**, the table name with its use site, in quotes: where the instance first reads that table,
  after the charge of `limitLookup`.

Each key counts as the preimage that holds it writes it: with the use sites below the instance or the innermost
shared child. The digests beside the keys have one length and are not counted. The count changes no
preimage and no digest (Annex C items 144 and 160).

### Counting a mesh

Step 7 counts each record's mesh before it makes the next one, in the order it bakes them: the
representation entries in order and the records of each in op order, then the [voids](cuts.md#voids) (1.1) in id order, then the envelopes in id order,
then the shared children, each in the same way
([Canonical order](evaluation.md#canonical-order) item 5). For each mesh, in this order:

1. its points, those the rules of [Solids](ops.md#solids-1) list, so a point on the axis of a `revolve` once,
   against the per-file vertices and then against the vertices of `limitOutput`;
2. its points are placed and rounded, and one that is not finite is `nonFinite`;
3. its bytes, against the bytes of `limitOutput`: what the mesh adds to the RFC 8785 form of the
   `usd::usdgeom::mesh` value of the baked node it belongs to,
   `{"faceVertexIndices":[...],"points":[...]}`. These are its indices, offset by the points before
   them in that node, and its placed and rounded points, with the comma that joins each list to what
   the node already holds. The first mesh of a node also adds the 36 bytes of that object with
   both lists empty.

The bytes counted for a node therefore sum to the bytes of its stored mesh value; its key and the
node's other attributes do not count. The first test that fails decides. A mesh that exceeds both
the per-file vertices and `limitOutput`, in vertices or in bytes, stops the evaluation of the file
and leaves its instance pending. One that exceeds `limitOutput` alone fails its instance, whose later
meshes are not counted. A mesh whose points [Solids](ops.md#solids-1) fixes needs no kernel, so no
kernel failure changes its count. An envelope counts as the solid its op is: a `cutOut` adds the 66
points and 128 triangles of an `extrude` of a `circle`, a `block` its 8 points and 12 triangles, to
the same totals as the `Body`, and each is one record for `limitRecords`. Under a profile without
`Clearance` it is neither evaluated nor counted, while Cost, below, always counts its op. The mesh of a boolean is counted when the kernel returns it, and an
empty one counts nothing.

Decided 2026-12-22 (maintainer, Annex C item 133): what a boolean makes on the way to its
result counts too, so these limits bound the meshes that are alive at once and what all the kernel
calls of an instance are given. The points of each operand mesh, and those of an inner boolean's
result, count as in 1 when the mesh is made, at the op it comes from. Their bytes do not count, since
no baked node stores them. Instead the triangles of every result the kernel returns, an inner one or
not, count at 6 bytes each, the least that three indices take, and those of an instance must fit the
bytes of `limitOutput`. This test follows the count of the result's points. A supplied mesh in a
`union` is counted once, as any placed one, when it is appended. The one operand left of a boolean that
needs no kernel call ([Geometry calls](ops.md#geometry-calls)) is its result, and its points count
once.

### Counting the work of a cut

What a kernel has to do for a [cut](cuts.md#the-cut) does not follow from the size of its result, so its work is counted from what it is given. One call
subtracts the voids that reach a solid from that solid. Its work is

`V * V + floor(H * H / 100) + 200 * (H + V) + the sum over its voids of t * m * d * d`

* `H` is the number of triangles of the solid and `V` that of all its voids together.
* `t` is the number of triangles of one void, `d` the number of voids near it, itself included, and `m` the number of their triangles, its own included.
* Two voids are **near** each other when their boxes are at most 0.0001 m apart on each axis, so boxes that touch or overlap are near. A box is the least one
  parallel to the axes of the host around the corners of the triangles of a void, as [step 3](cuts.md#the-cut) places them, without rounding. On each axis, in binary64:
  `low - 0.0001 <= other high` and `other low - 0.0001 <= high`.

`limitCutWork` bounds the sum over the calls of a host. All numbers are whole, and the count is exact: a tool takes every number of triangles or voids, every
product and every sum above 40,000,001 as 40,000,001, but `H * H` only after it is divided by 100 and rounded down. No product of two such numbers reaches 2^53, so 64-bit integers and the numbers of JavaScript agree on
every host. This changes no outcome, since no factor is below 1 and no term below 0.

Counting stays cheap. The terms without `t`, `m` and `d` are summed over all calls first, and a host they take past the limit fails there. So boxes are
compared only where the `V * V` sum to at most 40,000,000, and each void has a triangle or more. That is at most 20,000,000 pairs of boxes for a host, and
1,250,000 where every void is a closed mesh, which has 4 triangles at least.

What passes, in one wall of 12 triangles whose openings are not near each other: 518 rectangular ones, or 67 round ones of 24 corners. A host over the
limit passes when its holes have fewer corners, or when it is drawn as several solids side by side, each with some of the openings. Layers do not help, since every
opening reaches all of them.

The work of the cuts is also [summed over the file](#watchdogs-and-per-file-limits), at most 80,000,000 units, in the [order in which the hosts are
cut](cuts.md#which-host-is-cut-and-when). A host is charged once its own count is within `limitCutWork` and before its first call. One over `limitCutWork` fails
and charges nothing, since no kernel works for it. The host that passes the sum is pending, and so is each after it that an opening still has to cut. A writer says so at each and
names the limit. It never writes such a host uncut as if that were its result: the host keeps what the file stored of it.

In plain numbers, a file can have about 7,000 walls with three rectangular windows each. Or it has 1,000 such walls and two slabs with 60
round holes of 24 corners each, which take 75,498,282 units. A program that opens larger buildings may set a higher sum for its files, as it may for the other
numbers per file. That changes how many hosts are cut and never what a cut gives. `limitCutWork` itself is the same for every program.

The formula and both numbers are provisional. They were fitted to measured times of the reference kernel, version 41.0.0, and promise no time: some cuts take much
longer than their count says. They are set again before 1.1 is released, from a measurement with the kernel it is released with, which also covers voids that are not
prisms and hosts with holes or of several solids. From then on they can only be raised.

## The static recurrence

Six functions of a definition document d bound its expansion before anything is evaluated:
Depth(d), the deepest chain of nested uses; Uses(d), the use occurrences its expansion can reach;
Cost(d), the weighted work; Booleans(d), how deep its booleans nest; Slots(d), the slots by path its
[body key](hashes-records.md#body-key) can hold; and Placed(d), the same for the shared children it
places. Each walks every representation entry of d (Cost also its
envelopes), whatever the bake profile, and counts every op regardless of `when`. They cover the v1.0 ops, `place`, `mirror` and `element`; a later
slice that adds an op holding ops adds its row. For an op list L, X(L) is the sum of X(o) over
its ops, but for those that only a `place` or `mirror` names, which count 0 there. For a `place` or `mirror` o, D(o) is what it draws:
each op that its `of` names, with the operands that come along ([Placed ops](ops.md#placed-ops)), an op counted again for each name that
brings it, and there by its own row.

| Op o | Uses(o) | Cost(o) |
|---|---|---|
| `use` with `ref` naming d′ | 1 + Uses(d′) | w(o) + N(o) + E(d′) + Cost(d′) |
| `use` with `slot`, at load | 0 | w(o) + N(o) |
| `use` with `slot`, in step 4, candidate c | 1 + Uses(c) | w(o) + N(o) + E(c) + M(o) + Cost(c) |
| `repeat` | `max` × Uses(`body`) | w(o) + N(o) + `max` × (N(`key`) + Cost(`body`)), the bracket at least 1 |
| `switch` | the greatest Uses(case) | w(o) + N(o) + the greatest Cost(case) |
| `group` | Uses(`ops`) | w(o) + N(o) + Cost(`ops`) |
| `place`, `mirror` (1.1) | Uses(D(o)) | w(o) + N(o) + Cost(D(o)) |
| `element` (1.1) | 1 + Uses(the `ops` of its entries) | w(o) + N(o) + 1 for each entry + Cost(the `ops` of its entries) |
| `extrude`, `revolve` | 0 | w(o) + N(o) + Cost(`profile`) |
| any other op | 0 | w(o) + N(o) |

* Uses(d) is Uses(L) over the op lists of d's representation entries.
* Depth(d) is 0 when d holds no `use`, and otherwise the greatest 1 + Depth(d′) over its uses at any
  depth of `group`, `repeat` and `switch`, d′ being the definition the use reaches, drawn where it stands or not. An `element` counts as a
  use, whose uses and elements are those in its entries, so elements nest in one chain with uses. A slot use
  adds no level at load or when its slot is unset; in step 4 it reaches its candidate (below).
* Booleans(d) is the greatest Booleans(o) over the ops of d's representation entries, those of its elements included. For a
  `difference` or `union` it is 1 plus the greatest over the ops its `of` names, where a `group`,
  `switch`, `repeat`, `place`, `mirror` or `use` counts 1 more, for the `union` it may stand for; for a `group`, `switch`
  or `repeat` it is the greatest over the ops it holds; for a `place` or `mirror` the greatest over the ops its `of` names; for a `use` it is Booleans of the definition it
  reaches, and 0 through a slot at load or when the slot is unset; for any other op it is 0. So no
  record nests more booleans than its definition counts, and at 256 a record set stays within the
  nesting of `limitJsonDepth` (Annex C item 127).
* Slots(d, R), for a representation identifier R, is a set of slot paths, as the `slots` of a
  [body key](hashes-records.md#body-key) lists them: the id of each slot that a non-shared `use` in
  d's entries for R names, and `<use id>/` before each path of Slots(d′, R), for each non-shared `use`
  with `ref` naming d′ in them. It takes every op, in every case of a `switch`, whatever the `max` of a
  `repeat`, since the body key lists a slot also where no evaluation draws it. A `place` or `mirror` adds no path, and neither does an op in an
  `element`, which no body key covers. A path of an unset slot
  is in it. In step 4 a slot with a slot value in effect also adds the path of every slot value nested
  in its `values`, at any depth, as `frame.bracket`.
* SlotBytes(d, R) is the sum over Slots(d, R) of the UTF-8 bytes of the path plus 77, for what a
  preimage writes with it: a digest of 71 characters, four quotation marks, a colon and a comma. Ids are ASCII,
  so the bytes of a path are its characters. A walk need not list the paths: n paths of b bytes in all take
  b + n × (k + 1) under the prefix of a `use` whose id has k bytes, so each definition gives two numbers.
* Placed(o) follows the rows of Uses, that of `place` and `mirror` included: it is SlotBytes(d′) for a shared `use` that reaches d′, and
  Placed(d′) for a non-shared one, by `ref` or, in step 4, through a slot. Placed(d) is Placed(L) over
  the op lists of d's entries.
* SlotBytes(d) is the greatest SlotBytes(d, R) plus Placed(d). It bounds what the body keys of one
  identifier hold, those of the shared children included. A candidate that only a non-shared use
  reaches has no body key: its own slots count nothing, and the shared children it places count as any
  other. All of it is Annex C item 141.
* Cost(d) is the AST nodes of every expression of d outside its representations and envelopes
  (such as derived values, checks, inputs' `ui`, anchors, ports, properties, `ifc` attributes, and from v1.1 datums and outputs), plus Cost(o) of each
  envelope's solid op o, plus, for each representation entry, the nodes of its `when` and Cost of
  its ops. An entry and a port each count at least 1, also one that holds nothing to count
  (Annex C item 114).
* In Cost, a string `lit` of n code points counts 1 + ⌊n / 64⌋ nodes, so string comparison and
  scanning work stays bounded; `limitAstNodes` still counts it as one. The divisor is a number of this profile
  like the others (L4). A `flatten` call (1.1) counts 1 more for each element it gives, in an untaken branch too
  ([B3](builtins.md#decisions)).
* N(o) is the AST nodes of the op's own expression members: `when`, `at`, a `repeat`'s `count`, a
  `switch`'s `on`, the length of a `mirror`'s `plane`, a `use`'s `values`, an `element`'s `properties`, `ifc` and the `when` of its entries, and every other member that is not `body`, `ops`, `cases`,
  `profile` or a `repeat`'s `key`, which the `repeat` row counts per iteration. Each name in an `of` counts 1 as well.
  The operand that a boolean names is counted where it is defined, not again (Annex C item 114).
* w(o) is the [weight](#op-weights) of the op's kind.
* E(d) is what each placement of d reads again, shared or not: its `inputs`, its `tables` that name a
  `package`, and its inline tables that [check its values](value-resolution.md#tables-that-check-themselves),
  each with the inputs it compares, an input once for each table that compares it. A table without such an input
  counts nothing (Annex C item 153). M(o) is the entries in the `values` of the slot value in effect for the slot that o names,
  those of a slot value nested in them not included. [Op weights](#op-weights) gives what each counts.
  The root pays no E, as nothing places it (Annex C item 142).

In step 4 every slot use, at any depth, counts as the step 4 row with the candidate its use site
resolves by [value resolution](value-resolution.md#slots-and-nested-values): the instance's value, a
slot value's `values`, a binding or the slot input's `default`, resolved for the walk though step 6
resolves them again. An unset slot counts as at load.

The walks run in the canonical order over the nodes the expansion reaches, a node being a document
at load and in step 4 a document with the slot candidates in effect, since one document can count
differently at two use sites. First a cycle check: a chain of uses that reaches a definition already
on it is a cycle, whatever candidates are in effect at each. A cycle of `ref` uses alone is a load
error; in step 4 one with a slot use is `slotCycle` ([Acyclic](evaluation.md#the-graph),
[registry](error-codes.md)). For example, if A uses B through a slot and B uses A through a slot,
the second A closes the cycle even if its slots differ from the first A's.
The check expands each node once, a finished node keeping the
definitions it reaches, which are tested against any chain that reaches the node again. Then Depth,
Uses, SlotBytes, Cost and Booleans, each stored per node and stopping once it passes its limit; an
implementation may fuse the walks if it reports in this order. So the work is bounded by the nodes and
the ops they hold, not by paths. At load the documents bound both, each a node once; in step 4
`limitUseCount` and `limitNodeOps` do.

Example of E: a `repeat` with `max` 1,000 over a `use` of a definition with 200 inputs and no ops counts
1 + 1 + 1,000 × (N(`key`) + 13 + 200): its own weight, its `count`, and for each iteration the key, the
`use` and the inputs.

Example of SlotBytes: 16 uses, `u00` to `u15`, of a definition with 16 uses, also `u00` to `u15`, of one
that reads 64 slots, `s00` to `s63`, give 16,384 paths such as `u00/u00/s00`. Each takes 11 + 77 bytes,
1,441,792 in all, whatever the `max` of a `repeat` around them.

Example of Booleans: a `union` of a `group` that holds a `union` of a block counts 1 + 1 + 1 = 3.

Example: the `use-count` vector at the limit N holds one `repeat` with `max` N whose body is a `use`
of a definition without uses, so Uses is N × (1 + 0) = N and Depth is 1.

### Curve budgets

The `curve-points` cases draw 10,000 full turns of 33 points and 6,700 polylines of
100 points. Closing the last polyline takes the total from 1,000,000 to 1,000,001.
Each center costs 2 list elements. Each polyline costs 100 elements for the list of
points and 200 for their coordinates. Both cases cost 8 × (20,000 + 2,010,000) =
16,240,000 list bytes. Sampled points and the closing copy need no list expressions.

In `curve-list-before-output`, 9,306 full turns and 692,847 polyline vertices with
56 closing copies would also give 1,000,001 points. They cost 8 × (2 × 9,306 +
3 × 692,847) = 16,777,224 list bytes. Evaluating the last coordinate pair crosses
`limitListBytes` by eight bytes before the run can charge its points to `limitOutput`.

The `curve-text` cases use 8,192 groups of ten lines, six records
of 410 bytes and four of 409 bytes per group, then lengthen the last group by one byte.
The `curve-flatten` cases count the elements during typing, before the polyline point check.

Count a line as two points, an arc as its segment count plus one and a polyline as its input
length plus one if closed. Before keeping a record in step 6, charge these counts against the
1,000,000 points of `limitOutput` across the instance. Step 7 starts its combined count at zero.
It charges the points again alongside meshes, against both the file and instance budgets, before
sampling or placing them. Count the canonical bytes of each basiscurves value, including its
counts, type and wrap, towards the same byte limit as meshes. A record also pays for its frames,
text and expressions as other records do. The provisional weights follow the block, circle and
polygon respectively. The point limits bound the work that varies with run length.

### Op weights

One unit is 4,000 wasm instructions of the reference evaluator, about what one expression node costs
that reads a length. The weight of an op is what it costs to evaluate and bake in the cheapest form
measured, without its expression nodes, which N(o) counts, rounded to a whole unit and at least 1. A `profile`
carries the work of its outline and of the extruded mesh, so `extrude` weighs 1 itself and `revolve` what a turn of
90 deg adds. The numbers come from [the op bench](../rust/op-bench/README.md)
([research note 13](../docs/research/13-op-cost-weights.md), [Annex
C](../docs/spec-sketch.md#annex-c-open-items) item 22). The weight of `difference` and `union` is the
evaluator's own part, without the kernel's work: `limitOutput` counts the meshes a kernel gets and gives, and
the kernel has a budget of its own. Both weigh the least there is: a boolean of two blocks costs the evaluator
less than the two blocks alone, whose meshes it then does not write.

`place` and `mirror` have the weight of a `group`, the least there is, since what they draw counts in full, and an `element` that of a
`use`, as it makes a child. Neither is measured yet and both are provisional (Annex C item 22).

The weights leave out what grows with the points of one mesh: a wider turn, more points of a `polygon`, a
larger supplied mesh. `limitOutput` bounds that work.

| Op | w(o) |
|---|---|
| `group` | 1 |
| `switch` | 1 |
| `repeat` | 1 |
| `place` | 1 |
| `mirror` | 1 |
| `use` | 13 |
| `element` | 13 |
| `line` | 49 |
| `arc` | 669 |
| `polyline` | 55 |
| `block` | 49 |
| `extrude` | 1 |
| `revolve` | 309 |
| `mesh` | 69 |
| `difference` | 1 |
| `union` | 1 |
| `rectangle` | 68 |
| `rectangleHollow` | 141 |
| `circle` | 669 |
| `circleHollow` | 1339 |
| `polygon` | 55 |

What a placement reads again, E(d) and M(o), counts:

| Entry | Units |
|---|---|
| an input | 1 |
| a table that names a `package` | 11 |
| an inline table that compares an input | 1 |
| an input that an inline table compares | 1 |
| a member of a slot value | 3 |

How long an id, a `default` or a value is does not count. Only a shared placement writes and hashes them,
and `limitValueBytes` bounds that. An evaluator reads the values of a slot value once, not again for each use
of the slot.

### Nodes in step 4

Step 4 goes over the ops of every node, and one definition can give several. So that its work is
bounded before it is done, two limits stop it before it adds a node past them, `limitUseCount` first
where both do (Annex C item 141):

* `limitUseCount` also bounds the nodes below the root;
* `limitNodeOps` bounds NodeOps, a sum over the nodes, the root too. Each node adds 1 for each of
  these, wherever it stands and whatever a `when` or a `max`:
  * an op of the representations, in an `ops`, a `cases`, a `body` or an entry of an `element` at any depth, and the solid of an
    envelope. An empty `group` is an op. A profile is not one: it belongs to its solid. An operand
    counts where it is defined;
  * a case of a `switch`, a name in the `of` of a boolean, an op that a `place` or `mirror` draws, and an entry in the `values` of a `use`;
  * an input, and for a slot input each input and each port that its type `requires`;
  * an entry in the `values` of each slot value in effect.

The instance then fails ahead of `slotCycle` and the charges, and of the validation errors of the slot
values, which it leaves unfinished. The diagnostic names no slot key. An instance of a definition that has no slot
input and reaches none by `ref`, at any depth, has no nodes to count, since no slot value changes what its load counted.
In any other instance, nested definitions without slots also count as nodes.

Two uses reach one node when these are the same:

* the definition, by its `<id>@<version>` and its digest, whichever definitions use it;
* the instance's slot input whose supplied value contains the slot value that selects it, if any.
  A root definition's `default` does not count as supplied;
* for each slot input set from above, by a slot value's `values` or by the bindings of a `use` with
  `ref`, the slot value in effect and its holder. A binding to an unset slot input sets it too, to no slot
  value, which differs from no binding. The holder is the place in the instance's values, or
  in a `default` of the root definition; a slot value from the `default` of any other definition has
  none. Two slot values are the same when their canonical JSON is, where an absent `values` counts as
  `{}`; a slot value nested in one compares as it is written.

Each slot value in effect on a node leads to the node of its candidate, whether or not a `use` names
the slot.

## Names

`limitName` bounds the names a document holds, because field paths, use sites, origins and messages
are built from them. A **character** is a Unicode code point, as for `limitString`: `😀` is one. A
name is counted after NFC. A name is:

* **every member name of every object in the document**, whether the author chooses it, the schemas
  define it or no release knows it, since an error quotes an unknown one too. The names an author
  chooses are those of inputs, derived values, enums, tables, columns, rows, row cells, checks,
  datums, contexts and the fields they provide, anchors, ports, envelopes, outputs, voids,
  properties, `ifc` attributes, the cases of a `switch`, the `values` of a `use`, a slot literal and
  a flex case, the members a flex case expects, accessories and the language tags of a text;
* **each string that declares an id**: the `id` and `version` of a definition or data package, the
  `id` of an enum member, the `targetView` of a representation entry, also in an `element`, and the `id`, the `part` and
  the `index` of an op.

A string that only refers to a name, such as a `ref` argument, a `slot`, an `of` or a `keys` entry,
is not counted: it names something declared, or is an error of its own. Nor is a pin
`<id>@<version>`: one with a longer part names a document that does not load. Labels, descriptions, messages, enum codes, URIs and every other string
value take any length the other limits allow. A flex case has no name of its own in v1.0.

The error is at the member the name stands for: the member itself for a member name, the string for
an id. Nothing below a member whose name is too long is read.

A name from outside a document is bounded by what it must equal. A value key of a node, or a member
of a slot value's `values`, past 256 characters names no declared input, and is the validation
error `undeclaredKey` at that key ([Stored values](value-resolution.md#stored-values)).

## Units, exponents and digits

Three limits close gaps the reference evaluator `rust/param` meets
([Decisions](#decisions) L1 to L3):

* **Exponents.** The grammar and the wire schemas allow any non-zero integer exponent, and nested
  `pow` multiplies exponents by up to 16 at each level, so `pow` nested eight deep reaches 16^8.
  The limit is the crate's own bound, the 32-bit signed range, which no unit comes near.
* **Unit names.** A compound unit may hold any number of names. Only the names whose factor is not
  a power of ten grow the exact factor, but this file counts every name: the count does not
  depend on which units in the table have such a factor, and it still bounds the factor.
* **Digits.** A numeral or a `q` is converted exactly, at a cost that grows with its digits. The
  shortest decimal of any finite binary64, written without an exponent as both forms require, has at
  most 325 digits (one integer digit and 324 fraction digits near the smallest normal number), so
  the table's number leaves room for a unit with a larger factor. An exact midpoint between two
  subnormals, an odd multiple of 2^-1075, needs more than 1,000 digits in a unit whose factor is 1
  and several hundred in the other units of the table, always more than 400, so no numeral or `q`
  within the limit reaches one, and subnormal tie rounding has no vector.

## Vectors

[vectors/limits.json](vectors/limits.json) holds the boundary vectors, in strict JSON with one case
per line. `tools/limits.mjs` generates it from the table above and, in CI, checks that the file is
what it generates, that every code has a [registry](error-codes.md) row of the right kind, and that
each case recounts to its `count`. It validates each document against the
[wire schemas](wire-schemas.md) and runs each case through the example tools, lowering every
document and evaluating every expression case: a case of a limit those tools enforce must give its
outcome, and any other case must pass there, which shows it breaks none of the rules those tools
check. The example tools load document cases. The general example evaluator does not meter
list bytes. For the [curve budgets](#curve-budgets), the generator independently recounts
the literal lists and points of each repeated run in evaluation order and checks the first
limit exceeded. Rust evaluates these plans and checks the point count of the successful
output case after baking. An `ok` case is not
checked against the limits those tools do not enforce, `limitCost` among them; the `cost-*` cases
recount by the recurrence with the [op weights](#op-weights) and change with them. Each holds the op it
names next to two nested repeats that make up the rest, so a weight that is one off moves its outcome.
`cost-placed` and `cost-placed-shared` hold a `use` of a definition with two inputs and a `use` in a
`repeat` of `max` 0, which each placement pays for. The two `cost-of` cases differ by one name in an `of` and in
nothing else. `cost-place` has a block that two `place`s draw and `cost-mirror` a `union` that a `mirror` draws with
its block. The `drawn-*` cases count overlapping boolean operands at and past `limitDrawn`,
including a placement under a zero repeat, an operand outside the list, and two entries, or an entry
and a void, that only exceed the limit together. At 1,000,000, `drawn-elsewhere-at` fails only because the operand
stands outside the list. The name counts but the operand itself is never visited. One more
visit in the first entry makes `drawn-elsewhere` fail with `limitDrawn` instead.
`cost-repeat-empty`, `cost-entry` and `cost-port` hold an iteration, an entry and a port that count 1.

The file holds `format`, `description`, `limits` (each tested code to its number, and
`limitTable.cells` to the second number of `limitTable`) and `cases`. A case has an
`id`, the `code` it tests, the `count` it reaches under that code's rule, `part: "cells"` when that
is the count of the second number, and one of:

* `text` or `value`: an expression, with an optional `scope`, evaluated as the
  [numeric vectors](types-numerics.md#vectors) evaluate one, in a position that imposes no type;
* `document`: a source definition or a data package, loaded, the package
  [by itself](evaluation.md#data-packages), with `bundle` when its uses name other definitions, a
  map from `<id>@<version>` to those definitions. Every digest is `sha256-` and 64 zeros; step 2 is outside these
  vectors. `canonical: true` marks a case whose `count` is the JSON nesting of the document's
  canonical form.

The json-depth cases nest the file four levels deeper than `limitJsonDepth`; a parser whose
default depth bound is lower, such as serde_json's 128, needs it raised.

`outcome` is `"ok"`, or `{kind, code}` for the error the case must raise. A case at the limit is
`"ok"`, except `name-unknown-256` and `json-depth-600`, whose arrays also break other load rules (AST depth, the derived
value's type): its outcome is `{kind}` alone, a load error with any code but its own. A case past
the limit raises its own code. The `json-depth-canonical` cases are shallow source definitions
whose canonical forms reach the limit and pass it. `typing: true` marks a load error that only typechecking finds. The two
`exponent-pow` cases nest `pow` seven deep with exponent 16 and close with 7 or 8, reaching
7 × 16^7 and 8 × 16^7 = 2^31, the limit plus one.

The `name-*` cases hold a name of 256 and of 257 characters. Those whose name need not be an
identifier start it with `😀`, so that a count of UTF-16 code units refuses the first; an id, a
row's included, is ASCII.
`name-unknown-256` is an unknown member, which breaks another rule: its outcome is `{kind}` alone.

The rows of the `table-cells` cases are empty: `limitTable` counts rows times columns, whichever
cells a row leaves out. The tables have 10,000 rows of 100 columns and 9,901 rows of 101. The
`string-input`, `string-default` and `string-lookup` cases read a string from an input's stored
value, from its default and from a table cell; each starts with `😀`, as the names do.

The `package-*` cases hold a data package. `package-depth` nests arrays in a `migrations` entry,
where the package schema takes any JSON. `package-name-id` has an id, and `package-name-row` a row
id, of 256 and 257 characters. `package-rows` and `package-cells` are the tables of `table-rows`
and `table-cells`.

The `boolean-depth` cases chain unions; `boolean-depth-groups` nests half as many, each over a
`group` that counts one more; `boolean-depth-use` has a `union` of a `use` and `boolean-depth-mirror` one of a `mirror`.
`use-count-place` has the `repeat` of `use-count` drawn by a `place`, so its uses count there and not where it is written.

The uses of the `slot-bytes` cases stand where no evaluation expands them, and the ids of the slots
differ in length so that the bytes meet the limit.
`slot-bytes-shared` reaches it by two shared children with half the paths each, and
`slot-bytes-identifiers` has as many bytes for `Body` as for `Clearance`, of which the greater count.

The [file vectors](#file-vectors) hold the cases of `limitListBytes`, `limitRecords`, `limitFrames`, `limitRecordText`,
`limitValueBytes` and `limitOutput`, which trip while an instance evaluates or bakes, of `limitUseDepth`,
`limitUseCount`, `limitNodeOps`, `limitSlotBytes`, `limitCost` and `limitBooleanDepth` in step 4, and of `limitString` on a
string read from a slot value and on a material.
The [intake vectors](#intake-vectors) hold the cases of the intake limits.
The cases of `limitCutPairs` are the `pairs` of [vectors/cuts.json](vectors/cuts.json), which state the numbers of triangles and no mesh. Those of `limitCutWork`
are its `work`, the units of one call from its numbers, where 40,000,001 stands for all above the limit, its `near`, which voids are near each other, and its `host`, the units
of a whole host from its meshes.
The `flatten` cases of `limitListLength` are of its load part. `flatten-context` reads a field of a context and `flatten-datum` a datum (1.1), in documents. No boundary vectors exist yet for its
evaluation part, which no construct before 1.2 reaches; its cases come with the 1.2 builtins.

From this directory, after `npm ci --ignore-scripts`:

```sh
node tools/limits.mjs           # checks
node tools/limits.mjs --write   # regenerates vectors/limits.json
```

## File vectors

[vectors/file-limits.json](vectors/file-limits.json) holds the vectors of the
[per-file limits](#watchdogs-and-per-file-limits) and of the per-instance limits that need an
instance to trip, in strict JSON with one definition and one case
per line. The file holds `format`, `description`, `limits` (each per-file limit's number in the
table: `instances`, `vertices`, `cost`, `lookup` and `values`), `definitions`, a map from `<id>@<version>` to
source definitions, `packages`, the same for the data packages their tables pin, and `cases`. The digest
of a package is its own; every other is `sha256-` and 64 zeros, as in the [vectors](#vectors) above. A
case has:

* `id`;
* `limits`, optional: the per-file limits it lowers, the others keeping their number;
* `instances`: the top-level instances of one file, in no order, each a `path`, the `definition` it
  pins and its resolved `values`, if any, in their stored form. Each evaluates under the bake
  profile `{"representations": ["Body"]}` and is baked;
* `expect`: `instances`, the outcome of each in evaluation order, and `stopped` when a per-file
  limit was exceeded: the `limit` and the `path` of the instance being evaluated. An outcome is the
  `path` and a `status`: `evaluated` with `vertices`, the points of all its meshes, those of its
  generated children included; `failed` with the `code`, which is absent for a failed check, also one
  that an error reached, and with `slot`, the slot input whose slot key a charge of step 4 names, if
  it names one ([Diagnostics](evaluation.md#diagnostics)); or `pending`.

`tools/file-limits.mjs` generates the file. In CI it checks that the file is what it generates and
counts each case again: it walks the ops with the example tools' evaluator and the meshes of
`tools/geometry.mjs`, and reads the limits from the tables above. Each per-file limit has a case at
its total and one past it.

The `*-at-instance-limit` and `*-past-instance-limit` cases hold one instance at a per-instance limit
and one past it by the least a charge can add. In every case past the limit but that of
`shared-lookup`, which has one instance, the instance after it evaluates. They are:

* `list-bytes`, `flatten-bytes`, `records`, `vertices` and `bytes`: `limitListBytes`, in the second by lists that `flatten` gives too, `limitRecords` and the two
  numbers of `limitOutput`. The least is a list of one element (8 bytes), a record, a vertex and a
  byte;
* `values-string`, `values-material` and `values-slot`: `limitValueBytes` over 2,048 placements of a shared
  child that takes one value of that type, nearly all of it characters of four bytes, and the keys of all
  uses. Past the limit the value of the last placement is one byte longer;
* `values-keys`: the same limit by keys of `uses` and `packages` alone, but for the `{}` of one shared child. Nested
  repeats of one iteration make the use sites long. One definition is placed at each: it has two uses and
  reads a data package twice, which counts once. The last key is that of a data package which an `error` check
  of a nested definition reads first. Past the limit that key and the use site in it, which is a key too,
  are each one byte longer, so this case passes the limit by two bytes;
* `values-after-table` and `table-before-values`: a last use whose key alone passes `limitValueBytes`. Where its
  values are a row of the table of its definition, the limit is the failure, and otherwise `rowNoMatch`, since
  the tables check first;
* `values-at-limit` and `values-past-limit`: the per-file limit on those bytes, lowered.
  `values-instance-limit-alone` and `values-both-limits`: an instance far past `limitValueBytes`, which
  charges the file one byte more than it had left;
* `list-before-element`: the last list passes `limitListBytes` before its element can divide by zero;
* `held-records`: `limitRecords` on records that booleans hold as operands and none draws;
* `frames-record`, `frames-use`, `frames-child`, `frames-group` and `frames-mirror`: the first number of `limitFrames`, passed
  by a block, a block in a `use` that is not shared, a shared child, a `group` without ops, and the plane of a `mirror`. Each
  `at` moves nothing. `angle-before-frames`: a `revolve` whose `angle` passes `limitString` and whose `at`
  passes that number. The `angle` evaluates first;
* `frames`, `shared-frames` and `held-frames`: the second number, by drawn records, by two shared children with
  their records, and by records that booleans hold, copies included.
  `records-and-frames-past-instance-limit`: one record that passes `limitRecords` and `limitFrames`;
* `records-before-frames`, `frames-before-records` and `frames-first-when-false`: two independent booleans of
  a scope, one past `limitRecords` and one past `limitFrames`, so the one put together first gives the code
  ([Counting records](#counting-records)). In the last, an op whose `when` is false names the second first;
* `record-text`, `shared-record-text` and `held-record-text`: `limitRecordText` by drawn blocks with a material, by two
  shared children with theirs, and by records that booleans hold, copies included, which have no material. The use
  sites are as long as in `values-keys`. Past the limit the material of the last record is one byte longer.
  `frames-and-record-text-past-instance-limit`: one record that passes `limitFrames` and `limitRecordText`;
* `slot-use-depth`, `slot-use-count` and `slot-cost`: `limitUseDepth`, `limitUseCount` and
  `limitCost` in step 4. The candidate in the slot loads on its own, and its use passes the limit;
* `slot-cost-members`: the same for a candidate with two inputs, which the slot value sets. The `use`
  pays for each input and each member, and the candidate past the limit costs one unit more;
* `slot-cost-mixed`: the same for a candidate that also has an inline table, a table that pins a data
  package and a `cutOut` envelope. The `use` pays for the package and not for the inline table, and the
  `cutOut` counts as its `extrude` and `circle`;
* `slot-cost-operands`: the same for a candidate with a `union` of two operands, which count 1 each, and
  with an iteration, an entry and a port that hold nothing to count, so they count 1 each. The `union`
  stands in a `group` whose `when` is false, so it needs no kernel;
* `slot-boolean-depth`: `limitBooleanDepth` in step 4, by a `union` of a slot `use` whose candidate chains
  unions and loads on its own. They stand in a `group` whose `when` is false, so they count but need no kernel;
* `slot-nodes`: `limitUseCount` in step 4 by the nodes, not by the uses expanded;
* `slot-nodes-shared`: the same number of nodes, nearly all below one definition that the root and two
  candidates use by `ref`. An evaluator that tells its nodes apart by who uses them counts three times
  as many;
* `slot-node-ops`: `limitNodeOps`, by 2,070 nodes with 474 empty groups each;
* `slot-bytes` and `slot-bytes-shared`: `limitSlotBytes` in step 4, in the second case in two shared
  children. The slot values nested in the instance's own give nearly all of it, and the one past the
  limit has an id one character longer;
* `slot-key-at-bound` and `slot-key-past-bound`, which are no boundary of a limit: `limitUseDepth` in
  step 4 of an instance that gives 80 slot values, one of them nested. Over 12,500 ops the charge names its
  slot key, and over 12,501 it names none ([Diagnostics](evaluation.md#diagnostics));
* `slot-string`: `limitString` on a string read from a slot value, one character longer;
* `material-path`, `material-default` and `slot-material`: `limitString` on the material a block reads: a
  node path the instance gives, the default URI of a definition that a `use` places, and a node path in a
  slot value;
* `shared-lookup`, `shared-list-bytes`, `shared-records`, `shared-frames` and `shared-record-text`: the count spread over
  two placements of a shared child that read the same. In all but the first the parent makes the last charge. An evaluator
  that reuses the second placement and does not charge it misses the limit, and the check of the
  file runs such an evaluator to show that the case past the limit catches it. `shared-lookup` passes
  its limit by one lookup in each placement.

The `bytes-*` cases rest on the [count of a mesh](#counting-a-mesh), the `held-records-*` cases on the [count of
records](#counting-records), those of `limitFrames` on the [count of frames](#counting-frames), those of
`limitRecordText` on the [count of record text](#counting-record-text) and the `values-*` cases on the [count of
values and use sites](#counting-values-and-use-sites). No case covers a flex case or a supplied mesh.

```sh
node tools/file-limits.mjs           # checks
node tools/file-limits.mjs --write   # regenerates vectors/file-limits.json
```

## Intake vectors

[vectors/intake.json](vectors/intake.json) holds the vectors of the checks an IFCX reader makes before it
parses a file: the intake limits, `limitJsonDepth` on an embedded supplied mesh, the member names that
occur twice (`duplicateMember`, Annex C item 161) and the encoding (`fileEncoding`,
Annex C item 164). It is strict JSON with one case per
line. Some files are hundreds of megabytes, so a case states a recipe and the runner builds the bytes.

The file holds `format`, `description`, `limits`, the numbers of the table by code, `classes`, the most
bytes of a `small` and of a `medium` file, and `cases`. A case has:

* `id`, `section`, the file and anchor of the rule it tests, and an optional `note`;
* `limits`, optional: the numbers it lowers, in the form of the file's `limits`; the others keep theirs;
* `file`, the recipe: a list of parts. A part is a string, which stands for its UTF-8 bytes, an object
  `{"hex": "<digits>"}`, which stands for the bytes these lower-case hex digits give, two each, or a pair
  `[what, n]`, which stands for `what` n times in a row, n an integer of at least 1. `what` is a string,
  such an object or a list of parts;
* `bytes` and `sha256`, the length of the built file and its SHA-256 in lower-case hex. A runner
  compares both before it judges the file;
* `expect`: `{"accept": true}`, or `{"code": "<code>"}` for the validation error of the file.

For example, `["{\"data\":[", ["{\"path\":\"a\"},", 2], "{\"path\":\"a\"}]}"]` is a file of three entries.

`accept` says that the file passes these checks and nothing more: a reader may still find it invalid for
another reason. A case breaks one rule at most, so no case fixes the order of the checks, but for
`encoding-first`: a name that occurs twice before a byte that is no UTF-8 is `fileEncoding`. A file above
both numbers of `classes` is large. A runner may leave out the medium or the large class; it
states which one and how many cases it left out.

Each number has a case at the limit and one past it: the number of the table, and one lowered so
that the file is small. For the number per node of `limitMesh` on an embedded mesh there are lowered
cases only. The other cases test what counts: escapes and characters of several bytes in an
embedded string, brackets in strings, names written with an escape, whitespace between tokens,
numbers in several spellings, elements of `points` that are no point, a text that is not JSON,
keys that mean something only at their place, two entries of one path, sums over baked and
embedded meshes, and byte sequences that are no UTF-8.

`tools/intake.mjs` generates the file from the table and prints the number of `limitFileBytes` it
used. In CI it checks that the file is what it generates, builds every case and counts its bytes with
the counter in `tools/intake-count.mjs`. It compares these counts with those the recipe was built to
reach, where it notes them, and the verdict they give with the `expect` of the case. The counter reads
the bytes in one pass and takes nothing from the generator. With `--max` it does not build the files of
the classes above, and takes their stored hashes as they stand.

No vector exists yet for (Annex C item 164):

* a baked curve in a large intake file. Count its `usd::usdgeom::basiscurves.points` as mesh points.
* an escaped lone surrogate in an embedded string, whose UTF-8 length is not defined.

```sh
node tools/intake.mjs                 # checks
node tools/intake.mjs --max medium    # checks, without building the large files
node tools/intake.mjs --write         # regenerates vectors/intake.json
node tools/intake-count.mjs a.ifcx    # prints the counts of any IFCX file
```

## Decisions

The maintainer decided L1 to L5 on 2026-12-07 and L6 and L7 on 2026-12-18. Each is in
[Annex C](../docs/spec-sketch.md#annex-c-open-items) with the number given. v1.0 is released with them (Annex C
item 16).

| Id | Annex C | Point | Decision |
|---|---|---|---|
| L1 | 111 | A bound on dimension exponents | `limitExponent`, as [above](#units-exponents-and-digits) |
| L2 | 112 | A bound on the names in one compound unit | `limitUnitNames`, counting every name, as [above](#units-exponents-and-digits) |
| L3 | 113 | A bound on the digits of a numeral or a `q` | `limitDigits` stays 400, as [above](#units-exponents-and-digits) |
| L4 | 114 | The shape of the static recurrence, a bound on `repeat` `max`, and a bound on the work of the walks | the [recurrence](#the-static-recurrence) above, a string `lit` charged by its length; `limitRepeat`; `limitUseCount` on the [nodes](#nodes-in-step-4) of step 4 and `limitNodeOps` on what they hold, either of which can hide a `slotCycle` behind it (Annex C item 141) |
| L5 | 115 | Rows of the sketch's table whose scope or number this file sets | the rows of [the table](#the-table) for `limitPoints` (down from the sketch's 100,000 points in one literal, which could not load under `limitAstNodes` since a 2D point is three nodes), `limitListLength`, `limitString` (results and strings read from inputs, slot values and `lookup`), `limitLookup`, `limitListBytes`, `limitStructure` depth, `limitMesh` per file and `limitOutput` bytes; `limitMesh` counting points only. The sketch's "nesting depth of the IFCX structure" is read as the file's JSON nesting, which intake can count before parsing; no v1.0 limit bounds the depth of composed `children`; that of `inherits` is `limitInherits` (item 188). `limitJsonDepth` counts a source definition in canonical form, where each AST level is two JSON levels, so an expression at `limitAstDepth` nests up to 2 × 256 + 1 = 513 deep; this gives one verdict whatever form a loader receives, where counting the form received would let a definition load as text and fail once embedded; `limitEmbedded` covers embedded supplied meshes |
| L6 | 122 | A bound on the length of a name | `limitName`, 256 characters, a load error with a code of its own, since every limit of a document has one; what counts as a name, as [above](#names). Names past it are reported alone |
| L7 | 123 | A bound on the report of a failed load, and on the memory that names within `limitName` can still take | at most 1,000 errors, each path at most 4,096 characters, with the total ([Load report](evaluation.md#load-report)). The peak-memory [watchdog](#watchdogs-and-per-file-limits) covers the rest, on a load as on an evaluation |
