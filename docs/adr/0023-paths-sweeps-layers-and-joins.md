---
status: draft
date: 2027-01-01
decision-makers: Louis Trümpler
---

# Paths, sweeps, layer sets and wall joins

**Release:** v1.2. Draft for v1.2: nothing here is normative until the M3 slices put it in `spec/`.

## Context and Problem Statement

M3 adds paths, sweeps, lists built by rule, layer and profile sets, and the `level` and `joins`
contexts ([implementation plan](../implementation.md#milestones)). [Annex C](../spec-sketch.md#annex-c-open-items)
items 31 and 37 leave their meaning open. The results must be bit-identical on every target
([0004](0004-numeric-determinism.md)), and two walls that are evaluated apart must still meet.

The numbers below come from throwaway prototypes, not from the reference crate.

## Considered Options

For the meeting of two walls:

* End planes: the join moves the end of the sweep onto a plane
* `clips`: planes cut material off a finished solid ([0015](0015-materials-and-layer-sets.md))
* A boolean between the two walls

For sweep corners:

* Mitre by formula, and refuse what would fold
* Round corners, or leave them to a kernel

## Decision Outcome

Proposed: end planes, and mitres by formula. Both are fixed point by point, so neither needs the kernel.

### Path value

`{start, segments, closed?}`. `start` and each `end` are points in the object frame. A segment is
`{kind: "line", end}` or `{kind: "arc", through, end}`. An arc runs through three points, as
`IfcArcIndex` does, and its three points share one z.

* Evaluation errors: `pathSegment` (a segment shorter than 1e-6 m), `pathArcPlane`, `pathArcFlat`
  (`through` less than 1e-6 m off the chord), `pathOpen`.
* `closed: true` needs the last `end` equal to `start` bit for bit, else `pathOpen`. The ends are never snapped:
  in the prototype an end 1e-12 m off is an error, and the same points without `closed` give a seam with two caps.
* Segment count of an arc of angle θ: `m = 8 × ceil(θ / (π / 2) − 1e-3)`. The rule of `revolve` without the guard
  gives about half of all quarter arcs 16 segments, because `atan2` lands one ulp above π / 2.
* An arc needs `atan2` once and `sin` and `cos` per ring, all pinned.

### Path functions

| Function | Result | Rule |
|---|---|---|
| `length(path)` | length | sum of the segments, in order |
| `pointAt(path, d)` | point | |
| `tangentAt(path, d)` | vector, dimensionless | at a corner, the outgoing segment |
| `frameAt(path, d)` | frame | upright: z up, x along the horizontal part of the tangent, y to the left |
| `offsetPath(path, left, up)` | path | lines meet in a mitre, arcs stay concentric; a segment that vanishes is an error |
| `segments(path)` | list of paths | proposed addition: one path per segment |
| `pathOf(points, closed?)` | path | proposed addition: lines through a list of points |

A distance within 1e-9 m of a corner or an end is that corner or end. Further outside is `pathRange`. Without the snap,
1,302 of 8,000 posts meant for a corner fell beside it by up to 1.4e-14 m and took the wrong
tangent, and 452 of 15,000 last stations lay past the end by up to 8.9e-16 m.

`segments` is needed because posts at equal steps along a whole path miss its corners. `pathOf` is
needed because 1.2 otherwise has no way to compute a path, which a stair handrail needs.

### Lists

* `get(value, "field")` as [Part 3](../spec-sketch.md#part-3-v12-and-v13-design-direction) has it. Field paths
  on a `layerSet` input, a lambda variable and a list element are allowed and typed at load.
* `range(n, max)` gives the integers 0 to n − 1. `map(list, x => body, max)` gives one value per element.
  `max` is an integer literal; a longer list is `limitListLength`.
* A list built this way has an element type and a `max`, not a fixed length. `len`, `at`, `sum` and
  `flatten` take it. The `sum` of an empty one is the zero of its body type, known at load. The layered wall needs
  this when its core is the first layer.
* Maps nest. A lambda as the body of a lambda stays a load error.
* Static cost: `max × N(body)` plus the cost of the list. A `polygon` whose points come from `map` is checked against
  `limitPoints` in evaluation.
* Declared `list`, `point`, `vector`, `frame` and `path` types are allowed for derived values. Lists as
  inputs are a question for 1.3 ([0024](0024-repeated-elements-and-assemblies.md)).

### `sweep`

`{profile, path, joins?}`, one solid. The profile lies across the path: local x points left of
travel, local y up. Up is fixed for the whole path, so a profile never rolls.

* A ring stands at the start, at each corner, at each arc division and at the end. At a corner with tangents
  t0 and t1, side s and up w, the point (u, v) is `V + u s + v w − t0 (u (s·t1) + v (w·t1)) / (1 + t0·t1)`.
  It uses +, −, ×, ÷ and square root only.
* Triangles: sides and caps in the order `revolve` uses. No cap on a closed path.
* Errors:

| Code | Condition | Why |
|---|---|---|
| `pathTurn` | `1 + t0·t1 <= 0.125`, a turn above about 151 deg | the mitre grows without bound |
| `pathJoint` | an arc meets its neighbour with tangents more than 1e-3 apart | no mitre is defined on an arc |
| `pathTwist` | the two sections at a corner differ by more than 1e-3 | a path that turns while it climbs; 11.4 deg of twist at slope 0.1 |
| `pathVertical` | the horizontal part of a unit tangent is under 1e-3 | left and up are not defined; use `extrude` |
| `sweepFold` | an edge of the swept mesh does not run forward | a short segment between two mitres |

`sweepFold` is needed. With a 0.2 m profile and two turns of 45 deg the mesh folds when the middle
segment is under 0.0829 m. The folded mesh is still closed and its volume looks right, so no other
check finds it.

### `sweepLayers`

`{layers, path, height, offset, joins?}`. One solid per layer: a rectangle as thick as the layer and as high as
`height`, side by side across the path. The part of each solid is the layer's name.

* **Side.** Layers are listed exterior first. The exterior is on the right of travel and layers stack to the left.
  `offset` is how far the path lies inside the exterior face. A path that runs counter-clockwise round a building
  has the exterior outside. This matches the 1.1 host frame (exterior at y = 0, interior at +y).
* Two layers share their face exactly: the largest gap after rounding is 0 in the prototype.
* A layer of function `cavity` takes up space, has no material and gives no solid. A layer of zero thickness is allowed
  for `membrane` only and gives no solid. Every other thickness is above zero (`layerThickness`).

### Layer and profile sets

* `layerSet`: `{layers: [{name, material?, thickness, function}]}`, one or more. Names are unique within the set, and are
  names as [Limits](../../spec/limits.md#names) counts them. Functions: `core`, `finish`, `insulation`, `membrane`
  and, proposed, `cavity`. An expression reads `name`, `thickness` and `function`, not `material`.
* `profileSet`: `{profiles: [{name, material, profile}]}`. Each `profile` is a profile op of literals.
  `sweep` and `extrude` take exactly one of `profile` and `profiles`; `profiles` gives one
  solid and one part per entry. `extrude` needs it because mullions stand upright.
* Both stay input types, as [0015](0015-materials-and-layer-sets.md) says.

### `polyline3` and `Axis`

`polyline3` `{path, style}` is allowed only in the representation `Axis`, which holds at most one. Its baked curve
uses the same arc divisions as a sweep.

### `level`

A bound level gives `z`: the height of the level in the object's own frame, resolved from the
placements as `viewCut` is. An absolute elevation is wrong here. In the draft
[wall](../examples/wall.json) it is added to a wall that already stands on a raised storey, and counts twice.

### `joins`

A `joins` context is a list of at most two records `{end: "start" | "end", plane: {point, normal}, mode}`. `sweep` and
`sweepLayers` take it. The ring at that end slides along the path onto the plane. This trims or extends, and the
mesh stays closed.

* `mode` is how the plane was chosen and changes nothing in the evaluator. `miter`: the plane through the two points
  where the outer faces meet and the inner faces meet. `butt`: the near face of the neighbour. A T join is a `butt` end against
  the side of the through wall, which does not change.
* Errors: `joinPlane` (the tangent and the normal have `|t·n| < 0.25`), `joinClosed`, `joinEnd` (two records at one end).
* **Finding the plane.** The runtime computes it from both walls. Each wall publishes `interface.run`
  `{path, right, left}`: its path and how far its faces lie on each side. `run` may not read `joins`,
  directly or through a derived value; this is a load error. Two walls can then name each other without a cycle.
* **Rounding.** The plane is computed through the nearest common parent and rounded to 1 nm, in point and
  normal, before it enters `sourceHash`. Moving two joined walls together changed the raw bits in 11,770 of
  50,000 cases, and in none once rounded. Rounding makes such a change rare, not impossible: a value next to a
  rounding step can still flip, and the wall is then only evaluated again. Each wall's own plane differs from its neighbour's by at most 1.32 µm.

Measured against `clips`, for two walls of 0.2 m by 3 m at a right angle:

| | Volume |
|---|---|
| Wanted | 4.80 m³ |
| End planes | 4.80 m³ |
| `clips` | 4.77 m³, with a notch at the outer corner |

`clips` can only remove material, and the corner needs more of it. For walls of 0.3 m and 0.1 m the plane through
the face points gives the wanted 4.71 m³ and the bisector of the angle 4.65 m³.

### Hashes, records and limits

* One new record, `sweep`: `profile`, `curve` (the path), and the planes of its ends when it has any. The member is not
  called `path`, which already names the op's field path. `sweepLayers` and `profiles` give one record per solid.
  `polyline3` gives a `polyline3` record.
* Resolved levels and join planes enter `sourceHash` like other context. A neighbour that moves
  changes it; moving both walls together changes it only in the rare case above.
* `limitPath`: 1,000 segments. `limitLayers`: 32 layers or profiles. `limitListLength` gets its vectors here
  (Annex C item 15). The mesh counts under `limitOutput` as any other.
* A layered host has several bodies to cut, one per part. The cut stamp's `base` has to be a map from baked name
  to digest. If 1.1 ships one digest, 1.2 changes the preimage.

### Mapping

Public documentation only.

| | IFC4 and IFC4.3 | Revit | Archicad |
|---|---|---|---|
| Path | `IfcIndexedPolyCurve` with line and arc segments | location line; lines and arcs | reference line |
| Swept solid | baked mesh; `IfcFixedReferenceSweptAreaSolid` has the same fixed up direction | sweep, railing | complex profile |
| Layers | `IfcMaterialLayerSet`; air is a layer without material, `IsVentilated` true or unknown; a membrane may be 0 thick | compound structure: Structure, Substrate, Thermal/Air, Finish 1 and 2, Membrane of zero thickness | composite: skins Core, Finish, Other; the first listed is the outside |
| Position of layers | `IfcMaterialLayerSetUsage`: AXIS2, POSITIVE, `OffsetFromReferenceLine` = −`offset` | location line of the wall | reference line of the wall |
| Profile set | `IfcMaterialProfileSet` | mullion profile | profile attribute |
| Joins | `IfcRelConnectsPathElements` with `ATSTART`, `ATEND`, `ATPATH` | butt, miter, square off | reference lines that meet; building material priority, then junction order |
| `level` | `IfcBuildingStorey` placement | level | storey |

In the IFC 4.3 documentation, `IfcMaterialLayerSetUsage`, `IfcMaterialProfileSetUsage` and
`IfcRelConnectsPathElements` are in no standardised view. Our exporter's header names the
Reference View, which does have the plain sets. So [0015](0015-materials-and-layer-sets.md)'s usages do not fit that header.

Sources:
[IFC 4.3](https://ifc43-docs.standards.buildingsmart.org/),
[Revit wall joins](https://help.autodesk.com/cloudhelp/2023/ENU/Revit-ArchDesign/files/GUID-19EAF7A9-331F-4271-94CC-43B76B13011E.htm),
[Revit layer functions](https://help.autodesk.com/cloudhelp/2026/ENU/Revit-Model/files/GUID-1CCD1005-CBDA-4338-8D60-489095D4BB25.htm),
[Archicad wall junctions](https://help.graphisoft.com/AC/24/INT/_AC24_Help/040_ElementsVB/040_ElementsVB-268.htm),
[Archicad composites](https://help.graphisoft.com/AC/30/INT/Topics/050_ViewsVB/050_ViewsVB-97.html).

### Out of this proposal

* Joins by layer priority, where core meets core and finishes wrap round.
* Three or more walls at one end, and joined walls of different height: each wall gets one plane, over its full height.
* An end against a curved wall: a plane cannot follow the curved face.
* Sweeps that are vertical, or that turn while they climb.

### Consequences

* L and T joins need no boolean and are the same on every target. An independent Rust version of the sweep gave the same bits for
  3,403,668 coordinates on aarch64, x86_64 and wasm32.
* `clips` leaves the 1.2 tables. A plane cut stays possible as a `difference` with a block.
* `spec/tools/trig.mjs` needs a port of the pinned `atan2` before it can check arc vectors: the engine's own gave other bits.
* The draft wall and railing examples need changes before they can become 1.2 fixtures.

## Decisions for the maintainer

1. **Side of the layers.** (a) Exterior on the right of travel, as proposed; (b) on the left. Recommended: (a), since it
   matches the 1.1 host frame and the POSITIVE sense of IFC.
2. **Joins.** (a) End planes in place of `clips`; (b) `clips`, with the notch; (c) both. Recommended: (a).
3. **Level.** (a) `z` in the object's frame; (b) the storey's elevation attribute. Recommended: (a).
4. **T joins.** (a) In 1.2, as end planes only; (b) later. Recommended: (a). They need nothing beyond the L join but the plane.
5. **`segments` and `pathOf`.** (a) Add both; (b) leave posts at corners and computed rails out. Recommended: (a).
6. **Air layers.** (a) Function `cavity`, and zero thickness for `membrane`; (b) neither, and a gap needs
   two sweeps. Recommended: (a).
7. **IFC export.** (a) Write the plain sets and keep the Reference View header; (b) also write usages and path connections under
   another view. Recommended: (a) for 1.2, and report what is left out.
8. **Numbers.** `limitPath` 1,000, `limitLayers` 32, mitre limit 4, `|t·n|` 0.25. Recommended: take them, since a
   limit can be raised later.

## Slices

Sizes are relative: S, M, L. Every slice follows the common rules of the v1.1 plan: spec text, load rules, vectors, evaluator, both
reference implementations and limits in one pull request, and 1.0 and 1.1 documents keep their bytes.

| # | Slice | Needs | Vectors | Size |
|---|---|---|---|---|
| 1 | `get`, `range`, `map`, list types | 1.1 builtins | types, cost, empty `sum`, `limitListLength` at the number and one past | M |
| 2 | Path value, functions, pinned `atan2` in the tools | 1 for `segments` and `pathOf` | arcs, guard of the segment count, snap, each error | M |
| 3 | `sweep`, its record, `polyline3`, `Axis` | 2 | corners, closed path, slopes, folds just above and below the bound, three targets | L |
| 4 | `layerSet`, `profileSet`, `sweepLayers`, parts | 3 | offsets, shared faces, cavity, membrane, duplicate names | M |
| 5 | `level` | 1.1 contexts | raised storey, unbound top | S |
| 6 | `joins`, `interface.run`, rounding of planes | 3, 1.1 contexts | L, unequal thickness, head to head, T, common move, cycle through `run` | L |
| 7 | Examples and export | 4, 5, 6 | wall and railing as fixtures, hosted opening in a layered wall, material sets in IFC4 and IFC4.3 | M |

Slices 1 and 5 can start in parallel, and 4 and 6 once 3 is in.

### More Information

Amends the direction in [0003](0003-expression-language-units-and-geometric-types.md),
[0008](0008-context-through-declared-inputs.md) and [0015](0015-materials-and-layer-sets.md); they change when this record
is accepted.
