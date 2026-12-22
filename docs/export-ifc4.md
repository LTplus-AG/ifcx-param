# IFC4 and IFC4.3 export mapping

This page proposes the mapping a baked-only exporter, one that does not evaluate definitions,
would apply when it writes an ifcx-param file as IFC4 ADD2 TC1 or IFC4.3 ADD2.
The decision and its reasons are in [ADR 0012](adr/0012-ifc4-export.md); the
carrier keys are in the [spec sketch](spec-sketch.md#ifcx-carrier). The main tables cover v1.0.
Rows needed only for hosted openings are in [Hosted openings](#hosted-openings-v11-direction).

**What was run.** A script following this page exported the
[catalog example](examples/catalog-products.ifcx) as IFC4 and as IFC4X3_ADD2: three type nodes,
four occurrences, their values and catalog sets, ports, materials, classification, library
references, `Body` and `Clearance` maps with shape aspects, project, units, contexts, site,
building and storey. Each file has 82 rooted entities. `ifcopenshell.validate` with
`express_rules=True` (IfcOpenShell 0.8.2) reported 0 issues for both. Reals follow the
Reals row. The run does not cover mirrored occurrences,
occurrences without a map, constituent sets, generated children, a file without a storey,
`IfcSite` or `IfcBuilding` nodes, strings over 255 characters or `{uri}` material defaults. Nor
does it cover rows added since: the `IfcRelDefinesByObject` port link,
`Pset_ManufacturerTypeInformation`, `ReferencedSource`, body-part shape aspects or the storey
anchored on the building. The
[casement example](examples/casement-in-wall.ifcx) was not exported. The buildingSMART validation
service was not run. Neither the script nor its output is published ([what was run](review-log.md)).

Status: settled: another document in this folder states the rule; draft: proposed here. Every
draft row, and every unconfirmed fact, is confirmed at the start of M1d against the
[export acceptance bar](implementation.md#export-acceptance-bar) (IDS and IfcOpenShell checks), and
stays draft until then; opening placement is confirmed in M2 (Annex C item 32). "Type
node", "occurrence" and "instance" are as in the [glossary](spec-sketch.md#glossary). An
*export error* belongs to this mapping only and is not one of the sketch's
[error kinds](spec-sketch.md#error-kinds): the exporter writes nothing for the entity or
occurrence named and reports it. An export error on a type also drops and reports its
occurrences. Schema facts stated here were
read in `IFC4_ADD2_TC1.exp` and, for IFC4.3, in `IFC4X3.exp` (the development snapshot
`IFC4X3_DEV_923b0514`, not ADD2), both in `packages/codegen/schemas`. At the start of M1d every
IFC4.3 cell is rechecked against the published ADD2 schema, which replaces the snapshot there.
*Unconfirmed* marks a schema or property-set fact not yet checked against the published
documentation.

## Identity

| Entity | GlobalId | Status |
|---|---|---|
| Any entity written from an IFCX node (project, spatial node, type, occurrence, generated child) | the node path's 128 bits in IFC base-64 | settled for generated children ([sketch](spec-sketch.md#generated-identity)); draft for other nodes |
| Any rooted entity with no IFCX node | role GlobalId: UUIDv5(identity namespace, `"<anchor path>/<role>"`) over UTF-8, in IFC base-64, with anchor and role from the table below | draft |
| Two exports of one file, IFC4 or IFC4.3 | identical GlobalIds; baked-only against evaluating in [Evaluating exporters](#evaluating-exporters) | settled for two exports by one exporter ([plan](implementation.md#export-acceptance-bar)); across schemas and exporters draft |

Every role starts with `#`, which no op id or repeat key contains, so a role preimage never equals
a generated child's. The role list is closed; an exporter that needs another entity waits for a
row here.

| Anchor | Role | Entity |
|---|---|---|
| project node | `#site`, `#site/aggregates` | synthesized `IfcSite` and its `IfcRelAggregates` |
| site node; for a synthesized site, the project node path plus `/#site` | `#building`, `#building/aggregates` | synthesized `IfcBuilding` and its `IfcRelAggregates` |
| building node; for a synthesized building, its site anchor plus `/#building` | `#storey`, `#storey/contains` | synthesized `IfcBuildingStorey` and its `IfcRelContainedInSpatialStructure` |
| project node | `#declares` | `IfcRelDeclares` project to every type |
| project or spatial node | `#aggregates` | `IfcRelAggregates` to its spatial children, written or synthesized |
| storey node | `#contains` | `IfcRelContainedInSpatialStructure` |
| instance | `#aggregates` | `IfcRelAggregates` to its generated children and accessories |
| type node | `#definesByType` | `IfcRelDefinesByType` |
| type node | `#accessory/<id>`, `#accessory/<id>/definesByType` | the `IfcDiscreteAccessoryType` of an [accessory](#accessories) and its `IfcRelDefinesByType` |
| type node | `#accessory/<id>/pset/<set name>` | `IfcxParam_Catalog` or `Pset_ManufacturerTypeInformation` of that type |
| instance | `#accessory/<id>` | the `IfcDiscreteAccessory` of an accessory |
| type node or instance | `#pset/<set name>` | `IfcxParam_Values`, `IfcxParam_Catalog`, `Pset_ManufacturerTypeInformation` or a [standard set](#standard-properties) |
| instance | `#definesByProperties` | `IfcRelDefinesByProperties` for its values set |
| instance | `#pset/<set name>/definesByProperties` | `IfcRelDefinesByProperties` for a standard set |
| type node or instance | `#port/<port id>`, `#port/<port id>/pset`, `#port/<port id>/definesByProperties`, `#nestsPorts` | `IfcDistributionPort`, its `IfcxParam_Port` set and relationship, `IfcRelNests` |
| type node | `#port/<port id>/definesByObject` | `IfcRelDefinesByObject` from a type port |
| type node or instance | `#material` | `IfcRelAssociatesMaterial` |
| type node | `#classification/<n>` (`n` the entry's index, from 0) | `IfcRelAssociatesClassification` |
| type node, or instance with its own `ifcxparam::ref` | `#library` | `IfcRelAssociatesLibrary` |

A relationship is written only when its related set is not empty, since `RelatedObjects`,
`RelatedDefinitions` and `RelatedElements` (containment) are `[1:?]` in both schemas. A type with
no occurrence has no `IfcRelDefinesByType`, no `RepresentationMaps`, no ports, and no
`IfcRelAssociatesMaterial` unless it has its own `material` edge.

## File, project and spatial structure

| Item | Rule | Status |
|---|---|---|
| Header | `FILE_SCHEMA(('IFC4'))` or `(('IFC4X3_ADD2'))`; in IFC4, `FILE_DESCRIPTION(('ViewDefinition [ReferenceView_V1.2]'),'2;1')`, or the Design Transfer View with [openings](#hosted-openings-v11-direction) (both unconfirmed); in IFC4.3 the IFC4.3 Reference View, the same choice as IFC4 (decided 2026-12-07, its exact string unconfirmed); `FILE_NAME` name `<header id>.ifc` and time stamp the IFCX header `timestamp`; the other `FILE_NAME` fields are the exporter's | draft |
| `IfcOwnerHistory` | `$` on every rooted entity (optional in both schemas) | draft |
| Units | SI `IfcUnitAssignment`: metre, radian, square metre, cubic metre, plus kilogram `(MASSUNIT, .KILO., .GRAM.)`, watt, kelvin, pascal, volt, ampere, second or m3/s when a property or attribute of that measure is written | settled for SI ([ADR 0012](adr/0012-ifc4-export.md)); unit set draft |
| Contexts | one `IfcGeometricRepresentationContext` (`Model`, dimension 3, precision 1e-5, world origin); one subcontext per identifier and view, `ContextIdentifier` the identifier, `TargetView` the baked name's `@<view>` or `MODEL_VIEW`; a view not in `IfcGeometricProjectionEnum` is `USERDEFINED` with `UserDefinedTargetView` the view name (rule `UserTargetProvided`) | draft |
| Project | `IfcProject` from the node with class `IfcProject`; `Name` the IFCX header `id` | draft |
| Spatial nodes | a node of class `IfcSite`, `IfcBuilding` or `IfcBuildingStorey` that is a child of the project or of a written spatial node is written, `Name` its child name; each project or spatial node aggregates its spatial children | draft |
| Missing levels | of project, site, building and storey, the levels missing above a written spatial node are synthesized, with role GlobalIds, `Name` `$`, identity placements, `CompositionType` `ELEMENT`; each written or synthesized building without a storey gets one (role `#storey`, anchored on the building); an occurrence with no storey ancestor and no element parent goes into the synthesized storey of its building, or, when its building has storeys of its own, into the first of them in file order; one under a site or the project uses the first building in file order; when an occurrence needs a storey and no building is written or synthesized, `#building` is synthesized as above under the first written site in file order, or under a synthesized `#site` when there is none, with its storey | draft |
| Spatial placement | a written spatial node is placed from its `usd::xformop` like an element; a storey's `Elevation` is the z of that translation, `$` without one | draft |
| Types | `IfcRelDeclares` from the project to every exported type | draft |
| Strings | NFC, then ISO 10303-21 encoding (`''`, `\\`, `\X2\`, `\X4\`); never read as STEP syntax | settled ([sketch](spec-sketch.md#trust-and-strings)) |
| String length | counted in code points after NFC, before encoding; a property value over 255 is `IfcText` whatever type its row names, and in an `IfcPropertyListValue` every member is then `IfcText` (rule WR31); an entity attribute string over 255 is an export error | draft |
| Reals | the shortest digits that read back as the same binary64, always with a `.` and an upper-case `E` exponent (`0.`, `0.45`, `1.E-05`) | draft |

## Types and occurrences

| Item | Rule | Status |
|---|---|---|
| Type entity | the specific `*Type` of the type node's `bsi::ifc::class` (`IfcSanitaryTerminal` gives `IfcSanitaryTerminalType`), with a `StandardCase` suffix dropped (`IfcWallStandardCase` gives `IfcWallType`); a class absent from the target schema (`IfcBuiltElement` in IFC4), or with no `*Type`, is an export error; IFC2x3 rules in ADR 0012 | settled for the specific type ([ADR 0012](adr/0012-ifc4-export.md)); the rest draft |
| Type `Name` | `bsi::ifc::prop::TypeName`, else `ifcxparam::row`, else the definition id | draft |
| Type `Tag` | catalog `articleNumber`, else `$` | draft |
| Type attributes | only from `ifcxparam::ifc` `type`; an attribute the target entity lacks is skipped and reported; a mandatory enumeration attribute the key lacks is `NOTDEFINED` (read from the target schema, such as `OperationType` on `IfcDoorType`); the allowlist is [Settable IFC attributes](../spec/settable-attributes.md) | settled for the key as the only source ([sketch](spec-sketch.md#properties-and-ifc-attributes)); the rest draft |
| Type attribute defaults | on `IfcWindowType` and `IfcDoorType`, `ParameterTakesPrecedence` FALSE when the key lacks it | draft |
| Type property sets | through `HasPropertySets` on the type | draft |
| Occurrence entity | the occurrence's `bsi::ifc::class`, linked by `IfcRelDefinesByType`; a child of a storey is contained in it; one with no storey ancestor as in Missing levels | draft |
| Occurrence `Name` | its child name in the parent's `children` | draft |
| Occurrence attributes | only from `ifcxparam::ifc` `occurrence`; `PredefinedType` `$` when absent | settled for the key as the only source ([sketch](spec-sketch.md#properties-and-ifc-attributes)); `$` draft |
| Enumeration values | a value not in the target schema's enumeration (`LIFTING_*` door operations are IFC4.3 only, and so are seven [port systems](#ports)) is an export error, and so is `USERDEFINED` without `ElementType` on a type or without `ObjectType` on an occurrence (rule `CorrectPredefinedType`) | draft |
| Instance status | an instance whose `inputsHash` no longer matches its composed inputs, whose `ifcxparam::stale` is `stale` or `failed`, or that has no derived record, is an export error, since its stored geometry and its current values can disagree; a `sourceHash` mismatch needs an evaluator ([Evaluating exporters](#evaluating-exporters)) | draft |
| Generated child | a child of an instance whose name, with `~` read as `/`, is a key of the parent's `derived.dependencies.uses`, or is the id of an `element` op of the parent's pinned definition with any `:<key>` suffix | draft |
| Generated children | `IfcRelAggregates` from the parent element; never contained | draft |

## Values and properties

| Item | Rule | Status |
|---|---|---|
| Values set | `IfcxParam_Values` (provisional name). A type node's set holds every type-scoped input after defaults; an instance's set holds every instance-scoped input after defaults and, for an instance with no type node such as a generated child, every input after defaults. A value that a [standard property](#standard-properties) takes is not in it. A node gets the set when it holds any exported key or the set is not empty: through `HasPropertySets` on a type, `IfcRelDefinesByProperties` on an instance | settled for the name ([ADR 0012](adr/0012-ifc4-export.md)); the rest draft |
| Inputs after defaults | the stored value key, else the input's default from the pinned definition (embedded or cached); a `{q, u}` default in SI by [lowering](../spec/grammar-and-lowering.md#lowering) rules 1 and 2 (exact decimal rounded once; `deg` through the fixed factor); an unset input without a default is omitted | draft |
| Property names | the input id, or the names of its [bare references](#standard-properties) | draft |
| Unresolved definition | the stored value keys only, typed from the JSON value alone since the inline schema is not trusted (number `IfcReal`, boolean `IfcBoolean`, string `IfcLabel`, any other value omitted), and the loss reported | draft |
| `properties` outputs, property cells, publisher keys | into the values set of the node that holds the key, named by the key's last segment (`bsi::ifc::prop::Width` gives `Width`, `org.example::prop::NominalDiameter` gives `NominalDiameter`); `bsi::ifc::prop::TypeName` is not repeated | draft |
| Their measure types | a property cell takes its column `type`; a `properties` output takes its expression's type in the pinned definition; both through the value-type table below; a key no pinned definition types is typed from the JSON value as for an unresolved definition | draft |
| Name clash | two properties with one name in one set is an export error | draft |

| Value type | IFC4 ADD2 TC1 | IFC4.3 ADD2 | Status |
|---|---|---|---|
| `length` | `IfcLengthMeasure` | same | draft |
| `angle` | `IfcPlaneAngleMeasure`, radians | same | draft |
| `area`, `volume`, `mass` | `IfcAreaMeasure`, `IfcVolumeMeasure`, `IfcMassMeasure` | same | draft |
| `power`, `temperatureDifference` | `IfcPowerMeasure`, `IfcThermodynamicTemperatureMeasure` (kelvin); a reader sees an absolute temperature, since neither schema has a difference measure | same | draft |
| `pressure`, `time`, `voltage`, `current` | `IfcPressureMeasure` (pascal), `IfcTimeMeasure` (second), `IfcElectricVoltageMeasure` (volt), `IfcElectricCurrentMeasure` (ampere) | same | draft |
| `volumetricFlow` | `IfcVolumetricFlowRateMeasure` (an `IfcDerivedUnit` of m3/s, `VOLUMETRICFLOWRATEUNIT`) | same | draft |
| `dimensionless` | `IfcReal` | same | draft |
| `integer`, `boolean` | `IfcInteger`, `IfcBoolean` | same | draft |
| `string` | `IfcLabel`; `IfcText` over 255 code points | same | draft |
| `{"enum"}` | `IfcLabel` holding the member id | same | draft |
| `material` | `IfcPropertyReferenceValue` to the material node's `IfcMaterial`; a `{uri}` default with no material node is omitted and reported | same | draft |
| slot | `IfcLabel` holding `<id>@<version>` of the slot value | same | draft |
| expression of a dimension no value type has | an export error | same | draft |
| quantities | no `IfcElementQuantity` and no `Qto_` set; `area`, `volume`, `mass` go to the values set | same | draft |

ADR 0012 settles IFC measure types in SI units; the type names above are draft.

### Standard properties

An `ifcProperty` on an input or a property names the standard property that the value is
([Properties and IFC attributes](spec-sketch.md#properties-and-ifc-attributes)). This section says where an
exporter writes such a value, and is provisional ([Annex C](spec-sketch.md#annex-c-open-items) item 178).

A **bare reference** is a property whose expression is one input and nothing else, `= ratedCurrent`. It is a second
name for the input's value. An input and its bare references on the same node are one value, written by the first
of these that applies:

1. **`ifcProperty`.** Each one the input or a bare reference states is written to its standard set. When at least
   one is written, the value is nowhere in `IfcxParam_Values`, under its key and its id neither.
2. **Bare reference.** Each is written to `IfcxParam_Values` under the last segment of its key, two with the same
   last segment once, and the input's id is not written.
3. **Input id.** The value is written to `IfcxParam_Values` under the input's id.

A bare reference counts only where its node holds its key: one whose `when` is false replaces nothing, nor
does one on an instance for an input on the type. `bsi::ifc::prop::TypeName` is never one: it is written as the
type's `Name` and not as a property, and the input keeps its own name. Any other property, such as `= width / 2`, goes to its standard
property, else to `IfcxParam_Values` under its key's last segment.

| Item | Rule |
|---|---|
| Node | the node that holds the value: a type node's through `HasPropertySets` on the type, an instance's through `IfcRelDefinesByProperties`. One `IfcPropertySet` per set name and node, named by the set, holding every value of the node that goes there; no set without a property |
| Fits | the value goes to the standard property when all of these hold, else it stays (below): the target schema has the set and the property; the set applies to the entity, by its applicable classes and their subtypes and, where they name one, the `PredefinedType` written. A type entity counts as the occurrence class it types, `IfcTankType` as `IfcTank`, since IFC4 lists occurrence classes only; its template type allows it there, so `PSET_TYPEDRIVENONLY` only on a type and `PSET_OCCURRENCEDRIVEN` only on an occurrence; the property's kind and data type take the value, as below |
| Single value | `IfcPropertySingleValue` with the property's own data type, when the table below lists that type for the value type and the value meets the type's rule |
| Bounded value | `IfcPropertyBoundedValue` with the value as `SetPointValue`, no `UpperBoundValue` and no `LowerBoundValue`, since the definition gives one value and no range; the data type as for a single value. A user who writes an IDS on such a property may see a failure: the [IDS manual](https://github.com/buildingSMART/IDS/blob/master/Documentation/UserManual/property-facet.md) asks for at least one bound and does not mention the set point, and checkers differ ([ADR 0012](adr/0012-ifc4-export.md#export-acceptance)). A value of an input with a `part` does not fit, since `min` or `max` is a bound |
| Enumerated value | `IfcPropertyEnumeratedValue` with one `IfcLabel` and no `EnumerationReference`, when an enum member's id or a string is one of the property's values, character for character |
| List, table and reference value | does not fit |
| Does not fit | the value is written by the next step above and the exporter reports the input or property, the set, the name and which condition failed. That alone is no export error. But the name it falls back to can be that of another value in `IfcxParam_Values`. That is a [name clash](#values-and-properties) and so an export error, even if only one target schema lacks the property, and the report names both values |
| Same property twice | a catalog field of `Pset_ManufacturerTypeInformation` keeps its property, and a value that names the same one does not fit |
| Unresolved definition | an `ifcProperty` is in the definition alone, so every value stays as [Unresolved definition](#values-and-properties) says |

| Value type | Data types that take it |
|---|---|
| `length` | `IfcLengthMeasure`; `IfcPositiveLengthMeasure` above 0; `IfcNonNegativeLengthMeasure` from 0 |
| `angle` | `IfcPlaneAngleMeasure`; `IfcPositivePlaneAngleMeasure` above 0 |
| `area`, `volume`, `mass`, `power`, `pressure`, `time`, `voltage`, `current`, `volumetricFlow` | the one of the table of value types |
| `temperatureDifference` | none: `IfcThermodynamicTemperatureMeasure` is a temperature, not a difference |
| `dimensionless` | `IfcReal`, `IfcRatioMeasure`; `IfcPositiveRatioMeasure` above 0; `IfcNormalisedRatioMeasure` from 0 to 1 |
| `integer` | `IfcInteger`, `IfcCountMeasure` |
| `boolean` | `IfcBoolean`, `IfcLogical` |
| `string` | `IfcText`; `IfcLabel` and `IfcIdentifier` up to 255 code points |
| `{"enum"}` | `IfcLabel` and `IfcText`, the member id |
| `material`, slot | none |

The standard sets differ between versions, and so can the meaning of one name: `RatedVoltage` of
`Pset_ElectricalDeviceCommon` is the voltage a device is designed for in IFC4 and the range it is certified for in
IFC4.3. The set point is true in both. An author reads both before naming a property.

**The way back.** A reader that comes back from IFC finds an input through the pinned definition, on the node that holds
it, at the first of these places that the file has:

1. the standard property that the `ifcProperty` of the input or of one of its bare references names. A bounded one gives
   its `SetPointValue`. A property that a catalog field of the node fills, such as `ModelLabel` with the row id, is
   skipped;
2. `IfcxParam_Values`, under the last segment of the key of a bare reference;
3. `IfcxParam_Values`, under the input's id.

In the example below, `ratedCurrent` is found in step 1 by its own `ifcProperty`, `volume` of an IFC4.3 file in step 1 by
that of `Capacity`, `connection` in step 2 as `ConnectionSize`, and `height` in step 3.

In steps 2 and 3 a name that is also the last segment of another property, one that is no bare reference to this input,
is not taken: with an input `capacity` that is not set, `capacity` in the file is the value of `x::capacity`.
In step 2 a name that is the id of another input is not taken either, unless that input has a bare reference that is there
whenever the input has a value: with inputs `a` and `b` and only `x::a`, `= b`, `a` in the file can be the value of `a`.

**Worked example.** Two type nodes, their definitions resolved, no value null and nothing overridden:

| Class, input or property | Value | `ifcProperty` | IFC4 ADD2 TC1 | IFC4.3 ADD2 |
|---|---|---|---|---|
| `IfcElectricFlowStorageDevice`, a vehicle charger, input `ratedCurrent` | 32 A | `Pset_ElectricalDeviceCommon`, `RatedCurrent` | that property, bounded: `IFCPROPERTYBOUNDEDVALUE('RatedCurrent',$,$,$,$,IFCELECTRICCURRENTMEASURE(32.))` | same |
| the same, property `org.example::prop::RatedCurrent`, `= ratedCurrent` | 32 A | none | not written: the input is, by step 1 | same |
| the same, input `voltageNominal` | 400 V | `Pset_ElectricalDeviceCommon`, `RatedVoltage` | that property, bounded: `IFCPROPERTYBOUNDEDVALUE('RatedVoltage',$,$,$,$,IFCELECTRICVOLTAGEMEASURE(400.))` | same |
| `IfcTank`, input `diameter` | 0.4 m | `Pset_TankTypeCommon`, `NominalLengthOrDiameter` | that property, `IfcPositiveLengthMeasure` | same |
| the same, input `volume` | 0.05 m3 | `Pset_TankTypeCommon`, `NominalCapacity` | that property, `IfcVolumeMeasure` | IFC4.3 has renamed it, so reported; the next row holds the value |
| the same, property `org.example::prop::Capacity`, `= volume` | 0.05 m3 | `Pset_TankTypeCommon`, `TankNominalCapacity` | IFC4 lacks it, so reported; the row above holds the value | that property, `IfcVolumeMeasure` |
| the same, input `height` | 0.6 m | none | `IfcxParam_Values`, `height`, `IfcLengthMeasure` | same |
| the same, input `connection` | 0.02 m | none | not written: the next row holds the value | same |
| the same, property `org.example::prop::ConnectionSize`, `= connection` | 0.02 m | none | `IfcxParam_Values`, `ConnectionSize`, `IfcLengthMeasure` | same |

Without the row of `Capacity`, an IFC4.3 file would hold `volume` in `IfcxParam_Values`.

The sets of the example were read on 2026-12-22 in the published documentation of IFC4 ADD2 TC1 and of IFC4.3
([ElectricalDeviceCommon](https://standards.buildingsmart.org/IFC/RELEASE/IFC4/ADD2_TC1/HTML/schema/ifcelectricaldomain/pset/pset_electricaldevicecommon.htm)
and [4.3](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_ElectricalDeviceCommon.htm),
[TankTypeCommon](https://standards.buildingsmart.org/IFC/RELEASE/IFC4/ADD2_TC1/HTML/link/pset_tanktypecommon.htm)
and [4.3](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/Pset_TankTypeCommon.htm)). All are
`PSET_TYPEDRIVENOVERRIDE`, so they fit a type and an occurrence. `NominalSupplyVoltage`
of `Pset_ElectricFlowStorageDeviceTypeCommon` is not for the voltage of the charger: that set describes a source of supply, and a
charger takes its voltage from the grid. No exporter has written them yet.

## Catalog fields

Catalog fields go to `IfcxParam_Catalog` (provisional name) on the type, through `HasPropertySets`,
so a catalog field never clashes with an input or property; some also go to
`Pset_ManufacturerTypeInformation`. Names and IFC types are draft.
`IfcURIReference` is not usable as a property value in IFC4 ADD2 TC1, so URIs are `IfcLabel`
there.

| Field | Property | IFC4 ADD2 TC1 | IFC4.3 ADD2 |
|---|---|---|---|
| `manufacturer` | `Manufacturer` | `IfcLabel` | `IfcLabel` |
| `uri` | `DefinitionURI` | `IfcLabel` | `IfcURIReference` |
| `articleNumber`, `gtin`, `gln` | `ArticleNumber`, `GTIN`, `GLN` | `IfcIdentifier` | `IfcIdentifier` |
| `status` | `Status`, the role value | `IfcLabel` | `IfcLabel` |
| `successor` | `Successor`, the successor as stored: a row id, or `<package id>#<row id>` | `IfcLabel` | `IfcLabel` |
| `validFrom`, `validTo` | `ValidFrom`, `ValidTo` | `IfcDate` | `IfcDate` |
| `text`, `disclaimer` | `CatalogText`, `Disclaimer` | localised text, below | same |
| `accessories` | [Accessories](#accessories) | n/a | n/a |
| `package`, `digest` | not exported: together they are the package pin | n/a | n/a |
| `ifcxparam::row` | not exported, except as type `Name` and `ModelLabel` | n/a | n/a |

The type also gets `Pset_ManufacturerTypeInformation` (set and property names unconfirmed:
the `.exp` files hold no property sets; they are confirmed against the published IFC4 and IFC4.3
property set definitions before M1d): `Manufacturer`, `ArticleNumber`,
`GlobalTradeItemNumber` from `gtin`, `ModelLabel` from `ifcxparam::row`. An absent field
writes no property, and the set is not written when it would be empty (draft).

Localised text is one `IfcPropertyTableValue`: `DefiningValues` the BCP 47 tags as `IfcLabel`,
sorted, `DefinedValues` the texts as `IfcText` (draft).

### Accessories

Each accessory in the type node's `ifcxparam::catalog` `accessories` is a part of every occurrence of
that type (provisional, [Annex C items 69 and 174](spec-sketch.md#annex-c-open-items)).

| Item | Rule | Status |
|---|---|---|
| Type | one `IfcDiscreteAccessoryType` for each type node and accessory, `Name` the accessory id, `Tag` its `articleNumber`, `PredefinedType` `NOTDEFINED`; no representation map and no material; declared by the project as every exported type is | draft |
| Its catalog fields | `ArticleNumber`, `GTIN` and `CatalogText` from `articleNumber`, `gtin` and `text`, in an `IfcxParam_Catalog` and a `Pset_ManufacturerTypeInformation` of that type, as [above](#catalog-fields); `Manufacturer` is the type node's, and `ModelLabel` is not written | draft |
| Occurrence | one `IfcDiscreteAccessory` for each occurrence and accessory, linked to that type by one `IfcRelDefinesByType`, `Name` the accessory id, `Tag` `$`, `PredefinedType` `$`; in the occurrence's `IfcRelAggregates` with its generated children, never contained | draft |
| Geometry | none: `Representation` `$`, `ObjectPlacement` identity relative to the occurrence. The accessory's geometry, if any, is in the body of the occurrence | draft |
| Label | the package's `label` of the accessory is not on the type node and is not exported | draft |

## Placement and geometry

| Item | Rule | Status |
|---|---|---|
| Matrix | `usd::xformop` `transform` is row-vector: rows 0 to 2 are the images of x, y, z, row 3 the translation | draft |
| Placement | `IfcLocalPlacement` relative to the placement of the parent node's entity (spatial node or parent element), since `usd::xformop` is parent-relative; a synthesized storey does not change this; an element whose parent is the project has `PlacementRelTo` `$`; a hosted occurrence as in [Hosted openings](#hosted-openings-v11-direction); `Location` row 3, `RefDirection` row 0, `Axis` row 0 × row 1 | draft |
| Non-rigid | rows 0 to 2 not orthonormal within 1e-9: export error for that occurrence | draft |
| Mirrored | determinant −1: placement as above, no map (see Maps), points written with z negated and each triangle's index order reversed; applied top-down: when an element is mirrored after its own negation, each of its generated children and child elements first has z negated in rows 0 to 3 of its transform, which flips whether it is mirrored; "mirrored" in Maps and ports means after this negation; a spatial node with determinant −1 is an export error that stops the export | draft |
| Digest check | each baked node checked before export; a failure withholds that geometry and is reported | settled ([ADR 0012](adr/0012-ifc4-export.md)) |
| Body | each baked child an `IfcTriangulatedFaceSet` (indices + 1, `Closed` `$`, no normals); split parts (`Body.<part>`) are items of one representation, sorted by child name | settled for the face set; the rest draft |
| Representation type | `Tessellation` for a representation of face sets (on a map, or on an occurrence without one); `MappedRepresentation` for an occurrence representation that holds an `IfcMappedItem` | draft |
| Maps | decided once per type for all identifiers: when every occurrence of the type uses the same baked node paths for every identifier and none is mirrored, one `IfcRepresentationMap` per identifier and view on the type, `MappingOrigin` the object origin, used through `IfcMappedItem` with an identity operator; otherwise every identifier per occurrence | settled for the shared-body criterion ([ADR 0012](adr/0012-ifc4-export.md)); the rest draft |
| Clearance | one `Clearance` representation with one closed face set per envelope (`Closed` `.T.`); per envelope an `IfcShapeAspect` with its own `IfcShapeRepresentation` (`Clearance`, `Tessellation`, that one face set), `Name` the envelope id, `Description` its kind from the pinned definition (else `$`), `ProductDefinitional` FALSE, `PartOfProductDefinitionShape` the map or the occurrence shape; ISO 16757-2's overall space is derived on export from the product's `Body` and the other envelopes, with no envelope kind of its own (Annex C item 82) | draft |
| Body parts | an `IfcShapeAspect` per `Body.<part>`, `Name` the part name, `ProductDefinitional` TRUE, holding that part's items; IFC4 links a constituent to its aspect by equal names (unconfirmed) | draft |
| Clearance in IFC2x3 | dropped and reported | settled |

## Ports

| Item | Rule | Status |
|---|---|---|
| Entity | `IfcDistributionPort` nested by `IfcRelNests`, `RelatedObjects` ordered by port id; `Name` the port id; `PredefinedType` `domain`, `FlowDirection` `flow`, `SystemType` `system` or `$`; an enumeration error ([Enumeration values](#types-and-occurrences)) in `domain`, `flow` or `system` drops that port only. Every `domain` and `flow` a definition can state is in both schemas; the systems `CATENARY_SYSTEM`, `FIXEDTRANSMISSIONNETWORK`, `MOBILENETWORK`, `MONITORINGSYSTEM`, `OPERATIONALTELEPHONYSYSTEM`, `OVERHEAD_CONTACTLINE_SYSTEM`, `RETURN_CIRCUIT` are IFC4.3 only, so each is an export error for IFC4, as Annex C item 29 decides for other values | settled for the attributes ([sketch](spec-sketch.md#ports)); order and `$` draft |
| Source | the derived record's evaluated ports, object frame, SI | settled |
| On the type | when every occurrence of the type has the same evaluated ports and none is mirrored; `PlacementRelTo` `$`, frame in the object frame (the map origin) | settled for the same-ports condition ([sketch](spec-sketch.md#ifcx-carrier)); the mirrored exclusion and the rest draft |
| On each instance | always, so instances can be connected; `PlacementRelTo` the instance placement | draft |
| Type ports to instance ports | `IfcRelDefinesByObject` from each type port to the instance ports with the same port id (unconfirmed) | draft |
| Placement | `Location` frame `origin`, `Axis` frame `axis`, `RefDirection` frame `refDirection`; on a mirrored occurrence or mirrored generated child (after the negation in [Mirrored](#placement-and-geometry)), the z of all three negated | draft |
| `IfcxParam_Port` | per port with any of these fields: `Code` `IfcIdentifier`; `ConnectionTypes` `IfcPropertyListValue` of `IfcLabel` (IFC4) or `IfcURIReference` (IFC4.3); `NominalSize` `IfcLabel`; `Size` `IfcPositiveLengthMeasure`; `Height` `IfcPositiveLengthMeasure`, when the port states it; the cable fields `voltage` (one nominal value), `voltageType` (`AC`, `DC` or `ACDC`), `phases` (1 to 3) and `crossSection` are written aligned with their ETIM features, in rows added in M1b (Annex C item 70) | draft |

## Materials, classification, library reference

| Item | Rule | Status |
|---|---|---|
| Material | one `IfcMaterial` per material node, `Name` its `bsi::ifc::material` `code`; its `uri` as an `IfcLibraryReference` (`Location` the URI, `Identification` the code) through `IfcExternalReferenceRelationship` | draft |
| Material source | the material nodes the `Body` baked children inherit, else the node's own `material` edge: one gives `IfcMaterial`, several an `IfcMaterialConstituentSet` with constituent `Name` the part name; on `IfcWindow`, `IfcDoor` and their types a part not named `Lining`, `Framing` or `Glazing` is reported (names unconfirmed) | draft |
| Material target | `IfcRelAssociatesMaterial` on the type when every occurrence has the same materials, otherwise on each occurrence; a generated child gets its own | settled for the relationship ([ADR 0012](adr/0012-ifc4-export.md)); target draft |
| Classification | per entry: `IfcClassification` (`Name` `system`, `Edition` `version`) shared per system and version; `IfcClassificationReference` (`Identification` `code`, `Location` `uri`, `ReferencedSource` the system's `IfcClassification`) shared per entry; one `IfcRelAssociatesClassification` per type node and entry | settled for the relationship ([ADR 0012](adr/0012-ifc4-export.md)); attributes draft |
| Library reference | `IfcLibraryReference` shared per pin: `Location` the catalog `uri` (for an instance without a type node, the pinned definition's `uri` when resolved, else `$`), `Identification` `id@version`, `Name` `$`, `Description` `ref.digest`; one `IfcRelAssociatesLibrary` per type node, and per instance that has its own `ifcxparam::ref` and no type node | draft |

## Skipped nodes

Nodes with `ifcxparam::definition`, material nodes, baked nodes (written as geometry of
the occurrence that uses them) and nodes without `bsi::ifc::class` are not written as entities.
A node whose class is not a product, spatial element or project is skipped and reported (draft).
Not exported (draft): `ifcxparam::bakeProfile` (the exported identifiers are those baked),
`ifcxparam::bind`, the derived record except its ports, and `usd::usdgeom::visibility`.

## Evaluating exporters

An evaluating exporter may write swept solids, such as `IfcExtrudedAreaSolid`, where a
baked-only exporter writes `IfcTriangulatedFaceSet`; both conform. Between the two exports of
one file, GlobalIds, entity classes, names and attributes, property sets and values,
relationships, placements, ports, representation identifiers and maps are identical; only
representation items and representation types may differ.

## Hosted openings (v1.1, direction)

Hosts and openings are [Part 2](spec-sketch.md#hosts-and-cutting) of the sketch. Every row here is
draft, and none was exported. A window or door's operation type follows IFC handing, the export
target's convention, so no hinge mapping step applies (Annex C item 40).

| Item | Rule |
|---|---|
| Hosted occurrence | a typed child of an element that is not a generated child; contained in its host's storey; when an opening is written it is placed relative to the host at the occurrence transform and the occurrence relative to the opening with an identity placement (unconfirmed); without an opening the occurrence is placed relative to the host; when a hosted occurrence with a `Void` gets no written opening, its host is written as a host with `baseKnown: false`; it gets none when it is an export error or is skipped, is mirrored, or sits in a mirrored host (the last two after the negation in [Mirrored](#placement-and-geometry), and outside the sketch's [placement restriction](spec-sketch.md#hosts-and-cutting)) |
| Opening element | `IfcOpeningElement`, `PredefinedType` `OPENING`; neither contained nor given a material (rule `NoVoidElement`) |
| Roles | on the hosted occurrence: `#opening` (`IfcOpeningElement`), `#voids` (`IfcRelVoidsElement`), `#fills` (`IfcRelFillsElement`); never the `Void` node path, which equal windows share |
| Host with `baseKnown: true` | its `BodyBase` written under identifier `Body`; each filling's `Void` written as the `Body` of its `IfcOpeningElement`; neither `BodyBase` nor `Void` written under its own identifier |
| Host with `baseKnown: false` | its stored `Body`, no `IfcOpeningElement`, fillings without `IfcRelFillsElement`, the loss reported per host ([ADR 0012](adr/0012-ifc4-export.md)) |
| Model view | declared as in the Header row; a Reference View export, which writes bodies already cut and no `IfcRelVoidsElement`, is not mapped here |
