# Evaluation order and diagnostics

M0 deliverable 7 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is normative for v1.0 in the sense the [spec sketch](../docs/spec-sketch.md) gives
Part 1. It fixes the graph an instance evaluates, which failure an instance reports when several
could, how a failure is located, and what a writer writes after each outcome. The codes are in the
[registry](error-codes.md); where input values come from is in [Value resolution](value-resolution.md).
The steps are those of [Steps](../docs/spec-sketch.md#steps). Points the maintainer decided on
2026-12-07, and the parts that stay open, are under [Decisions](#decisions).

## The graph

An instance evaluates one directed graph. Its vertices are the resolved inputs, the derived
values, the tables `lookup` reads, `handedness`, the checks, each op and each expression member of
an op, each binding of a `use` op's `values`, each member of a port, each property and each `ifc`
attribute; from v1.1 also the datums, the context fields and the interface outputs. An edge runs
from a vertex to each vertex it reads: from an expression to every name a `ref` in it names, from an
op to the ops its `profile`, `body`, `cases` and `ops` hold and its `of` names, from a binding to the
nested input it binds.

**Typed.** Every vertex has a type fixed at load, since every v1.0 type is known at load
([Types and numerics](types-numerics.md)). Evaluation never checks a type.

**Acyclic.** [Step 3](../docs/spec-sketch.md#steps) rejects a cycle in `derived` and [`datums`](datums.md) (1.1), in op references
and in `use` bindings within a document, and a cycle between definitions through `ref`, as load
errors; a cycle that closes through a slot value is `slotCycle` in step 4. A cycle of op references
is one error, at the `of` that closes it: the walk takes an entry's ops in document order and goes
from each op to those it holds, then to those its `of` names, and the error is at the last `of` on
the way when it returns to an op of the way (Annex C item 130). In v1.0 no cycle can
close through `values`: a binding is an expression in the parent scope, a name there resolves to a
parent input, derived value, table, `handedness` or `repeat` index ([rule 5](grammar-and-lowering.md#lowering)),
and no expression in a parent reads a value of a nested definition. So every binding edge runs from
the parent into the nested definition. From v1.1 binding edges are edges of this graph like any other, so a cycle through them is
rejected as any cycle is (Annex C item 59). [Datums](datums.md) add none: a parent's datum reads nothing of a nested definition.

**Expanded per instance.** A definition's graph is fixed at load. An instance expands it: `when`,
`switch` and `if` select what is evaluated, a `repeat` repeats its `body` once per index, and every
expanded `use` adds its nested definition's graph at its use site, with the inputs resolved as
[Value resolution](value-resolution.md#slots-and-nested-values) says. Only the expanded graph is
evaluated, and only the uses step 6 expands are tested and checked.

## Evaluation order

An implementation MAY evaluate the expanded graph in any order the edges allow: eagerly, lazily or
in parallel. Three rules fix what it observes:

1. **Lazy constructs.** `if`, the `switch` builtin (1.1), `&&` and `||` evaluate lazily left to
   right; an op whose `when` is false, a `switch` case that is not selected and a representation
   entry whose `when` is false are not evaluated. An error in a part that is not evaluated has no
   effect.
2. **Operand order.** The operands of an operator, the arguments of a call and the elements of a `list`
   evaluate in AST order, so of two that fail the left one raises its error
   ([Operators](types-numerics.md#operators), [Calls](builtins.md#calls)). A `list` node charges
   [`limitListBytes`](limits.md#the-table) for all its elements before evaluating the first.
3. **Reported failure.** Report the first failure in canonical order. Within an op, a limit metered
   per instance takes effect at the point of its charge. A
   derived value is evaluated on demand: an error in one takes effect at the first vertex in the
   canonical order that reads it, and only there. An error in a derived value nothing reads has no
   effect. Charge a derived value's lookups and lists on its first actual read only. An unread
   derived value incurs no charge. A [datum](datums.md) (1.1) is evaluated and charged as a derived value is. The top-level instance and all its expanded uses, including
   shared children, draw from the same per-instance limits. `when`, the op member `material`, `at` and `part` are geometry arguments, so an error
   reaching one fails the instance where the canonical order evaluates it. An error that reaches
   only `ui.enabled`, `ui.visible` or an envelope the effective profile leaves out does not fail the
   instance, since only what reaches emitted output fails (Annex C item 53).

### Canonical order

1. **Step 4, resolution.** The validation errors of [Value resolution](value-resolution.md#stored-values),
   all of them; with any, the instance is not evaluable and nothing below runs. Then the value
   tests of the occurrence's own keys, in input id order. Then `slotCycle`, then the per-instance
   charges in this order: `limitUseDepth`, `limitUseCount`, `limitSlotBytes`, `limitCost`,
   `limitBooleanDepth` ([registry](error-codes.md#resource-limits)). An instance whose slot values give
   more [nodes](limits.md#nodes-in-step-4) than `limitUseCount`, or nodes that hold more than
   `limitNodeOps`, fails with that code before all of these (Annex C item 141).
   Then, from v1.1, a [required context](context.md#errors) that is unbound, `contextUnbound` at `#/context/<name>`, the first in name order.
2. **Step 5, checks.** Every check of the root definition, in check id order, all of them. A check
   fails when its expression is false or raises an error; an error gives it severity `error`. The
   first check in id order that fails with severity `error` is the failure; a `limitLookup`,
   `limitListBytes` or `limitValueBytes` that reaches it is the failure in its place
   ([Diagnostics](#diagnostics); `limitValueBytes`: Annex C item 160). A failed `warning` check is a lint warning.
3. **Step 6, geometry.** The representation entries whose identifier the effective profile lists,
   in the order of `representations`; an entry's `when` first, then its ops in list order. Entries
   with one identifier and view share a record-set key ([Record set](hashes-records.md#procedural-records)), and
   `mixedPartition` for a key is tested right after the ops of the last entry sharing it, so an op
   error in any of them comes first. `partMaterial` is tested on a solid's record once all its
   members have evaluated, so an error in any of them comes first
   ([Material partition](hashes-records.md#material-partition)). An op that an `of` names is evaluated
   where it stands in the list, whatever becomes of its boolean, and a boolean's `partMaterial` is
   tested where the boolean stands (Annex C item 129). Within an op, `when` first;
   then
   * `repeat`: `at`, then `count`; then for each index from 0, its `key`, then its `body`. The
     `at` is evaluated even when `count` is 0 ([E4](#decisions));
   * `place` and `mirror` (1.1): `at`, then the length of a `plane`, then each op that `of` names, in that order, with
     the operands it brings along at their place in the list. An op that only a `place` or `mirror` names is not evaluated where it is written.
   * `element` (1.1): `at`, then `sharedOperand` or `sharedHidden` as for a shared `use`, then `duplicateKey` at its `id`, then its `material`, then its
     representation entries in the order of this step, then its properties in key order and its `ifc` attributes in name order, as in step 4.
     A field path in it is that of the definition that holds it, `#/representations/0/ops/2/ifc/Tag`;
   * `switch`: `at`, then `on`, then the case it selects. The `at` is evaluated even when no case
     is selected ([E4](#decisions));
   * `use`: `at`, then for a shared `use` in an operand `sharedOperand` (Annex C
     item 128) or under an `emit: false` `sharedHidden` (Annex C item 126), then for a slot `use` its slot, read at the `slot` member (an unset slot is
     `unsetInput`), then each binding of `values` in input id order, then the value tests of the
     nested inputs in input id order, then a required context of the nested definition that it does not get (1.1), then the [tables](value-resolution.md#tables-that-check-themselves)
     of the nested definition in name order, then its steps 5 and 6 in this order, at
     its use site. For a non-shared `use`, step 6 runs over only the nested entries with the key of
     the entry that holds the `use` ([Procedural records](hashes-records.md#procedural-records),
     ruled 2026-12-11); a shared `use`'s child is its own instance, so step 6 runs over every entry
     of the effective profile, then its outputs ([E1](#decisions));
   * any other op: its expression members and op-valued members in name order, an op-valued member
     (`profile`, `ops` in list order) evaluated where its name falls.

   A condition on one member (`interval`; `nonPositiveSize`; `frameAxis` for its sum of squares;
   `meshDigest`; every `polygon` condition and its signed-area and extent overflow, at `points`) is tested when
   that member is evaluated. A `mesh` op's `digest` chosen by value is then checked against the pin
   list and resolved, at `digest`; failing either is `meshUnresolved` (Annex C item 51). A frame's `frameAxis` for orthogonality is tested after the frame's
   last member, at `refDirection`. A profile op's own `at` is its first member in name order; `profileFrame`
   is tested on it after that, at the member that leaves the profile plane, so before any other
   member of the profile ([Profile frames](transforms-identity.md#profile-frames)). Any other condition between members (`hollowWall`,
   `revolveProfile`, which reads the [placed outline](ops.md#placed-outlines)) is tested after the op's last member, at the member it names: `wall` or
   `profile`. So is a `revolve`'s `angle` range (`revolveAngle`, at `angle`), which O7 places
   after the profile: every member of a `revolve`, `material` included, is evaluated first, then
   O7's tests (ruled 2026-12-11). Where an `extrude` or `revolve` and the profile it holds, or a profile op on its own,
   trip more than one of the failures [O7](ops.md#decisions) orders (their conditions, a point or
   mesh coordinate that is not finite, the area overflow), O7's reference order overrides this
   order. A `revolve`'s own tests follow every member, as above, so an expression error in any of
   its members, its profile included, comes before them. How O7's order meets an expression error
   raised in an `extrude`, or inside a profile against that profile's own O7 tests (an
   `extrude`'s, a `revolve`'s or one on its own), is still open ([E1](#decisions)). A mesh coordinate that is not finite, a placed supplied-mesh point
   included, is tested in step 7 at its op, after every output. Whether that moves the coordinates O7 orders out of step 6, and which member a
   coordinate names, are still open (E1). Then the [voids](cuts.md#voids) (1.1) in id order, whatever the
   profile. Then the envelopes in id order, when the effective profile includes `Clearance`.
4. **Outputs**, after geometry ([E1](#decisions)): `interface.outputs` (1.1) in id order; the ports in id order, each `when` first,
   then its members in name order, a frame's members in name order; the properties in key order; the
   `when` of a port member or a property before its `expr`, which is not evaluated where that is false;
   the attributes of `ifc.occurrence` in name order. A shared child then evaluates its own
   `ifc.type` attributes in name order at the same use site (Annex C item 33).
5. **Step 7, mesh.** The first `meshDifference` of the instance, over its representations in the
   order of step 3 and its envelopes, at the `of` of the `difference`, an inner one before the one
   that holds it, before any kernel work of the instance. Then, per representation in the same
   order, each boolean the kernel performs and each mesh coordinate that is not finite, in op order.
   A boolean meshes all its operands in `of` order, an inner boolean with its kernel call included,
   and then makes its own call (Annex C item 132). Mesh the parent first, then its
   shared children in the order their use sites were evaluated. Apply this order recursively to each
   child (Annex C item 53). Each mesh is counted against `limitOutput` before the next is made
   ([Counting a mesh](limits.md#counting-a-mesh)).

Ids, keys and member names are ordered as RFC 8785 orders object members, by UTF-16 code units.
The geometry arguments and the errors that do not fail an instance are those of rule 3 under
[Evaluation order](#evaluation-order) (Annex C item 53). Among the [vectors](#vectors), the
`error-only-in-*` cases hold errors that do not fail an instance, `error-in-when` and `error-in-at`
those that fail it through `when` and `at`, and `revolve-material-before-angle` one through
`material`.

The instance's failure ends its evaluation. A tool MAY evaluate past it, but it MUST report that
failure as the instance's error and MUST NOT let anything evaluated after it change the outcome. A boolean that trips its work budget
leaves the instance pending, and a tool stops at the trip: an evaluation error later in the
canonical order is not reported ([E3](#decisions)).
In a flex case, `expect.error` is the code of that failure, or `meshUnresolved`, which a case may
name although its kind is load (Annex C item 51); a failed check raises no code, whatever its
[diagnostic](#diagnostics) carries, so the case expects `error` absent unless a `limitLookup`, `limitListBytes` or `limitValueBytes` took the check's place
([E1](#decisions); [Canonical order](#canonical-order) items 2 and 3;
[Flex cases](../docs/spec-sketch.md#flex-cases)).

### Type nodes

A type node is not an instance. When a writer expands one
([Expanding a type node](../docs/spec-sketch.md#expanding-a-type-node)), it tests the type node's
values and evaluates the properties that belong on it and `ifc.type`. Each failure is a validation
error of the type node with the code the failure has on an instance; a validator reports every one,
and a writer that finds one MUST NOT write the type node.

## Field paths

A field path locates a member of a definition at a use site: `<use site>#<pointer>`. The use site
is empty for the root definition and otherwise written as
[Generated identity](transforms-identity.md#generated-identity) writes one: the op id,
`:<key>` for each enclosing `repeat`, nested sites joined by `/`, as `handle:sash1`. Unlike a
generated child's use site, it runs from the root definition (of the top-level instance, flex case
or type node) through every enclosing `use`, shared ones included. The pointer is an RFC 6901
JSON Pointer into the canonical form of the definition used there, naming a member:

| Member | Pointer |
|---|---|
| an input | `/inputs/width` |
| a derived value's expression | `/derived/area/expr` |
| a check | `/checks/fits` |
| an op member | `/representations/0/ops/1/depth`, `/representations/0/ops/0/profile/x`, `/representations/0/ops/2/key`, a `use` op's `/representations/0/ops/1/slot` |
| a `use` binding | `/representations/0/ops/3/values/projection` |
| a frame member | `/representations/0/ops/1/at/axis` |
| a port member, bare or as `{expr, when}` | `/interface/ports/outlet/size` |
| a property, bare or as an object, and an `ifc` attribute | `/properties/org.example::prop::Area`, `/ifc/occurrence/PredefinedType` |
| the `when` of either | `/interface/ports/outlet/size/when` |
| a slot default's nested value | `/inputs/handleModel/default/values/projection` |

A pointer names a member, never a node inside its expression, so the source and canonical forms of
a definition give the same paths. A path into a `repeat` body is the same for every index; by the
canonical order the lowest failing index is the one reported.

## Diagnostics

A diagnostic is what a tool reports for a failure. No carrier key holds one in v1.0
([Error kinds](../docs/spec-sketch.md#error-kinds)). Its members are these, each present exactly
when its row says, so two conforming tools give equal diagnostics. A message, if a tool adds one, is
free text and is not compared.

| Member | Present | Value |
|---|---|---|
| `kind` | always | `load`, `evaluation` or `validation` ([Error kinds](../docs/spec-sketch.md#error-kinds)) |
| `code` | always, except for a check that is false | a [registry](error-codes.md) code |
| `path` | an evaluation error, one that reached the failed check included (Annex C item 185), other than a limit metered per instance (below), or than a per-instance charge or `slotCycle` ([E2](#decisions)); a validation error found by evaluating a type node's properties or `ifc.type`, other than a limit metered per instance; a load error, where the rule below gives one ([E2](#decisions)) | the field path of the member where the failure arose: the input of a value test, the derived value whose own expression raised it, or else the member whose expression raised it or whose condition failed; for a condition on an op's operands rather than one member, the member that holds them (`of` for `kernelBoolean` and `meshDifference`), except that `kernelBoolean` on the `union` that an op named by an `of` stands for ([Procedural records](hashes-records.md#procedural-records), Annex C item 124) is at that op itself, which has no `of` (Annex C item 132); for `mixedPartition`, the `ops` of the first entry, in the order of `representations`, whose records make its key mixed; for a load error, the member that breaks the rule, or for a step 2 outcome the member that holds the pin |
| `at` | an evaluation error that arose in a derived value, other than a limit metered per instance; a value test of a nested value from a binding or a slot `default` | the field path of the member where the failure took effect: the member outside `derived` that read the derived value, directly or through other derived values, or the binding or `default` member that supplied the value |
| `check` | a failed check | the check's field path |
| `node`, `attribute` | a validation error of a node (`node` alone for a limit metered per instance on a type node, and for `inheritsMissing`, `typeAmbiguous` and `limitInherits`; Annex C item 188); a value test of a value a node holds; a load error, where the rule below gives them; a per-instance charge or `slotCycle` of a slot value, where one slot key selects the candidate ([E2](#decisions)); `schemaDiffers` (`attribute` alone; Annex C item 135) | the node's path and the key |
| `pointer` | a diagnostic on a member of a slot value's `values`; `catalogField` on `ifcxparam::catalog`, whose member may be missing (Annex C item 175); `recordShape`, `portShape` and `portDigest` (Annex C items 146 and 190) | the JSON Pointer within the key's value, as `/values/projection` or `/ports/waste/size` |

A limit metered per instance (`limitLookup`, `limitListBytes`, `limitRecords`, `limitFrames`, `limitRecordText`, `limitValueBytes`, `limitOutput`)
carries `kind` and `code`. On a type node only `limitLookup` and `limitListBytes` meter, over the
whole expansion, and the limit is a validation error that also carries `node`. A `limitLookup`,
`limitListBytes` or `limitValueBytes` that reaches the failing check is reported in its place ([Canonical
order](#canonical-order) items 2 and 3) ([E1](#decisions); `limitValueBytes`: Annex C item 160). A [file
vector](limits.md#file-vectors) holds `limitValueBytes` in a check of a nested definition; no vector holds
another yet. A failed check that no such limit replaces carries `kind` `evaluation` and `check`. A check that is
false carries nothing else. One that an evaluation error reached, such as `divisionByZero`, also carries the
`code`, `path` and `at` that error has by the rows above, so `code` beside `check` tells a check that cannot be
computed from one that is false (Annex C item 185). A validation error of the file, such as an intake limit,
carries `kind` and `code` alone, except that `schemaDiffers` also carries `attribute`, the key whose
descriptor differs; no node holds it. A validation error found by evaluating a type node, other than a
limit metered per instance, also carries `node` and `attribute`, the attribute being the value key,
property key or `ifcxparam::ifc` whose value failed.
A load error carries `kind` `load` and its [registry](error-codes.md) code.
[Load vectors](#load-vectors) hold load error diagnostics. A step 2 outcome, or a slot candidate that fails to load, whose pin or digest a node
key holds carries `node` and `attribute` of that key; any other load error carries `path` to the
member that breaks the rule, or for a step 2 outcome the member that holds the pin, where there is
one. A per-instance charge or `slotCycle` of a slot value carries `node` and `attribute` of the slot
key that selects the candidate, where one slot key does. For a charge, that is the one slot key of
the instance such that, with that slot's uses counted as at load, a charge with that code would
pass. A later charge may still fail then, and names its own key where exactly one qualifies for it.
A charge names no key when the slot values the instance gives, times the ops that `limitNodeOps` counts,
are more than 1,000,000, which bounds the work of finding the key. Each slot value
of a slot key counts, and each slot value nested in the `values` of one, at any depth; a `default` does
not. The diagnostic then carries `kind` and `code`
alone, as where no key or several qualify (Annex C item 141). `slotCycle` keeps its key,
which the cycle itself gives.

### Load report

A loader finds every load error of a document ([E2](#decisions)), except for checks stopped by
[`limitDrawn`](limits.md#counting-placed-ops), and reports at most the first 1,000
(ruled 2026-12-18):

* **Order.** Errors are sorted by field path, by the UTF-16 code units of the pointer as reported,
  as ids and keys are ordered, so `/representations/10` comes before `/representations/2`. Errors at
  one path are sorted by code: `limitUseDepth`, `limitUseCount`, `limitSlotBytes`,
  `limitCost`, `limitBooleanDepth` and `limitDrawn` first, in that order, then the other codes by
  their code units. Only the first five apply in step 4. Two errors with one whole path and one code are
  one error; members whose paths differ only past the cut are reported alike and each counts.
* **Total.** A report that leaves errors out says how many the load found. Up to 1,000 errors the
  list itself gives the number. A loader need not remember the errors it leaves out, so one it finds
  twice may count twice there. How a tool writes the total is its own; the crate and the npm
  package give `truncated: {"/diagnostics": <total>}`.
* **Paths.** A field path of more than 4,096 characters, its `#` included, is reported as its first
  4,096, then `…` and its length in parentheses: `#/representations/0/…(75021)`. A cut that would
  split an escape, `~0` or `~1`, falls before it. A character is a
  code point, as [`limitName`](limits.md#names) counts one. A pointer into source text is cut alike.
* **Outcome.** Leaving an error out never changes the outcome: a document with any load error does not
  load, whatever its report shows.
* **Memory.** A loader keeps the first 1,000 errors so far and drops the rest as it finds them, so
  the report takes the same memory however many errors the document holds.

A failure of the [wire schemas](wire-schemas.md) is a load error like any other and ends no report:
the loader goes on to every rule it can still check. One mistake is one error: where a rule
of the loader and a schema fail at one member, or one inside the other's member, the report has the
one at the deeper path. A text that is not in NFC is always reported: at its path `notNfc`
stands in place of the code `load`, as for an input whose name is then outside the id grammar too.

What the schemas and the NFC rule report is bounded: the first failure in each member of the document, and in each
member or item of one, such as `#/id`, `#/inputs/w` or `#/representations/0`. Others in the same one
may follow from the first, as a wrong `op` puts its `args` under the wrong schema, so a tool that
fixes it may then see the next. A source document meets its schema in canonical form, once the
loader has passed it. A `form` that is neither `source` nor `canonical` is reported alone.

#### Literals that are objects

Decided 2026-12-22 (maintainer, Annex C item 189). Where a typed literal stands, an object that is none is read as the literal whose member names it
has: a quantity (`q`, `u`), an enum member (`enum`, `member`), a material (`uri`) or a slot value (`definition`,
`digest`, `values`), of those that may stand there. The error is at the member that is missing, unknown or
malformed: `{"enum": "Hand"}` lacks `/member`. A missing member comes before the others, and each group is in name order. An
object that has a member of none of these literals, or of several, is an error at the object itself. So is any
other value that is no literal. If the [cell schema](schemas/common-1.schema.json#/$defs/cell) accepts a
cell but the type of its `input`, `lookup` or `property` column rejects it, report the cell itself.
For example, `{"uri": "http://example.org/oak"}` passes as localised text but fails as a material.

#### What stops a load

Three things stop a load before the other rules: JSON that does not parse or nests past
`limitJsonDepth`, names past `limitName`, all of which are reported, and a
[watchdog](limits.md#watchdogs-and-per-file-limits), whose report holds no error. A canonical document
whose bytes are not its canonical form is reported alone too, at `#`, and so is a document read as a
[data package](#data-packages) whose `kind` is another, at `#/kind`, unless a name in it is past
`limitName`.

### Data packages

A [data package](../docs/spec-sketch.md#tables-and-data-packages) is loaded in two steps, since its
`for` names a definition id without a version (Annex C item 136):

1. **By itself.** Its bytes are canonical, every string and member name is in NFC, and it passes the
   wire schema and the
   [limits](limits.md#the-table) `limitJsonDepth`, `limitName` and `limitTable`. `keys` names
   `lookup` columns, and no two rows have one key tuple. No single-valued role has two columns, those of
   the product and of each accessory counted apart, and no two `property` columns name one property, and
   none a key that the [wire schema](wire-schemas.md) keeps for the writer (Annex C item 170).
   A column's `accessory` names one of `accessories`, and each of
   those has an `article` column (Annex C item 172). The `displayUnit` of a `property` column stands on
   a quantity and has its dimension ([Types and numerics](types-numerics.md#the-unit-a-value-is-shown-in),
   Annex C item 198). Each row id follows the [id grammar](wire-schemas.md#unknown-members).
   Each cell names a column and fits its role: a `lookup` or `property` cell is a literal of the
   column's type, and the metadata cells follow the
   [role table](../docs/spec-sketch.md#tables-and-data-packages). The names and members of enums
   and the cells of `input` columns wait for the second step.
2. **Against a definition version**, for a catalog package that passed the first. Its `for` is the
   definition's id; a package for another definition is not checked further. Its id is in the
   package family of the definition's catalog table, else the code is `catalogFamily`. Its `language`
   is no later than the definition's. Each `input` column names an input, and each accessory's
   `input` a boolean, type-scoped one. A row whose cell sets that input to `true` gives the accessory an article
   number: `null` is `load` at the article cell (Annex C item 173). No `property` column names a property of the definition's `properties`. An `{"enum"}` column type names an enum of the definition, and
   its cells members of it. Each cell of an `input` column is `null`
   or left out, for an input without a default only, or a literal of its input's
   type, in a unit the type [lists](types-numerics.md#units-of-an-inputs-literals), and passes the
   input's [value test](value-resolution.md#range-step-and-allowed), as a `default` does. The cell of
   a slot input is a slot value, whose candidate is not read here: the
   [carrier checks](value-resolution.md#slots-and-nested-values) run on the type node that takes the
   value, and the writer checks its `values` against the candidate when it
   [expands the row](../docs/spec-sketch.md#expanding-a-type-node).

Every error has kind `load` and, but for `catalogFamily`, `notNfc` and the limits, the code `load`. Its `path`
is `#` and a pointer into the package, such as `#/rows/B600/width`; the
[load report](#load-report) applies to each step. Where a type node pins the package, the diagnostic also
carries that `node` and the `attribute` `ifcxparam::catalog`. A package that does not resolve
(`unresolved`), or is not the one the pin and digest name (`pinMismatch`), has no `path`. The
occurrences of that type node are not evaluable, and these errors alone are reported, as for a slot's
candidate (Annex C item 152). A pinned
lookup package is part of the load of the definition that pins it, whose table is the path of a
package that does not resolve or parse, breaks its schema, holds a string or member name not in NFC,
is no lookup package for that definition or has a later `language` than it; a cell keeps its place below the table, as
`#/tables/dims/rows/DN25/od`.

## No partial writes

Step 9 emits atomically ([Steps](../docs/spec-sketch.md#steps)). The unit is the top-level instance
with all its generated children. A writer MUST NOT write any output of the unit before its outcome
is known, and writes all of them in one layer save, so no composed stack holds part of a result.

| Outcome | A writer writes | A writer does not write |
|---|---|---|
| current | baked nodes, the derived record, properties, `ifcxparam::ifc`, the generated children with their stored values, and the deletion of children no key produces any more | |
| failed | the `failed` marker, as the [marker rule](../docs/spec-sketch.md#instance-status) says | any output of the unit, child deletions included; the stored body stays and is shown |
| not evaluable | nothing | anything; the stored body is shown with a diagnostic, except in a file over an intake limit, which is not rendered ([Steps](../docs/spec-sketch.md#steps) step 1) |
| pending | nothing | the interrupted instance's partial results ([Limits](limits.md#watchdogs-and-per-file-limits)) |

A type node with a validation error is not written at all. A flex case writes nothing in any
outcome.

## Decisions

The maintainer decided E1 to E3 on 2026-12-07 and E4 on 2026-12-11. Each item with a number
is in [Annex C](../docs/spec-sketch.md#annex-c-open-items) under that number.

| Id | Annex C | Point | Decision |
|---|---|---|---|
| E1 | 91 | Where ports, properties and `ifc` attributes fall in the canonical order, when a shared child's outputs evaluate, how [O7](ops.md#decisions)'s order meets an expression error raised in an `extrude` or `revolve` or its profile, or in a profile op on its own, where a [mesh](ops.md#meshes) coordinate that is not finite falls and which member it names, which failure an instance or type node reports when a limit metered per instance trips, the members of its diagnostic, what a type node's meter counts over, and what `expect.checks` records for a root check a `limitLookup` or `limitListBytes` reaches | outputs after geometry, as [Canonical order](#canonical-order) item 4 says; a shared child's outputs after its geometry at its use site, in the same order; a mesh coordinate that is not finite, a placed supplied-mesh point included, in step 7 at its op; the limit rules of [Diagnostics](#diagnostics) and of `expect.error` at the end of [Canonical order](#canonical-order); other gaps follow the step order. Still open, since the step order does not settle them: how O7's order meets an expression error raised in an `extrude`, or inside a profile against that profile's own O7 tests (an `extrude`'s, a `revolve`'s or one on its own; a `revolve`'s own tests follow every member, ruled 2026-12-11), whether the step 7 rule moves the coordinates O7 orders out of step 6, which member a non-finite mesh coordinate names, and the `expect.checks` record |
| E2 | 92 | Load error diagnostics: the code of a load error no other registry row names; which of several load errors of one document a loader reports; which members locate a load error; the kind of the step 2 outcomes and of a candidate that fails to load; whether a mesh whose placement or digest depends on values is a load error ([Annex C 51](../docs/spec-sketch.md#annex-c-open-items)); whether a candidate whose own bound exceeds `limitCost`, `limitUseDepth`, `limitUseCount` or `limitBooleanDepth` fails to load; and the members of a per-instance charge or `slotCycle` | the code `load`; a loader reports every load error of a document, sorted by field path, except for checks cut short by [`limitDrawn`](limits.md#counting-placed-ops) and except that JSON nesting is found first while parsing and stops it ([Limits](limits.md#rules)), and, ruled 2026-12-18, that names past `limitName` stop it too and that the [load report](#load-report) lists the first 1,000; the order of load errors that no field path locates, such as step 2 outcomes, is open; members of a load error, a charge or `slotCycle` as [Diagnostics](#diagnostics) says; kind `load`, since the failure belongs to the document and a node only decides which instance it reaches; the mesh case `meshUnresolved` of kind `load` too, an exception to the Error kinds rule that a load error never depends on a node's values, also for a digest chosen by value that is not on the pin list (Annex C item 51); a candidate whose own bound exceeds a limit fails to load, as step 3 bounds every loaded document, and the [Limits](limits.md#the-table) rows' "evaluation, step 4" covers only the charges a slot value adds |
| E3 | 119 | The outcome when a boolean's work-budget trip comes before an evaluation error in the [canonical order](#canonical-order) | pending; a tool stops at the trip, so the later error is not reported. An error before the trip is the instance's failure |
| E4 | – | Clarification, 2026-12-11: where a `repeat`'s or a `switch`'s own `at` falls, which the list above left out | right after the op's `when` and before `count` or `on`, always, so a failing `at` fails the instance even when `count` is 0 or no case is selected. Vectors `switch-at-no-case` and `repeat-at-count-0` |

## Vectors

[vectors/resolution.json](vectors/resolution.json) is one fixture bundle for this file and
[Value resolution](value-resolution.md), in strict JSON. Every case runs under the bake profile
`{"representations": ["Body"]}`.

```json
{ "format": "ifcx-param-resolution-vectors/1",
  "definitions": { "<id>@<version>": <a source-form definition> },
  "packages": { "<id>@<version>": <a canonical data package> },
  "pins": [ "<mesh digest>", ... ],
  "meshes": { "<mesh digest>": { "points": [[x, y, z], ...], "faceVertexIndices": [...] } or "<bytes>" },
  "cases": [ <case>, ... ] }
```

`packages`, `pins` and `meshes` are optional and shared by every case. `packages` holds the data
packages the definitions and type nodes pin. The other two are the fixed pin list of a conformance
run, absent meaning empty, and the supplied meshes of the file bundle. A `meshes` value is a mesh
object, standing for its RFC 8785 bytes, or a string holding the bytes as they stand, which can be
non-canonical or hold a number that is not finite, such as `1e999`
([Supplied meshes](../docs/spec-sketch.md#supplied-meshes), ruled 2026-12-11, Annex C item 51). A
mesh resolves from them only, never from a cache. Every `meshes` value, pinned or not, passes the
intake limits `limitEmbedded` and `limitJsonDepth` ([limits.md](limits.md)) on the bytes it stands
for; one that does not is a validation error of the file, which fails every case. Its depth
counts `[` and `{` up and `]` and `}` down outside strings, a backslash in a string escaping the
next character, whether or not the bytes are JSON. `limitMesh` is not checked on them: a mesh
that resolves cannot pass it within `limitEmbedded`, since a point takes at least 8 bytes.

A case has `id`, `section` (the file and anchor of the rule it tests), an optional `note`, exactly
one subject and `expect`, and no other member; `expect` and each diagnostic have only the members
named here:

* **Node subject**: `nodes` maps a node path to `{attributes, inherits?}`, `inherits` mapping an
  edge name to a node path; `instance` names the occurrence evaluated. Paths are opaque strings.
  The composed `ifcxparam::ref` names the definition.
* **Flex subject**: `definition`, a key of `definitions`, and `flex`, `{values}` as a flex case's
  `values`. A value that is no typed literal of its input's type is a validation error, `valueType`
  or `enumMember`. An explicit `null` in `flex.values` gives `valueType`. A diagnostic on a value
  has the input id as `attribute` and no `node`.
* **Row subject**: `definition`, a key of `definitions`, and `row`, `{id, package?, digest?, values?}`: the
  row a writer writes a type node from ([Expanding a type node](../docs/spec-sketch.md#expanding-a-type-node),
  steps 1 to 5), the data package it pins, whose pin has both members or neither, and the values it
  gives beside the row, typed literals as those of a flex subject. A value for an instance-scoped input is
  that of an occurrence of the type. No node exists yet, so a diagnostic has no `node`, and the
  `attribute` of one on a value, a slot cell included, is the input id. The candidate of a slot cell with `values`
  that is not among `definitions` is `unresolved`.

A runner resolves every pin by its `<id>@<version>` among `definitions` and `packages` and checks no
digest of a definition; each is `sha256-` and 64 zeros. The digest of a data package is its own, since a
load and a type node's pin compare it: a package that `packages` does not hold is `unresolved`. Step 2 is
otherwise outside these vectors.

`expect` is one of:

* `{"status": "current", "values", "uses"?, "checks"?, "otherRow"?, "childValues"?, "missingMaterials"?}`: the instance evaluates
  without failure. `childValues`, for a node subject only, lists the `childValue` errors of its [generated
  children](value-resolution.md#generated-children) among `nodes`, each `{kind, code, node, attribute}`. It is always
  compared, as a set, absent meaning none. A child stands at its generated path, and its
  `ifcxparam::ref` has the 64 zeros of every pin. `missingMaterials`, for a node subject only, lists the
  warnings of [Material nodes](value-resolution.md#material-nodes) among all `nodes`, each
  `{node, attribute, pointer?, material}` with the path in `ref` as `material`. It is compared, as a set, when
  present, since the materials of most cases have no node.
* `{"status": "failed", "diagnostic", "values"?, "checks"?}`: the instance fails with exactly that
  diagnostic.
* `{"status": "notEvaluable", "diagnostics"}`: value resolution finds exactly these validation
  errors, compared as a set; or step 6 finds `meshUnresolved`, one diagnostic of kind `load` at
  the `mesh` op's `digest`; or the package the type node pins does not load, with its
  [load errors](#data-packages).
* `{"status": "written", "attributes", "values"?}`, for a row subject only: the row gives a type node with
  exactly these `attributes`. What the writer adds is not among them: `bsi::ifc::class`, what step 6
  evaluates, the key of every material input that neither the row nor a value given beside it states as a
  `{"ref"}`, and the key of each slot input the writer resolves itself. The digest of the definition is
  written as 64 zeros. Its `values` are those of the row and those given, in stored form, a material's
  URI as `{"uri"}`; an input without one is left out. A row subject is `notEvaluable` when the
  row gives no valid type node or occurrence, and never `current` or `failed`.

But for a row subject, `values` holds every declared input of the root, and `uses` every expanded use site, keyed by its use site as a field path writes it, each mapped to
the values of the definition there: both in the form of the `sourceHash` `values` member
([Hashes](hashes-records.md)), so a quantity as its SI double, an enum as its member id,
a material as its node path (a material that a flex case does not set, or that a use site neither
binds nor sets, as its default URI, and so any such URI a binding passes on:
[V5](value-resolution.md#decisions), under which `childValue` compares such a URI with the URI of a
shared child's stored material node), a slot as `{definition: "<id>", values}` and an unset input as `null`.
`checks` maps a root check id to `"pass"` or `"fail"` and is compared when present. `otherRow` is the
warning of [Tables that check themselves](value-resolution.md#tables-that-check-themselves), rule 6:
`{path, row}`, the table and the first matching row. It is always compared, absent meaning no warning.

**Numbers.** A binary64 value in `attributes`, `values`, `uses` and a stored slot value's `values`
is written `{"real": "<decimal>"}`, an exact decimal that rounds once to that double, so no JSON
parser's reading of a fraction can change it; values compare bit for bit. Integers are JSON
numbers within ±(2^53 − 1). Nothing else is wrapped. The `values` of a flex and a row subject are typed literals, as in a
definition.

`spec/tools/check-resolution.mjs` runs every case with the example evaluator and a resolver
written from these two files, and checks that every definition passes the source schema and the
example lowering and that every code in the bundle is in the registry ([Checks](README.md#checks)).

## Load vectors

[vectors/load.json](vectors/load.json) holds load error vectors, in strict JSON with one case per
line: `format` (`ifcx-param-load-vectors/1`), `description`, the optional `pins` and `meshes` of
[Vectors](#vectors), against which a literal mesh digest is `notPinned`, and `cases`. A case has `id`,
`section`, an optional `note`, `document`, a canonical definition or data package, an optional
`bundle` of canonical definitions and data packages keyed by `id@version`, and `expect`, the document's
load error diagnostics in the order a loader reports them, each `{kind, code, path}` with `path` a
field path of the document, cut as the [load report](#load-report) says. `total` is the number
of errors in all, present when that is more than the 1,000 listed. Compare the list and total for the
document's canonical bytes with a loader that supports its declared [release](../docs/spec-sketch.md#definition-documents).

In these cases the runner looks up definitions in `bundle` by `id@version`. A definition digest of
`sha256-` and 64 zeros is a placeholder only in the vectors. A pinned data package must match
its digest.
A data package loads [by itself](#data-packages). Only a package case can name a `definition` in
`bundle` to check the package against. Each document passes the wire schemas, or fails them only in these
ways, so a schema validator's choice of failures does not enter a case:

- it lacks a required member, which the case expects at that member;
- a row id, or an input's name that is not in NFC, is outside the id grammar, which the case expects at that row or input;
- an accessory of a package has an unknown member, which the case expects at that member;
- a port `domain`, `flow` or `system`, a `keyKind` or an input's `part` is outside its [closed set](wire-schemas.md#closed-sets),
  which the case expects at that member;
- a port of another domain than `CABLE` has a cable field, which the case expects at that field;
- a `size` its port needs has a `when`, which the case expects at the `size`;
- a profile has an `emit`, which the case expects at that member;
- an `ifcProperty` is no `{set, name}` as [it must be](../docs/spec-sketch.md#properties-and-ifc-attributes), which the case
  expects at the member that is missing, unknown or malformed, or at the `ifcProperty` that is no object;
- a value in a flex case's `values`, `expect.derived` or `expect.properties` is a bare number that is no safe
  integer, an AST node, `null` or a list, which the case expects at that value;
- such a value is an object that is no [literal](#literals-that-are-objects), which the case expects where that section says. No
  case holds one with two members at fault.

`spec/tools/check-load.mjs` checks the file's shape: unique ids, sections that name a heading,
documents and bundle documents the schemas accept but for such a member, row id or value, codes of kind `load` in the registry or the codes of a [slot value](value-resolution.md#slots-and-nested-values) at a slot `default`, paths whose parent member is in
the document, and the order. It also checks `pins` and `meshes` as [Vectors](#vectors) states them,
that a case expects `notPinned` exactly at each literal digest off `pins` of a `mesh` op in a
representation, and every `ifc` error of [Settable IFC attributes](settable-attributes.md#decisions):
`load` at an attribute that is not settable, whose literal is not a member of its enumeration or
whose value is not of its kind, and `ifcBound` at a literal outside its IFC bound and nowhere
else, every error of a closed set, every required `size` with a `when` and every literal `portSize`, every cable field on a port that is not `CABLE` or of another
type than the field's, every `material` that is not a bare reference to a material input, every `emit` of a profile, every frame written as an expression before 1.2, every binding of a nested enum input that is refused, every slot `default` whose candidate does not fit, every `targetView` whose baked child name holds a `/` or could be taken twice, every malformed or repeated `ifcProperty`, every error at the `of` of a `difference`, `union`, `place` or `mirror`, every `plane` written as an expression, every `emit: false` that hides a shared `use`, and every error of a data package or
below `/tables`. The JavaScript tools have no full loader; the crate's conformance runner checks each case's
outcome.
