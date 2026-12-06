# Settable IFC attributes

Status: draft, M0 deliverable 15 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is the normative text for which IFC attributes `ifc.type`, `ifc.occurrence` and an
`element` op's `ifc` (1.1) may set, and so which keys `ifcxparam::ifc` may hold
([Properties and IFC attributes](../docs/spec-sketch.md#properties-and-ifc-attributes)). The list
itself is [settable-attributes.json](settable-attributes.json); this file states the rules it
follows and why each excluded attribute is excluded. Where the two differ, this file governs and
the JSON is fixed. [ADR 0012](../docs/adr/0012-ifc4-export.md) records the decision; the
[export mapping](../docs/export-ifc4.md#types-and-occurrences) applies it.

MUST and MUST NOT are used as in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in
capitals. Undecided points are listed under [Open items](#open-items) with the provisional choice
this file and the JSON make.

## Contents

- [Schemas](#schemas)
- [Rules](#rules)
- [Classes](#classes)
- [Attributes every class has](#attributes-every-class-has)
- [Class-specific attributes](#class-specific-attributes)
- [Excluded attributes](#excluded-attributes)
- [The JSON list](#the-json-list)
- [Examples](#examples)
- [What was run](#what-was-run)
- [Open items](#open-items)

## Schemas

| Schema | `FILE_SCHEMA` | Source read |
|---|---|---|
| IFC4 ADD2 TC1 (ISO 16739-1:2018) | `IFC4` | buildingSMART's `IFC4_ADD2_TC1.exp`, as published in the `reference_schemas` folder of buildingSMART/IFC4.3.x-development (SHA-256 `a2704ba20a1b3d0b7d9b61d6fd37d0baa3b4996ba3e90d968a1d2ca2819d1046`) |
| IFC4.3 ADD2 (ISO 16739-1:2024) | `IFC4X3_ADD2` | the `IFC4X3_ADD2` schema compiled into IfcOpenShell 0.8.2; unconfirmed against the published EXPRESS ([open item 1](#open-items)) |

Attribute names, the entity that declares them and their types are as written in those schemas.

## Rules

1. **Covered classes.** A class is covered in a schema when it is a non-abstract subtype of
   `IfcElement` there and the schema has a non-abstract entity named after it with a `StandardCase`
   suffix dropped and `Type` appended. That entity is the class's *type entity*, the one the
   [export mapping](../docs/export-ifc4.md#types-and-occurrences) writes. [Classes](#classes) lists
   them.
2. **Type attributes.** `ifc.type` of a definition whose `class` is covered MAY set the explicit
   attributes of the type entity, inherited ones included, except those under
   [Excluded attributes](#excluded-attributes).
3. **Occurrence attributes.** `ifc.occurrence`, and the `ifc` of an `element` op (1.1), MAY set the
   explicit attributes of the class entity (the definition's `class`, or the op's `class`),
   inherited ones included, except those under [Excluded attributes](#excluded-attributes).
4. **Closed.** Any other key is a load error, as the sketch's
   [rule](../docs/spec-sketch.md#properties-and-ifc-attributes) says. A class that is not covered
   in either schema allows no key. `label` and `description` are member metadata, not attributes.
5. **Both schemas.** A key is settable when its class allows it in either schema. Every class
   covered in both schemas has the same settable attributes with the same IFC types in both, so an
   allowed key is missing from a target schema only when its whole class is; the export mapping
   makes that class an export error.
6. **Value kinds.** Each attribute's IFC type fixes the kind of value its expression yields and how
   `ifcxparam::ifc` stores it:

   | IFC type | Value kind | Stored as |
   |---|---|---|
   | `IfcLabel`, `IfcText`, `IfcIdentifier` | `string` | JSON string |
   | an enumeration (`IfcDoorTypeEnum`, ...) | `enum`: a string naming a member, `[A-Z][A-Z0-9_]*`; a document enum member is not one | JSON string |
   | `IfcBoolean` | `boolean` | JSON boolean |
   | `IfcInteger` | `integer` | JSON integer |
   | `IfcPositiveLengthMeasure` | `length` | JSON number, metres |
   | `IfcAreaMeasure` | `area` | JSON number, square metres |

   Enumeration membership per schema is [Annex C](../docs/spec-sketch.md#annex-c-open-items)
   item 29; the consequence of a non-member is the sketch's. What a value of the wrong kind, or a
   non-positive `IfcPositiveLengthMeasure`, is: [open items](#open-items) 2 and 3.

## Classes

134 classes: 112 in IFC4, 127 in IFC4.3.

In both schemas (105): `IfcActuator`, `IfcAirTerminal`, `IfcAirTerminalBox`,
`IfcAirToAirHeatRecovery`, `IfcAlarm`, `IfcAudioVisualAppliance`, `IfcBeam`, `IfcBoiler`,
`IfcBuildingElementPart`, `IfcBuildingElementProxy`, `IfcBurner`, `IfcCableCarrierFitting`,
`IfcCableCarrierSegment`, `IfcCableFitting`, `IfcCableSegment`, `IfcChiller`, `IfcChimney`,
`IfcCivilElement`, `IfcCoil`, `IfcColumn`, `IfcCommunicationsAppliance`, `IfcCompressor`,
`IfcCondenser`, `IfcController`, `IfcCooledBeam`, `IfcCoolingTower`, `IfcCovering`,
`IfcCurtainWall`, `IfcDamper`, `IfcDiscreteAccessory`, `IfcDistributionChamberElement`,
`IfcDistributionElement`, `IfcDoor`, `IfcDuctFitting`, `IfcDuctSegment`, `IfcDuctSilencer`,
`IfcElectricAppliance`, `IfcElectricDistributionBoard`, `IfcElectricFlowStorageDevice`,
`IfcElectricGenerator`, `IfcElectricMotor`, `IfcElectricTimeControl`, `IfcElementAssembly`,
`IfcEngine`, `IfcEvaporativeCooler`, `IfcEvaporator`, `IfcFan`, `IfcFastener`, `IfcFilter`,
`IfcFireSuppressionTerminal`, `IfcFlowInstrument`, `IfcFlowMeter`, `IfcFooting`,
`IfcFurnishingElement`, `IfcFurniture`, `IfcGeographicElement`, `IfcHeatExchanger`,
`IfcHumidifier`, `IfcInterceptor`, `IfcJunctionBox`, `IfcLamp`, `IfcLightFixture`,
`IfcMechanicalFastener`, `IfcMedicalDevice`, `IfcMember`, `IfcMotorConnection`, `IfcOutlet`,
`IfcPile`, `IfcPipeFitting`, `IfcPipeSegment`, `IfcPlate`, `IfcProtectiveDevice`,
`IfcProtectiveDeviceTrippingUnit`, `IfcPump`, `IfcRailing`, `IfcRamp`, `IfcRampFlight`,
`IfcReinforcingBar`, `IfcReinforcingMesh`, `IfcRoof`, `IfcSanitaryTerminal`, `IfcSensor`,
`IfcShadingDevice`, `IfcSlab`, `IfcSolarDevice`, `IfcSpaceHeater`, `IfcStackTerminal`, `IfcStair`,
`IfcStairFlight`, `IfcSwitchingDevice`, `IfcSystemFurnitureElement`, `IfcTank`, `IfcTendon`,
`IfcTendonAnchor`, `IfcTransformer`, `IfcTransportElement`, `IfcTubeBundle`,
`IfcUnitaryControlElement`, `IfcUnitaryEquipment`, `IfcValve`, `IfcVibrationIsolator`, `IfcWall`,
`IfcWallStandardCase`, `IfcWasteTerminal`, `IfcWindow`.

IFC4 only (7): `IfcBeamStandardCase`, `IfcColumnStandardCase`, `IfcDoorStandardCase`,
`IfcMemberStandardCase`, `IfcPlateStandardCase`, `IfcSlabStandardCase`, `IfcWindowStandardCase`.
Each has the rows of the class without the suffix.

IFC4.3 only (22): `IfcBearing`, `IfcBuiltElement`, `IfcCaissonFoundation`, `IfcConveyorSegment`,
`IfcCourse`, `IfcDeepFoundation`, `IfcDistributionBoard`, `IfcElectricFlowTreatmentDevice`,
`IfcImpactProtectionDevice`, `IfcKerb`, `IfcLiquidTerminal`,
`IfcMobileTelecommunicationsAppliance`, `IfcMooringDevice`, `IfcNavigationElement`, `IfcPavement`,
`IfcRail`, `IfcSign`, `IfcSignal`, `IfcTendonConduit`, `IfcTrackElement`, `IfcVehicle`,
`IfcVibrationDamper`.

Not covered, so no attribute is settable:

| Classes | Why |
|---|---|
| `IfcDistributionControlElement`, `IfcDistributionFlowElement`, `IfcEnergyConversionDevice`, `IfcFlowController`, `IfcFlowFitting`, `IfcFlowMovingDevice`, `IfcFlowSegment`, `IfcFlowStorageDevice`, `IfcFlowTerminal`, `IfcFlowTreatmentDevice` | their type entity is abstract in both schemas |
| `IfcOpeningElement`, `IfcOpeningStandardCase` (IFC4), `IfcProjectionElement`, `IfcSurfaceFeature`, `IfcVoidingFeature`, `IfcVirtualElement`, `IfcSlabElementedCase` and `IfcWallElementedCase` (IFC4); `IfcBorehole`, `IfcEarthworksCut`, `IfcEarthworksElement`, `IfcEarthworksFill`, `IfcGeomodel`, `IfcGeoslice`, `IfcGeotechnicalStratum`, `IfcReinforcedSoil` (IFC4.3) | no type entity |
| Spatial elements (`IfcSpace`, `IfcSite`, ...), `IfcProject`, anything not under `IfcElement` | not products a definition describes in v1.0 ([open item 6](#open-items)) |

## Attributes every class has

| On | Attribute | Declared by | IFC type | Value kind |
|---|---|---|---|---|
| type entity | `Description` | `IfcRoot` | `IfcText` | `string` |
| type entity | `ElementType` | `IfcElementType` | `IfcLabel` | `string` |
| type entity | `PredefinedType` | the type entity | `<class>TypeEnum`, `StandardCase` dropped (`IfcDoorTypeEnum`) | `enum` |
| occurrence | `Description` | `IfcRoot` | `IfcText` | `string` |
| occurrence | `ObjectType` | `IfcObject` | `IfcLabel` | `string` |
| occurrence | `Tag` | `IfcElement` | `IfcIdentifier` | `string` |
| occurrence | `PredefinedType` | the class entity | the same enumeration as the type entity's | `enum` |

`PredefinedType` is absent, on both the type entity and the occurrence, for `IfcBuiltElement`,
`IfcCivilElement`, `IfcDeepFoundation`, `IfcDistributionElement` and `IfcFurnishingElement`.

## Class-specific attributes

Every attribute below is in both schemas wherever its class is. The `StandardCase` classes repeat
the rows of their base class.

| Class | On | Attributes | IFC type | Value kind |
|---|---|---|---|---|
| `IfcDoor` | `IfcDoorType` | `OperationType` | `IfcDoorTypeOperationEnum` | `enum` |
| `IfcDoor` | `IfcDoorType` | `ParameterTakesPrecedence` | `IfcBoolean` | `boolean` |
| `IfcDoor` | `IfcDoorType` | `UserDefinedOperationType` | `IfcLabel` | `string` |
| `IfcDoor` | occurrence | `OverallHeight`, `OverallWidth` | `IfcPositiveLengthMeasure` | `length` |
| `IfcDoor` | occurrence | `OperationType` | `IfcDoorTypeOperationEnum` | `enum` |
| `IfcDoor` | occurrence | `UserDefinedOperationType` | `IfcLabel` | `string` |
| `IfcWindow` | `IfcWindowType` | `PartitioningType` | `IfcWindowTypePartitioningEnum` | `enum` |
| `IfcWindow` | `IfcWindowType` | `ParameterTakesPrecedence` | `IfcBoolean` | `boolean` |
| `IfcWindow` | `IfcWindowType` | `UserDefinedPartitioningType` | `IfcLabel` | `string` |
| `IfcWindow` | occurrence | `OverallHeight`, `OverallWidth` | `IfcPositiveLengthMeasure` | `length` |
| `IfcWindow` | occurrence | `PartitioningType` | `IfcWindowTypePartitioningEnum` | `enum` |
| `IfcWindow` | occurrence | `UserDefinedPartitioningType` | `IfcLabel` | `string` |
| `IfcStairFlight` | occurrence | `NumberOfRisers`, `NumberOfTreads` | `IfcInteger` | `integer` |
| `IfcStairFlight` | occurrence | `RiserHeight`, `TreadLength` | `IfcPositiveLengthMeasure` | `length` |
| `IfcFurniture` | `IfcFurnitureType` | `AssemblyPlace` | `IfcAssemblyPlaceEnum` | `enum` |
| `IfcElementAssembly` | occurrence | `AssemblyPlace` | `IfcAssemblyPlaceEnum` | `enum` |
| `IfcPile` | occurrence | `ConstructionType` | `IfcPileConstructionEnum` | `enum` |
| `IfcMechanicalFastener` | type entity and occurrence | `NominalDiameter`, `NominalLength` | `IfcPositiveLengthMeasure` | `length` |
| `IfcReinforcingBar` | type entity and occurrence | `NominalDiameter`, `BarLength` | `IfcPositiveLengthMeasure` | `length` |
| `IfcReinforcingBar` | type entity and occurrence | `CrossSectionArea` | `IfcAreaMeasure` | `area` |
| `IfcReinforcingBar` | type entity and occurrence | `BarSurface` | `IfcReinforcingBarSurfaceEnum` | `enum` |
| `IfcReinforcingBar` | `IfcReinforcingBarType` | `BendingShapeCode` | `IfcLabel` | `string` |
| `IfcReinforcingBar` | occurrence | `SteelGrade` | `IfcLabel` | `string` |
| `IfcReinforcingMesh` | type entity and occurrence | `MeshLength`, `MeshWidth`, `LongitudinalBarNominalDiameter`, `TransverseBarNominalDiameter`, `LongitudinalBarSpacing`, `TransverseBarSpacing` | `IfcPositiveLengthMeasure` | `length` |
| `IfcReinforcingMesh` | type entity and occurrence | `LongitudinalBarCrossSectionArea`, `TransverseBarCrossSectionArea` | `IfcAreaMeasure` | `area` |
| `IfcReinforcingMesh` | `IfcReinforcingMeshType` | `BendingShapeCode` | `IfcLabel` | `string` |
| `IfcReinforcingMesh` | occurrence | `SteelGrade` | `IfcLabel` | `string` |
| `IfcTendon` | type entity and occurrence | `NominalDiameter` | `IfcPositiveLengthMeasure` | `length` |
| `IfcTendon` | type entity and occurrence | `CrossSectionArea` | `IfcAreaMeasure` | `area` |
| `IfcTendon` | `IfcTendonType` | `SheathDiameter` | `IfcPositiveLengthMeasure` | `length` |
| `IfcTendon` | occurrence | `AnchorageSlip`, `MinCurvatureRadius` | `IfcPositiveLengthMeasure` | `length` |
| `IfcTendon` | occurrence | `SteelGrade` | `IfcLabel` | `string` |
| `IfcTendonAnchor`, `IfcTendonConduit` (IFC4.3) | occurrence | `SteelGrade` | `IfcLabel` | `string` |

## Excluded attributes

These explicit attributes are never settable. The evaluator or the exporter owns them, or v1.0 has
no value kind for them.

| On | Attribute | IFC type | Owner and reason |
|---|---|---|---|
| both | `GlobalId` | `IfcGloballyUniqueId` | identity: the node path or role GlobalId ([Identity](../docs/export-ifc4.md#identity), [Generated identity](../docs/spec-sketch.md#generated-identity)) |
| both | `OwnerHistory` | `IfcOwnerHistory` | exporter; written `$` ([File, project and spatial structure](../docs/export-ifc4.md#file-project-and-spatial-structure)) |
| type entity | `Name` | `IfcLabel` | exporter: `TypeName`, the row or the definition id (Type `Name` row of the [export mapping](../docs/export-ifc4.md#types-and-occurrences)) |
| type entity | `Tag` | `IfcLabel` | exporter: the catalog `articleNumber` (Type `Tag` row) |
| type entity | `ApplicableOccurrence` | `IfcIdentifier` | exporter: the occurrence class follows from the definition's `class` ([open item 5](#open-items)) |
| type entity | `HasPropertySets` | `SET [1:?] OF IfcPropertySetDefinition` | relationship: property sets come from values, properties and catalog fields ([Values and properties](../docs/export-ifc4.md#values-and-properties)) |
| type entity | `RepresentationMaps` | `LIST [1:?] OF IfcRepresentationMap` | representation: baked geometry ([Placement and geometry](../docs/export-ifc4.md#placement-and-geometry)) |
| occurrence | `Name` | `IfcLabel` | exporter: the child name (Occurrence `Name` row) |
| occurrence | `ObjectPlacement` | `IfcObjectPlacement` | placement: `usd::xformop` |
| occurrence | `Representation` | `IfcProductRepresentation` | representation: baked geometry |
| `IfcReinforcingBarType`, `IfcReinforcingMeshType` | `BendingParameters` | `LIST [1:?] OF IfcBendingParameterSelect` | no list value kind for an attribute in v1.0 ([open item 4](#open-items)) |
| `IfcTendon` | `FrictionCoefficient` | `IfcNormalisedRatioMeasure` | no dimensionless value type ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 65, [open item 4](#open-items)) |
| `IfcTendon` | `PreStress` | `IfcPressureMeasure` | pressure is not a declarable value type (item 65, [open item 4](#open-items)) |
| `IfcTendon` | `TensionForce` | `IfcForceMeasure` | force is not a value type ([open item 4](#open-items)) |

Inverse and derived attributes are not explicit, so they are never settable; relationships such as
`IfcRelDefinesByType` are entities of their own, written by the exporter.

## The JSON list

[settable-attributes.json](settable-attributes.json) has:

- `schemas`: the two schema identifiers.
- `owned`: the exporter-owned attributes of the type entity and the occurrence, each with its
  reason (`identity`, `exporter`, `relationship`, `representation`, `placement`).
- `excluded`: the class-specific exclusions, keyed `<class>.<type|occurrence>.<attribute>`.
- `classes`: per covered class, the `schemas` it is covered in, its `typeEntity`, and the settable
  attributes under `type` and `occurrence`, each with its `ifc` type and its `value` kind.

## Examples

[check-settable.mjs](../docs/examples/tools/check-settable.mjs) checks every attribute the examples
set: `ifc.type`, `ifc.occurrence` and `element` op `ifc` in each definition, source, canonical or
embedded, and `ifcxparam::ifc` on each IFCX node, with the value kind of each literal or stored
value: a quantity's dimension, and a positive value for `IfcPositiveLengthMeasure`. CI runs it in the `Docs and examples` job. Every attribute the examples set is on the list,
so no example is wrong:

| Example | Class | Attributes |
|---|---|---|
| basin | `IfcSanitaryTerminal` | type `PredefinedType` |
| elbow | `IfcPipeFitting` | type `PredefinedType` |
| casement window | `IfcWindow` | type `PredefinedType`, `PartitioningType`, `ParameterTakesPrecedence`; occurrence `OverallWidth`, `OverallHeight` |
| interior door | `IfcDoor` | type `PredefinedType`, `OperationType`, `ParameterTakesPrecedence`; occurrence `OverallWidth`, `OverallHeight` |
| wall | `IfcWall` | type `PredefinedType` |
| railing | `IfcRailing`; elements `IfcMember` | type `PredefinedType`; element `PredefinedType` |
| stair | `IfcStair`; elements `IfcStairFlight`, `IfcMember` | type `PredefinedType`; element `PredefinedType`, and `ObjectType` on the tread |

Every enumeration value they use is a member in both schemas.

## What was run

- A script read the two schemas through IfcOpenShell 0.8.2 and wrote the JSON by rules 1 to 3 and
  the exclusions above.
- A second script parsed `IFC4_ADD2_TC1.exp` as text, without IfcOpenShell, and compared every
  IFC4 row: each covered class listed, each settable attribute name and IFC type: 224 entity checks,
  0 failures. The same script against the IFC4.3 development snapshot `IFC4X3_DEV_923b0514`, the
  file the export mapping read: 254 entity checks, 0 failures.
- The enumeration values the examples use were looked up in both schemas through IfcOpenShell.
- `node tools/check-settable.mjs ../../spec/settable-attributes.json .` from `docs/examples/`:
  35 checks, 0 failures. Fourteen mutations each gave one failure: an owned attribute on a type, on
  a node and on an element; a type `Tag`; `constructor` as a key; a non-boolean
  `ParameterTakesPrecedence`; a lower-case enumeration value; a string, an area (source and
  canonical), a zero and a negative value for a length; a length for a string (source and
  canonical).

Neither script is published. The published IFC4.3 ADD2 EXPRESS and HTML documentation on
standards.buildingsmart.org refused scripted downloads (HTTP 403) when this was written.

## Open items

1. **IFC4.3 source.** The IFC4.3 rows come from IfcOpenShell's compiled `IFC4X3_ADD2` schema and
   agree with the `IFC4X3_DEV_923b0514` snapshot; neither is the published ADD2 EXPRESS file.
   Provisional: the rows stand until a check against the published file.
2. **Wrong value kind.** Provisional: an expression whose type is not the attribute's value kind is
   a load error, like other type errors ([Typing](../docs/spec-sketch.md#typing), M0 deliverable
   4).
3. **Positive measures.** Provisional: an `IfcPositiveLengthMeasure` value of zero or below is an
   evaluation error when computed and a load error when a literal, as for an enumeration value.
4. **No value kind.** `BendingParameters`, `FrictionCoefficient`, `PreStress` and `TensionForce`
   are excluded until v1.0 has list attributes and value types for dimensionless numbers, pressure
   and force. Adding them later relaxes the list; no definition that loads today stops loading.
5. **`ApplicableOccurrence`.** Provisional: excluded, since the exporter knows the occurrence class.
6. **Class set.** Which classes a definition may declare as `class` is not settled here. Spatial
   elements with a type (`IfcSpace` and `IfcSpaceType`, `IfcSpatialZone` and `IfcSpatialZoneType`)
   are provisionally not covered.
