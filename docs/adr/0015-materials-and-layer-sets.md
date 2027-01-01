---
status: accepted
date: 2026-12-23
decision-makers: Louis Trümpler
---

# Materials, layer sets and profile sets

**Release:** v1.0 for material inputs and per-part materials. `layerSet`, `profileSet`,
`sweepLayers`, and joins that move the ends of sweeps are the v1.2 approach (design direction, decided in part on 1 January 2027).

## Context and Problem Statement

Manufacturer doors carry frame and panel material parameters. Takeoff, rendering and IFC
export need materials, walls need layer sets and mullions need profile sets. Existing layer
slicers can refuse layers with offsets or taper
([implementation plan](../implementation.md#hosts-joins-and-diagnostics-v11-v12)).

## Considered Options

* Material inputs, `material` on ops, `layerSet` and `profileSet` input types
* Materials as plain string properties
* Materials left to the host tool

## Decision Outcome

Chosen option: "material inputs and set types".

* An input of type `material` is stored in IFCX as an Object `{"ref": <path>}` (schema
  Object with a String `ref`) naming an IFCX material node, a node with
  `bsi::ifc::material`. Its default in the definition is a dictionary `uri` (bSDD or
  another); the writer creates or reuses a matching material node. Its path is the writer's
  choice, so `inputsHash` and `sourceHash`, which hold that path, compare within a file and
  its layers, not across writers.
* Every solid op and `element` takes `material`. Baked children are split per part: an op
  whose `material` is a bare reference to a material input belongs to the part named
  after that input (`Body.frameMaterial`). No v1.0 expression gives a material, so any other `material`
  is a load error, with a `part` or without (item 147).
  A representation that resolves to one part is stored unsplit under its own identifier.
  Each part inherits its material node. Amended 2026-12-07 (maintainer): a solid with neither `material` nor `part` takes the object's, one
  with a `part` and no `material` is a load error, and a representation whose own solids mix split and unsplit is a load error, while a mix that
  arises only through the records a non-shared `use` merges in, pinned or slot-selected, is the evaluation error
  `mixedPartition`; a part whose material is a
  default URI inherits no material node, and the omission is reported
  ([Annex C](../spec-sketch.md#annex-c-open-items) items 47 and 117). Amended 2026-12-11: the
  records of one part name one material; a record whose part already holds another, `{ref}`
  against `{uri}` or two different values, is the evaluation error `partMaterial` at its path
  (Annex C item 47). Amended 2026-12-22 (maintainer): only drawn solids count for the split and
  for `partMaterial`; an operand of a boolean and a solid that `emit: false` hides do not (Annex C
  item 129).
* (v1.2) `layerSet` is an input type, not a value type for derived values or table columns:
  layers listed exterior first, each with name, material, thickness and function (`core`,
  `finish`, `insulation`, `membrane`). `sweepLayers` sweeps one rectangle per layer along a
  path from a reference offset. The STEP layer slicer is not used.
* (v1.2) Joins arrive as context records `{end, plane: {point, normal}, mode: butt | miter}`.
  Solid ops take `clips: list<plane>`. Layer-priority cleanup (core joins core, finishes
  wrap) is not part of any v1.x release.
* (v1.2) `profileSet` is an input type, like `layerSet`: named profiles with materials, swept
  along a path, for mullions and members. Its encoding is an M3 deliverable.
* IFC4 export uses `IfcRelAssociatesMaterial`. A body with one material gives `IfcMaterial`,
  one with several an `IfcMaterialConstituentSet`, whatever the class
  ([export mapping](../export-ifc4.md#materials-classification-library-reference)). (v1.2)
  Layer and profile sets give `IfcMaterialLayerSetUsage` or `IfcMaterialProfileSetUsage`.

Decided by the maintainer on 1 January 2027, with the reasons in [0023](0023-paths-sweeps-layers-and-joins.md#decisions); where the
v1.2 points above differ, these hold:

* The exterior is on the right of travel.
* Joins move the end of a sweep onto a plane, in place of `clips`, with the modes `miter`, `butt` and `through`.
* `cavity` is a fifth layer function, for air, without a material or a solid. Only a `membrane` may have zero thickness.
* In IFC4, layer and profile sets give an `IfcMaterialConstituentSet`. The form in IFC4.3 is not ruled on.

### Consequences

* Takeoff and rendering read materials without evaluating.
* Material inputs enter the baked content, so two colours of one window are two baked
  nodes.
* In the proposed v1.2 approach, layered walls with offsets would work, which the slicer
  path cannot do; per-layer sweeps would produce more solids than a sliced body, and walls
  would meet at one plane per end, through all layers.

### More Information

The material input is in the [spec sketch](../spec-sketch.md#inputs) and its carrier under
[IFCX carrier](../spec-sketch.md#ifcx-carrier).
Export rules are in [0012](0012-ifc4-export.md).
