# Evaluation order and diagnostics

M0 deliverable 7 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is normative for v1.0 in the sense the [spec sketch](../docs/spec-sketch.md) gives
Part 1. It fixes the graph an instance evaluates, which failure an instance reports when several
could, how a failure is located, and what a writer writes after each outcome. The codes are in the
[registry](error-codes.md); where input values come from is in [Value resolution](value-resolution.md).
The steps are those of [Steps](../docs/spec-sketch.md#steps). Undecided points are under
[Open items](#open-items).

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

**Acyclic.** [Step 3](../docs/spec-sketch.md#steps) rejects a cycle in `derived`, in op references
and in `use` bindings within a document, and a cycle between definitions through `ref`, as load
errors; a cycle that closes through a slot value is `slotCycle` in step 4. In v1.0 no cycle can
close through `values`: a binding is an expression in the parent scope, a name there resolves to a
parent input, derived value, table, `handedness` or `repeat` index ([rule 5](grammar-and-lowering.md#lowering)),
and no expression in a parent reads a value of a nested definition. So every binding edge runs from
the parent into the nested definition. What a binding cycle is from v1.1 stays Annex C item 59.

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
2. **Operand order.** Operands evaluate in AST order, so of two failing operands the left one
   raises its error ([Operators](types-numerics.md#operators), [Calls](builtins.md#calls)).
3. **Reported failure.** The instance's failure is the first one in the canonical order below. A
   derived value is evaluated on demand: an error in one takes effect at the first vertex in the
   canonical order that reads it, and only there. An error in a derived value nothing reads has no
   effect. Where that vertex is a member Annex C item 53 leaves open (`when`, the op member
   `material`, `at`, `part`, `ui.enabled`, `ui.visible`, an envelope outside the effective profile),
   this rule and the canonical order are provisional: they settle only the order of failures among
   members that are geometry arguments, ports, properties or `ifc` attributes.

### Canonical order

1. **Step 4, resolution.** The validation errors of [Value resolution](value-resolution.md#stored-values),
   all of them; with any, the instance is not evaluable and nothing below runs. Then the value
   tests of the occurrence's own keys, in input id order. Then `slotCycle`, then the per-instance
   charges in this order: `limitUseDepth`, `limitUseCount`, `limitCost`
   ([registry](error-codes.md#resource-limits)).
2. **Step 5, checks.** Every check of the root definition, in check id order, all of them. A check
   fails when its expression is false or raises an error; an error gives it severity `error`. The
   first check in id order that fails with severity `error` is the failure; a `limitLookup` or
   `limitListBytes` that reaches it is the failure in its place, provisionally
   ([Diagnostics](#diagnostics)).
   A failed `warning` check is a lint warning.
3. **Step 6, geometry.** The representation entries whose identifier the effective profile lists,
   in the order of `representations`; an entry's `when` first, then its ops in list order. Within an op, `when` first;
   then
   * `repeat`: `count`; then for each index from 0, its `key`, then its `body`;
   * `switch`: `on`, then the case it selects;
   * `use`: `at`, then for a slot `use` its slot, read at the `slot` member (an unset slot is
     `unsetInput`), then each binding of `values` in input id order, then the value tests of the
     nested inputs in input id order, then the nested definition's steps 5 and 6 in this order, at
     its use site;
   * any other op: its expression members and op-valued members in name order, an op-valued member
     (`profile`, `ops` in list order) evaluated where its name falls.

   A condition on one member (`interval`; `nonPositiveSize`; `frameAxis` for its sum of squares;
   `meshDigest`; every `polygon` condition and its signed-area overflow, at `points`) is tested when
   that member is evaluated. A frame's `frameAxis` for orthogonality is tested after the frame's
   last member, at `refDirection`. Any other condition between members (`hollowWall`,
   `revolveProfile`) is tested after the op's last member, at the member it names: `wall` or
   `profile`. Where an `extrude` or `revolve` and the profile it holds, or a profile op on its own,
   trip more than one of the failures [O7](ops.md#open-items) orders (their conditions, a point or
   mesh coordinate that is not finite, the area overflow), O7's reference order overrides this
   order; how O7's order meets an expression error raised in an `extrude` or `revolve` or its
   profile, or in a profile op on its own, is open ([E1](#open-items)). Where a mesh coordinate that
   is not finite, a placed supplied-mesh point included, falls against those of its op's own
   conditions O7 does not order, against other ops and against the outputs, in step 6 or 7, and
   which member it names, is open too. Then the envelopes in id order, when the effective profile
   includes `Clearance`.
4. **Outputs**, provisionally here ([E1](#open-items)): the ports in id order, each `when` first,
   then its members in name order, a frame's members in name order; the properties in key order;
   the attributes of `ifc.occurrence` in name order.
5. **Step 7, mesh.** Per representation in the order of step 3: `meshDifference` before any kernel
   work, then each boolean the kernel performs, in op order.

Ids, keys and member names are ordered as RFC 8785 orders object members, by UTF-16 code units.
Which op members are geometry arguments, so that an error reaching them stops evaluation (`when`,
`material`, `at`, `part`), and the consequence of an error reaching only `ui.enabled`, `ui.visible`
or an envelope the effective profile leaves out, stay Annex C item 53; the vectors do not exercise
them.

The instance's failure ends its evaluation. A tool MAY evaluate past it, but it MUST report that
failure as the instance's error and MUST NOT let anything evaluated after it change the outcome.
In a flex case, `expect.error` is the code of that failure; a failed check has no code, so the case
expects `error` absent unless a `limitLookup` or `limitListBytes` took the check's place,
provisionally ([E1](#open-items); [Canonical order](#canonical-order) items 2 and 3;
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
| a port member | `/interface/ports/outlet/size` |
| a property, an `ifc` attribute | `/properties/org.example::prop::Area`, `/ifc/occurrence/PredefinedType` |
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
| `code` | always, except for a failed check | a [registry](error-codes.md) code |
| `path` | an evaluation error other than a failed check or a limit metered per instance (below), or than a per-instance charge or `slotCycle` provisionally ([E2](#open-items)); a validation error found by evaluating a type node's properties or `ifc.type`, other than a limit metered per instance; a load error, where its provisional rule below gives one ([E2](#open-items)) | the field path of the member where the failure arose: the input of a value test, the derived value whose own expression raised it, or else the member whose expression raised it or whose condition failed; for a condition on an op's operands rather than one member, the member that holds them (`of` for `kernelBoolean` and `meshDifference`); for a load error, the member that breaks the rule, or for a step 2 outcome the member that holds the pin |
| `at` | an evaluation error that arose in a derived value, other than a limit metered per instance; a value test of a nested value from a binding or a slot `default` | the field path of the member where the failure took effect: the vertex that read the derived value, or the binding or `default` member that supplied the value |
| `check` | a failed check | the check's field path |
| `node`, `attribute` | a validation error of a node (`node` alone for a limit metered per instance on a type node); a value test of a value a node holds; a load error, where its provisional rule below gives them; a per-instance charge or `slotCycle` of a slot value, where one slot key selects the candidate, provisionally ([E2](#open-items)) | the node's path and the key |
| `pointer` | a diagnostic on a member of a slot value's `values` | the JSON Pointer within the key's value, as `/values/projection` |

A limit metered per instance (`limitLookup`, `limitListBytes`, `limitRecords`, `limitOutput`)
carries `kind` and `code`. On a type node only `limitLookup` and `limitListBytes` meter, over the
whole expansion, and the limit is a validation error that also carries `node`. A `limitLookup` or
`limitListBytes` that reaches the failing check is reported in its place ([Canonical
order](#canonical-order) items 2 and 3). These rules are provisional ([E1](#open-items)); no vector
holds one. A failed check that no such limit replaces carries `kind` `evaluation` and `check` alone;
an error that reached it is not reported. A validation error of the file, such as an intake limit,
carries `kind` and `code` alone. A validation error found by evaluating a type node, other than a
limit metered per instance, also carries `node` and `attribute`, the attribute being the value key,
property key or `ifcxparam::ifc` whose value failed.
A load error carries `kind` `load` and its [registry](error-codes.md) code.
Which members locate it is open ([E2](#open-items)), and no vector holds a load error's diagnostic.
Provisionally: a step 2 outcome, or a slot candidate that fails to load, whose pin or digest a node
key holds carries `node` and `attribute` of that key; any other load error carries `path` to the
member that breaks the rule, or for a step 2 outcome the member that holds the pin, where there is
one. A per-instance charge or `slotCycle` of a slot value carries `node` and `attribute` of the slot
key that selects the candidate, provisionally, where one slot key does.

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

## Open items

Each item is in [Annex C](../docs/spec-sketch.md#annex-c-open-items) with the number given.

| Id | Annex C | Open point | Provisional choice |
|---|---|---|---|
| E1 | 91 | Where ports, properties and `ifc` attributes fall in the canonical order, which the steps do not place, when a shared child's outputs evaluate, how [O7](ops.md#open-items)'s order meets an expression error raised in an `extrude` or `revolve` or its profile, or in a profile op on its own, and where a [mesh](ops.md#meshes) coordinate that is not finite, a placed supplied-mesh point included, falls (in step 6 or 7, against those of its op's own conditions O7 does not order, against other ops and against the outputs) and which member it names; which failure an instance or type node reports when a limit metered per instance trips, since whether and where it trips depends on that order, the members of its diagnostic, what a type node's meter counts over, and, in a flex case, what `expect.checks` records for a root check a `limitLookup` or `limitListBytes` reaches | [Canonical order](#canonical-order) item 4; the limit rules of [Diagnostics](#diagnostics) and of `expect.error` at the end of [Canonical order](#canonical-order); a shared child's outputs after its geometry at its use site, in the same order, which no vector uses; no provisional choice for the O7 interaction or the mesh coordinate, which no vector locates, nor for the `expect.checks` record |
| E2 | 92 | Load error diagnostics: the code of a load error no other registry row names; which of several load errors of one document a loader reports; which members locate a load error (no member names the document; the use site of a load error's `path`; a digest from a default, lookup or expression that no node key supplies); the kind of the step 2 outcomes and of a candidate that fails to load; whether a mesh whose placement or digest depends on values is a load error at all ([Annex C 51](../docs/spec-sketch.md#annex-c-open-items)); whether a candidate whose own bound exceeds `limitCost`, `limitUseDepth` or `limitUseCount` fails to load; and the members of a per-instance charge or `slotCycle`, also where several slot keys or none select the candidates | the code `load`; members of a load error, a charge or `slotCycle` as [Diagnostics](#diagnostics) says; kind `load`, since the failure belongs to the document and a node only decides which instance it reaches; the mesh case `meshUnresolved` of kind `load` too, an exception to the Error kinds rule that a load error never depends on a node's values; a candidate whose own bound exceeds a limit fails to load, as step 3 bounds every loaded document, and the [Limits](limits.md#the-table) rows' "evaluation, step 4" covers only the charges a slot value adds; no choice of which load error a document breaking several rules reports, except that JSON nesting is found first while parsing ([Limits](limits.md#rules)), so a limit vector that breaks two other rules expects the kind alone |
| E3 | 119 | The outcome when a boolean's work-budget trip comes before an evaluation error in the [canonical order](#canonical-order); an error before the trip is the instance's failure, as far as that order is itself settled (E1, [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 53) | none |

## Vectors

[vectors/resolution.json](vectors/resolution.json) is one fixture bundle for this file and
[Value resolution](value-resolution.md), in strict JSON. Every case runs under the bake profile
`{"representations": ["Body"]}`.

```json
{ "format": "ifcx-param-resolution-vectors/1",
  "definitions": { "<id>@<version>": <a source-form definition> },
  "cases": [ <case>, ... ] }
```

A case has `id`, `section` (the file and anchor of the rule it tests), an optional `note`, exactly
one subject and `expect`, and no other member; `expect` and each diagnostic have only the members
named here:

* **Node subject**: `nodes` maps a node path to `{attributes, inherits?}`, `inherits` mapping an
  edge name to a node path; `instance` names the occurrence evaluated. Paths are opaque strings.
  The composed `ifcxparam::ref` names the definition.
* **Flex subject**: `definition`, a key of `definitions`, and `flex`, `{values}` as a flex case's
  `values`.

A runner resolves every pin by its `<id>@<version>` among `definitions` and checks no digest; each
digest in the bundle is `sha256-` and 64 zeros. Step 2 is outside these vectors.

`expect` is one of:

* `{"status": "current", "values", "uses"?, "checks"?}`: the instance evaluates without failure.
* `{"status": "failed", "diagnostic", "values"?, "checks"?}`: the instance fails with exactly that
  diagnostic.
* `{"status": "notEvaluable", "diagnostics"}`: value resolution finds exactly these validation
  errors, compared as a set.

`values` holds every declared input of the root, and `uses` every expanded use site, keyed by its use site as a field path writes it, each mapped to
the values of the definition there: both in the form of the `sourceHash` `values` member
([Hashes](hashes-records.md)), so a quantity as its SI double, an enum as its member id,
a material as its node path (a material that a flex case does not set, or that a use site neither
binds nor sets, as its default URI, and so any such URI a binding passes on, provisionally:
[V5](value-resolution.md#open-items), which also leaves open how `childValue` compares such a URI with a
shared child's stored material node path), a slot as `{definition: "<id>", values}` and an unset input as `null`.
`checks` maps a root check id to `"pass"` or `"fail"` and is compared when present.

**Numbers.** A binary64 value in `attributes`, `values`, `uses` and a stored slot value's `values`
is written `{"real": "<decimal>"}`, an exact decimal that rounds once to that double, so no JSON
parser's reading of a fraction can change it; values compare bit for bit. Integers are JSON
numbers within ±(2^53 − 1). Nothing else is wrapped. Flex `values` are typed literals, as in a
definition.

`spec/tools/check-resolution.mjs` runs every case with the example evaluator and a resolver
written from these two files, and checks that every definition passes the source schema and the
example lowering and that every code in the bundle is in the registry ([Checks](README.md#checks)).
