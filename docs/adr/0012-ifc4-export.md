---
status: accepted
date: 2026-12-23
decision-makers: Louis Trümpler
---

# IFC4/IFC4.3 export (IFC2x3 later): specific types, mapped items, parameters, library reference

**Release:** v1.0 for IFC4 and IFC4.3 (M1d). Openings and hosts from v1.1; IFC2x3 ships in
M5, after v1.0.


## Context and Problem Statement

We target IFC4 and IFC4.3 (ISO 16739-1:2024) first, with IFC2x3 considered later. Typical
vendor exports retain evaluated geometry and properties but not portable formulas
([01](../research/01-revit-families.md)). IFC reserves the `Pset_` prefix for buildingSMART.
Typed occurrences must use their type's representation maps when the type has any. With
`IfcRelVoidsElement`, the exporter writes the known uncut host body; whether target
applications apply the relationship must be tested. The export is checked against
a written [subset of EN 17549-2](../export-acceptance.md#the-en-17549-2-subset), the standard ISO 16757-5 builds on
([research 08](../research/08-iso-16757-vdi-3805.md)).

## Considered Options

* Types, representation maps, a parameter property set and a library reference
* Flat geometry only
* Embed the full definition in the IFC file

## Decision Outcome

Chosen option: "types, maps, parameters and reference". The IFC4 and IFC4.3 mapping, one rule
per row, is in [export-ifc4.md](../export-ifc4.md). In summary:

| Concept | IFC4 / IFC4.3 | IFC2x3 |
|---|---|---|
| Type | Specific `*Type`, one per IFCX type node, attributes only from `ifcxparam::ifc` ([types](../export-ifc4.md#types-and-occurrences)) | `IfcWindowStyle`, `IfcDoorStyle`, other `*Type` |
| Geometry | Type `RepresentationMaps` only when all occurrences share one body, used through `IfcMappedItem`; otherwise per occurrence. An evaluating exporter may write `IfcExtrudedAreaSolid` where a baked-only one writes `IfcTriangulatedFaceSet` ([geometry](../export-ifc4.md#placement-and-geometry)) | meshes as `IfcFacetedBrep` |
| Values and catalog fields | a value with an `ifcProperty` in its standard property set where that fits ([standard properties](../export-ifc4.md#standard-properties), Annex C item 178), every other in `IfcxParam_Values`, IFC measure types, SI units; catalog fields except the package pin in `IfcxParam_Catalog` ([values](../export-ifc4.md#values-and-properties), [catalog](../export-ifc4.md#catalog-fields)) | same, but a bounded standard property never fits: IFC2x3 has no `SetPointValue` and asks for a bound; `DefinitionDigest` in `IfcxParam_Values` |
| Classification, materials, library reference | `IfcRelAssociatesClassification`, `IfcRelAssociatesMaterial`, `IfcRelAssociatesLibrary` on the type ([rules](../export-ifc4.md#materials-classification-library-reference)); layer and profile sets in [0015](0015-materials-and-layer-sets.md) | `IfcMaterialList`; profile sets lost; `ItemReference` for `Identification` |
| Openings (v1.1) | Host from its uncut `BodyBase`; `IfcOpeningElement`, `IfcRelVoidsElement`, `IfcRelFillsElement` ([hosted openings](../export-ifc4.md#hosted-openings-v11-direction)) | same |
| Ports | `IfcDistributionPort` via `IfcRelNests`. For a `SINK`, reverse both `Axis` and `RefDirection` to preserve local Y ([ports](../export-ifc4.md#ports)) | occurrence ports only |
| Identity | node paths and keyed role GlobalIds ([identity](../export-ifc4.md#identity), [0010](0010-composition-iteration-and-generated-identity.md)) | same |
| Representations | Subcontexts per `targetView` ([0016](0016-2d-symbols-and-representations.md)); `Clearance` envelopes kept | the profile drops `Clearance` and reports the loss |

The attributes `ifcxparam::ifc` may set on each type entity and occurrence are a closed per-class
list read from the IFC4 ADD2 TC1 and IFC4.3 ADD2 schemas
([settable attributes](../../spec/settable-attributes.md)), with the enumeration members of each
schema. Identity, owner history, names, type
`Tag`, placement, representation and relationship attributes stay with the evaluator and the
exporter, so a definition cannot contradict the mapping.

Amended 2026-12-07 (maintainer): the allowlist rules are confirmed (a value of the
wrong kind is a load error, a non-positive `IfcPositiveLengthMeasure` is an evaluation or load
error, `ApplicableOccurrence` and spatial and IFC4 `ElementedCase` classes are left out), and a
value loads when it is a member of the enumeration in any schema covering the class, with an
export error per target ([Annex C](../spec-sketch.md#annex-c-open-items) items 7 and 29). The
IFC4.3 rows are diffed against the published ADD2 file, and every IFC4.3 export fact rechecked
against ADD2, before or at the start of M1d; an IFC4.3 export declares the IFC4.3 Reference View
([export mapping](../export-ifc4.md)).

Amended 2026-12-22: the IFC4.3 rows are compared with the published ADD2 file, which is the pinned copy
byte for byte, and every row of the export mapping for v1.0 is checked
([what the check changed](../export-ifc4.md#what-the-check-changed)). The Reference View stays the declared view.
The validation service refuses the Design Transfer View, so the view of a file with openings is open until M2.

Library reference attribute names are those of `IfcLibraryReference` and its supertype
`IfcExternalReference` in the published EXPRESS schemas IFC2X3 TC1, IFC4 ADD2 TC1 and
IFC4X3 ADD2; that does not establish exchange semantics or import behaviour.

Strings are data: the exporter never reads a string from a definition, package or layer as
STEP syntax ([sketch](../spec-sketch.md#trust-and-strings)). Conformant exporters keep every
catalog field through the mapping. Nothing prevents a third party from stripping them from an
exported file.

**Before export.** The exporter must check baked nodes against their digests
([0006](0006-always-baked-geometry.md)) and withhold a mismatch. A cut pending host is
refused until rebaked. A host with `baseKnown: false`, or one the
[export mapping](../export-ifc4.md#hosted-openings-v11-direction) sends to this route, is exported
baked-only: its stored
`Body`, no `IfcOpeningElement`, fillings without `IfcRelFillsElement`, and the loss reported
per host ([spec sketch](../spec-sketch.md#hosts-and-cutting)).

### Export acceptance

An exporter conforms when its IFC4 and IFC4.3 exports of every suite case, with an evaluator
and from baked data alone, pass the buildingSMART validation service with no errors, an IDS
published with the suite, and the scripted checks below. Opening in named authoring tools is a
demo [before a formal submission](../proposal.md#before-a-formal-submission), not a conformance
criterion.

The version of the validation rules is pinned, with IfcOpenShell and the service's header policy: errors count,
warnings do not, and each expected warning is listed with its reason
([validation pin](../export-acceptance.md#validation-pin), 2026-12-22). The
[EN 17549-2 subset](../export-acceptance.md#the-en-17549-2-subset) is written from public sources. The IDS and the
script exist and run on the catalog example and its cases ([the IDS and the script](../export-acceptance.md#the-ids-and-the-script),
2026-12-22). They also passed on baked files of the reference definitions that are not published
([review log](../review-log.md)). Still open, an M1d item
([plan](../implementation.md#milestones)): published baked files, to run them on in CI.

The IDS, one specification set each for `IFC4` and `IFC4X3_ADD2`, checks per suite case: the entity
and `PredefinedType` of every type and occurrence; the type of each occurrence, through a value of the type;
containment through `IfcRelContainedInSpatialStructure`; each `IfcxParam_Values` and `IfcxParam_Catalog` property by
name, data type and exact value, required or prohibited per type node; each single or enumerated value
that an `ifcProperty` sends to a standard set, in the same way (Annex C item 178); patterns for `GTIN` and `GLN`
and an enumeration for `Status`; classification system, code and URI; material; ports nested through
`IfcRelNests` with their `PredefinedType` and `FlowDirection`.

IDS 1.0 cannot express these, so a script published with the suite checks them: the `SetPointValue` of a
bounded standard property, which the IDS manual does not count without a bound; the library
reference tied to its type, GlobalIds against the [identity rules](../export-ifc4.md#identity),
representation maps and mapped items, `Clearance` items and shape aspects, placements and port
placements.

ifc-lite's adapter plan is in the [implementation plan](../implementation.md#ifc-export-adapter).

### Consequences

* IFC readers get geometry, specific types, materials, classification,
  readable parameters and manufacturer attribution.
* Formulas and tables do not travel in IFC; the definition is fetched by
  reference.
* Occurrences of one type with different bodies lose mapped geometry.
* An exporter needs triangulated bodies, type products, maps, mapped items,
  library references, mirrored placements and keyed GlobalIds.
