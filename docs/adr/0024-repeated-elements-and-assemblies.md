---
status: proposal
date: 2027-01-01
decision-makers: Louis Trümpler
---

# Repeated elements, frame datums and rotation

**Release:** v1.3. Partly decided: the maintainer decided lists as inputs, the identity of a repeated part and the value of one single part on
1 January 2027 ([Decisions](#decisions) 1 to 3). The rest is a proposal. Nothing here is normative until the M4 slices put it in `spec/`. It builds on [0023](0023-paths-sweeps-layers-and-joins.md).

## Context and Problem Statement

M4 adds `repeat` over `element`, frame datums with `in`, and `rotate`
([implementation plan](../implementation.md#milestones)). Products made of many
parts need them: railings, curtain walls, stairs and frames. Five such products were written out in the planned
language to find what is missing. They are in [examples/planned](../examples/planned/README.md).

The numbers below come from throwaway prototypes, not from the reference crate.

## Considered Options

For the identity of a repeated part:

* A key the author writes, as [0010](0010-composition-iteration-and-generated-identity.md) has it
* A key built from the position
* Matching old and new parts after a change

For lists such as column widths:

* Inputs of type list
* Spacing by rule only

## Decision Outcome

Decided by the maintainer on 1 January 2027: keep the author's key, and allow lists of scalars as inputs.

### `repeat` over `element`

* `body` may hold `element` ops. The child's path is built from the op id and the keys of the repeats around it, as
  `panel:R2:C3`, the outermost key first. The rule is the one of 1.0 for `use`; nothing new enters a hash.
* Keys are unique per op and level, else an error. `when` on the element leaves one instance out and the
  other keys stay.
* A generated element counts as a `use` does in `limitUseCount` (4,096), and a `repeat` takes its `max` times. An
  `element` of 1.1, outside a `repeat`, has to count the same way from the start, since a limit never gets stricter later.
* A nested `repeat` multiplies its `max`, so authors meet both limits early. The first version of the railing
  allowed 50 legs, 100 bays and 30 balusters: 109.9 million units against `limitCost` of 10 million. With 20, 20 and 12 the cost
  fits, but the 5,201 elements do not. With 15, 20 and 12 it has 3,901 elements and costs 2.7 million. The cost figures use
  assumed weights for the new ops.

What a changed count does to the eight parts that were there, by kind of key:

| Change | Key from the index | Key from the position |
|---|---|---|
| fixed spacing from the start, 12 to 13 m | 8 kept, none moves | 8 kept, none moves |
| equal split, 12 to 13 m | 8 kept, move up to 0.417 m | 1 kept |
| equal split, spacing at most 1.5 to 1.2 m | 8 kept, move up to 2.25 m | 2 kept |
| fixed spacing, centred, 12 to 13 m | 8 kept, move up to 1.0 m | 1 kept |

No key keeps both the identity and the place once the layout itself moves. The specification should say so, and advise
authors to start fixed spacing at one end when data is attached to the parts. A column added at the
start of the curtain wall keeps 21 of 23 paths, but each now names the cell beside it. No lint can
see this.

### `rotate`

`{origin, rotate: {axis, angle}}`, with `axis` a vector and `angle` an angle. It is evaluated to
`axis` and `refDirection`, so records, hashes and consumers see an ordinary frame.

* Diagonal entries are computed as `k² + c (1 − k²)`, with k the component of the unit axis. About an object axis
  this gives exactly 1. The textbook form `c + (1 − c)` does not in 2,189 of 20,000 angles.
* 200,000 random frames stay within 0.011 of the frame tolerance.
* A zero axis is the error a zero `axis` already is. `rotate` together with `axis` or `refDirection` is a load error.
* `rotate` as one expression is dropped from the direction: no type holds such a value. Part 3 of the sketch and the frame row of
  [Wire schemas](../../spec/wire-schemas.md) still allow it; slice 2 changes both.

### Frame datums and `in`

A frame datum is `{frame: <frame>}`, written in the object frame. A plane datum with `in: F` is an offset along an
axis of F.

* An `at` may name a frame datum. A datum `in: F` may be read as a coordinate only where the innermost frame around that coordinate is F
  itself, and only on its own axis. In a group placed at F, a block without an `at` may read it, and a block with its own `at` may not.
  Anywhere else it is a load error. So an offset in one frame is never read in another, and the evaluator never converts.
* A frame datum may not itself have `in`. Nested `at`s already compose frames.

### Lists as inputs

Decided by the maintainer on 1 January 2027: lists of scalars are an input type in 1.3. Proposed form:
`{list: <scalar type>, max: n}`, the scalar being a length, angle, number, integer,
boolean, string or enum.

* `max` is a literal up to 10,000. A longer value is `listMax`. An empty list is allowed; a check can refuse it.
* `range` and `step` apply to each element, and an error names the element.
* It is stored as an Array, each element as the scalar is stored, and enters `inputsHash` and `sourceHash` as that array in order.

Without it a curtain wall can have equal or fixed columns only, and a frame one opening.

## Product tests

Each definition was run through a throwaway evaluator without static types. Every `block` and `extrude`, and every profile, went through the
repository's own [geometry code](../../spec/tools/geometry.mjs), so the polygon rules of
[Outlines](../../spec/ops.md#outlines) hold, self-intersection included. Sweeps used the prototype of 0023. A solid counts as closed when, after rounding,
every directed edge occurs once and its reverse once, and its volume is positive. This does not show that a sweep does not cross
itself, nor that two solids are apart; the overlap figures below compare bounding boxes.

| Product | Result | What is missing |
|---|---|---|
| Layered wall, L join | four solids for five layers; walls with exterior paths of 5 m and 4 m have the expected 9.2868 m³ | layer priority at joins; a third wall at one end. Both stay out |
| Railing on a path | 54 children, a post on each corner; the first leg grows from 4 to 5 m and all 54 paths stay; a closed path has no second post at its start | `segments` (0023). Posts at equal steps along the whole path miss the corner |
| Curtain wall with door | 23 children and the door, no two bounding boxes overlap; the door fills a cell through a slot and its size comes from the grid; without a door the cell gets glass | lists as inputs; a value for one single panel |
| Stair, straight and quarter turn | rise 2.95 m: 17 risers of 173.5 mm, going 282.9 mm, flights of 8 and 9; the last tread is at 2.776 m, one riser below the upper floor; both shapes build for all rises from 1 to 6 m in steps of 10 mm | one continuous handrail round the turn |
| Stud frame | 15 members round a door and a window, no bounding boxes overlap; 4.8 to 5.4 m keeps all 15 paths | lists as inputs; openings read from the hosting wall |

A flight ends at its last tread: the last riser is the edge of the landing or the floor. Drawing that riser too gives a spike without width, which the
polygon rule refuses. The lower flight has at least three risers, since with two the underside would cut through the floor, and a check
covers a deeper waist.

The products are simple on purpose:

* The stud frame's bottom plate runs through a door opening, and there are no short studs above or below openings.
* The stair has no floor slabs, and its handrails stop at each flight.

### What the language cannot say

| Gap | Smallest addition | Proposal |
|---|---|---|
| Irregular grid, several openings | scalar lists as inputs | add in 1.3 |
| One panel differs from the rest | an input keyed by child key | out. It is a second way to set values; a slot, or a list of flags, covers the known cases |
| Handrail that turns while it climbs | a profile that rolls with the path, or a helix | out. The second flight starts one riser above the landing, so the inner rail has to rise within the turn. One rail per flight works |
| Winders, spiral flights | none that is small | out. Treads can be drawn as polygons by rule, rails cannot |
| Frame that follows the openings of its wall | the host's openings as context | out. Openings depend on the host already, so this would be a cycle |
| A list of records, such as openings as one input | record types | out. Parallel lists with a check on their lengths do it |

### A stair needs no solver

* Number of risers: `max(fewest, min(most, round(rise / wanted)))`, with `fewest = ceil(rise / maxRiser − 1e-9)` and
  `most = floor(rise / minRiser + 1e-9)`. Going: `stepLength − 2 × riser`.
* For all 5,001 rises from 1.0 to 6.0 m in steps of 1 mm this meets the rule (riser 150 to 190 mm, going 250 to
  320 mm, 2R + G = 630 mm). In 82 a search for the riser nearest to 170 mm
  in length finds another count, since this rounds the count and not the riser, and `round` takes ties to even.
* The `1e-9` matters. Plain `ceil(rise / maxRiser)` gives one riser too many in 665 of 5,889 exact cases, and in 7,356 of
  23,556 when the rise is the difference of two levels.
* The draft [stair](../examples/stair.json) has a stringer that is too long: it ends at y 4.559 m and z 2.826 m
  where the last tread ends at 4.48 m and 2.776 m. It takes the full rise with the pitch of 16 treads.

### Mapping

Public documentation only.

| | IFC4 and IFC4.3 | Revit | Archicad |
|---|---|---|---|
| Curtain wall | `IfcCurtainWall` aggregates `IfcMember` (MULLION) and `IfcPlate` (CURTAIN_PANEL); a door is an `IfcDoor` in the aggregate | grid by fixed distance, fixed number or maximum spacing; a door replaces a panel and has to be a curtain wall door | [scheme](https://help.graphisoft.com/START/27/INT/_AC27_Help/040_ElementsVB/040_ElementsVB-156.htm) of columns and rows, panels by class; [panels that serve as doors or windows](https://help.graphisoft.com/AC/30/INT/Topics/040_ElementsVB/040_ElementsVB-153.html) |
| Stair | `IfcStair` aggregates `IfcStairFlight`, `IfcSlab` (LANDING), `IfcRailing` | runs and landings; maximum riser, minimum tread, 2R + T rule | stair with rules and standards that proposes valid solutions |
| Railing | `IfcRailing`, with `IfcMember` parts aggregated | a railing type along one connected path of lines and arcs in a horizontal plane | nodes and segments on a reference line, a pattern per segment |
| Stud frame | `IfcElementAssembly`, or members aggregated in an `IfcWall`; `IfcWallElementedCase` is gone in IFC4.3 | structural framing and columns | beams and columns |
| Parts | `IfcRelAggregates`; the body of the whole is the sum of its parts | elements owned by the system family | subelements |

The rows for the stud frame and for parts are our own suggestion, not taken from a source.

Two differences matter for anyone who maps these definitions. Revit's own railing path is level, so a sloped one comes from its host. Revit and
Archicad lay out the grid and the steps by their own rules, so a native element matches our parts only if
the values agree, not by construction.

Sources:
[IFC 4.3](https://ifc43-docs.standards.buildingsmart.org/),
[Revit curtain wall layout](https://help.autodesk.com/cloudhelp/2022/ENU/Revit-ArchDesign/files/GUID-B9263125-74EA-4C78-AAAA-F40916EFE2DB.htm),
[Revit curtain wall doors](https://help.autodesk.com/cloudhelp/2027/ENU/Revit-ArchDesign/files/GUID-4B806EBE-2B46-4889-BC12-77FA23BFBA88.htm),
[Revit railing by path](https://help.autodesk.com/cloudhelp/2026/ENU/Revit-API-MainReference/files/html/34a36770-964a-60eb-5ad7-c013913dfd05.htm),
[Archicad stair rules](https://help.graphisoft.com/AC/30/INT/Topics/040_ElementsVB/040_ElementsVB-188.html),
[Archicad railings](https://help.graphisoft.com/AC/30/INT/Topics/040_ElementsVB/040_ElementsVB-205.html).

### Consequences

* The five products need two things that the plan for 1.2 and 1.3 does not list: `segments`, and lists as inputs.
* Parts keep their paths when a count changes, but only the author can choose a layout where they also keep their place.
* The static limits take every `max` at once. Authors of nested repeats will meet `limitUseCount` or `limitCost` first.

## Decisions

Numbers 1 to 3 are decided. The others are recommendations the maintainer has not ruled on.

1. **Lists as inputs.** Decided by the maintainer on 1 January 2027: lists of scalars, in 1.3. Reason: irregular grids and several openings need them, and nothing
   in 1.2 does. Not taken: in 1.2, or not at all.
2. **Panel identity.** Decided by the maintainer on 1 January 2027: the author's key stays the identity, with the advice above. Reason: no key keeps both identity and
   place once the layout moves. Not taken: rules for matching parts after a change.
3. **Value for one panel.** Decided by the maintainer on 1 January 2027: not in 1.3; an author offers a slot or a list of flags. Reason: an input keyed by
   child would be a second way to set values. Not taken: inputs keyed by child.
4. **Nested repeats.** (a) Elements count as uses, and authors write tight maxima; (b) a limit of their own for elements; (c) raise
   `limitUseCount` and `limitCost`. Recommended: (a).
5. **Turning handrails.** (a) Out of 1.3; (b) a sweep that rolls. Recommended: (a).
6. **Framed openings from the host.** (a) Out; the frame gets lists; (b) a new context kind. Recommended: (a).

## Slices

Sizes are relative: S, M, L. The common rules are those of [0023](0023-paths-sweeps-layers-and-joins.md#slices).

| # | Slice | Needs | Vectors | Size |
|---|---|---|---|---|
| 1 | `repeat` over `element` | 1.1 element children and keyed repeat | paths, duplicate keys, `when`, count up and down, `limitUseCount` and `limitCost` at the number and one past | M |
| 2 | `rotate` | none of 1.2 | object axes exactly, random axes, zero axis, three targets | S |
| 3 | Frame datums and `in` | 2, 1.1 datums | read inside and outside the frame, under a nested `at`, wrong axis | M |
| 4 | Lists as inputs | 1.2 slice 1 | stored values, hashes, empty list, `range` on an element, `max` at the number and one past | M |
| 5 | The five products as fixtures | 1 to 4, all of 1.2 | each product, and each with a changed count | L |
| 6 | Export of assemblies | 5 | aggregates in IFC4 and IFC4.3 | M |

Slices 1 and 2 need nothing from 1.2, so they can start once the 1.1 slices they name are in.

### More Information

Amends the direction in [0002](0002-declarative-core-and-datums.md),
[0003](0003-expression-language-units-and-geometric-types.md), which says that no input declares a `list`, and
[0010](0010-composition-iteration-and-generated-identity.md), which change further when this record is accepted.
