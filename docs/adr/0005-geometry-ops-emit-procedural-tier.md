---
status: accepted
date: 2026-12-23
decision-makers: Louis Trümpler
---

# Geometry ops emit procedural records; the mesh is derived

**Release:** v1.0. The release of each op and op member is in the
[Op catalogue](../../spec/ops.md).


## Context and Problem Statement

What does a definition's geometry graph produce? IFC5's draft PR #93 covers 2D
profiles and the open PR #130 proposes a mesh tier; neither is part of IFCX today
([proposal](../proposal.md#relation-to-existing-work)). Whether procedural geometry is planned for
the IFC5 core schema is the one question asked of the IFCX group
([proposal](../proposal.md#questions-for-the-ifcx-group)). The Rust kernel of ifc-lite, an
open-source IFC toolkit, already implements the IFC procedural vocabulary.

## Considered Options

* Ops emit procedural records in ifcx-param's own schema; the mesh is derived from them
* A standard-specific CSG and sketch op set
* Ops emit meshes directly

## Decision Outcome

Chosen option: "procedural records". ifcx-param defines its own procedural record schema.
Profile records reuse PR #93's 2D profile shapes; solid, boolean and structure records are
ifcx-param's own until IFC5 defines them. Records are internal to the evaluator: files
store meshes ([0006](0006-always-baked-geometry.md)). Ops address named anchors and op
outputs (from v1.1 also datums), never faces or edges. The record schema and worked records
are in [Hashes and records](../../spec/hashes-records.md#procedural-records). Amended
2026-12-07 (maintainer): its layout and boolean records are decided as that file states
([Annex C](../spec-sketch.md#annex-c-open-items) items 106 and 107). Ruled 2026-12-18 (maintainer): a
profile op's own `at` is the member `frame` of its profile record (item 54). The profile member names are
not yet compared with PR #93, and a later alignment bumps the versioned record schema
(`record-1`). A "yes" from the IFCX group on procedural geometry reopens it. Decided 2026-12-22 (maintainer):
the records of operands that expand other ops and of ops several booleans name, and a shared `use` in an operand
(items 124, 125, 128 and 129), that a profile takes no `emit` (item 148), that a frame written as one expression
is 1.2 (item 149), that a boolean its operands leave empty emits no record, that `emit: false` hides everything an
op expands, and that in 1.0 it does not hide a shared `use`, which is a load error (items 126 and 131).

The ops (profiles, solids and structure), their common members and the members of each op
are in the [Op catalogue](../../spec/ops.md). Later groups: `place`, `mirror`, `element`
and the 2D ops `line`, `arc` and `polyline` ([0016](0016-2d-symbols-and-representations.md))
in v1.1; `sweep`, `sweepLayers` and `polyline3` in v1.2, without the `clips` once planned for solids
([0015](0015-materials-and-layer-sets.md)). `fill`, `textAnchor` and an optional derived
`section` are named but pending: they have no members yet, so no release allows them. The v1.0
worked examples are a wall-hung basin and a pipe elbow ([examples](../examples/README.md)).
The member lists there are closed in every release; defaults and the remaining signatures are
[open items](../spec-sketch.md#annex-c-open-items) for M0; what `element`
produces is specified in M2, reusing the identity rules of
[Transforms and generated identity](../../spec/transforms-identity.md) (Annex C item 4). Provisional since 2027-01-01:
`place` and `mirror` draw the ops they name again, in their own frame, and emit no record of their own. A mirror plane is an entry of a
record's `frames`, so the bake reflects and the profile and solid records stay as they are
([Placed ops](../../spec/ops.md#placed-ops), [Mirror planes](../../spec/transforms-identity.md#mirror-planes)).

**Supplied meshes.** The v1.0 op `mesh` places a mesh the publisher supplies, such as a moulded
basin, named by its mesh digest in the definition or through an input a catalog row sets. No input
deforms it: it may be placed by a rigid frame and unioned with generated geometry. It is never
in a `difference` operand: a definition whose own ops put it there fails to load, and one that
arrives through a `use` that evaluation expands is an evaluation error. Its bytes travel in the
file bundle or the content-addressed cache by digest, and the stamp lists the digest under
`dependencies.meshes` ([Supplied meshes](../spec-sketch.md#supplied-meshes)). Open details are
[Annex C](../spec-sketch.md#annex-c-open-items) item 51. Amended 2026-12-11 (maintainer): a
conformance run's pin list and mesh bytes are declared per vector file, in the optional top-level
members `pins` and `meshes` that all its cases share ([Vectors](../../spec/evaluation.md#vectors)).
The mesh object is exactly `{points, faceVertexIndices}` with at least one triangle; other bytes
are unresolved.

**Kernel.** The [segment-count rule](../../spec/ops.md#tessellation) and the
[mesh rules](../../spec/ops.md#meshes) ([0004](0004-numeric-determinism.md)) fix every mesh but a
boolean's. Ruled 2026-12-21 (maintainer): the evaluator makes those meshes itself, so `block`,
`extrude` and `revolve` bake the crate's own mesh rules, and a kernel serves booleans only. Before
0.5.0 a kernel also returned the meshes of these three ops, and bake rejected any that differed from
the rules. Bake passes the operands
placed and unrounded and rounds the result once, and a boolean with one operand left is that operand,
without a kernel call ([Annex C](../spec-sketch.md#annex-c-open-items) item 132). A boolean the kernel rejects
is an evaluation error; a boolean cancelled by a work budget leaves the instance pending
([0017](0017-resource-limits.md)). Which boolean outcomes count as rejection is in
[0004](0004-numeric-determinism.md#decision-outcome). For ifc-lite, the per-op mapping onto the
existing public geometry API is in the
[implementation plan](../implementation.md#geometry-through-the-public-api). `extrude_profile`,
which baking no longer needs, `subtract_operand`, `clip_mesh` and `union` have run natively and on
wasm32 on fixed cases
([ifc-lite#13003](https://github.com/LTplus-AG/ifc-lite/pull/13003)). `subtract_mesh` has no wasm32
parity case there, though ifc-lite's void router calls it. The ifc-lite adapter
(`rust/ifcx-kernel`) implements `difference` and `union`
([ifc-lite#14538](https://github.com/LTplus-AG/ifc-lite/pull/14538)).

### Consequences

* An evaluating exporter may write supported extrusions as `IfcExtrudedAreaSolid`; one that works
  from baked data writes the stored meshes ([0012](0012-ifc4-export.md)).
* The record schema is independent of any one kernel.
* The record schema does not wait on IFCX; only the stored mesh does.
* ifcx-param owns a record schema that may diverge from what IFC5 adopts.
* Moulded products can be shown in v1.0 through supplied meshes, but their parameters cannot
  reshape them; only generated geometry follows the inputs.
