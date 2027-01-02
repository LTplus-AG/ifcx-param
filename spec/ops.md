# Op catalogue

M0 deliverable 8 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is normative for v1.0 in the sense the [spec sketch](../docs/spec-sketch.md) gives Part 1;
the 1.1 additions are provisional. Frames, reflection and generated identity are in
[Transforms and generated identity](transforms-identity.md); member kinds and member shapes are in
the [wire schemas](wire-schemas.md). Points decided after the first draft are under
[Decisions](#decisions); points still open are in [Annex C](../docs/spec-sketch.md#annex-c-open-items). MUST and the
error kinds are used as in the sketch's conventions.

Arithmetic is binary64 as [Types and numerics](types-numerics.md#binary64-arithmetic) says, each
operation in the order written, left to right. `sin` and `cos` are the functions
[Types and numerics](types-numerics.md#elementary-functions) defines, bit for bit, by a pinned port.
π is the binary64 nearest to π.

## Common members

Every op takes these, but a profile takes no `emit`. A solid is a `block`, `extrude`, `revolve`, `difference` or `union`
(`sweep` and `sweepLayers` from 1.2).

| Member | Value | Default | Rule |
|---|---|---|---|
| `op` | the op name, a row of [Ops](#ops) | required | another name is a load error |
| `id` | an op id, `[A-Za-z][A-Za-z0-9_]*` (Annex C item 46) | none | required on `use` (and `element`, 1.1). Op ids form their own namespace and are unique in the definition; a duplicate is a load error. |
| `when` | a boolean expression | always taken | false: the op yields an empty result and none of its other members, nested ops or nested definitions is evaluated; a `use` whose `when` is false is not expanded ([step 6](../docs/spec-sketch.md#steps)). An error that reaches `when` stops evaluation, as for every geometry argument (Annex C item 53). |
| `emit` | boolean | `true` | an op with `emit: false` is not drawn where it stands; a `place` or `mirror` (1.1) that names it [draws it](#placed-ops). An op named in an `of` is consumed: it is not drawn on its own, whatever its `emit`. `emit: false` hides only an op that no `of` names, and an `emit: false` operand still takes part (Annex C item 4). On a `group`, `switch`, `repeat` or non-shared `use` it hides everything the op expands, and an op in there that an `of` names still takes part. On a shared `use` that no `place` or `mirror` draws it is a load error, and so it is on an op that holds one, [below](#a-shared-use-is-not-hidden) (Annex C item 126). A [profile](#profiles) is never drawn on its own, so an `emit` on one is a load error, `true` or `false` (Annex C item 148). |
| `at` | a frame, an object of `origin`, `axis` and `refDirection`; one written as a single expression is 1.2 and a load error before (Annex C item 149) | the parent frame | places the op ([Frames](transforms-identity.md#frames)); on a profile it places the outline and keeps the profile plane ([Profile frames](transforms-identity.md#profile-frames)); on a `difference` or `union` it places nothing, since the operands' frames place the result, and the `at` of an op enclosing the boolean but none of its operands does not place the boolean's result but still places its other ops. Both `at`s are evaluated and validated like any `at` ([Procedural records](hashes-records.md#procedural-records), H2) |
| `label`, `description` | localised text, literal-only | none | metadata ([Hashes](hashes-records.md) says which locations the evaluation digest drops) |
| `material` | a bare reference to a material input | none | solids and `mesh` only. No expression of v1.0 gives a material, so an `if` over two material inputs, or anything else that is no bare reference, is a load error, with a `part` or without (Annex C item 147). To choose a material by value, write two ops with opposite `when`, or let the catalogue row set the material input. A solid with neither `material` nor `part` takes the object's material; one with a `part` and no `material` is a load error (Annex C item 47). A node path or URI longer than [`limitString`](limits.md#the-table) is the evaluation error `limitString` at this member (Annex C item 145) |
| `part` | a structural string | none | solids and `mesh` only; names the baked part ([Baked children](../docs/spec-sketch.md#ifcx-carrier)) |
| `clips` | 1.2 | | solids only; its meaning is specified in the milestone that adds it (Annex C item 37) |

#### A shared use is not hidden

A generated child is placed or it is not generated. `emit: false` on a shared `use` that no `of` names is a load error at
that `emit`, whatever its `when` and in every release, since nothing would draw what it hides. In 1.1 a `place` or `mirror` can
name the `use`, or an op around it, and then [draws it](#placed-ops). The same error is on an op that
no `of` names and that holds a shared `use`: at any depth, in every `switch` case and `repeat` body, and through a
non-shared `use` with `ref` in the entries of its definition that it merges in. To switch a shared `use` off, set its `when`
(Annex C item 126). An [`element`](#child-elements) is held to the same rules.

One that only a slot value brings under such an `emit` is the evaluation error `sharedHidden`, at the `emit` of the
innermost op that hides it. It is raised in step 6 where the shared `use` stands, after its `at`, and one whose `when` is
false is no error. Where the shared `use` is in an operand too, the innermost of the two ops, the one that hides or
the one an `of` names, gives the code: `sharedHidden` or [`sharedOperand`](#solids).

A member a row below does not list for an op is a load error, as the
[wire schemas](wire-schemas.md#unknown-members) say.

## Ops

Lengths are SI doubles after evaluation. A length interval is a `list` of two lengths, a 2D point
a `list` of two lengths. A member of the wrong type or dimension is a load error (typechecking,
[step 3](../docs/spec-sketch.md#steps)). The conditions in the Fails columns are evaluation errors of
the instance, raised at [step 6](../docs/spec-sketch.md#steps), except a kernel's rejection, at
[step 7](../docs/spec-sketch.md#steps); their codes are in the [registry](error-codes.md).

### Profiles

A profile op is the `profile` of an `extrude` or `revolve`, a `cutOut` envelope's among them, and lies in
the local xy plane of the op that holds it ([Frames](transforms-identity.md#frames)). A profile op
anywhere else is a load error ([O5](#decisions)).
`origin` defaults to `[0 m, 0 m]`. A profile op's own `at` places its outline in that plane, after
`origin` ([Placed outlines](#placed-outlines)); the conditions in the table read the members as given,
before it.

| Op | Members | Fails when | Outline ([Meshes](#outlines)) |
|---|---|---|---|
| `rectangle` | `x`, `y` lengths; `origin` the lower-left corner | `x` or `y` is not positive | four corners |
| `rectangleHollow` | `x`, `y`, `wall` lengths; `origin` the lower-left corner | `x` or `y` is not positive; `wall` is not positive or not below half the smaller of `x` and `y` | outer and inner rectangle |
| `circle` | `radius` length; `origin` the centre | `radius` is not positive | ring of 32 points |
| `circleHollow` | `radius`, `wall` lengths; `origin` the centre | `radius` is not positive; `wall` is not positive or not below `radius` | outer and inner ring |
| `polygon` | `points`, a `list` of 2D points | fewer than 3 points; two points equal; zero signed area; the outline intersects itself ([O3](#decisions)); [ear clipping](#cap-triangulation) finds no ear, each tested on the outline (below) | the points, counter-clockwise |

A hollow profile's `wall` of zero or below is an evaluation error (Annex C item 67). A
self-intersecting polygon is an evaluation error ([O3](#decisions)).

### Solids

| Op | Members | Fails when | Emits |
|---|---|---|---|
| `block` | `x`, `y`, `z`, length intervals in the op's frame | a first bound is not below its second | an `extrude` record in block form: the rectangle and the depth given by the bounds x0, x1, y0, y1, z0 and z1 themselves |
| `extrude` | `profile` (one profile op), `depth` a length | `depth` is not positive; the profile fails | an `extrude` record: the profile at local z = 0, swept along local +z by `depth` |
| `revolve` | `profile`, `angle` an angle | `angle` is outside (0, 360 deg], compared in binary64 with the lowered `360 deg` (2π); a point of the [placed outline](#placed-outlines) has local x < 0, or no point of the outer one has x > 0 (Annex C item 179); the profile fails | a `revolve` record ([orientation](#revolve-orientation)) |
| `difference` | `of`, a list of op ids | the kernel rejects the boolean ([step 7](../docs/spec-sketch.md#steps)). A supplied mesh in an operand is a load error at step 3, or an evaluation error at step 7 when a `use` brings it ([Supplied meshes](../docs/spec-sketch.md#supplied-meshes)). | a boolean record: the first operand minus the others, in `of` order |
| `union` | `of`, a list of op ids | the kernel rejects the boolean | a boolean record: the union of the operands |
| `mesh` | `digest`, a string expression | the value is not `sha256-` and 64 lowercase hex digits | a placement of the supplied mesh ([Supplied meshes](../docs/spec-sketch.md#supplied-meshes)); the op takes `material` and `part` but no other solid member |

The record schema, and so the bytes of each record, is in [Hashes and records](hashes-records.md#procedural-records). A block-form `extrude`
record MUST carry x0, x1, y0, y1, z0 and z1 exactly and stay distinguishable from an `extrude` of a
`rectangle`, since its mesh is built from the bounds, not from an origin and a size (the case
"block bounds kept" in [meshes.json](vectors/meshes.json) bakes differently from the rectangle;
a block-form record has `block` and no `profile`, which the [record schema](schemas/record-1.schema.json) checks).
An `of` that names an op that does not exist is a load error. The `of` of a boolean names only ops of the same
representation entry in the same scope as the boolean (a `place` and a `mirror` have [a rule of their own](#placed-ops)): an op inside a `repeat` body or a `switch`
case is named only from within that body or case, and a profile is never named. Any other operand,
and an empty `of`, is a load error ([O2](#decisions)).

Decided 2026-12-22 (maintainer):

* An operand that is a `group`, `switch`, `repeat`, `place` or `mirror` or a non-shared `use` stands for the solids it
  draws: for their `union`, in their order, when they are two or more, for the solid itself when
  there is one, and for an empty operand when there is none (Annex C item 124).
* Several booleans may name one op, and each takes its own copy of it; an `of` that names one op
  twice is a load error (Annex C item 125).
* A shared `use` in an operand, at any depth of the ops the operand holds or names, is a load error.
  One that only a slot value brings there is the evaluation error `sharedOperand`, at the `of` that
  names the innermost operand around it, the first in document order when several do. It is raised
  in step 6 where the shared `use` stands, after its `at`, whatever becomes of the boolean. One whose
  `when` is false is no error (Annex C item 128).

#### Revolve orientation

The axis is local y through the local origin. A positive `angle` turns by the right-hand rule about
local +y, so local +x turns towards local −z. An outline point (u, v) at sweep angle t lies at local
(u × cos t, v, −(u × sin t)). Outline points may lie on the axis (u = 0), but not all of them. A
definition whose outline ends on the axis, as that of a dome or a cone does, writes the 0 there and does not
compute it: `cos(90 deg)` is 6e-17, which is a point beside the axis with a ring of its own
([Solids](#solids-1)). An `angle` of exactly 2π closes the solid. The profile's winding does not matter: every outline is taken counter-clockwise
([Outlines](#outlines)).

To stand a `revolve` upright, its axis along the object's z, give the op
`"at": { "axis": [0, -1, 0], "refDirection": [1, 0, 0] }`. The outline point (u, v) at sweep angle t then
lies at (u × cos t, u × sin t, v): v is the height, the profile starts in the object's xz plane and
turns from +x towards +y, as an `extrude` of a `circle` along z does.

### Structure

| Op | Members | Fails when | Result |
|---|---|---|---|
| `group` | `ops`, a list of ops | | its ops, in list order, placed in its frame |
| `switch` | `on`, an expression of an enum type; `cases`, a map of member ids of that enum to one op or a list | | the ops of the case `on` selects; a member with no case gives an empty result. Only that case is evaluated; every case is checked at load. A case key that is not a member of the enum, or an `on` of another type, is a load error. |
| `repeat` | `count` (an integer); `max`, a literal integer ≥ 0; `index`, a name bound to the integer 0 to `count` − 1 in `key` and `body` only ([lowering rule 5](grammar-and-lowering.md#lowering) gives its errors); `key` (a string); `keyKind`; `body`, one op or a list. A shared `use` in `body`, at any depth, is 1.1 and gives one generated child for each key; an `element` there is 1.3. | `count` is outside `0..max`; two iterations give equal keys; a key is malformed ([Generated identity](transforms-identity.md#generated-identity)) | `body` once per index 0 to `count` − 1, in that order, with `index` bound |
| `use` | `ref` or `slot`, exactly one; `values`, a map of nested input ids to expressions, each of the type of the nested input or, for an enum input, of an enum of the parent as [below](#structure); `shared`, a boolean, default `false`; `context` (1.1), a list of the [host contexts it passes on](context.md#generated-children) | a resolved nested value fails its range or step test, or a nested `error` check fails ([step 6](../docs/spec-sketch.md#steps)) | not shared: the nested definition's geometry merges into the parent's representations; shared: a generated child |
| `place` (1.1) | `of`, a list of op ids | placing one `use` twice ([Generated identity](transforms-identity.md#generated-identity)) | each op that `of` names, in that order, [drawn in its frame](#placed-ops) |
| `element` (1.1) | `id`, `class`, `material`, `representations`, `properties`, `ifc` | as a shared `use` | a child node with [geometry of its own](#child-elements) |
| `mirror` (1.1) | `of`, a list of op ids; `plane`, an object with exactly one of `x`, `y` and `z`, a length | as `place` | as `place`, [reflected through the plane](transforms-identity.md#mirror-planes) |

`group`, `switch`, `repeat`, `place` and `mirror` emit no record of their own; the ops they expand emit theirs, placed
through every enclosing frame. A `repeat` whose body contains a `use` or `element` and has no `key`
is a load error. A `count`, `max` or `key` of another type is a load error, computed or not
(Annex C item 58); `keyKind` takes the one value
`ordinal` and any other is a load error (Annex C item 42). The other `repeat` rules are in the
sketch's [`repeat`](../docs/spec-sketch.md#repeat) section.

A `values` member of an enum input binds an expression whose type is an enum of the parent, since a
parent cannot name an enum of the nested definition. It passes the member's id, and every member id of
the parent's enum MUST be a member id of the nested enum. The enums compare by ids alone, whatever their names,
labels, codes and order. A binding of any other type, a string that spells a member included, or of an
enum with a member that the nested one lacks is a load error at the binding, in any branch and whichever
member it would give. Through a `slot`, only the type is checked at the binding; the candidate's enum is
checked when the candidate is known
([`slotRequires`](value-resolution.md#slots-and-nested-values); Annex C item 150).

Slots, value precedence and mirroring are in [`use` and slots](../docs/spec-sketch.md#use-and-slots).

#### Placed ops

`place` and `mirror` are 1.1 and a load error in a 1.0 document. They draw ops that the definition already has, in
another place. The rules below are provisional (Annex C item 4).

**What an `of` names.** An op in the list the `place` stands in, before it or after it, or in a list that holds an
op around it. So a `place` in a `group`, a `switch` case or a `repeat` body may name an op outside it, and no
`place` names an op inside one that does not hold the `place`. A profile, an id of no op, an empty `of`, one
that names an op twice, one that names an op around the `place` and a cycle are load errors at the `of`. Several ops may name one op,
and a `place` may name another `place`.

The walks that find the ops drawn together share [`limitDrawn`](limits.md#counting-placed-ops) across the definition.

**What it draws.** Each op named, in `of` order, as though it were written where the `place` stands, in a
`group` with the `at` of the `place`. Its own `at`, `when` and nested ops count as they do where it is written.
The frames around the place where it is written do not count, and neither do a `repeat` index and the keys of the `repeat`s there that
do not hold the `place`. A record keeps the `path` of the op that emitted it, so two records of one op differ in their `frames`.

**An op that an `of` names is consumed.** It is drawn where it is written by no op, whatever its `emit`. If only `place`s and
`mirror`s name it, it is not evaluated there either: each `place` evaluates it where it draws it, and a limit counts it
each time. To draw an op in its own place as well, name it in a `place` without `at`.

**Booleans.** A `difference` or `union` that is drawn brings its operands along, those of booleans in its
operands included, each in its own frames. Each of them stands in the list of the op named or in an op
so drawn; if not, it is a load error at the `of` of the `place`. A `difference` or `union` that names an op inside one that only
a `place` or `mirror` names, and does not stand in that op itself, is a load error at its own `of`. A `place` or `mirror` as an operand
stands for what it draws, as a `group` does.

**Uses.** A `use` is evaluated, and its use site is the one where it is written: a `place` adds nothing to it. So
a `place` of a shared `use` moves its one child, and placing one `use` twice, or naming it in a `place` and as an
operand, gives one address twice: the evaluation error `duplicateKey` at the `id` of the `use`, shared or not. To place
a component twice, write two `use` ops, or one in a `repeat` with a `key`.

Example: one half of a pair of jambs, and the other reflected through the middle of the opening, where the input `w` is
the width. `jambL` is named by both, as nothing draws it where it is written.

```json
{ "op": "extrude", "id": "jambL", "depth": "= h", "material": "= frame", "part": "frame",
  "profile": { "op": "rectangle", "x": "= 60 mm", "y": "= 90 mm" } },
{ "op": "place", "id": "left", "of": ["jambL"] },
{ "op": "mirror", "id": "right", "of": ["jambL"], "plane": { "x": "= w / 2" } }
```

#### Child elements

`element` is 1.1 and a load error in a 1.0 document. It makes a child node of a class of its own, as a shared `use` does,
but its geometry, properties and attributes stand in the definition that holds it. The rules below are provisional
(Annex C item 4).

| Member | Type | Default | Meaning |
|---|---|---|---|
| `id` | an op id | required | names the child ([Generated identity](transforms-identity.md#generated-identity)) |
| `class` | a class, as the definition's own | required | the class of the child |
| `at` | a frame | none | places the child in the frames around the op |
| `material` | a bare reference to a material input | none | the material of the child as a whole; its parts can have their own |
| `representations` | entries, as the definition's own | none | the geometry of the child, in the frame of the child |
| `properties` | as the definition's own `properties` | none | the properties of the child |
| `ifc` | a map of attribute to expression | none | occurrence attributes of the child, for its own `class` ([Settable attributes](settable-attributes.md)) |

**Names.** Every expression in an `element` reads the names of the definition, `handedness` among them, and op ids are
unique over the definition and its elements. An entry of an element is a scope of its own: no `of` in it names an op outside it, and none
outside it names an op in it.

**Where it stands.** In a `Body` entry, of the definition or of another element, in a `group`, in a `switch` case or directly. In
any other entry it is a load error at its `op`, and in a `repeat`, at any depth, it is 1.3. Elements nest.

**What it gives.** One child of the node around it, and no record in the entry it stands in. It is a child as a
shared `use` is, so these rules hold for both: an operand that is or holds one, and an `emit: false` on it or around it, are load errors, or the evaluation errors
`sharedOperand` and `sharedHidden` when a slot brings it; a `place` or `mirror` moves the one child, and two that draw it give `duplicateKey`
at its `id`; under an odd number of mirror planes the child is placed as a mirrored one is. An element with nothing to draw is a child all the same.

**Its entries.** They go by the effective bake profile of the instance, in which their identifiers count as declared, and
give baked children of the child. Parts, `mixedPartition` and `partMaterial` are judged for each element by itself, and so are the
names a `targetView` may have and the properties that name one IFC property.

**What it stores.** Its class, its placement, its properties, its attributes under `occurrence` in `ifcxparam::ifc`, and the edge `material` to
the node of its material; a material at its default URI gives no edge and a warning. It pins no definition and stores no input
and no derived record: the record of the instance covers it ([Derived record](hashes-records.md#derived-record)).

```json
{ "op": "element", "id": "flight", "class": "IfcStairFlight", "material": "= concrete",
  "at": { "origin": "= [0 m, 0 m, landing]" }, "ifc": { "NumberOfRisers": "= risers" },
  "representations": [{ "identifier": "Body", "ops": [
    { "op": "extrude", "id": "waist", "depth": "= width", "material": "= concrete",
      "profile": { "op": "polygon", "points": "= [[0 m, 0 m], [run, 0 m], [run, rise]]" } }] }] }
```

### Curves

From 1.1 a `FootPrint` or `Annotation` entry requires `targetView` equal to `PLAN_VIEW`,
`ELEVATION_VIEW` or `SECTION_VIEW`. Both identifiers are load errors in 1.0. Each entry draws in
its own view plane. It accepts only the three curves below and `group`, `switch`, `repeat`,
`place` and `mirror` over them. A curve anywhere else is a load error, including a void or
a boolean operand. No curve takes a material or part. On any op here `at` takes only an
optional `origin` of two lengths, zero by default. A mirror plane names x or y.

The required `class` is `cut` or `projection`. The required `style` matches
`[A-Za-z][A-Za-z0-9_-]{0,63}`. Both are structural strings. A point is a list of two lengths.
Evaluate expressions in member name order. Compare line ends and polyline vertices after
placement and rounding to six decimal places as for the baked points. Keep the unrounded
local points in the records. The closing copy of a closed polyline is added after this check.

| Op | Required expressions | Rule |
|---|---|---|
| `line` | `from` and `to`, points | Equal ends fail `curvePoints` at `to`. |
| `polyline` | `points`, a list of points | Optional boolean literal `closed` defaults to false. Require at least two points, three if closed. Too few or any equal pair fails `curvePoints` at `points`. Do not supply a closing copy. |
| `arc` | `center`, a point, `radius`, a length, and angles `start` and `end` | A radius at or below zero fails `nonPositiveSize` at `radius`. Then s = end − start in radians must satisfy 0 < s ≤ 2π + ε or fail `arcSweep` at `end`. |

Each curve is one run of a linear nonperiodic `usd::usdgeom::basiscurves` value. Write
`type: "linear"`, `wrap: "nonperiodic"`, the concatenated `points` and `curveVertexCounts`,
one length per run. The writer extends the points-only descriptor of usd@v1 with these
three members so disjoint runs stay separate. A reader of only `points` would draw a
spurious segment from the last point of one jamb to the first point of the other.
How to carry these fields with an imported usd@v1 descriptor remains open upstream.
Use the inline descriptor for these layers. See [Partition](hashes-records.md#material-partition).

Take line ends and polyline points in order. Append the first point once if closed. For an
arc use ε = 10⁻¹² radians for both the sweep limit and segment count. This absorbs rounding
when subtracting angles converted separately from degrees. Take
n = 8 × max(1, ceil((s − ε) / (π / 2))) segments. At j = 0 through n use start + (s × j) / n,
using end itself at n, or start there when |s − 2π| ≤ ε. Reduce each angle by the floating
remainder modulo 2π, adding 2π if negative. At angle t add radius × (cos t, sin t) to
the center, with the pinned functions. Reverse an arc's sample order for an odd number
of reflections so the sweep stays positive. Append zero as z, apply frames innermost
first and round once as for meshes. [Curve budgets](limits.md#curve-budgets) apply.

### Later releases

The following rows name members only (Annex C item 37).

| Op | Release | Members |
|---|---|---|
| `sweep` | 1.2 | `profile`, `path` |
| `sweepLayers` | 1.2 | `layers`, `path`, `height`, `offset` |
| `polyline3` | 1.2 | `path`, `style` |

## Geometry calls

Each geometry call ends in one of these outcomes. "Pending" and "not evaluable" are
[instance statuses](../docs/spec-sketch.md#instance-status), not errors.

| Call | Success | Empty result | Failure |
|---|---|---|---|
| any op whose `when` is false | | yes | |
| a profile, `block`, `extrude`, `revolve` | a mesh by the [mesh rules](#meshes) | no | a condition in its Fails column (step 6); a point coordinate, outline points included, that is not finite ([Numbers](#numbers)); a polygon whose doubled signed area or extent overflows ([O7](#decisions), an evaluation error); baked output over its limit ([Limits](limits.md#the-table), an evaluation error); a watchdog: pending |
| `difference`, `union` | the kernel's mesh, then, in a `union`, its supplied mesh operands, those of nested unions included ([Assembly](#assembly)) | when the kernel returns no triangles, without a rejection or a budget trip, and a `union` has no supplied mesh operand: the call succeeds with none | the kernel rejects the boolean, a work-budget trip aside: an evaluation error at step 7; the kernel's work budget trips: pending ([ADR 0017](../docs/adr/0017-resource-limits.md)); a supplied mesh in a `difference` operand: a load error at step 3, or an evaluation error at step 7 when a `use` brings it |
| `mesh` | the supplied mesh, placed | no | a malformed digest (step 6); a placed point coordinate that is not finite ([Numbers](#numbers)); an unresolved mesh, or a digest chosen by value that is not on the pin list: `meshUnresolved` at step 6, not evaluable |
| `group`, `switch`, `repeat`, `place`, `mirror` | the results of what they expand | when nothing is expanded | the Fails column, or a failure of what they expand |
| `use` | the nested geometry, or a generated child | when the nested definition yields none | a nested evaluation error is one of the top-level instance; a nested budget trip leaves it pending |
| an op whose `at` is not a valid frame, or a profile op whose `at` leaves the profile plane | | | an evaluation error ([Frames](transforms-identity.md#frames)) |

An empty result is not an error: a representation with no triangles is not stored
([What is stored](../docs/spec-sketch.md#ifcx-carrier)). A `difference` whose first operand is
empty is empty; an empty operand after the first changes nothing. A `union` of empty operands is
empty. [O6](#decisions) confirms these rules. A boolean that is empty by its operands emits no
record (Annex C item 126).

The kernel is called once for each boolean of the record set, an inner one before the boolean that
holds it, with its operands in `of` order: placed, not rounded ([Numbers](#numbers)), without the empty
ones and without the supplied meshes. No call is made where these rules give the result (Annex C item 132): for a `difference` whose first operand is empty, which stays empty, and for any
other boolean with at most one operand left. The one left is the result. It is what that operand gives
when it is drawn in the boolean's place, with the boolean's material: the same points, rounded once
and counted once. So the kernel gets at least two operands, and a `difference` whose only cutter is
switched off bakes without a kernel.

An operand of a `difference` that cuts through another should run past both of its faces, by 1 mm for
example. Faces that coincide leave the result to the kernel's rounding: a skin of no thickness may
stay, or the kernel may reject the call.

What the kernel returns is not trusted. A mesh with an index outside its points, or with a point that
is not finite, is a rejection. Otherwise it is counted ([Counting a mesh](limits.md#counting-a-mesh))
before it is used.

A boolean known to be degraded is never a success
([ADR 0004](../docs/adr/0004-numeric-determinism.md#decision-outcome)). When the kernel's work budget
trips, nothing is baked, the stored geometry stays
([stale](../docs/spec-sketch.md#instance-status) where its stamps no longer match) and the instance
is evaluated again later. Any other known degradation, for example a plain merge of the operands in
place of their union, and an empty result caused by a kernel failure are rejections. An
informational note a kernel records on a result it keeps is not a failure. When a trip comes
before an evaluation error in the canonical order, the instance is pending: a tool stops at the
trip ([E3](evaluation.md#decisions)).

Any evaluation error fails the top-level instance, and [step 9](../docs/spec-sketch.md#steps) writes
none of its outputs.

### Geometry errors

The Fails columns above and the frame errors of [Frames](transforms-identity.md#frames).

## Tessellation

The segment-count rule. Counts depend on nothing but the op and its angle, never on size.

* **Circles.** Every ring of a `circle` or `circleHollow`, inner rings included, has 32 points.
  Point k, for k = 0 to 31, is at angle φk = ((2 × π) × k) / 32.
* **Revolve sweeps.** A `revolve` of angle a has m = 8 × ceil(a / (π / 2)) sweep segments, the
  quotient in binary64: 8 up to 90 deg, 16 up to 180 deg, 24 up to 270 deg and 32 up to 360 deg.
  Since `90 deg` lowers to π / 2 exactly, a 90 deg revolve has 8. Ring j, for j = 0 to m, is at
  sweep angle tj = (a × j) / m.
* **Straight edges** are never subdivided.

A circle and a full `revolve` both have 32 sides, so round parts of one radius fit. Around the same axis,
from the same direction, their corners are the same numbers. Started a quarter turn on or seen from the
other end, they differ by about 1e-15 m at the size of a building part, which the baked mesh almost
always rounds away. A `revolve` of 90 or 180 deg has the circle's corners over its part of the turn, one
of 270 deg has them within about 1e-15 m in the same way, and one of another angle in general has not.
The mesh lies inside the true surface: the corners at the radius r, the middle of a side at 0.995 r. Two
parts whose corners do not meet, such as a circle turned by half a side, leave gaps of up to 0.005 r
where they should touch, so a definition lets them overlap by more than that.

## Meshes

A baked mesh is `usd::usdgeom::mesh` with `points`, a list of `[x, y, z]` in metres in the object
frame, and `faceVertexIndices`, three point indices per triangle. These rules fix both lists for
every record except a boolean that needs a kernel call ([Geometry calls](#geometry-calls)).

### Numbers

Each point is computed in the op's local frame, taken to object coordinates through every enclosing
frame ([Frames](transforms-identity.md#frames)), and only then rounded, once: `round(v × 10^6) /
10^6`, each operation in binary64, `round` giving the nearest integer with halves towards +∞, and
`-0` written as `0`. A coordinate that is not finite, before or after `× 10^6`, is the evaluation
error `nonFinite` of the [registry](error-codes.md#expressions),
and so is an outline point that is not finite. Record values, ports included, are not rounded: the
basin's waste port sits at z `-0.45999999999999996`, its tail mesh ends at `-0.46`.

Decided 2026-12-22 (maintainer, Annex C item 132): the points of a boolean's operand are
placed and not rounded, the kernel's result of an inner boolean goes to the outer one as it is, and
the result of the outermost one is rounded once, when it joins the baked mesh. A point of an operand
that is not finite is `nonFinite` at the operand's op. One of the result that is not finite after
`× 10^6` is `nonFinite` at the outermost boolean's op. Where a boolean's result is the one operand left,
that op is the operand's, or the inner boolean's whose kernel result it is.

### Outlines

Each profile gives one or two outlines in the profile plane, as lists of points (u, v), with
(ou, ov) its `origin` and each sum taken left to right:

| Profile | Outline |
|---|---|
| `rectangle` | (ou, ov), (ou + x, ov), (ou + x, ov + y), (ou, ov + y) |
| `rectangleHollow` | outer: as `rectangle`; inner: (ou + w, ov + w), (ou + x − w, ov + w), (ou + x − w, ov + y − w), (ou + w, ov + y − w), w the `wall` |
| `circle` | point k: (ou + r × cos φk, ov + r × sin φk), r the `radius`; centre (ou, ov) |
| `circleHollow` | outer ring: as `circle`; inner ring: the same with r − w, computed once |
| `polygon` | the points, without a last point equal to the first, counter-clockwise (below) |

**Polygon orientation.** With n points, the doubled signed area is
A = Σ (ui × vi+1 − ui+1 × vi) for i = 0 to n − 1, indices mod n, accumulated from 0 left to right.
A > 0 keeps the order; A < 0 takes the points as p0, pn−1, …, p1; A = 0 is an evaluation error;
an A that is not finite is an evaluation error too ([O7](#decisions)). So is an outline whose
extent e, the larger of its width umax − umin and height vmax − vmin, gives a 2 × (e × e) that is
not finite (O7, ruled 2026-12-11).

**Self-intersection** ([O3](#decisions), ruled 2026-12-11). The outline intersects itself when two
of its edges touch. Edge k runs from point k to point k + 1 (indices mod n) of the outline as
Polygon orientation leaves it, counter-clockwise, and every pair of edges i < j is tested, with
orient as in [Cap triangulation](#cap-triangulation) and each sum and product in binary64:

* Edges whose bounding boxes do not meet, ends included on both axes, do not touch.
* Two edges that share an end v, (p, v) and (v, s), with (p, v) the edge before v, touch when
  they fold back: orient(p, v, s) = 0 and (pu − vu) × (su − vu) + (pv − vv) × (sv − vv) > 0.
  These are the pairs j = i + 1, and i = 0 with j = n − 1, where v is point 0. For n = 3 every
  pair shares an end.
* Any other two edges, (p, q) the edge i and (r, s) the edge j, touch when, with
  d1 = orient(r, s, p), d2 = orient(r, s, q), d3 = orient(p, q, r) and d4 = orient(p, q, s),
  d1 and d2 are non-zero with opposite signs and so are d3 and d4, or a di is 0 and its point
  (p, q, r or s) lies in the other edge's bounding box, ends included.

So a crossing, a point on another edge, and two edges that overlap along a line all intersect;
two neighbours on one line that run on do not. A tool may skip pairs whose bounding boxes do not
meet, so the test costs less than n² pairs on most outlines; the work is charged to the
kernel-steps watchdog ([Limits](limits.md#watchdogs-and-per-file-limits)), as ear clipping is.

#### Placed outlines

A profile op's own `at` F (Annex C item 54) places every outline above, and a `circle`'s centre,
before anything else does: (u, v) becomes the first two coordinates of the point (u, v, 0) taken
through F by the rule of [Frames](transforms-identity.md#frames). The third is 0, since F keeps the
profile plane ([Profile frames](transforms-identity.md#profile-frames)). When F turns the profile
over (the z of its `axis` is below 0), each placed outline, a ring or an inner one included, is then
taken as p0, pn−1, …, p1, which keeps it counter-clockwise. The outline of a profile without its
own `at` is its placed outline.

Which points each rule reads:

* **The outline as given, before F**: every condition of the [Profiles](#profiles) table, with the
  orientation, area, extent, self-intersection and ear tests of a `polygon`. They depend on the profile
  op's members alone and are not repeated on the placed outline. So are the ears of every
  [cap](#cap-triangulation), with or without F.
* **The placed outline**: the test that each point is finite (`nonFinite` at `profile`, a `circle`'s
  centre included), a `revolve`'s test of the profile against its axis, the tests of a placed
  [cap](#cap-triangulation) (its extent, that the outline does not touch itself and that its area is
  positive), and the points of the [solids](#solids-1). So a frame can take an
  outline across the axis of a `revolve`, or bring one back from x < 0.

No test of a placed outline has a tolerance, so rounding can fail an outline that is valid as
given: one that a frame turns until it touches the axis can have an x just below 0
(`revolveProfile`), or just above it, where it is no point [on the axis](#solids-1), and one whose parts meet in binary64 once placed has no valid cap
(`capTriangulation`). Moving any outline far enough does that, and a turn can do it to one with a
point that nearly touches another edge. Points on one line that a turn rounds off it fail nothing,
since the ears are found before F. A frame that rounds nothing gives no outline that is valid as
given `capTriangulation`, unless the area of the whole outline is within the rounding of its orients.

A flip is written with an exact −1, as `axis` [0, 0, −1]: the plane test of
[Profile frames](transforms-identity.md#profile-frames) is exact, so a half turn computed from an
angle, `axis` [0, sin t, cos t] with t = 180 deg, is `profileFrame`.

#### Cap triangulation

A cap of a polygonal outline without a hole (`rectangle`, `polygon`, `block`) is triangulated by
ear clipping on the outline before its profile's own `at` F, if any, places it (ruled 2026-12-18),
so no rounding in F moves an ear. The ears are found once, on that outline in its given order,
also when F turns the profile over, so an outline that has ears as given has them under every F.
With orient(a, b, c) = (bu − au) × (cv − av) − (bv − av) × (cu − au) and the list R of remaining
point indices, initially 0 to n − 1:

1. For s = 1, 2, …, |R|, with a, b, c the entries s − 1, s and s + 1 of R (positions mod |R|):
   b is an ear when orient(a, b, c) > 0 and no other remaining point q has orient(a, b, q) ≥ 0,
   orient(b, c, q) ≥ 0 and orient(c, a, q) ≥ 0. The first ear found gives the triangle (a, b, c)
   and is removed from R.
2. Repeat while R holds three or more indices. Every orient is computed in binary64, as written.
   A pass that finds no ear is an evaluation error, for a `polygon` only after a second search: start
   over once from step 1 with all n points in R and exact orients, those of the binary64 coordinates
   without rounding (Annex C item 180).
   For a rectangle in an `extrude` or a partial `revolve`, report `capTriangulation` at
   `profile` in step 6 after the other O7 tests. For a `block`, check the cap after all
   three interval checks and report the same code at the op. Before these ears, a `rectangle`'s or
   `block`'s width umax − umin and height vmax − vmin must be finite in binary64, or an orient
   would be ∞ × 0: if not, report `nonFinite` at the same path ([O7](#decisions); vectors
   `block-infinite-width` and `block-infinite-extent`). A full turn has no cap. A `polygon` still
   checks its ears as a profile condition and reports `polygon` at `points`.
3. The triangles, in the order found, are the list T. When F turns the profile over, point k as
   given is point (n − k) mod n of the [placed outline](#placed-outlines), so each triangle
   (a, b, c) is written ((n − a) mod n, (n − c) mod n, (n − b) mod n), in the same order of
   triangles. Swapping the last two corners keeps it counter-clockwise in the placed outline, and
   the faces point outward.
4. For a `rectangle` or `polygon` with its own `at`, in an `extrude` or a partial `revolve`, these
   are tested in order, all at `profile`:
   * The extent e of the placed outline, the larger of its width and height, gives a finite
     2 × (e × e), the bound of [O7](#decisions), or it is `nonFinite`. The sides of a placed
     `rectangle` need not be parallel to the axes.
   * Step 2 finds its ears, or it is `capTriangulation`. Only a `rectangle` can fail
     this: a `polygon` without an ear has failed at `points`.
   * The placed outline does not touch itself by the [self-intersection](#outlines) test, or it is
     `capTriangulation`. The test reads the placed points in the order of the outline as given,
     also when F turns the profile over, so before they are reversed. An exact mirror then negates
     every orient exactly and an exact quarter turn keeps it, so neither can change the verdict;
     the reversed order would round other products. This finds an outline that rounding collapses,
     wholly or in part.
   * The sum of orient(a, b, c) over the triangles of T, with the placed points, accumulated from 0
     in T's order, is above 0, or it is `capTriangulation`. It is twice the area of the placed
     outline.

   With these the mesh is closed, and its caps cover the placed outline facing outward as a signed
   sum: the orients of T add up to twice its area. Placed triangles, one or several, may still lose
   their area or turn over, each when its height is below the rounding of the placed coordinates, as
   with points that rounding alone takes off a slanted line. They are kept, as a triangle that
   rounding a baked point turns over is ([O6](#decisions)); failing them would fail such an outline
   at many angles.

The second search is for an outline with a point on the line of the edge (c, a), or a rounding away
from it: such an orient can come out just below 0, and the ear clipped there cuts the outline through
that point, so that a later pass finds none. With exact orients an outline that is counter-clockwise
and does not touch itself always has an ear, points on one line included. So a `polygon` that passes
the tests of [Outlines](#outlines) fails here only when rounding has decided one of these tests: its
exact area has the other sign, or two of its edges do touch. An outline whose first search ends is
never searched again. A `rectangle` or `block` has no ear only when a side is lost in binary64, and
no second search. A tool needs only the sign of the exact orient, which integers or a
floating-point expansion give, and may take the binary64 orient where its error bound proves the sign.

A full-turn `revolve` (a = 2π) builds no caps, so it clips no cap, and a `rectangle` profile whose
cap would have no ear revolves. Its profile's own conditions still apply, a `polygon`'s ear
clipping among them, as do the `revolve`'s other conditions in [O7](#decisions)'s order (ruled
2026-12-11, Annex C item 99; vector `revolve-full-turn-no-cap`). A `polygon` keeps its ear clipping in
a full turn because no other test can refuse an outline whose area has the wrong sign by rounding,
which would be baked inside out. It finds most of them: one whose first search ends is accepted.

Steps 1 and 2 give a strictly convex outline the fan (0, 1, 2), (0, 2, 3), …. The cap's triangle
list is T.

### Solids

Indices below refer to the points in the order listed; n is the outline's point count and
k1 = (k + 1) mod n.

**`block` and `extrude`.** Two levels of the outline: for `extrude` at local z = 0 and z = `depth`,
for `block` the corners (x0, y0), (x1, y0), (x1, y1), (x0, y1) at z0 and z1.

* One polygonal outline: points: the outline at the first level (0 to n − 1), then at the second
  (n to 2n − 1). Triangles: for each (a, b, c) of T, (a, c, b); then for each, (n + a, n + b, n + c);
  then for k = 0 to n − 1, (k, k1, n + k1) and (k, n + k1, n + k).
* `circle`: points: the ring at both levels, then the centre at the first level (c0 = 2n) and at the
  second (c1 = 2n + 1). Triangles: for k = 0 to n − 1, (k, k1, n + k1), (k, n + k1, n + k),
  (c0, k1, k), (c1, n + k, n + k1).
* Hollow: points: outer at both levels, then inner at both levels; O(j, k) = j × n + k and
  I(j, k) = 2n + j × n + k for level j. Triangles: for k = 0 to n − 1, the outer side
  (O(0,k), O(0,k1), O(1,k1)), (O(0,k), O(1,k1), O(1,k)); the inner side (I(0,k), I(1,k1), I(0,k1)),
  (I(0,k), I(1,k), I(1,k1)); the first cap (O(0,k), I(0,k1), O(0,k1)), (O(0,k), I(0,k), I(0,k1)); and
  the second cap (O(1,k), O(1,k1), I(1,k1)), (O(1,k), I(1,k1), I(1,k)).

**`revolve`.** Each outline is swept: ring j, for j = 0 to m, is the outline turned to tj, each
point at (u × cos tj, v, −(u × sin tj)). With r rings, r = m + 1, or r = m for a full turn (a = 2π),
where ring m is ring 0 and every index j below is taken mod r.

A point of a placed outline is on the axis when its u is 0 in binary64, −0 included. No tolerance
applies, as for every other test of a placed outline. The turn does not move such a point, so it is
one point of the mesh, a pole, and not one in every ring (Annex C item 179).

* Points: the outer surface, then the inner one (hollow only), then, for a `circle` that does not
  make a full turn, the centre turned to t0 (cs) and to tm (ce). A surface has ring 0 with all n
  points of its outline, then rings 1 to r − 1, each without the points on the axis. Within a ring
  the points keep the order of the outline.
* Indices: let a surface start at point b, let n′ of its outline's points be off the axis, and k′ of
  those come before point k. The index of point k, k mod n, in ring j is b + k when j = 0 or point k
  is on the axis, and b + n + (j − 1) × n′ + k′ otherwise. O(j, k) is that index on the outer surface,
  where b = 0, and I(j, k) that on the inner one. For an outline that does not touch the axis,
  O(j, k) = j × n + k.
* Triangles: for j = 0 to m − 1 and, within it, k = 0 to n − 1: (O(j,k), O(j+1,k), O(j+1,k+1)) and
  (O(j,k), O(j+1,k+1), O(j,k+1)), then, when hollow, (I(j,k), I(j+1,k+1), I(j+1,k)) and
  (I(j,k), I(j,k+1), I(j+1,k+1)). One of these with the same point at two corners is left out. So an
  edge of the outline with one end on the axis gives one triangle a segment, and an edge that lies
  on the axis none. Then the caps, none for a full turn, which therefore clips no
  cap ([Cap triangulation](#cap-triangulation)):
  * hollow, for k = 0 to n − 1: (O(0,k), O(0,k+1), I(0,k+1)), (O(0,k), I(0,k+1), I(0,k)),
    (O(m,k), I(m,k+1), O(m,k+1)), (O(m,k), I(m,k), I(m,k+1));
  * `circle`, for k = 0 to n − 1: (cs, O(0,k), O(0,k+1)), (ce, O(m,k+1), O(m,k));
  * polygonal: for each (a, b, c) of T, (O(0,a), O(0,b), O(0,c)); then for each,
    (O(m,a), O(m,c), O(m,b)).

  A cap triangle with all three corners on the axis is left out of both caps. Only the profile's own
  frame can bring one about, when it rounds a point of the outline onto the axis.

The mesh is closed by its indices: each edge belongs to two triangles, in opposite directions. Only a
profile's own frame can round points of the outline so that an edge on the axis belongs to four. The
two caps of a partial turn share an edge that lies on the axis. In a full turn a point between two others
on the axis is in no triangle. It stays in the list of points; an author avoids it by leaving it out of the
outline. An outline that only touches the axis
in a point gives a mesh whose parts meet in the pole alone.

**`mesh`.** The supplied mesh's points, each placed and rounded as above; its triangles keep their
order and index order ([Supplied meshes](../docs/spec-sketch.md#supplied-meshes)).

### Assembly

A representation, or one part of it, concatenates its solids in op order: representation entries
in list order (when two layers give an entry with one identifier and view, the last layer's entry wins whole, Annex C item 25), the ops of each in list order, a `group` or taken `switch` case in place, `repeat`
iterations by index, and a non-shared `use`'s geometry at the `use`. Each solid's points are
appended and its indices offset by the points before them, with no union and no shared points. The
basin `Body` is the block's 8 points then the tail's 66: 74 points and 140 triangles.

A `difference` or `union` contributes its result at its position, already in the object frame,
so no frame of its record moves it ([H2](hashes-records.md#decisions)). The points and triangles a
kernel makes are kernel-specific, and they decide no conformance pass (Annex C item 57). In a `union`,
a supplied mesh operand skips the boolean: its triangles follow the result of the other operands, in
`of` order. That holds at any depth
of nested unions, the `union` an operand stands for included: every supplied mesh below a `union`
skips the kernel, and their triangles follow in the order of the records (Annex C
item 124). They follow the result of the outermost boolean, not that of the inner one that names
them, each mesh placed and rounded once (Annex C item 134).

Solids of one representation may overlap, as a pipe that ends inside a vessel does. Each keeps its own
closed mesh and nothing is cut. The volume or area a tool computes from such a mesh counts the overlap
more than once, so it is no quantity of the object; a definition states one in a property.

For every valid record but a boolean's, these rules give a closed mesh with each triangle
counter-clockwise seen from outside, before rounding. In exact arithmetic none of them has zero
area. Rounding can collapse a triangle to zero area or turn a nearly degenerate one over, and such a
triangle is kept. It happens in three places:

* in the baked coordinates, where two bounds of a `block` or two points of an outline round to the
  same micrometre, and so do the rings of a `revolve` around a point less than that from its axis;
* in binary64, where a size is lost beside a large `origin`, such as the radius of a `circle` at
  1e17 m, and in the cap of an outline its own frame has placed ([Cap
  triangulation](#cap-triangulation));
* in what these rules do not make: a supplied mesh keeps the triangles and the winding it was
  published with, and a kernel's result is the kernel's own.

### Status of the meshes

The rules make each mesh a function of its records, unless a kernel call makes a part of it. Coordinates that use `sin`
or `cos` take the pinned functions ([top of this file](#op-catalogue)). The meshes of a representation without a
boolean are conformance values, as records are ([O4](#decisions)); this amends
[ADR 0013](../docs/adr/0013-conformance-and-second-implementation.md), which says mesh comparison
decides no pass. So are those of a representation whose booleans need no kernel call
([Geometry calls](#geometry-calls); Annex C item 132). A mesh with
the result of a kernel call in it stays kernel-specific.

The examples: every mesh in [catalog-products.ifcx](../docs/examples/catalog-products.ifcx), of the
basins and of the elbow, is the one these rules give. A test of the crate bakes each stored product
again and compares it point by point. The example tools use V8's trig (see the end of this paragraph);
`tools/vectors.mjs` checks the elbow at every allowed angle, the basin bowl and the basin's tail, with
V8's trig, against these rules. The
window and wall meshes in [casement-in-wall.ifcx](../docs/examples/casement-in-wall.ifcx) are
assembled from boxes and do not follow them, but the handle `Body` there (three blocks) does in
point and triangle order, which `tools/vectors.mjs` checks. The example tools use V8's `sin` and `cos`,
not the pinned functions, so a mesh they make may differ from these rules in coordinates and, where a
cap's ear clipping reads those coordinates, in triangle order. The stored meshes of the catalog file
do not differ.

## Vectors

[vectors/meshes.json](vectors/meshes.json) holds the rounding rule, sweep
segment counts, `block`, `extrude` and `revolve` meshes of every profile kind, among them profiles with their own
frames, turned and turned over, I, T and HEA 200 sections at angles where the placed points have no ear, a polygon turned over that has ears only in its given order, one turned over exactly whose points nearly touch its edges, a `cutOut` envelope in no frame and in a turned one (`envelope` names its kind, and its one frame is the envelope's `at`), meshes reflected through one plane, through two and through a plane between turned frames, and the failing cases with
their reason, profile frames that leave the plane, a section whose web a frame collapses, `revolve` outlines with an edge or a point on the axis, near it and on it as a whole, `revolve` profiles reaching x < 0, polygons whose edges touch, polygons over the extent bound and blocks whose width is not finite among them. A `cutOut` case alone does not show that an implementation knows envelopes, since its op has the same mesh as a solid; the `cutOut` example of [vectors/records.json](vectors/records.json) does. Where a case trips more than one
condition, its reason follows the reference tool's order ([O7](#decisions)) for an `extrude` or
`revolve` with its profile, and the [canonical order](evaluation.md#canonical-order) for `block` (a
mesh coordinate that is not finite is reported at its op, in step 7, [E1](evaluation.md#decisions)). Meshes that need `sin` or
`cos` take the pinned ones from `tools/trig.mjs`, a JavaScript port checked bit for bit against the
reference library's vectors. `tools/vectors.mjs` also checks that every profile,
extruded and revolved, in no frame of its own, a turned one and one turned over, gives a closed mesh with positive volume. Numbers whose binary64 value
matters are strings in shortest round-trip form. `spec/tools/vectors.mjs` regenerates and checks
them; [README.md](README.md#checks) says how.

## Decisions

The maintainer decided each item on 2026-12-07. Each is also an
[Annex C](../docs/spec-sketch.md#annex-c-open-items) item (O1 is item 93, O2 item 94, through O7,
item 99).

* **O1.** An `extrude` or `revolve` whose profile's `when` is false gives an empty result, like any
  op whose `when` is false. Ruled 2026-12-11: the op's own conditions still hold, so a `revolve`'s
  `angle` outside (0, 360 deg] is `revolveAngle` even then, as an `extrude`'s `depth` is
  `nonPositiveSize`; only the profile and its two tests against the axis are skipped, x < 0 and all of
  it on the axis
  ([resolution.json](vectors/resolution.json), `revolve-angle-false-profile-when`).
* **O2.** An `of` names only ops of the same representation entry in the same scope as the
  boolean; an op in another entry, an op inside a `repeat` body or a `switch` case named from
  outside it, a profile, and an empty `of` are load errors. An op an `of` names is consumed and not
  drawn on its own (Annex C item 4).
* **O3.** A self-intersecting polygon is an evaluation error, found by a test of every pair of
  outline edges, whose cost `limitPoints` bounds. Which contacts count as an intersection, and
  where the test falls in O7's order, are fixed with its vectors in M0.5. Ruled 2026-12-11: any
  contact counts, as [Self-intersection](#outlines) gives it, and the test comes after the
  zero-area test and before ear clipping; its vectors are in [meshes.json](vectors/meshes.json).
  A stricter rule can be relaxed later without failing a document that passes it.
* **O4.** Meshes made under these rules, for representations without a boolean, are conformance
  values, as the record vectors are. This amends
  [ADR 0013](../docs/adr/0013-conformance-and-second-implementation.md). A boolean that needs no
  kernel call does not change that (Annex C item 132).
* **O5.** A profile op outside a `profile` member (in a representation entry's `ops`, a `group`, a
  `switch` case or a `repeat` body) is a load error.
* **O6.** The rules M0 added are confirmed as written: the polygon errors (fewer than 3 points, two
  points equal, zero signed area, no ear), dropping a last point equal to the first, the
  empty-operand rules of `difference` and `union`, O7's scoping, a composed frame and its stored
  placement ([Composed frames](transforms-identity.md#frames): no renormalisation, ŷ carried, the
  row layout, unrounded, `-0` written as `0`), and keeping triangles that rounding collapses or
  turns over.
* **O7.** An `extrude` or `revolve` with its profile that trips more than one condition reports
  the first in the reference tool's order (other ops follow the
  [canonical order](evaluation.md#canonical-order)): an `extrude`'s `depth`, then its profile (the
  profile's Fails column, with a polygon's points checked as finite and its area for overflow
  after the count and equality tests and before the zero-area test, then the self-intersection
  test (ruled 2026-12-11), then outline points, then ear clipping; its own `at` before all of these,
  and the placed outline's points after them; the tests of a placed cap,
  [Cap triangulation](#cap-triangulation) step 4, follow the other tests of the solid), and a `revolve`'s profile, then `angle`, then the profile against the axis, x < 0 or all of it on the axis (ruled 2026-12-11: these three follow every member of the `revolve`, so an unset `material` comes first); rounding comes last. An
  orientation or signed area that overflows while every point is finite is an evaluation error.
  Ruled 2026-12-11: the orientation case is caught by one test that does not depend on the order
  a tool takes pairs or corners in, `nonFinite` at `points`, right after the area overflow test
  and before the zero-area test: with w = umax − umin and h = vmax − vmin, each in binary64, and
  e the larger, 2 × (e × e) must be finite. Proof that no orient or fold product then overflows:
  binary64 rounding is monotonic, so each difference of two outline coordinates has magnitude at
  most e, each product of two of them at most e × e (rounded), and a sum or difference of two
  such products at most 2 × (e × e), which is finite and is rounded to at most that. The bound
  is e ≤ 9.480751908109176e153 m; [meshes.json](vectors/meshes.json) holds a polygon at it, one
  just over it, and a triangle whose area is finite but whose orient at its first corner is
  inf − inf. A stricter rule can be relaxed later without failing a document that passes it.
  A `rectangle` or `block` cap has sides parallel to the axes, so one product of each orient has a
  factor 0 and no orient is NaN once its width and height are finite; it needs that test only
  ([Cap triangulation](#cap-triangulation)).
  Ruled 2026-12-11: a full-turn `revolve` builds no caps, so it clips no cap
  ([Cap triangulation](#cap-triangulation)); the rest of this order still applies to it.
