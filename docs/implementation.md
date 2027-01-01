# ifcx-param in ifc-lite: implementation plan

Status: draft, December 2026. This plan covers the reference evaluator `ifcx-param` in this
repository and its integration in [ifc-lite](https://github.com/LTplus-AG/ifc-lite); it binds no
other implementation. The standard is described in the [proposal](proposal.md), the [spec
sketch](spec-sketch.md) and [ADRs 0001 to 0018](adr/README.md); ifc-lite decisions are in
[adr/implementation/](adr/README.md#implementation-decisions-ifc-lite). Paths under `rust/param/` and
`docs/examples/`, and files the text places in this repository, are here; every other path, with
its line numbers, is in ifc-lite. "Proposed" marks a file that does not exist yet.

Words used in their plain sense: a **module** is a unit of code with an **interface**
(what callers see) and an **implementation** (what they do not). A module has **depth**
when a small interface hides a lot of behaviour. A **seam** is the place where one module
can be swapped for another; an **adapter** translates between a module and the outside
format. **Leverage** is existing code we reuse; **locality** means one change touches one
module.

## Modules

```
            authoring surfaces (ADR 0020)
  text form | flex panel | MCP | grips (v1.1) | node graph (M5)
                     │ definitions (text or AST), values
                     ▼
  ┌──────────────────────────────────────────────────┐
  │ ifcx-param, rust/param (this repository)         │
  │ resolve + typecheck + resource profile → evaluate│
  │ evaluate(def, values, context) → records,        │
  │   properties, outputs, diagnostics, hashes       │
  │ bake(records, kernel) → meshes, outputDigest;    │
  │   the kernel makes the booleans only             │
  └──────────────┬───────────────────────────────────┘
                 │ Kernel trait (seam)
  ═══════════════╪═══════════════ below: ifc-lite
                 ▼
  rust/ifcx-kernel (adapter): implements Kernel
                 │ existing public decoder-free API
                 ▼
  rust/geometry (ifc-lite-geometry) → mesh
                 │
  ┌──────────────┴─────────────────────────────────────┐
  │ packages/param-runtime: bindings, order, cache,    │
  │ evaluator worker client, Evaluator implementation  │
  └──────┬───────────────────┬───────────────────┬─────┘
         ▼                   ▼                   ▼
  IFCX adapter         IFC export adapter    collab (Y.Doc keys)
  (packages/ifcx,      (packages/create,
   Evaluator interface) sibling emit modules)
```

| Module | Where | Interface | Owns | Status |
|---|---|---|---|---|
| `rust/param` (`ifcx-param`) | this repository | resolve, evaluate, migrate, bake; booleans through `Kernel` | language, units, reference math library, op graph, `use`, tables, limits, migrations, every ifcx-param hash, the mesh rules, the `Kernel` trait | expressions: lowering, typing, evaluation (m0a to m0f) |
| `rust/ifcx-kernel` (adapter) | ifc-lite | `Kernel` implementation | the only calls into `rust/geometry`: metres, `Profile2D`, failure mapping | exists, with `difference` and `union` |
| [`rust/geometry`](https://github.com/LTplus-AG/ifc-lite/tree/main/rust/geometry) (`ifc-lite-geometry`) | ifc-lite | existing public decoder-free API | meshing | exists |
| `packages/param-runtime` | ifc-lite | evaluate requests, preview, commit | binding graph, order, result cache, worker client, `src/ifcx-evaluator.ts` | exists (M0.5 d): worker client and `src/ifcx-evaluator.ts`; the rest proposed |
| [`packages/ifcx`](https://github.com/LTplus-AG/ifc-lite/tree/main/packages/ifcx) (IFCX adapter) | ifc-lite | `Evaluator` interface in parse options; key mapping | `ifcxparam::*` keys, `inputs-hash.ts`, baked-node verifier | extends existing |
| [`packages/create`](https://github.com/LTplus-AG/ifc-lite/tree/main/packages/create) (export adapter) | ifc-lite | IFC4 and IFC4.3 emit modules | types, maps, library references, keyed GlobalIds | extends existing |
| `param-ts` | this repository (path not chosen) | same data shapes as `rust/param` | second evaluator | proposed (M4 parity) |

What callers learn:

- Callers of `ifcx-param` learn one data shape (definition, values, context) and one result
  shape. They never see STEP, a mesher or composition.
- The IFCX adapter is the only place that knows IFCX keys. Unsettled IFCX alpha details
  (`null` versus `DELETE`, the post-alpha component form) stay there.
- param-runtime is the only place that knows evaluation order, caching and the worker.
- `ifcx-param` is the only place that turns records into meshes and `Kernel` calls,
  and the ifc-lite adapter is the only place that calls `rust/geometry` ([Kernel
  seam](#kernel-seam)).

`ifcx-param` is first published to crates.io as 0.1.0 after m0e, an intermediate M0 release with
the load side of the expression language ([publishing](#publishing-the-crate)). From this
repository, the npm package is first published at M1a as 0.x ([ADR 0020](adr/implementation/0020-authoring-surfaces.md#decisions-d1-to-d17));
the Python wheel, and the suite in both, follow in M1d. With the kernel-free core, only the ifc-lite adapter carries the
dependency weight of `ifc-lite-geometry` ([below](#engineering-risks)).

**Second evaluator.** `param-ts` is the second evaluator of
[ADR 0013](adr/0013-conformance-and-second-implementation.md). Milestone exits up to M3 need
`rust/param` and the suite. `param-ts` grows alongside; record-level parity over the whole
suite is an M4 exit. It shares the reference math library, so it does not count as an external
implementation; a formal submission needs one implementer outside ifc-lite to pass the
catalog suite.

**Hashing in two languages.** `rust/param` is the source of truth for every ifcx-param hash, with
one exception: readers without an evaluator need document digests, `inputsHash` and `outputDigest`
(the baked-node verifier) in TypeScript (`packages/ifcx`), so those hashes are also computed there.
`packages/ifcx/src/canonical.ts` (NFC plus blake3) is a different scheme. ifc-lite #12778 added the
TypeScript RFC 8785 canonicaliser (`packages/ifcx/src/param/jcs.ts`) and the shared vector file
(`tests/vectors/jcs/rfc8785.json`); the Rust one is `rust/param/src/jcs.rs` and passes a copy of
that file ([provenance](../rust/param/tests/vectors/jcs/PROVENANCE.md)). This exception sits
against ifc-lite's Rust-first rule. `param-ts` is a second exception, for the second evaluator
above.

## Seams and code paths

### Kernel seam

Conformance is decided on canonical records
([ADR 0013](adr/0013-conformance-and-second-implementation.md#decision-outcome)): an evaluator
passes on bit-identical records, and mesh comparison decides no pass. So the `ifcx-param` core
does not depend on ifc-lite. Amended 2026-12-07 (maintainer): meshes of representations without a
boolean are conformance values too ([Annex C](spec-sketch.md#annex-c-open-items) item 96).

Ruled 2026-12-21 (maintainer): `block`, `extrude` and `revolve` bake the crate's own mesh rules, and
`Kernel` serves booleans only ([ADR 0005](adr/0005-geometry-ops-emit-procedural-tier.md)). The spec
fixes those meshes point by point ([Solids](../spec/ops.md#solids-1)), so a kernel could only repeat
them. The core therefore makes every mesh a rule fixes: the outlines, placed by a profile's own
frame ([Placed outlines](../spec/ops.md#placed-outlines)); the caps ([Cap
triangulation](../spec/ops.md#cap-triangulation)); `revolve` tessellation under the segment-count
rule; and the transforms of supplied meshes.

The trait has one method per boolean, both on meshes in the object's frame:

| Method | Result |
|---|---|
| `difference(first, others)` | the first operand less every other |
| `union(operands)` | the union of the operands, without the supplied ones, which bake appends |

Each returns a mesh, `Rejected` with a reason, or `Pending` when its work budget trips. An empty
mesh is a valid result; one left by a failure is `Rejected`
([Geometry calls](../spec/ops.md#geometry-calls)). There are no default bodies. Clip planes
(v1.2) have no method yet.

`Evaluation::bake` makes one call for each boolean record with two or more operands left, an inner one
first. No operand is empty or a supplied mesh. A boolean with one operand left is that operand, with
no call. The operands are placed and not rounded, an inner result is passed on as it came, and the
outermost result is rounded once ([Numbers](../spec/ops.md#numbers)). What counts against `limitOutput` is in
[Counting a mesh](../spec/limits.md#counting-a-mesh) ([Annex C](spec-sketch.md#annex-c-open-items) items 132
to 134). The core checks the mesh it gets back: an index outside its points or a point that is not finite is
`kernelBoolean`. It cannot tell an empty mesh that a failure left from a valid one, or a plain merge from a
union, so the kernel has to reject those. It does not test whether a result is closed, wound right or free of
triangles without area. A host without a kernel implements both methods with `Rejected`, and bakes every boolean
with one operand left.

ifc-lite implements `Kernel` in an adapter crate, `ifc-lite-ifcx-kernel` in ifc-lite
`rust/ifcx-kernel` (M0.5 b0-i), over the published `ifc-lite-geometry`. Callers of the trait learn
meshes in, mesh or typed failure out; they never see `ClippingProcessor`, `GroupCut` or the kernel
budget. Another implementation brings its own kernel and still passes the suite. The cost is a trait
that must stay stable across `ifcx-param` minor versions.

### Geometry through the public API

The ifc-lite adapter calls what ifc-lite
[`rust/geometry`](https://github.com/LTplus-AG/ifc-lite/tree/main/rust/geometry) already exports.
The public `ClippingProcessor::new()` assumes metres (`length_unit_scale` 1.0, `epsilon` 1e-6,
`csg/mod.rs`) and its unit-scale constructor is crate-private (`csg/consolidate.rs`), so the adapter
must pass metres. It uses the `nalgebra` types `lib.rs` re-exports, not its own `nalgebra`
dependency:

| Op | Call | Where | Failure |
|---|---|---|---|
| `block`, `extrude`, `revolve` | none; `ifcx-param` makes their meshes ([Kernel seam](#kernel-seam)) | `rust/param/src/kernel.rs` | |
| `difference` | `ClippingProcessor::subtract_operand` (plain weld, boolean-operand path) | `csg/mod.rs` | some `GroupCut::Rejected` variants (`GroupReject` in `csg/group_cut.rs`), see below |
| clip planes | `ClippingProcessor::clip_mesh(&Mesh, &Plane) -> Result<Mesh>`; keeps front triangles and splits straddlers, does not cap the cut | `csg/mod.rs` | `Err` |
| `union` | `kernel::mesh_bridge::union` | `kernel/mesh_bridge.rs` | an unexpected empty mesh; a budget trip is pending, see below |
| `mesh` | none; `ifcx-param` transforms the supplied points and appends them, with no boolean ([Supplied meshes](spec-sketch.md#supplied-meshes)) | proposed | |

`subtract_mesh` (`csg/mod.rs`) applies the opening weld the void router needs; it serves host
openings from M2 and is not used for `difference`. `GroupCut::Cut` and `Retessellated` count as
success. `GroupCut` is `#[must_use]` (`csg/group_cut.rs`). `Rejected(NoOverlap)` (an empty operand
or one that misses the base's bounds) means result = base, and `Rejected(EmptyHost)` means result =
empty (`subtract_single` in `csg/mod.rs`): a hole that moves outside the body is a valid result.
`Rejected(BudgetTripped)` (same function) leaves the instance pending ([ADR
0017](adr/0017-resource-limits.md)). Only `Nonconforming`, `InvalidOutput` and `GateRejected` are
evaluation failures. The adapter decides by this variant, not by `take_failures()`: a trip records
`OperandTooLarge`, and a kept result can carry an informational note. A clip plane on a solid yields
an open mesh, so capping is adapter work or a later geometry API addition (joins cut nothing). The
kernel-level `subtract` and `union` return an
empty `Mesh` when the kernel budget trips (`kernel/mesh_bridge.rs`). `union` calls `budget::begin()`
first, and `kernel::budget::tripped()` is public and, outside an element scope, stays set until the
next `begin()` (`kernel/budget.rs`).

The one union entry for both `difference` and `union` is `kernel::mesh_bridge::union`
([ADR 0004](adr/0004-numeric-determinism.md#decision-outcome)), not `ClippingProcessor::union_mesh`
(`csg/union.rs`), which on a trip degrades to a plain merge. The adapter reads `tripped()` after
every `union` call, before it uses the mesh, and a trip leaves the instance pending: passed on, the
empty mesh would come back from `subtract_operand` as `Rejected(NoOverlap)`, which means result =
base. Without a trip, two empty operands give a valid empty mesh, and an empty mesh when either
operand encloses volume after the kernel's snap is a kernel failure (`kernelBoolean`); operands the
snap flattens are untested. A non-conforming arrangement is not detected: `union` discards the bit
`union_with_conformity` returns, and `subtract_operand` can return `Cut` or `Retessellated` for one.

`Profile2D` is public (re-exported from `lib.rs`), but the `profile` module is `pub(crate)`
(`lib.rs`), so `create_rectangle` and `create_circle` (`profile.rs`) are not reachable; the adapter
builds profiles itself. Mesh positions are `f32` (`Mesh::positions` in `mesh.rs`). None of these
calls is exported through `rust/wasm-bindings`. The program constructors stay crate-private
(`program/mod.rs`). There is no STEP fallback: the STEP re-mesh path refuses IFCX stores
(`remeshHeld` in `apps/viewer/src/lib/remesh/remesh-service.ts`).

[ifc-lite#13003](https://github.com/LTplus-AG/ifc-lite/pull/13003) ran `extrude_profile`,
`subtract_operand`, `clip_mesh`, both union entries and the `IfcRevolvedAreaSolid` processor on
fixed cases: wasm32-wasip1 and wasm32-unknown-unknown match aarch64 native bit for bit, and x86_64
Linux matched in that PR's CI ([M0 exit record](milestones/m0-exit.md)). The adapter itself is not
written.

### Evaluator interface and worker client

`@ifc-lite/ifcx` depends only on `@ifc-lite/data`, `@ifc-lite/mutations`, `@ifc-lite/pointcloud` and
`@noble/hashes` (`packages/ifcx/package.json`), and meshes through a small generated kernel
(`createImportedGeometryKernel` in `packages/ifcx/src/generated/imported-geometry-static.js`, wrapped
by `imported-kernel.ts`). It must not pull in the
full `@ifc-lite/wasm`. So `packages/ifcx` declares an async `Evaluator` interface in its parse
options. The implementing module is `packages/param-runtime/src/ifcx-evaluator.ts` (M0.5 d), which
depends on `@ifc-lite/ifcx` types and wraps the worker client. Loaders (viewer ingest, CLI) inject
it. The `evaluator` option goes on `IfcxParseOptions` (`packages/ifcx/src/parse-result.ts`) so it
reaches all three entries; PRs c and d below stage its export. With none injected, a reader shows
baked geometry and compares
`inputsHash`, computed by `packages/ifcx/src/param/inputs-hash.ts` (M0.5 c). These loaders inject
none: `loadIfcModelFromBytes` in `packages/mcp/src/loader.ts`, `elementsFromIfcx` in
`packages/clash/src/adapters/ifcx.ts`, and the two `parseIfcxViewerModel` calls in `startCollab`
(`apps/viewer/src/store/slices/collabSlice.ts`): the owner seed, and the parser passed to
`createRoomReconstructor`, which `reconstructSlot` in `apps/viewer/src/lib/collab/room-reconstruct.ts`
calls.

The geometry worker pool does not fit: it serves one streaming STEP load (module docs of
`packages/geometry/src/geometry-parallel.ts`). IFCX parses on the main thread through a dynamic
import of `@ifc-lite/ifcx` (`parseIfcxViewerModel` in
`apps/viewer/src/hooks/ingest/viewerModelIngest.ts`). The client follows `RemeshClient`
(`packages/geometry/src/remesh/remesh-client.ts`): one long-lived worker, answers in request order,
a deadline that kills the worker because a wasm call cannot be interrupted. Files
`evaluator-client.ts`, `evaluator-protocol.ts`, `evaluator.worker.ts` and `evaluator-core.ts` under
`packages/param-runtime/src/evaluator/` mirror the four `remesh-*` files in
`packages/geometry/src/remesh/`. Requests carry definition bytes by digest, resolved values and
context, and the bake profile; results carry meshes as typed arrays, the derived record and
diagnostics.

### One evaluation seam in a shared finalize step

In `packages/ifcx/src/index.ts`, `parseIfcx` composes with `composeIfcx` and repeats the extraction
phases inline, `extractImportedScene` included. `parseFederatedIfcx` and `addIfcxOverlay` compose
with `composeFederated` and end in the synchronous `finalizeFederatedResult`. M0.5 extracts one
async finalize that all three call and puts the seam there: after composition, before
`extractImportedScene`. Evaluated meshes are appended as `MeshData`, not re-encoded as
`usd::usdgeom::mesh` nodes. For a re-evaluated occurrence the finalize step masks the occurrence's
reference to its stale baked node in the extraction view, so `node_reply` in
`rust/imported-geometry/src/graph.rs` does not extract it a second time; it never removes the baked
node, which other occurrences may share. An evaluator failure degrades to the stored body plus a
diagnostic. `addIfcxOverlay` keeps its rollback, which also covers errors thrown in finalize; its
finalize call becomes `return await` so an async rejection reaches that `catch`. The shared core returns the
`IfcxParseResult` fields; the federated wrapper adds `pathToLayers`, opinions and `layerStack` in
`finalizeFederatedResult`. `parseIfcx` runs `extractGeoreference` before compose reports 100% and
the federated path after it, so `parseIfcx`'s progress order may shift by one event. Moving the
phases out shrinks `index.ts`, so PR a lowers its entry in `scripts/module-size-allowlist.txt` with
`pnpm lint:module-size-baseline`.

### How the viewer loads layers

The viewer never calls `addIfcxOverlay`; `packages/parser/src/index.ts:99` only re-exports
it. A layer commit goes through `addIfcxOverlays`
(`apps/viewer/src/hooks/useIfcFederation.ts:415`, called from
`apps/viewer/src/lib/layers/draft-workflow.ts:27`), which re-runs `loadFile` as a primary
reset with the whole stack (`useIfcFederation.ts:476`). `loadFile` composes through
`composeIfcxViewerModel` (`apps/viewer/src/hooks/useIfcLoader.ts:1002`,
`apps/viewer/src/hooks/ingest/federatedIfcxComposition.ts:34-40`), which calls
`parseFederatedIfcx`. Every commit re-parses, recomposes and re-uploads the model. M0
measures that cost; if it misses the target set at M0.5, M1c adds incremental recompose.

### Layer hashing, bake and verification

Derived records, `baked` markers and mesh payloads are ordinary layer data, so canonical
layer hashing (`packages/ifcx/src/canonical.ts`) is unchanged. `BAKE_STRIPPED_PREFIXES`
(`packages/ifcx/src/bake.ts:28`) strips `ifclite::derived`, which `ifcxparam::derived`
does not match; a test will pin that. `materializeNode` (`bake.ts:86`) resolves `inherits`
into plain attributes; a param-aware path will keep the type node, the occurrence's
`inherits` and own attributes. One verifier, `checkBakedNodes`
(`packages/ifcx/src/param/baked-nodes.ts`), recomputes each baked child's digest against its path,
marker and record within the points of `limitMesh`. It runs on every load, when the CLI publishes a
layer and when a collaboration room is seeded. A mismatch is reported, and that geometry stays
visible but is kept out of analysis and export
([#14357](https://github.com/LTplus-AG/ifc-lite/pull/14357)). The merge rule lands in
`packages/merge/src/component-state.ts`.

### IFC export adapter

No IFCX to STEP writer exists. `rust/export` re-serialises a parsed STEP buffer,
`packages/export` overlays a source buffer, and `rust/export/src/ifc5.rs` goes the other way.
The only from-scratch STEP writer is `IfcCreator` (`packages/create/src/ifc-creator.ts:75`).
It emits `IfcRelVoidsElement` (`:2680`), `IfcRelAssociatesMaterial` (`:2173`),
`IfcMaterialLayerSet` (`:1672`), `IfcRelNests` (`:1880`) and, through
`ifc-creator-relationships.ts:72`, `IfcRelFillsElement`. Its product bodies are
`IfcExtrudedAreaSolid` (`:481`, `:2395`); its only tessellated body is the IFC4X3 terrain
`IfcTriangulatedIrregularNetwork` (`ifc-creator-terrain.ts:166`), and it has no general
`IfcTriangulatedFaceSet` writer, no type products, `IfcRepresentationMap`, `IfcMappedItem`, `IfcRelDefinesByType`, library references,
classification references, `IfcMaterialLayerSetUsage` or `IfcMaterialProfileSet`.
`Placement3D` cannot express a mirrored transform (`packages/create/src/types.ts:23-27`) and
`GuidSource` takes no arguments (`types.ts:619`), so it cannot mint keyed GlobalIds.
`ifc-creator.ts` is at its 2804-line budget (`scripts/module-size-allowlist.txt:160`), so
additions go in sibling `ctx.emit` modules. `@ifc-lite/create` depends on `@ifc-lite/export`
(`packages/create/package.json:25`), so the adapter cannot live in `packages/export`.

### Collab and merge

Parameter values are ordinary attributes in the per-entity `attributes` map
(`packages/collab/src/doc/schema.ts:61`). Concurrent edits to different parameters merge; the same
parameter is last-writer-wins. A merge that changes a node's inputs keeps its derived record and
marks it stale; the rule lands beside the skip of `ifclite::derived`
(`packages/merge/src/component-state.ts:257`). Publish scopes come from the last key segment
(`packages/cli/src/commands/layer-publish.ts:92-95`), so a rebake asks for `model.mutate:derived`
and `model.mutate:mesh`; a writer allowed to edit a node's parameters holds those two scopes for
that node and its baked children. The Y.Doc holds geometry references only
(`packages/collab/src/doc/geometry.ts:4-10`). The IFCX seed copies every attribute except the
tombstone (`packages/collab/src/snapshot/from-ifcx.ts:149-166`), so stripping mesh payloads from the
seed is an M1c work item. `packages/collab/src/geometry/parametric.ts` and `determinism.ts` are a
second TS mesher, public through `packages/collab/src/geometry/index.ts:8-9`; M1c deletes both and
the `'parametric'` member of `GeometryType` (`packages/collab/src/doc/geometry.ts:16`), with a
changeset and an update of `scripts/api-surface.json` (ifc-lite guidelines).

### Type nodes and properties in ifc-lite

Done in M1a. ifc-lite takes type classes from the IFC schema tables, so the basin and elbow type
nodes in `catalog-products.ifcx` are types with their `DefinesByType` links, and shows the stored
input values as one read-only property set, `IfcxParam_Values`; the other `ifcxparam::` keys no
longer appear as properties ([#14254](https://github.com/LTplus-AG/ifc-lite/pull/14254)). Geometry
under a type node is drawn at its occurrences only
([#14261](https://github.com/LTplus-AG/ifc-lite/pull/14261)).

### Hosts, joins and diagnostics (v1.1, v1.2)

hello-wall (`apps/viewer/public/samples/hello-wall.ifcx`) stores the wall already cut, and invisible
frames are not eligible for meshing (`node_reply` in `rust/imported-geometry/src/graph.rs`), so
ifc-lite subtracts nothing at load. M2 adds `BodyBase`/`Body` cutting as in [ADR
0009](adr/0009-object-interface-anchors-ports-voids.md). The wall-join module writes STEP and
refuses IFC5 (`wallJoinRefusal` in `apps/viewer/src/store/slices/mutation-wall-joins.ts`), so M3
adds an IFCX-native join seam. The Rust layer slicer (`material_layer_index.rs` in `rust/geometry`)
refuses layers with offsets or taper, which M3 layer sets need. `rust/param` diagnostics go to the
load diagnostics and the property panel. `IfcxParseResult` has no diagnostics field
(`packages/ifcx/src/parse-result.ts`) and the IFCX branch never sets `loadDiagnostics`
(`apps/viewer/src/hooks/useIfcLoader.ts` sets it only from the STEP stream), so PR c adds a
`diagnostics` field. `useIfcLoader.ts` is near its budget (its entry in
`scripts/module-size-allowlist.txt`), so IFCX milestones, evaluator injection and diagnostic
plumbing go in `hooks/ingest/viewerModelIngest.ts` or `federatedIfcxComposition.ts`.

### Importers and CLI (M1b)

The ETIM MC importer reads a manufacturer's MC data into a definition's classification,
inputs, ports and a catalog package. A batch CLI writes catalog rows and bakes them into IFCX
type nodes without a viewer. IFC type recovery (M5) lifts `IfcTypeProduct` with
`IfcParameterizedProfileDef` content and repeated mapped geometry into definitions where the
mapping is exact. All three are ifc-lite tools; the standard defines only the host exchange
contract ([ADR 0014](adr/0014-importers.md)). Formula parsing must be bounded and must never
interpolate text into a host expression; no parser does this yet.

### Leverage

In ifc-lite: the kernel's public decoder-free API; IFCX composition with `inherits`
(`packages/ifcx/src/composition.ts`); the layer model; the
`RemeshClient` worker pattern; GPU instancing (`packages/renderer/src/gpu-instance-pool.ts`),
which IFCX ingest does not use yet; the viewer's grip and property-card patterns; the flow
node graph; the MCP tool surface; `IfcCreator` for STEP output.

## M0 specification deliverables

M0 writes the normative text and vectors; the [spec sketch](spec-sketch.md) shows the shapes. How
the M0 exit criteria were run is in the [M0 exit record](milestones/m0-exit.md).

0. **ISO 16757 comparison (before any language detail is frozen).** Author a manufacturer's
   VDI 3805 rectangular silencer as an ifcx-param definition and measure what
   [the proposal](proposal.md#iso-16757-and-vdi-3805) lists. Confirm the envelope mapping to the
   ISO 16757-2 space types in [Envelopes](spec-sketch.md#envelopes). The manufacturer's silencer
   was transcribed and checked outside this repository, since the manufacturer's terms keep it out
   ([research note 10](research/10-iso-16757-comparison.md)); the committed
   [splitter-silencer.json](examples/splitter-silencer.json) is a synthetic stand-in with invented
   names and values. The ISO texts are read from public previews only, and the ISO 16757-5
   silencer example is dropped ([M0 exit record](milestones/m0-exit.md)).
1. **Reference math library.** Decided: a hand port of fdlibm for `sin`, `cos`, `tan` and
   `atan2`, recorded in [ADR 0004](adr/0004-numeric-determinism.md) from the experiment in
   [research note 09](research/09-maths-library-experiment.md); pxfm 0.1.30 was rejected. Ship
   it as Rust source and as a small wasm module that `param-ts` loads.
2. **Wire schemas.** Versioned schemas for definition and data package documents, both
   identified by `id` and `version`, with `form: source | canonical`, required and optional
   keys, unknown fields, and which fields take expressions. A standalone core schema for
   the fixed carrier keys and the exact generated-schema projection.
3. **Text grammar and lowering.** Lexing, escapes, precedence, member paths, lists,
   records, lambdas, and the [lowering rules](../spec/grammar-and-lowering.md#lowering) already decided:
   literals to `lit` with SI double and dimension, minus folded into literals, enum members
   to typed `lit`, names to `ref`, and unit names per [lowering rule 6](../spec/grammar-and-lowering.md#lowering).
4. **Type and numeric annex.** Operator signatures, branch unification, integer overflow,
   floor division, signed zero, the `deg` constant, `pow` multiplication order, and the
   full unit table with catalog units and a compound-unit grammar (`kg/m3`, `W/(m2.K)`);
   temperature differences only. Written in [Types and numerics](../spec/types-numerics.md).
5. **Builtin catalogue.** Overloads, `lookup` (role `lookup` columns only; key order, ties,
   misses), the `format` pattern grammar with round-half-even on the exact decimal,
   `roundTo`, `approx`, `isSet`, golden boundary vectors. Written in the
   [Builtin catalogue](../spec/builtins.md).
6. **Value resolution table.** Own versus inherited scope, multi-inheritance conflicts,
   optional inputs and `null` cells, precedence of defaults, rows, slot values and
   overrides, no-row and ambiguous-row behaviour, migration order, with error codes and a
   fixture bundle. Flex cases run without carrier row validation.
7. **Evaluation order and diagnostics.** One typed DAG across derived values, ops and
   bindings; stable error codes and field paths; no partial writes.
8. **Op catalogue.** Every v1.0 op, the `mesh` op included, with fields, defaults, id rules, `when`, `switch`, the
   success and failure variants of each geometry call, and revolve orientation. It fixes the
   [segment-count rule](../spec/ops.md#tessellation) and the [mesh rules](../spec/ops.md#meshes).
9. **Transform equations, identity fixtures and use-site addresses.** Matrix convention,
   reflection and winding per record kind; canonical name bytes for child paths and
   GlobalIds, repeat keys included.
10. **Hash preimages and record schema.** Exact bytes for both digests, `inputsHash`,
    `sourceHash`, `outputDigest` over own attributes in layer-composed form, the stamp's
    `dependencies`, the body key and baked paths; vectors for a metadata-only repin,
    inherited values, nested versions per use site, data packages and bake profiles.
11. **Worked example vectors.** Records and material partition for the basin and the elbow.
12. **Expression and structure limits.** Counting rules and the static recurrence with the numbers of v1.0;
    vectors generated from the table. The op weights are measured.
13. **RFC 8785 canonicaliser** in Rust and TypeScript, gated on one shared vector file. The
    TypeScript one merged in ifc-lite #12778; the Rust one is `ifcx_param::jcs`, which passes a
    copy of that file and a number corpus checked against V8.
14. **Kernel `union` budget trip.** Prove with a test that `union` followed by
    `budget::tripped()` distinguishes a trip from an empty result; change the kernel only if
    it does not. Done in ifc-lite #12755.
15. **Settable-attribute allowlist.** The closed per-class list of IFC attributes `ifc.type`
    and `ifc.occurrence` may set ([Annex C item 7](spec-sketch.md#annex-c-open-items)); M1d
    export uses it.

M1b adds tables, packages, ports and the baked-only port validation contract. M1d confirms the
draft [export mapping](export-ifc4.md), publishes an expected IFC4 export of the catalog example
with its IDS, pins the validation rules version and checks the IFC4 export against the
EN 17549-2 subset ([acceptance](export-acceptance.md)).
M2 adds host cut fixtures, 2D, datums, view cuts, the 1.1 ops and builtins; M3 paths, joins and `profileSet`; M4
generative identity.

## Milestones

Sizes S, M, L, XL. No calendar is set.
Every milestone ends with conformance cases, an example file and an ifc-lite demo.

### Export acceptance bar

The M1d exit uses the [export acceptance](adr/0012-ifc4-export.md#export-acceptance)
criterion plus one ifc-lite check: two exports of the same model give identical GlobalIds.

| M | Release | Scope | Exit criteria | Size | Main cost |
|---|---|---|---|---|---|
| M0 | v1.0 | The [M0 deliverables](#m0-specification-deliverables), starting with the ISO 16757 comparison; PRs m0a to m0e in this repository building `ifcx-param` for expressions, units and errors with the reference math library; conformance runner; then m0f, the Rust expression evaluator, a follow-up PR inside M0. Risk reducers, in ifc-lite: commit cost through `addIfcxOverlays` on an existing IFCX stack; a wasm32 check of `extrude_profile`, `subtract_operand`, `clip_mesh`, `union` and a prototype revolve against native; a TS test that two payloads at one body key get different baked paths. The wasm32 check has run ([ifc-lite#13003](https://github.com/LTplus-AG/ifc-lite/pull/13003), with the production revolve instead of a prototype). | ISO 16757 comparison reported. Math library chosen and recorded, licence checked. Crate on crates.io with an API snapshot. Rust passes the expression, unit, error and expression-limit suite. Grammar round-trips every v1.0 example. The wasm32 report says which ops the API serves; uncovered ops move to the release that needs them. Degraded-boolean policy decided ([ADR 0004](adr/0004-numeric-determinism.md#decision-outcome)). Commit cost recorded. | L | Language breadth; math library |
| M0.5 | v1.0 | Vertical slice: one extrude definition, two length inputs, no tables, delivered as the [PR list](#m05-pull-requests). ifc-lite PRs b through e use the published 0.2.1 slice API: `Definition::load`, `Definition::evaluate`, `Evaluation::bake` and `Evaluation::derived`. Informal engagement with the IFC5 group follows the viewer demo. | Every PR passes its gates. A value edit re-evaluates in the ifc-lite viewer. Determinism pins on x86_64, arm64 and wasm32 ([where compared](#m05-pull-requests)): the slice's records from b0, its geometry from b0-i. IFCX load probe numbers, before and after the change. A Linux commit-cost run with an A/A ([carried from M0](milestones/m0-exit.md#commit-cost-provisional)). Targets set from them. | M | wasm surface, worker, finalize refactor |
| M1a | v1.0 | Core: definitions, typed and optional values with allowed lists and segmented steps, core and generated schemas, `use`, the `mesh` op and embedded meshes, materials, `when` and the `switch` op, geometric types, parameter ids, `ui`, classification, hashes and stamp dependencies, baked bodies, stale handling, `checkBakedNodes`, resolution and trust, resource profile with measured op weights and watchdogs. Revolve tessellation. Extension shape checks and duplicate-key rejection; stale detection from composed inputs, placement and stamps; root filtering of removed nodes. Authoring: the 0.3.0 [release scope](#publishing-the-crate), npm package 0.x, read-only MCP tools with a standalone server, agent skill, first authoring eval (lever handle). The [M1a tracker](https://github.com/LTplus-AG/ifcx-param/issues/34) carries the 2026-12-07 follow-ups beyond the viewer slice. ifc-lite: `packages/mcp` registers the tools, definition diagnostics with source ranges in the code editor, MEP type classes as types, type-node geometry suppressed, parameter values as properties, `unverified` reader status in the viewer. | A definition without tables renders as instances via `loadFile` at `models.size` 1 and N. Stale detection by `inputsHash` without an evaluator. Rust passes the record suite for M1a scope. Every M1a semantic limit has a case. `catalog-products.ifcx` read baked-only: `DefinesByType` for its MEP types, verifier passes, zero reference validator errors. Nothing here needs M1b. | XL + L | Breadth of the core and the record suite |
| M1b | v1.0 | Catalog: tables and data packages, `lookup`, package identity checks, ports with codes and cable fields, baked-only port validation contract, `Clearance` envelopes with `cutOut`, catalog roles and accessories, `frameConvention` lint, package splitting. Three ETIM MC reference definitions, for classes this project chose, marked as its own examples (decided 2026-12-22; before, a third party was to pick them). ETIM MC importer (exchange format unverified). Batch CLI that writes rows and bakes types. Authoring evals over the v1.0 examples. Draft host exchange contract schema (not part of v1.0). Legal review of the output grant before the first published definitions. | `catalog-products.ifcx` evaluates and its stamps match. A package change (article, GTIN, status) repins type nodes and changes no definition pin and no `sourceHash`. The basin and its package render in the viewer. Three ETIM MC definitions pass their flex cases; the importer and the batch CLI produce them from MC data. Contract draft published. | L | Table semantics, ETIM mapping, importer |
| M1c | ifc-lite product work | Runtime and collab, alongside or after the v1.0 work: binding graph, cache, CRDT merge and scope rules, seed without mesh payloads, deletion of collab `parametric.ts` and `determinism.ts`, IFCX instancing in ingest, incremental recompose if commit cost misses. | A parameter edit merges across two peers. Equal baked nodes upload once. Commit cost meets the M0.5 target. | L | Recompose and instancing |
| M1d | v1.0 | The draft [export mapping](export-ifc4.md) confirmed first; an expected IFC4 export of the catalog example published with its IDS; the validation rules version pinned; export applying the M0 settable-attribute allowlist, and ISO 10303-21 string encoding; IFC4 and IFC4.3 export in sibling modules beside `IfcCreator`, checked against the EN 17549-2 subset; viewer flex panel; instance placement tools through ifc-lite's draft layers, never publishing; wheel with a baked layer writer ([ADR 0022](adr/implementation/0022-python-exposure.md)), with the suite in it and in the npm package. **v1.0 is announced at this exit, after M1a and M1b.** | The [export acceptance bar](#export-acceptance-bar) holds for the v1.0 reference definitions (basin, elbow, three ETIM MC classes). | L | `IfcCreator` gaps |
| M2 | v1.1 | Hosted openings: parent hosting, `BodyBase`/`Body` cutting, cut pending detection from composed voids, placements and cut stamps, keeping the old host body until the party that wrote the host recuts, datums, voids, the ops `place`, `mirror` and `element` and the builtins `switch`, `len`, `at`, `sum` and `flatten`, with their specification (what the ops produce, the builtins' signatures, empty `sum`; [Annex C](spec-sketch.md#annex-c-open-items) items 4 and 6), keyed `repeat` producing shared-use children, authored 2D, grips, and a native and wasm32 parity case for `subtract_mesh` ([uncovered in M0](milestones/m0-exit.md)). Tests datums on a set of door, window and casework products, not yet chosen. | A door in a plain IFCX wall cuts it, re-cuts on move and thickness change, and exports uncut with openings. Plan symbol from authored 2D. Datum report. | XL | Mesh-operand booleans, re-cut writer |
| M3 | v1.2 | Paths and path functions, `get`, lambdas with `range` and `map`, `sweep`, `sweepLayers`, `polyline3`, the `Axis` identifier, layer and profile sets, `level` and `joins` contexts, join records, IFCX-native join seam. | Wall and railing along a polyline; L joins resolve in evaluation; `sourceHash` changes when a neighbour does. | L | Sweeps, joins |
| M4 | v1.3 | `repeat` over `element`, frame datums with `in`, `rotate`, and lists of scalars as inputs; curtain wall, stair, stud frame. Report the cases the core cannot express. | Data on a generated panel survives a count change. `param-ts` at record-level parity over the whole suite. | L | Identity rules; second evaluator |
| M5 | after v1.0, each item with the release that needs it | Static index, yanks, upgrade tool with migrations, signing and authenticated revocation, IFC2x3 export, node graph round trip, MCP publish with confirmation, table editor, final host exchange contract, IFC type recovery. | A definition published, pinned, upgraded and migrated across two versions. A host exchange document loads as a definition with baked types. IFC2x3 export opens in a third-party viewer with stated losses. | XL | Index, migrations, importers |
| M6 | after the gate | Proposal to buildingSMART: spec, suite, implementations, key rename migration. | The conditions [before a formal submission](proposal.md#before-a-formal-submission) are met. | M | Process and review |

### Later work from the reference definitions

Gaps that the [reference definitions](../reference/README.md) showed. None is in v1.0:

* fields on a port for a range: the least and greatest voltage and conductor size;
* a flag on a port whose direction the source of the data does not state;
* a value of an `ifc` attribute for each IFC schema, such as `RECHARGER` in IFC4.3 and `USERDEFINED` in IFC4;
* short and long article texts, and `property` cells with a text in several languages;
* a coordinate as one `point` input in place of three lengths ([Annex C](spec-sketch.md#annex-c-open-items) item 37);
* a warning for a GTIN with a wrong check digit, once the npm tools check a data package by itself;
* a tool command that copies a definition and its catalogue under new ids, to start one from a template;
* `bounds` in the `expect` of a flex case, so that a definition tests its own geometry;
* a field on a port for the length that goes into the other part, such as the insert end of a duct valve;
* the `flow` of a port as an expression, for a catalogue whose products do not all have the same inlet;
* a property on a port, so that a value of one port needs no name of its own on the object;
* a field on a port for the kind of joint, such as an outside thread or a flange, where the source names no connection type;
* values on an enum member that an expression can read, in place of a `lookup` table with a row for each member;
* an arc in the outline of a profile, with a stated number of segments;
* standard properties by IFC version, for one that is `NominalCapacity` in IFC4 and `TankNominalCapacity` in IFC4.3.

### Later work

Points that a later release takes up, apart from those in the [Milestones](#milestones) table, in
[Annex C](spec-sketch.md#annex-c-open-items) and in the
[M1a exit record](milestones/m1a-exit.md#open-m1a-items).

After 0.5.0 of the crate, without a breaking change:

* a provided method on `Kernel`, such as `begin_instance`, that does nothing by default. Bake calls it
  before the first call of an instance, so a kernel can bound the instance and not only each call
  ([Watchdogs](../spec/limits.md#watchdogs-and-per-file-limits)).

Before v1.0:

* at the release of v1.0, `spec/tools/check.mjs` pins the digests of
  [core-1.ifcx](../spec/schemas/core-1.ifcx) and [generated-1.json](../spec/schemas/generated-1.json),
  so that a published version cannot change
  ([Schema versions](../spec/wire-schemas.md#schema-versions)).
* the ifc-lite kernel adapter: whether a union that `union_with_conformity` reports as
  non-conforming counts as degraded, and a test of operands that the kernel's snap flattens
  ([Geometry through the public API](#geometry-through-the-public-api)).

For v1.1 (M2):

* load vectors for the `element` op: each `element.ifc` attribute is checked against the op's own class
  and scope, as the root `ifc` maps are today;
* the name limit covers the `targetView` of a representation nested in an `element`. The walks in
  `rust/param/src/definition/names.rs` and `docs/examples/tools/lower.mjs` read the top-level list only,
  and have to tell a nested list from a switch case or an envelope of that name;
* a style in the name of a 2D baked child. Item 28 gives each style a child, and the names have no part
  for it, so two styles of one representation would share a name;
* vectors for `contextField` and `contextUnbound`, and in v1.2 for `limitListLength` at evaluation: no
  release before has a construct that raises them there.

## Publishing the crate

`ifcx-param` is its own Cargo workspace (the root `Cargo.toml`). It was first published as 0.1.0
after m0e, an intermediate M0 release. 0.1.0 lowers, types and prints
expressions and decides their load errors and literal values. The expression suite's evaluation
cases need the Rust expression evaluator, m0f, which follows m0e as a PR inside M0. With m0f
merged, and lowering bounding `limitDigits`, `limitUnitNames` and `limitExponent` under their own
codes, Rust passes the expression, unit, error and expression-limit suites: every `Limits`
expression case. The `Limits` document cases wait for document loading. m0f and the limits
follow-up have no release of their own and ship in 0.2.0. m0e removed `publish =
false`, packages the licence text and commits an API snapshot (`rust/param/public-api.txt`, a `cargo
public-api` dump checked in `.github/workflows/ci.yml`); `cargo semver-checks` against the last
published version starts with the release after, when a baseline exists. A maintainer does the first
publish by hand, since a new crate's first publish cannot use trusted publishing; later releases
publish from a tag through trusted publishing (proposed). While the version is 0.x a minor bump may
break the API, and ifc-lite takes each bump in one integration PR.

ifc-lite depends on published versions only. A git or path dependency would break its crate
release: `ifc-lite-wasm` is published, and a published crate's dependencies must already exist on
crates.io (the `ifc-lite-landxml` comment in `CRATES`, ifc-lite
[`scripts/lib/crates-io.mjs`](https://github.com/LTplus-AG/ifc-lite/blob/main/scripts/lib/crates-io.mjs)).
`ifcx-param` is a registry dependency there, not a workspace member, so it is not in `CRATES`. The
adapter crate `ifc-lite-ifcx-kernel` (M0.5 b0-i, [Kernel seam](#kernel-seam)) is a
`publish = false` workspace member until the PR that first publishes it, as `rust/param` was in
ifc-lite #12756: an unpublished `CRATES` entry makes `check:rust-semver` report `NO_BASELINE`. That
PR adds it to `CRATES` ahead of `ifc-lite-wasm` and raises both `CRATE_FLOOR` constants, because
`publishAllCrates` in `scripts/release-crates.mjs` stops at the first failed publish.

| `ifcx-param` | Contents | First consumed in ifc-lite by |
|---|---|---|
| 0.1.0 | m0a to m0e: parser, units and types, maths library, conformance runner (unstable, behind a feature); the load side of the expression suite; an intermediate M0 release ([above](#publishing-the-crate)) | nothing; ifc-lite takes no M0 dependency |
| 0.2.0 | m0f: the expression evaluator; M0.5: the slice evaluator on it, hashes, the `Kernel` trait (b0) | nothing; PR b0-i takes 0.2.1 |
| 0.2.1 | `kernel::spec_mesh`, the `block` and `extrude` mesh bake checks, made stable for the adapter | ifc-lite PRs b0-i and b |
| 0.3.0 | M1a: the wasm document API module (D16) with JavaScript bindings, the loader and `flex` (D1), compound units in expression text and the `unsupported` registry code (D15), and expression-text offsets through type checking and evaluation (D5) ([ADR 0020](adr/implementation/0020-authoring-surfaces.md#decisions-d1-to-d17)) | An M1a ifc-lite integration PR |
| 0.4.0 | M1a: the rest of its evaluator (`use`, slots, `group`, `switch`, `repeat`, `polygon`, `revolve`, `mesh`, lookup tables, shared children, value resolution, per-file limits), and the first release of the npm package, with the authoring tools, the MCP server and the agent skill | The M1a ifc-lite integration PRs |
| 0.5.0 | Breaking: the crate bakes `block`, `extrude` and `revolve` itself, and `Kernel` has `difference` and `union` only ([Kernel seam](#kernel-seam)). Also `difference` and `union`, op weights and new limits, and of M1b: data packages, tables that check themselves, type nodes written from rows and checked against them, accessories, `cutOut` envelopes, the port digest, six more value types. npm: `typeNode`, `checkPackage`, the check of data packages, the `frameConvention` lint and a time limit for each call of the MCP server ([changelog](../rust/param/CHANGELOG.md)) | The integration PR that moves the adapter to the new trait |
| 0.6.0 | Breaking: the rules decided on 2026-12-22 (`bakeProfileDigest` in the derived record of an object with a definition, `notNfc`, `rowMismatch`, `sharedHidden`, the dimension of a `displayUnit`) and the shape of derived records. Also `ui` and `ifc` in the result of `flex`, a `typeNode` that evaluates the type node, the check of generated children, a list of the materials whose node is missing, and the layer writer behind a feature. Of M1d: the Python package, which is not on PyPI yet ([changelog](../rust/param/CHANGELOG.md)) | The integration PR that writes derived records with `bakeProfileDigest` |
| 0.6.1 | Composing takes less time and memory where many nodes inherit the same attributes. Results, errors and limits are those of 0.6.0 ([changelog](../rust/param/CHANGELOG.md)) | The PR that moves the pinned version |
| one minor version per later milestone | that milestone's evaluator scope | that milestone's integration PRs |

The npm package (0.x from M1a) and the Python wheel (M1d) are built from this repository and carry
the kernel-free evaluator, and from M1d the suite. The wheel adds a baked layer writer; the
crate meshes everything but a boolean
([ADR 0022](adr/implementation/0022-python-exposure.md)). ifc-lite's wasm links `ifcx-param` from
crates.io and the adapter from its own workspace. Its `packages/mcp` registers the tool functions
of the npm package, which run on that package's own wasm, as the viewer's definition editor does
([D2](adr/implementation/0020-authoring-surfaces.md#decisions-d1-to-d17)).

## M0.5 pull requests

In this order. **Lands in** says which repository takes the PR.

PRs into this repository pass its own checks, called **CI** in the table:

- the `Rust` checks of `.github/workflows/ci.yml` on ubuntu-latest (x86_64), macos-latest (aarch64)
  and windows-latest: `cargo test --workspace --locked`, and on ubuntu also `cargo fmt --check`,
  `cargo clippy --workspace --all-targets --locked -- -D warnings` with the determinism bans in
  `clippy.toml` (FMA, platform `libm` functions, `HashMap` and `HashSet`), the wasm32 build, and
  the tests on `wasm32-wasip1` under wasmtime;
- the `Docs and examples` job: `verify.mjs` on each example, `selftest.mjs`, `check-lowering.mjs`,
  `check-settable.mjs`, `check-reference.mjs` on `reference/`, the wire schema check, the resolution
  vectors, the mesh, frame and identity vectors, offline link check;
- the [merge rule](../AGENTS.md#pull-requests): record the local correctness review on the PR for
  the exact head commit. Squash after CI passes and every review thread is answered and resolved.

m0d, the first PR with numeric tests, added the wasm32 test run to `ci.yml`. This repository's CI
compares determinism pins on x86_64, aarch64 and wasm32: the maths vectors from m0d and, from b0
on, the slice's evaluation records. Geometry pins come from b0-i and are compared under ifc-lite's
determinism rules.

PRs into ifc-lite pass ifc-lite's checks (its `package.json` and guidelines) and merge through its
queue. ifc-lite runs its revert oracle on every frontend or Rust PR unless the maintainer-only
`revert-oracle-exempt` label is set (`revert-oracle` job in `.github/workflows/test.yml`). A
whole-crate revert is INCONCLUSIVE for Rust (`classifyDiff` in `scripts/lib/revert-oracle.mjs`) and a
behaviour-preserving refactor is UNOBSERVED, so every ifc-lite PR below that needs it commits an
oracle manifest, `tests/evidence/<slug>/oracle.json` with a patch (issue 7955: `key` an added
production file, `mutation`, `test`; `discoverOracles` in `scripts/revert-oracle-discover.mjs`).

| # | PR | Lands in | Size | Gates |
|---|---|---|---|---|
| m0a | Crate skeleton, workspace, CI | this repository | ~250 lines | **Done.** Built in ifc-lite #12756 as `ifc-lite-param` and moved here as `ifcx-param` 0.1.0, unpublished |
| m0b | Lexer, parser, lowering, printer; starts from `docs/examples/tools/lower.mjs` as the reference and is gated on M0 deliverable 3 | this repository | m0b to m0f: 4,000 to 6,000 lines together | CI; round trip of every v1.0 example; each dependency declared in the PR that first uses it |
| m0c | Units, type rules, error model | this repository | | as m0b |
| m0d | Math library: the fdlibm port from ADR 0004, `libm` `=0.2.16` as test oracle, the licence notices, conformance vectors drawn from the experiment corpus | this repository | | as m0b, plus the wasm32 test run in `ci.yml` and pins on all three targets |
| m0e | Conformance runner | this repository | | as m0b; then the first crates.io release, 0.1.0, an intermediate M0 release; the Rust expression evaluator follows as m0f ([publishing](#publishing-the-crate)) |
| m0f | Rust expression evaluator: a typed expression against the values in scope to a value or a registry-coded evaluation error, `sin`, `cos`, `tan` and `atan2` from the m0d maths library; `limitLookup` metered per instance; the conformance runner decides every case of `numerics.json` and `builtins.json` and the `Limits` cases of `limitString` and `limitLookup` | this repository | | as m0b; no release of its own, it ships in 0.2.0. **Done** in #21; #23 decides the five `Limits` load cases it left. The 16 document cases wait for document loading ([M0 exit record](milestones/m0-exit.md#conformance-counts)) |
| f | IFCX load probe: an IFCX readiness rule in new sibling modules `scripts/perf/viewer-load-probe-ifcx.mjs` and `load-scoreboard-ifcx.mjs` (both named files are near the 400-line limit, not allowlisted); a plan JSON naming fixtures (the largest `ifc5/*.ifcx` in `tests/models/manifest.json` (`Tekla_House_TeklaHouse.ifcx`) and `IFC_Hero_Model_IFC_Hero_Model.ifcx`) and restricting lanes to `browser-cold` and its settled variant; ledger entry | ifc-lite | 300 to 450 lines | **Merged** as ifc-lite #12758. `pnpm check:module-size`; an A/A run on main proving the IFCX lane's noise floor; verdict in `scripts/perf/README.md` (ifc-lite guidelines, Performance) |
| a | One async finalize in a new `packages/ifcx/src/finalize.ts`, shared by `parseIfcx`, `parseFederatedIfcx` and `addIfcxOverlay`; `return await` in the overlay path. The only behavioural change is the `return await` contract, pinned by the overlay rollback test in `georeference.test.ts` | ifc-lite | 250 to 350 lines | **Merged** as ifc-lite #12773. `pnpm check:module-size` and `pnpm lint:module-size-baseline` to lower `index.ts`'s row; oracle manifest keyed on `packages/ifcx/src/finalize.ts`, mutation removing the `await`, test `packages/ifcx/src/georeference.test.ts`; probe numbers before and after the change; changeset decision recorded (no `models.size` gate: this is a `packages/ifcx` refactor) |
| b0 | Slice evaluator, on the M0 expression evaluator: definition subset, `extrude` lowering, `inputsHash`, `sourceHash`, the `outputDigest` function over a supplied mesh, derived record; the `Kernel` trait (proposed seam); record determinism pins on x86_64, aarch64 and wasm32 | this repository | ~900 lines | CI; bound tests for the `use` and `inherits` walks ([ADR 0017](adr/0017-resource-limits.md)); then release 0.2.0 |
| b0-i | Adapter crate `ifc-lite-ifcx-kernel` (`rust/ifcx-kernel`) implementing `Kernel` over `rust/geometry`, on `ifcx-param` 0.2.1; a bake writer (test harness) that produces `param-slice.ifcx`; x86_64, arm64 and wasm32 determinism pins for its geometry and `outputDigest` values; needs W1.16 | ifc-lite | ~500 lines | workspace `members`; `publish = false` per the rule above; `pnpm check:rust-api-surface`; `cargo clippy` and `cargo machete` (`rust-tests` job in `.github/workflows/test.yml`); `module_size_ratchet` and `function_length_ratchet` (`rust/processing/tests/`); committed pins compared as ifc-lite's guidelines (Geometry & WASM) require; the adapter's perf-sensitive line in ifc-lite's guidelines and the guidelines size check; perf verdict (ifc-lite guidelines, Performance) |
| b | `ifcx-param` 0.2.1 and the adapter exported through `@ifc-lite/wasm` for the viewer slice | ifc-lite | ~600 lines | `pnpm test:wasm-contract` extended to call the new export, run after `scripts/build-wasm.sh`; committed `packages/wasm/pkg/ifc-lite.d.ts` ("Verify committed wasm types are in sync" in the `build` job); wasm bundle-size delta; `.github/workflows/determinism.yml` dispatched on this PR (it runs weekly); `node scripts/retained-notices.mjs --refresh --cargo-only`, since `ifcx-param` is a registry crate joining the wasm closure (`--check` runs in the `node-guards` job); the adapter's first publish, by hand before the next wasm release: `publish = false` removed, its `CRATES` entry added ahead of `ifc-lite-wasm`, both `CRATE_FLOOR` constants raised ([publishing](#publishing-the-crate)); perf verdict; changeset |
| c | `Evaluator` interface in `packages/ifcx`, not yet exported from `index.ts` and reached through an internal options type, not `IfcxParseOptions`; `src/param/inputs-hash.ts` on the TypeScript canonicaliser, stale check, masking of re-evaluated occurrences' baked references before `extractImportedScene` | ifc-lite | ~800 lines | test script widened from `tsx --test src/*.test.ts` to cover `src/param/`; shared hash vectors; `pnpm check:test-wiring`; `pnpm check:api-surface`; oracle manifest under `tests/evidence/` for `src/param/`; changeset |
| d | `packages/param-runtime`: worker client and `src/ifcx-evaluator.ts`; `packages/ifcx` exports `Evaluator` in this PR, with its first consumer, and adds the `evaluator` option to `IfcxParseOptions` | ifc-lite | ~1,200 lines | `pnpm docs:check-readmes`; `pnpm check:test-wiring`; `pnpm check:api-surface` with `scripts/api-surface.json`; `pnpm docs:check-generated`; oracle manifest under `tests/evidence/`; changeset |
| e | Viewer injects the evaluator in ingest; commits `apps/viewer/public/samples/param-slice.ifcx` from b0-i's bake writer and a layer that changes one value | ifc-lite | ~300 lines | tests at `models.size` 1 and N (ifc-lite guidelines, Models & federation); `pnpm check:asset-usage`; reviewed counts in `check-single-load-path`; probe numbers before and after the change, and perf verdict; a screenshot |
| h | Recorded decision on exposing `ifcx-param` through ifc-lite `rust/python`, given this repository's own wheel in M1d: [ADR 0022](adr/implementation/0022-python-exposure.md) | this repository (implementation ADR) | small | CI |

The probe landed first so a and e each get a before-and-after number. ifc-lite's IFCX branch emits
neither `geometry.streamComplete` nor `parser.complete`, which `interactiveProbe` waits for
(`scripts/perf/viewer-load-probe.mjs`), hence f's own readiness rule. Of the default lanes
(`DEFAULT_LANES` in `scripts/perf/load-scoreboard-report.mjs`), `native-cold` runs Rust `perf_probe`
and cannot load IFCX (`scripts/perf/load-scoreboard-native.mjs`); the warm lanes read a geometry
cache the IFCX branch may not write (unproven). It measures `loadFile` end to end in the viewer:
main-thread parse and composition plus evaluator worker time, since IFCX bypasses the worker pool
that `scripts/perf/probe.sh` drives.

Before M0.5 starts, a maintainer opens the ifc-lite tracking issue with the `ready` label (ifc-lite
guidelines, Work selection); ifc-lite PRs close it and PRs here reference it. The maintainer also
decides the stacking plan for about 9,000 to 11,000 lines over fourteen PRs in two repositories.

How the M0.5 exit criteria were run is in the [M0.5 exit record](milestones/m05-exit.md), and where
the criteria of M1a, M1b and M1d stand is in their exit records: [M1a](milestones/m1a-exit.md),
[M1b](milestones/m1b-exit.md) and [M1d](milestones/m1d-exit.md).

## Performance

No number here is a commitment; provisional baselines were recorded at M0
([commit cost and cold open](milestones/m0-exit.md#commit-cost-provisional)) and calibrated on
Pop!_OS Linux hardware GPU in the [M0.5 exit record](milestones/m05-exit.md#linux-aa-baseline).
The 10k-instance cases wait for a generated fixture from b0-i's bake writer.

| Case | What is measured | Target |
|---|---|---|
| Load 10k instances whose stamps match inputs and dependencies | `inputsHash` and dependency checks plus normal IFCX load; display needs no evaluation | <= 2x Linux A/A noise floor per metric (`tekla-house` `frameMs` 4.0%, `ifc-hero` 1.9%); <= 5% overhead for 10k valid stamp checks (~440 ms on `tekla-house`) |
| Load the same file with every body stale | Occurrence work per instance and shared meshing per distinct body key, budgeted separately | <= 0.5 ms/occurrence plus <= 20 ms/distinct `bodyKey`; <= 250 ms first-instance preview |
| Grip drag on one instance (v1.1) | Preview evaluation outside composition, per update; synthetic until grips exist | <= 16 ms p95 per update (60 Hz target; <= 33 ms hard cap on RTX 4000 Ada class) |
| Commit after an edit | Layer write plus today's full reload through `addIfcxOverlays` | <= +3% vs 5600 ms / 700 ms full-reload baseline pre-M1c (noise-floor gated); <= 250 ms p95 post-M1c incremental recompose |
| Type edit affecting 10k instances | Re-evaluation scheduled by param-runtime with visible progress | <= 100 ms to first visible progress indicator; <= 2 s compute (<= 5 s wall clock to settled frame) |

Equal baked geometry is one node. Uploading it once as GPU instances needs IFCX instancing
in ingest (M1c); `ifcxViewerPayload` converts meshes per occurrence today
(`apps/viewer/src/hooks/ingest/viewerModelIngest.ts`).

## Engineering risks

| Risk | Mitigation |
|---|---|
| Trig results differ across targets: pxfm's bits depend on FMA, platform `libm` differs between aarch64 and x86_64, and `libm`'s maintainers may change algorithms in a minor release ([research note 09](research/09-maths-library-experiment.md)). | Resolved by the M0 experiment: an fdlibm hand port with no FMA ([ADR 0004](adr/0004-numeric-determinism.md)); `param-ts` loads the Rust library as wasm, so one algorithm runs everywhere. |
| Crate dependency weight: `ifc-lite-geometry` and `ifc-lite-core` pull in `jpeg-decoder` (ifc-lite `rust/geometry/Cargo.toml`) and `futures-util` (ifc-lite `rust/core/Cargo.toml`). | With the proposed Kernel seam only the ifc-lite adapter depends on them, and ifc-lite's wasm links them already; `ifcx-param`, its npm package and its wheel stay free of them. If the seam is rejected, measure in M0.5 and slim before the npm and wheel releases. |
| The public geometry API does not cover an op, or differs between wasm32 and native. | M0 wasm32 check in ifc-lite, `union` included; uncovered ops move to the release that needs them; revolve tessellated in `ifcx-param`. |
| `ifcx-param` and ifc-lite drift apart: a `Kernel` trait or API change breaks the adapter, or ifc-lite lags a release. | ifc-lite pins one `ifcx-param` minor version and takes each bump in one integration PR; the trait stays one method per boolean. |
| Every layer commit reloads the whole model. | Measured in M0; incremental recompose in M1c if needed. |
| The baked-only [export mapping](export-ifc4.md) is confirmed, but published runs cover five products and edits of the catalog example only. | Expected export and IDS are published ([acceptance](export-acceptance.md)), and since 2027-01-01 also those of the three [reference definitions](../reference/README.md#expected-files). |
| The declarative core cannot express real stairs or curtain walls. | M4 is the test and reports the cases the core cannot express; no Wasm profile is planned ([ADR 0002](adr/0002-declarative-core-and-datums.md)). |
| IFCX alpha keeps changing. | All IFCX keys behind one adapter. |
| Untrusted files exhaust memory or CPU, or trigger fetches. | Intake caps and resource profile ([ADR 0017](adr/0017-resource-limits.md)); resolution from the file bundle and pins, with fetches only by policy ([ADR 0011](adr/0011-versioning-distribution-and-resolution.md)); watchdog cancellation of one geometry job is unbuilt. |
| Baked geometry disagrees with its inputs. | `checkBakedNodes` before analysis and export; hashes show byte consistency only; checking output means local re-evaluation. |
| A second kernel in TS. | Collab `parametric.ts` deleted in M1c. |
