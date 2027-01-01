---
status: proposal
date: 2027-01-01
decision-makers: Louis Trümpler
---

# Paths, sweeps, layer sets and wall joins

**Release:** v1.2. Partly decided: the maintainer decided the side of the layers, how walls meet, air layers and the IFC4 export on
1 January 2027 ([Decisions](#decisions) 1, 2, 6 and 8). The rest is a proposal. Nothing here is normative until the M3 slices put it in `spec/`.

## Context and Problem Statement

M3 adds paths, sweeps, lists built by rule, layer and profile sets, and the `level` and `joins`
contexts ([implementation plan](../implementation.md#milestones)). [Annex C](../spec-sketch.md#annex-c-open-items)
items 31 and 37 leave their meaning open. The results must be bit-identical on every target
([0004](0004-numeric-determinism.md)), and two walls that are evaluated apart must still meet.

The numbers below come from throwaway prototypes, not from the reference crate. A mesh counts as closed there when, after
rounding, every directed edge occurs once and its reverse once. That test does not see a mesh that crosses itself.

## Considered Options

For the meeting of two walls:

* End planes: the join moves the end of the sweep onto a plane
* `clips`: planes cut material off a finished solid ([0015](0015-materials-and-layer-sets.md))
* A boolean between the two walls

For sweep corners:

* Mitre by formula, and refuse what would fold
* Round corners, or leave them to a kernel

## Decision Outcome

End planes, decided by the maintainer on 1 January 2027, and, proposed, mitres by formula. Both are fixed point by point, so neither needs the kernel.

### Path value

`{start, segments, closed?}`. `start` and each `end` are points in the object frame. A segment is
`{kind: "line", end}` or `{kind: "arc", through, end}`. An arc runs through three points, as
`IfcArcIndex` does, and its three points share one z.

* Evaluation errors: `pathSegment` (start and end of a segment less than 1e-6 m apart, so a full circle takes two arcs), `pathArcPlane`, `pathArcFlat`
  (`through` less than 1e-6 m off the chord), `pathOpen`.
* `closed: true` needs the last `end` equal to `start` bit for bit, else `pathOpen`. The ends are never snapped:
  in the prototype an end 1e-12 m off is an error, and the same points without `closed` give a seam with two caps.
* Segment count of an arc of angle θ: `m = 8 × max(1, ceil(θ / (π / 2) − 1e-3))`. Without the 1e-3, as in `revolve`,
  about half of all quarter arcs get 16 segments, because the computed angle lands just above π / 2. Without the `max`, a flat
  arc of up to 0.00157 rad gets none: at a radius of 1,000 m that is an arc of 1.5 m. Vectors on both sides of each bound.
* An arc needs `atan2` once and `sin` and `cos` per ring, all pinned.

### Path functions

| Function | Result | Rule |
|---|---|---|
| `length(path)` | length | sum of the segments, in order |
| `pointAt(path, d)` | point | |
| `tangentAt(path, d)` | vector, dimensionless | at a corner, the outgoing segment |
| `frameAt(path, d)` | frame | upright: z up, x along the horizontal part of the tangent, y to the left |
| `offsetPath(path, left, up)` | path | `left` is horizontal, `up` along z, on a slope too; each joint moves to the mitre of the two horizontal tangents, and `through` moves along its radius; `pathOffset` when a segment vanishes or turns round; the last end of a closed path is a copy of its start |
| `segments(path)` | list of paths | proposed addition: one path per segment |
| `pathOf(points, closed?)` | path | proposed addition: lines through a list of points |

On a closed path the distance 0 and the full length are both the start corner, with the first segment outgoing.
A distance within 1e-9 m of a corner or an end is that corner or end. Further outside is `pathRange`. Without the snap,
1,302 of 8,000 posts meant for a corner fell beside it by up to 1.4e-14 m and took the wrong
tangent, and 452 of 15,000 last stations lay past the end by up to 8.9e-16 m.

`segments` is needed because posts at equal steps along a whole path miss its corners. `pathOf` is
needed because 1.2 otherwise has no way to compute a path, which a stair handrail needs.

### Lists

* `get(value, "field")` as [Part 3](../spec-sketch.md#part-3-v12-and-v13-design-direction) has it. Field paths
  on a `layerSet` input, a lambda variable and a list element are allowed and typed at load.
* `range(n, max)` gives the integers 0 to n − 1. `map(list, x => body, max)` gives one value per element.
  `max` is an integer literal up to 10,000 (`limitListLength`). A list longer than its `max` is the evaluation error
  `listMax`, and a negative `n` is `rangeCount`.
* A list built this way has an element type and a `max`, not a fixed length. `len`, `at`, `sum` and
  `flatten` take it, and `at` also takes a point, with an index from 0 to 2. The `sum` of an empty one is the zero of its body type, known at load. The layered wall needs
  this when its core is the first layer.
* Maps nest. A lambda as the body of a lambda stays a load error.
* Cost at load: `max × N(body)` plus the cost of the list. A `polygon` whose points come from `map` is checked against
  `limitPoints` in evaluation.
* Declared `list`, `point`, `vector`, `frame` and `path` types are allowed for derived values. Lists of
  scalars as inputs come with 1.3 ([0024](0024-repeated-elements-and-assemblies.md)).

### `sweep`

`{profile, path, joins?}`, one solid. The profile lies across the path: local x points left of
travel. The section stands at a right angle to the path, so on a slope its up leans with the path. World z fixes the
left direction all along, so a profile never rolls.

* With unit tangent t and h = sqrt(tx² + ty²): s = (−ty / h, tx / h, 0) and w = t × s.
* A ring stands at the start, at each corner, at each arc division and at the end. At a corner with incoming
  tangent t0, outgoing t1, and s and w of t0, the point (u, v) is `V + u s + v w − t0 (u (s·t1) + v (w·t1)) / (1 + t0·t1)`.
  It uses +, −, ×, ÷ and square root only. Where an arc
  meets its neighbour the same formula holds, with the small angle `pathJoint` allows.
* Triangles: sides and caps in the order `revolve` uses. No cap on a closed path.
* Errors:

| Code | Condition | Why |
|---|---|---|
| `pathTurn` | `1 + t0·t1 <= 0.125`, a turn above about 151 deg | the mitre grows without bound |
| `pathJoint` | an arc meets its neighbour with tangents more than 1e-3 apart | no mitre is defined on an arc |
| `pathTwist` | with n = t0 + t1 and s′ = s0 − 2 n (s0·n) / (n·n), the length of s′ − s1 is over 1e-3 | a path that turns while it climbs; 11.4 deg of twist at slope 0.1 |
| `pathVertical` | the horizontal part of a unit tangent is under 1e-3 | left and up are not defined; use `extrude` |
| `sweepFold` | for two rings next to each other, with path points P, P′ and any outline point at R, R′: (R′ − R)·(P′ − P) ≤ 0, before rounding. R and R′ are taken after the ends moved, P and P′ before: they stay on the path | a short segment between two mitres, or an end moved back past the other one |

`sweepFold` is needed. With a 0.2 m profile and two turns of 45 deg the mesh folds when the middle
segment is under 0.0829 m. The folded mesh is still closed and its volume looks right, so no other
check finds it. A 4 m wall whose end plane lies 1 m behind its start is turned inside out; the test finds that
only because P stays on the path.

### `sweepLayers`

`{layers, path, height, offset, joins?}`. The path lies at one z (`pathLevel`). One solid per layer: a rectangle as thick as the layer and as high as
`height`, side by side across the path. The part of each solid is the layer's name.

* **Side** (decided). Layers are listed exterior first. The exterior is on the right of travel and layers stack to the left.
  `offset` is how far the path lies inside the exterior face. A path that runs counter-clockwise round a building
  has the exterior outside. This matches the 1.1 host frame (exterior at y = 0, interior at +y).
* Two layers share their face exactly: the largest gap after rounding is 0 in the prototype.
* (Decided.) A layer of function `cavity` takes up space, has no material and gives no solid. A layer of zero thickness is allowed
  for `membrane` only and gives no solid. Every other thickness is above zero (`layerThickness`).

### Layer and profile sets

* `layerSet`: `{layers: [{name, label?, material?, thickness, function}]}`, one or more. `material` may be left out only where no
  solid arises, as v1.0 refuses a part without one. A name becomes part of a baked child's name, so it follows the grammar of op ids (no `/`, no dot) and is unique
  within the set. It counts as a name for `limitName`, which reads no `name` of a value today; `label` holds free text. Functions: `core`, `finish`, `insulation`, `membrane`
  and `cavity`. An expression reads `name`, `thickness` and `function`, not `material`.
* `profileSet`: `{profiles: [{name, material, profile}]}`. Each `profile` is a profile op of literals.
  `sweep` and `extrude` take exactly one of `profile` and `profiles`; `profiles` gives one
  solid and one part per entry. `extrude` needs it because mullions stand upright.
* Both stay input types, as [0015](0015-materials-and-layer-sets.md) says.

### `polyline3` and `Axis`

`polyline3` `{path, style}` is allowed only in the representation `Axis`, which holds at most one. Its baked curve
uses the same arc divisions as a sweep.

### `level`

A bound level gives `z`: the height of the level in the object's own frame, resolved from the
placements as `viewCut` is. An absolute elevation is wrong here. The draft
[wall](../examples/wall.json) adds one to its own height. Its examples stand at elevation zero, where that does no harm. Placed on a
raised storey, the wall would count the elevation twice.

### `joins`

A `joins` context gives at most two records `{end: "start" | "end", plane: {point, normal}, mode}`, the one for `start` before the
one for `end`, since the list enters `sourceHash`. `sweep` and
`sweepLayers` take it. The ring at that end slides along the tangent there onto the plane. This trims or extends, and the
mesh stays closed. An end that is an arc is extended straight; trimmed further than its last division it is `sweepFold`.

**What is stored.** Under the `bind::` key of the context:
`{start?: {node: {ref}, at, mode}, end?: {…}}`. `at` is the neighbour's `"start"`, `"end"` or `"side"`. `mode` is `miter`,
`butt` or `through`. In an L, the neighbour names this end back: `miter` with `miter`,
`butt` with `through`. Anything else is the validation error `joinPair`. An end against a `"side"` is a T, always `butt`, and the
through wall stores nothing.

**Unbound.** An unbound `joins` reads as the empty list, so a wall on its own needs no test. This is an exception to
[0008](0008-context-through-declared-inputs.md), where reading an unbound context is an error. `isBound(joins)` still
tells.

**`interface.run`.** Each wall publishes `{path, right, left}`. `right` and `left` are signed positions of its faces across the
path, left positive, with right < left. A layered wall has `right = −offset` and `left = thickness − offset`.

**Cycles.** Two walls that name each other form a cycle of `bind::` keys, which Part 2 makes a validation error. The
exception: a `joins` binding depends on the neighbour's `run`, not on the neighbour. `run` may not read `joins`, directly, through a
derived value or by `isBound(joins)` (a load error), and is a node of its own in the cycle test, with the contexts it does read.
A cycle through those is still an error.

**The plane.** Seen in plan. For each of two walls A and B: p the end point of its path, a or b the unit horizontal tangent there pointing out of the wall, and
its two face lines as seen when walking out.

1. `miter`. P is where A's left face line meets B's right one, Q where A's right meets B's left. The plane passes
   through P and Q.
2. `miter`, if that plane is not usable: the faces are near parallel (`|a × b| < 0.02`), P and Q are within 1e-6 m,
   or `|n·a|` or `|n·b|` is under 0.25. Then the normal is a − b made unit, through the middle of the two path ends.
   If `|n·a|` or `|n·b|` is under 0.25 here too, or a − b is shorter than 0.02: `joinPlane`.
3. `butt`. The neighbour's face that this wall reaches first: its right face when a points to the neighbour's left, else its left face.
4. `through`. The other face of the neighbour.

For `butt` and `through` the face is a straight line beside one segment of the neighbour: its first or last segment for `at` `"start"` or
`"end"`. For `"side"` the candidates are every arc, and every line whose horizontal unit normal has `|n·a| ≥ 0.25`. The one nearest in
plan to p is taken: the distance to a line segment with its ends included, or to the arc itself. Within 1e-9 m of the smallest distance, a line whose
face the line through p along a meets beside the segment itself comes first, its ends included within 1e-9 m, then the lower index.
Nearest, not first along a: a cross wall of a U-shaped neighbour would else meet the wrong leg. So such a wall has to be drawn more than halfway across;
drawn shorter, the nearest leg is the one behind it, and the result is `sweepFold`. An arc as the chosen segment is
`joinArc`. When there is no candidate, or `|n·a|` is under 0.25, the error is `joinPlane`.

Two walls in one line get a straight cut by rule 2. Unequal walls in rule 2 keep a step between their faces. Path ends of a `miter` further apart than both
thicknesses together are `joinGap` (a proposed bound, not tried).

**One form, in this order.** The plane enters `sourceHash`, so its numbers are fixed, not only the plane:

1. A `miter` plane is computed once, in the object frame of the wall whose node path sorts first, and taken from there into the other
   wall's frame. `butt` and `through` are computed in the wall's own object frame. Frames are carried through the nearest common
   parent as [Composed frames](../../spec/transforms-identity.md#frames) says. The z axis of the one wall, in the
   frame of the other, must have x and y of at most 2^-44 in magnitude, the bound frames already use, and z above 0; else `joinFrame`.
2. `normal` is the unit normal that points out of the wall, `n·a > 0`, with z 0.
3. `point` is where the line through p along a meets the plane, with z 0.
4. Last, each number becomes `floor(v × 1e9 + 0.5) / 1e9`, and −0 becomes 0. The normal is not made unit again.
5. The sweep tests `|t·n| ≥ 0.25` with these rounded numbers, and its slide divides by `t·n`, so the length of n does not matter.
   A failed test is `joinPlane` in every mode.

The plane is vertical and in the object frame, so the frames of the op and its groups may only move along z (`joinFrame`). Other errors: `joinClosed`, and
`joinEnd` for two records at one end.

Moving two joined walls together changed the raw bits of the first wall's plane in 11,374 of 50,000 cases and of the second's in 16,030, and of neither
once rounded. Rounding makes such a change rare, not impossible: a value next to a
rounding step can still flip, and the wall is then only evaluated again. The baked corner points of two walls differ by at
most 1.32 µm in 20,000 random corners, since each wall rounds its mesh in its own frame.

Volumes for two walls 3 m high, each with a path of 4 m:

| Case | Paths on | Wanted | End planes | `clips` |
|---|---|---|---|---|
| L, 0.2 and 0.2 m, `miter` | centrelines | 4.80 m³ | 4.80 m³ | 4.77 m³, a notch at the outer corner |
| L, 0.2 and 0.2 m, `butt` and `through` | centrelines | 4.80 m³ | 4.80 m³ | |
| L, 0.3 and 0.1 m, `miter` | exterior faces | 4.71 m³ | 4.71 m³ | |

`clips` can only remove material, and the corner needs more of it. In the third case the bisector of the angle gives 4.65 m³, which is why
rule 1 comes first.

### Hashes, records and limits

* One new record, `sweep`: `profile`, `curve` (the path), and the planes of its ends when it has any. The member is not
  called `path`, which already names the op's field path. `sweepLayers` and `profiles` give one record per solid.
  `polyline3` gives a `polyline3` record.
* Resolved levels and join planes enter `sourceHash` like other context. A neighbour that moves
  changes it; moving both walls together changes it only in the rare case above.
* `limitPath`: 1,000 segments. `limitLayers`: 32 layers or profiles, checked with the value. `limitListLength` gets its vectors here
  (Annex C item 15). The mesh counts under `limitOutput` as any other.
* **Cost.** `sweep` and `polyline3` get a weight for a path of one line, `sweep` plus its `profile`, measured with the op bench like the others.
  The bench has not run, so no number is proposed. Further rings are bounded by `limitOutput`, as a wider turn of a `revolve` is.
* `layers` and `profiles` come with the value, so they are charged as a slot is: one layer or profile at load, and in step 4 as many
  as the value in effect holds, each with the weight of its rectangle or profile. At most 32 `circleHollow` are 42,848 units.
* A path function costs its nodes at load. Each call also charges the segments of its path to a new meter per instance, `limitPathWork`, proposed at
  10,000,000, as `limitLookup` does for rows. Lists that `segments` and `offsetPath` build count under `limitListBytes`.
* A layered host has several bodies to cut, one per part. The cut stamp's `base` has to be a map from baked name
  to digest. If 1.1 ships one digest, 1.2 changes the preimage.

### Mapping

Public documentation only.

| | IFC4 and IFC4.3 | Revit | Archicad |
|---|---|---|---|
| Path | `IfcIndexedPolyCurve` with line and arc segments | location line; lines and arcs | reference line |
| Swept solid | baked mesh; `IfcFixedReferenceSweptAreaSolid` has the same fixed up direction | sweep, railing | complex profile |
| Layers | IFC4.3: `IfcMaterialLayerSet`; air is a layer without material, `IsVentilated` true or unknown; a membrane may be 0 thick. IFC4: `IfcMaterialConstituentSet`, see below | compound structure: Structure, Substrate, Thermal/Air, Finish 1 and 2, Membrane of zero thickness | composite: skins Core, Finish, Other; the first listed is the outside |
| Position of layers | outside the Reference View: `IfcMaterialLayerSetUsage`: AXIS2, POSITIVE, `OffsetFromReferenceLine` = −`offset` | location line of the wall | reference line of the wall |
| Profile set | IFC4.3: `IfcMaterialProfileSet`. IFC4: `IfcMaterialConstituentSet` | mullion profile | profile attribute |
| Joins | outside the Reference View: `IfcRelConnectsPathElements` with `ATSTART`, `ATEND`, `ATPATH` | butt, miter, square off | reference lines that meet; building material priority, then junction order |
| `level` | `IfcBuildingStorey` placement | level | storey |

Our exporter names the Reference View in both schemas, and the two differ. By buildingSMART's validation rules:

| | IFC4, `ReferenceView_V1.2` (IFC400) | IFC4.3, `ReferenceView` (IFC430) |
|---|---|---|
| `IfcMaterialLayerSet`, `IfcMaterialProfileSet` and their members | out of scope | in scope |
| `IfcMaterialLayerSetUsage`, `IfcMaterialProfileSetUsage`, `IfcRelConnectsPathElements` | out of scope | out of scope |
| `IfcMaterialConstituentSet` | in scope | in scope |

So the usages of [0015](0015-materials-and-layer-sets.md) fit neither header, and the plain sets fit only IFC4.3.

Sources:
[IFC 4.3](https://ifc43-docs.standards.buildingsmart.org/),
[validation rules IFC400 and IFC430](https://github.com/buildingSMART/ifc-gherkin-rules/tree/main/features/rules/IFC),
[Revit wall joins](https://help.autodesk.com/cloudhelp/2023/ENU/Revit-ArchDesign/files/GUID-19EAF7A9-331F-4271-94CC-43B76B13011E.htm),
[Revit layer functions](https://help.autodesk.com/cloudhelp/2026/ENU/Revit-Model/files/GUID-1CCD1005-CBDA-4338-8D60-489095D4BB25.htm),
[Archicad wall junctions](https://help.graphisoft.com/AC/24/INT/_AC24_Help/040_ElementsVB/040_ElementsVB-268.htm),
[Archicad skins as core or finish](https://help.graphisoft.com/AC/30/INT/Topics/050_ViewsVB/050_ViewsVB-97.html),
[Archicad outside skin](https://help.graphisoft.com/AC/30/INT/Topics/150_UserInterfaceToolSettings/150_UserInterfaceToolSettings-3.html).

### Out of this proposal

* Joins by layer priority, where core meets core and finishes wrap round.
* Three or more walls at one end, and joined walls of different height: each wall gets one plane, over its full height.
* An end against a curved wall: a plane cannot follow the curved face.
* Sweeps that are vertical, or that turn while they climb.

### Consequences

* L and T joins need no boolean and are the same on every target. An independent Rust version of the sweep gave the same bits for
  3,404,256 coordinates on aarch64, x86_64 and wasm32, flat arcs included.
* `clips` leaves the 1.2 tables. A plane cut stays possible as a `difference` with a block.
* `spec/tools/trig.mjs` needs a port of the pinned `atan2` before it can check arc vectors: the engine's own gave other bits.
* The draft wall and railing examples need changes before they can become 1.2 fixtures.

## Decisions

Numbers 1, 2, 6 and 8 are decided. The others are recommendations the maintainer has not ruled on.

1. **Side of the layers.** Decided by the maintainer on 1 January 2027: the exterior is on the right of travel. Reason: it matches the 1.1 host frame and the
   POSITIVE sense of IFC. Not taken: on the left.
2. **Joins.** Decided by the maintainer on 1 January 2027: end planes in place of `clips`, with the modes `miter`, `butt` and `through`. Reason: `clips` can only
   remove material and leaves a notch at the outer corner. Not taken: `clips`, or both.
3. **Level.** (a) `z` in the object's frame; (b) the storey's elevation attribute. Recommended: (a).
4. **T joins.** (a) In 1.2, as end planes only; (b) later. Recommended: (a). They need nothing beyond the L join but the plane.
5. **`segments` and `pathOf`.** (a) Add both; (b) leave posts at corners and computed rails out. Recommended: (a).
6. **Air layers.** Decided by the maintainer on 1 January 2027: a function `cavity`, and zero thickness for `membrane` only. Reason: a wall with a gap stays one
   wall of its true total thickness. Not taken: neither, with two sweeps for a gap.
7. **IFC4.3 export.** (a) Write the plain sets and keep the Reference View header; (b) also write usages and path connections, under
   another view. Recommended: (a) for 1.2, and report what is left out.
8. **IFC4 export.** Decided by the maintainer on 1 January 2027: `IfcMaterialConstituentSet`, one constituent per layer or profile that has a material, as [0015](0015-materials-and-layer-sets.md) already does for
   parts; thickness, order and air layers are left out and reported. Reason: it is the only choice that keeps the Reference View header true.
   Not taken: the plain sets against the named view, or another view.
9. **Two exceptions for `joins`.** (a) Unbound reads as an empty list, and the cycle test takes `run` apart; (b) every wall writes
   `if(isBound(joins), …)`, and a wall pair names its neighbour on one side only. Recommended: (a).
10. **Numbers.** `limitPath` 1,000, `limitLayers` 32, `limitPathWork` 10,000,000, mitre limit 4, `|t·n|` 0.25. Recommended: take them, since a
   limit can be raised later.

## Slices

Sizes are relative: S, M, L. Every slice follows the common rules of the v1.1 plan: spec text, load rules, vectors, evaluator, both
reference implementations and limits in one pull request, and 1.0 and 1.1 documents keep their bytes.

| # | Slice | Needs | Vectors | Size |
|---|---|---|---|---|
| 1 | `get`, `range`, `map`, list types | 1.1 builtins | types, cost, empty `sum`, `limitListLength` at the number and one past | M |
| 2 | Path value, functions, pinned `atan2` in the tools | 1 for `segments` and `pathOf` | arcs, both bounds of the segment count, snap, closed paths, `limitPathWork`, each error | M |
| 3 | `sweep`, its record, `polyline3`, `Axis` | 2 | corners, closed path, slopes, folds just above and below the bound, three targets | L |
| 4 | `layerSet`, `profileSet`, `sweepLayers`, parts | 3 | offsets, shared faces, cavity, membrane, duplicate names | M |
| 5 | `level` | 1.1 contexts | raised storey, unbound top | S |
| 6 | `joins`, `interface.run`, rounding of planes | 3, 1.1 contexts | L in each mode, unequal thickness, in one line, shallow angle, end to end, T from both sides and against a bent wall, an end moved past the other, unbound, common move, `joinPair`, cycle through `run` | L |
| 7a | Examples | 4, 5, 6 | wall and railing as fixtures, hosted opening in a layered wall | M |
| 7b | Export to IFC4.3 | 7a | plain sets, air and membrane | S |
| 7c | Export to IFC4 | 7a | constituents, what is reported | S |

Slices 1 and 5 can start in parallel, and 4 and 6 once 3 is in.

### More Information

Amends the direction in [0003](0003-expression-language-units-and-geometric-types.md),
[0008](0008-context-through-declared-inputs.md) and [0015](0015-materials-and-layer-sets.md); [0015](0015-materials-and-layer-sets.md) has a note
on the decided parts, and the rest changes when this record is accepted.
