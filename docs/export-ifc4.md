# IFC4 and IFC4.3 export mapping

This page gives the mapping a baked-only exporter, one that does not evaluate definitions,
applies when it writes an ifcx-param file as IFC4 ADD2 TC1 or IFC4.3 ADD2.
The decision and its reasons are in [ADR 0012](adr/0012-ifc4-export.md); the
carrier keys are in the [spec sketch](spec-sketch.md#ifcx-carrier). The main tables cover v1.0.
Rows needed only for hosted openings are in [Hosted openings](#hosted-openings-v11-direction).

**Checked at the start of M1d (2026-12-22).** Every row was read against the EXPRESS files and the
documentation buildingSMART publishes for IFC4 ADD2 TC1 and IFC4.3 ADD2, and against the rules of
its validation service ([validation pin](export-acceptance.md#validation-pin)). The rows that were wrong
or open are corrected here and listed in [What the check changed](#what-the-check-changed). The
[reference exporter](examples/tools/export-ifc.mjs) follows this page. The [expected files](examples/expected) are its
exports of the [catalog example](examples/catalog-products.ifcx). They, and its exports of
[edits of that example](examples/tools/export-cases.mjs) for the rows it does not reach, have no error in the
service's schema, header and rule checks, run locally ([what was run](review-log.md)).

Status: *settled*: another document in this folder states the rule. *Confirmed*: a rule of this page,
checked as above. *Decided*: IFC leaves the point open, or its documents disagree, and this page chooses
(maintainer, 2026-12-22); the choice can change without a change to an IFCX file ([Annex
C](spec-sketch.md#annex-c-open-items) item 182). *Draft*: not checked; only the rows of [Hosted
openings](#hosted-openings-v11-direction), which are confirmed in M2. "Type node", "occurrence" and "instance"
are as in the [glossary](spec-sketch.md#glossary). An *export error* belongs to this mapping only and is not one
of the sketch's [error kinds](spec-sketch.md#error-kinds): the exporter writes nothing for the entity or
occurrence named and reports it. An export error on a type also drops its occurrences, and one on an
occurrence also drops the occurrences below it; each is reported by its own path. What a type holds because "every
occurrence" of it is the same depends on the occurrences that are written, and on no other. An error that *stops the
export* writes no file.

An attribute that no row names is `$` in the exports of the reference exporter. Another exporter may give it a value.

## Model view

Both files declare the Reference View, the maintainer's decision of 2026-12-07. The validation
service asks for exactly one view it knows, and in IFC4 it refuses the Design Transfer View.

The export also holds entities that the Reference View leaves out: `IfcLibraryReference`,
`IfcRelAssociatesLibrary` and `IfcExternalReferenceRelationship` in both schemas, and
`IfcShapeAspect` in IFC4.3. They carry the pin of the definition, the dictionary entry of a material and
the kind of an envelope, which have no other place. The service reports them as warnings, by rule
IFC430 in IFC4.3 and IFC400 in IFC4. The pinned local run gives no warning in IFC4
([limitation](milestones/m1d-exit.md#known-limitations)). A reader that knows the Reference View alone can ignore them.

IFC4.3 ADD2 gives `IfcDerivedUnit` and `IfcCartesianPointList3D` one more optional attribute than IFC4,
written `$`.

## Identity

| Entity | GlobalId | Status |
|---|---|---|
| Any entity written from an IFCX node (project, spatial node, type, occurrence, generated child) | the node path's 128 bits in IFC base-64 | settled for generated children ([sketch](spec-sketch.md#generated-identity)); confirmed for other nodes |
| A node whose path is not a UUID in lower case | the files of this carrier have UUID paths; for others, a path that is itself an IFC GlobalId is kept, and any other gives the role GlobalId `"<path>/#node"`. A UUID with capitals is such an other path, since two paths can differ in case alone. A kept GlobalId can be that of a UUID path in the same file; the export then stops with an error that names it | decided |
| Any rooted entity with no IFCX node | role GlobalId: UUIDv5(identity namespace, `"<anchor path>/<role>"`) over UTF-8, in IFC base-64, with anchor and role from the table below | confirmed |
| Two exports of one file, IFC4 or IFC4.3 | identical GlobalIds; baked-only against evaluating in [Evaluating exporters](#evaluating-exporters) | settled for two exports by one exporter ([plan](implementation.md#export-acceptance-bar)); across schemas and exporters confirmed |

Every role starts with `#`, which no op id or repeat key contains, so a role preimage never equals
a generated child's. The role list is closed; an exporter that needs another entity waits for a
row here.

| Anchor | Role | Entity |
|---|---|---|
| a node whose path is not a UUID in lower case, nor a GlobalId | `#node` | the entity of that node |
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
| Header | `FILE_SCHEMA(('IFC4'))` or `(('IFC4X3_ADD2'))`. `FILE_DESCRIPTION` names one model view, `'ViewDefinition [ReferenceView_V1.2]'` in IFC4 and `'ViewDefinition [ReferenceView]'` in IFC4.3, with level `'2;1'` ([Model view](#model-view)). `FILE_NAME`: name `<header id>.ifc`, or `model.ifc` when the header has no `id`; author the IFCX header `author`, empty and not reported without one; time stamp the IFCX header `timestamp`; one that is not an ISO 8601 date and time, or whose day is not in the calendar, is reported and written as `1970-01-01T00:00:00Z`, since the service refuses an empty one; originating system `<company> - <application> - <version>`, with no dash in the first two and a version such as `1.0.0`; the other fields are the exporter's | confirmed |
| `IfcOwnerHistory` | `$` on every rooted entity (optional in both schemas) | confirmed |
| Units | SI `IfcUnitAssignment`: metre, radian, square metre, cubic metre, plus kilogram `(MASSUNIT, .KILO., .GRAM.)`, watt, kelvin, pascal, volt, ampere, second or m3/s when a property or attribute of that measure is written | settled for SI ([ADR 0012](adr/0012-ifc4-export.md)); unit set confirmed |
| Contexts | one `IfcGeometricRepresentationContext` (`Model`, dimension 3, precision 1e-5, world origin); one subcontext per identifier and view, `ContextIdentifier` the identifier, `TargetView` the baked name's `@<view>` or `MODEL_VIEW`; the subcontext `Body` with `MODEL_VIEW` is always written, also in a file without a body (rule GEM052); a view not in `IfcGeometricProjectionEnum` is `USERDEFINED` with `UserDefinedTargetView` the view name (rule `UserTargetProvided`) | confirmed |
| Project | `IfcProject` from the node with class `IfcProject`; `Name` the IFCX header `id`; without one `model`, which is reported (the schemas require a name, rule `HasName`) | confirmed; without an `id` decided, Annex C item 184 |
| Spatial nodes | a node of class `IfcSite`, `IfcBuilding` or `IfcBuildingStorey` that is a child of the project or of a written spatial node is written, `Name` its child name; each project or spatial node aggregates its spatial children. A site may stand in a project or site, a building also in a building, a storey also in a building or storey; any other nesting stops the export (rule SPS002) | confirmed |
| Placement below a skipped node | a node that stands in the tree and is not written, such as an `IfcSpace` or a node with no class, passes its children on to the node above it. Its `usd::xformop` is multiplied into theirs: child × skipped node, the sum over k = 0, 1, 2 in that order, plus the translation | confirmed |
| Missing levels | of project, site, building and storey, the levels missing above a written spatial node are synthesized, with role GlobalIds, `Name` `$`, identity placements, `CompositionType` `ELEMENT`; each written or synthesized building without a storey gets one (role `#storey`, anchored on the building); an occurrence with no storey ancestor and no element parent goes into the synthesized storey of its building, or, when its building has storeys of its own, into the first of them; one under a site or the project uses the first building; when an occurrence needs a storey and no building is written or synthesized, `#building` is synthesized as above under the first written site, or under a synthesized `#site` when there is none, with its storey. First is by the tree from the project down, depth first: the children of a node by child name in code point order, as the names stand in the file, and synthesized ones last. A node that is not written counts there with its own name, and what is below it comes at its place: of a storey `B` and a group `A` that holds a storey `Z`, the first is `Z`. So `10` comes before `2`, and neither the order in which a node names its children nor the position in `data` counts, since JSON gives the members of an object no order. An occurrence that the file puts in no storey is [reported](#skipped-nodes) | confirmed; the order and the report decided, Annex C item 186 |
| Spatial placement | a written spatial node is placed from its `usd::xformop` like an element; a storey's `Elevation` is the z of that translation in IFC4, `$` without one, and always `$` in IFC4.3, which deprecates it (rule IFC102) | confirmed |
| Types | `IfcRelDeclares` from the project to every exported type | confirmed |
| Strings | NFC, then ISO 10303-21 encoding (`''`, `\\`, `\X2\`, `\X4\`); never read as STEP syntax | settled ([sketch](spec-sketch.md#trust-and-strings)) |
| String length | counted in code points after NFC, before encoding; a property value over 255 is `IfcText` whatever type its row names, and in an `IfcPropertyListValue` every member is then `IfcText` (rule WR31); an entity attribute of type `IfcLabel` or `IfcIdentifier` over 255 is an export error. `IfcText` and `IfcURIReference` have no limit, so a `Description` or a `Location` of any length is written | confirmed |
| Reals | the digits of canonical JSON (RFC 8785), always with a `.`, and with `E` for `e`: `0.`, `0.45`, `0.00001`, `1.E-7`, `1.E+21`. They are the shortest that read back as the same binary64 | confirmed |

## Types and occurrences

| Item | Rule | Status |
|---|---|---|
| Type entity | the specific `*Type` of the type node's `bsi::ifc::class` (`IfcSanitaryTerminal` gives `IfcSanitaryTerminalType`), with a `StandardCase` suffix dropped (`IfcWallStandardCase` gives `IfcWallType`); a class that is the `*Type` itself (`IfcWallType`) is that of the type of `IfcWall`; a class absent from the target schema (`IfcBuiltElement` in IFC4), or with no `*Type` that can be instantiated (`IfcFlowTerminalType` is abstract), is an export error; a deprecated class as in [Deprecated constructs](#deprecated-constructs); IFC2x3 rules in ADR 0012 | settled for the specific type ([ADR 0012](adr/0012-ifc4-export.md)); the rest confirmed |
| Type `Name` | `bsi::ifc::prop::TypeName`, else `ifcxparam::row`, else the definition id | confirmed |
| Type `Tag` | catalog `articleNumber`, else `$`; `ApplicableOccurrence` is `$` | confirmed |
| Type attributes | only from `ifcxparam::ifc` `type`; an attribute the target entity lacks is skipped and reported; a mandatory enumeration attribute the key lacks is `NOTDEFINED` (read from the target schema, such as `OperationType` on `IfcDoorType`); the allowlist is [Settable IFC attributes](../spec/settable-attributes.md) | settled for the key as the only source ([sketch](spec-sketch.md#properties-and-ifc-attributes)); the rest confirmed |
| Type attribute defaults | on `IfcWindowType` and `IfcDoorType`, `ParameterTakesPrecedence` FALSE when the key lacks it | confirmed |
| What a type inherits | the pin, row, catalog, value and slot keys that an `inherits` edge of the type node supplies count as its own. Everything else is read from the type node's own attributes; a base node is reported as not written, and what only it holds, such as a classification, a `TypeName` or a property, is not in the export | confirmed |
| Type property sets | through `HasPropertySets` on the type | confirmed |
| Occurrence entity | the occurrence's `bsi::ifc::class`, with a `StandardCase` suffix dropped, since both schemas deprecate those classes; linked by `IfcRelDefinesByType` to the type at its edge named after its class as stated ([sketch](spec-sketch.md#ifcx-carrier)): `wallStandardCaseType` for `IfcWallStandardCase`. Another `*Type` edge is reported and gives no type. The definition is the one that `ifcxparam::ref` pins, which comes through any edge ([Composition](../spec/value-resolution.md#composition)). Two edges of the occurrence, or of a node it inherits from, that supply the same pin, row, catalog, value or slot key are an export error (`inheritsConflict`). A class that is not that of the type, at whichever `*Type` edge, each after the replacements of [Deprecated constructs](#deprecated-constructs), is an export error that names both; a child of a storey is contained in it; one with no storey ancestor as in Missing levels | confirmed |
| Occurrence `Name` | its child name in the parent's `children` | confirmed |
| Occurrence attributes | only from `ifcxparam::ifc` `occurrence`; `PredefinedType` `$` when absent | settled for the key as the only source ([sketch](spec-sketch.md#properties-and-ifc-attributes)); `$` confirmed |
| Attributes the type decides | on an occurrence with a type, `PredefinedType` is `$` when the type has one other than `NOTDEFINED` (rule OJT001), and `OperationType`, `PartitioningType` and their `UserDefined` attributes are always `$` (rules BLT001 and BLT002). A value of the occurrence that differs from the type's is reported | confirmed |
| User-defined kinds | `UserDefinedOperationType` and `UserDefinedPartitioningType` only beside `USERDEFINED`; otherwise skipped and reported | confirmed |
| Deprecated constructs | a class or value is written as its replacement, written as it is or an export error, and an attribute is skipped; each is reported ([rules and list](#deprecated-constructs)) | decided |
| Enumeration values | a value not in the target schema's enumeration (`LIFTING_*` door operations are IFC4.3 only, and so are seven [port systems](#ports)) is an export error, and so is `USERDEFINED` without `ElementType` on a type or without `ObjectType` on an occurrence (rule `CorrectPredefinedType`) | confirmed |
| Instance status | an instance whose `inputsHash` no longer matches its composed inputs, whose `ifcxparam::stale` is `stale` or `failed`, or that has no derived record, is an export error, since its stored geometry and its current values can disagree; a `sourceHash` mismatch needs an evaluator ([Evaluating exporters](#evaluating-exporters)) | confirmed |
| Bake profile of an instance | an instance whose `bakeProfileDigest` is not that of [the project's bake profile](../spec/hashes-records.md#bake-profile-digest) is an export error, and so is one whose record has none (`recordShape`), since nothing says under which profile it was baked. A project's profile without a list of `representations` is read as `Body` alone, and this is reported | decided, Annex C item 71 |
| Later release | a record whose `language` is a release the exporter does not know: its definition does not load ([Release](spec-sketch.md#definition-documents)), so the record cannot be checked. The occurrence is written without geometry and ports, and this is reported | decided, Annex C item 184 |
| Generated child | a child of an instance whose name, with `~` read as `/`, is a key of the parent's `derived.dependencies.uses`, or whose last step (after the last `~`, without its `:<key>`s) is the id of an `element` op at any depth of the definition that encloses it: the one the parent pins itself or through its type node, or for a name with earlier steps the one that `uses` names for them | confirmed |
| Generated children | `IfcRelAggregates` from the parent element; never contained | confirmed |

### Deprecated constructs

What each schema deprecates among the classes, attributes and values a definition can set, from the documentation of
both schemas and from rule IFC102 of the validation service. Neither has the whole list. One definition should
export to both schemas, so the exporter helps where IFC names a way. *Decided* ([Annex
C](spec-sketch.md#annex-c-open-items) item 182):

1. **Replaced.** A class or value for which the IFC4.3 page names one replacement that a definition can set is written as
   that replacement, and reported. From there on the replacement is the class or value written, also where a
   [standard property](#standard-properties) asks for it. The new class of a distribution board has every
   `PredefinedType` of the old one.
2. **Error.** A class or value with no such replacement that rule IFC102 refuses is an export error.
3. **Written.** A class or value that only the documentation deprecates is written as it is, and reported.
4. **Skipped.** A deprecated attribute is not written, and reported. The exporter does not move its value to the type.

| Class or value | IFC4 ADD2 TC1 | IFC4.3 ADD2 |
|---|---|---|
| a `StandardCase` class | the class without the suffix, not reported | same |
| `IfcElectricDistributionBoard` | allowed | replaced: `IfcDistributionBoard` |
| `IfcCivilElement` | allowed | error |
| `IfcFlowTerminal`, `IfcFlowFitting`, `IfcFlowSegment`, `IfcFlowController`, `IfcFlowMovingDevice`, `IfcFlowStorageDevice`, `IfcFlowTreatmentDevice`, `IfcEnergyConversionDevice` | error, also on a node with no type | same |
| `IfcDistributionElement`, `IfcFurnishingElement` | written | written |
| `IfcCableCarrierFittingTypeEnum`: `TEE`, `CROSS` | allowed | replaced: `JUNCTION` |
| `IfcCableCarrierFittingTypeEnum`: `REDUCER` | allowed | replaced: `TRANSITION` |
| `IfcWallTypeEnum`: `POLYGONAL`, `STANDARD` | error | error |
| `IfcWallTypeEnum`: `ELEMENTEDWALL` | error | allowed |
| `IfcBuildingElementProxyTypeEnum`: `PROVISIONFORSPACE`, `PROVISIONFORVOID` | allowed | error: the page names `IfcVirtualElement`, which has no type |
| `IfcBuildingElementProxyTypeEnum`: `COMPLEX`, `ELEMENT`, `PARTIAL` | written | written |
| `IfcFireSuppressionTerminalTypeEnum`: `SPRINKLERDEFLECTOR` | allowed | error |
| `IfcGeographicElementTypeEnum`: `SOIL_BORING_POINT` | not in the schema, so an error | error: the page names `IfcBorehole`, which has no type |
| `IfcSanitaryTerminalTypeEnum`: `WCSEAT` | written | written |
| `IfcFootingTypeEnum`: `CAISSON_FOUNDATION` | allowed | written |

| Attribute | IFC4 ADD2 TC1 | IFC4.3 ADD2 |
|---|---|---|
| `SteelGrade` of `IfcReinforcingBar`, `IfcReinforcingMesh`, `IfcTendon`, `IfcTendonAnchor`, and of `IfcTendonConduit`, which IFC4 lacks | skipped | skipped |
| `NominalDiameter`, `BarLength`, `BarSurface` of `IfcReinforcingBar` | skipped | skipped |
| `MeshLength`, `MeshWidth`, `LongitudinalBarNominalDiameter`, `TransverseBarNominalDiameter`, `LongitudinalBarCrossSectionArea`, `TransverseBarCrossSectionArea`, `LongitudinalBarSpacing`, `TransverseBarSpacing` of `IfcReinforcingMesh` | skipped | skipped |
| `NominalDiameter`, `NominalLength` of `IfcMechanicalFastener` | skipped | skipped |
| `NumberOfRisers`, `NumberOfTreads`, `RiserHeight`, `TreadLength` of `IfcStairFlight` | skipped | skipped |
| `NominalDiameter`, `CrossSectionArea` of `IfcTendon` | skipped | skipped |
| `PreStress`, `FrictionCoefficient`, `AnchorageSlip`, `MinCurvatureRadius` of `IfcTendon`; `NominalDiameter`, `CrossSectionArea`, `SheathDiameter` of `IfcTendonType` | skipped, by the rule and the change log | allowed |
| `ConstructionType` of `IfcPile` | skipped | skipped |

The sizes of `IfcReinforcingBar`, `IfcReinforcingMesh` and `IfcMechanicalFastener`, and in IFC4 the `ConstructionType` of
`IfcPile`, are deprecated by the documentation and not by the rule, so a file that has them passes the service.
The type entity of the first three has the same attributes, and there they are allowed: a definition states a size on the type.

The IFC4 ADD2 TC1 pages contradict themselves here. The change log at the end of a page sets the status of more settable
attributes to deprecated than the text of the attributes does: the sizes and `BendingShapeCode` on `IfcReinforcingBarType`
and `IfcReinforcingMeshType`, `BarSurface` on the former, the sizes on `IfcMechanicalFastenerType`, and
`CrossSectionArea` of `IfcReinforcingBar`. For the bar and the mesh the text says the opposite: use the attribute of the
type. Rule IFC102 refuses none of these. This page follows the text, so they are allowed. For the other attributes of
`IfcTendon` and `IfcTendonType` in the table the rule and the change log agree, and they are skipped.

## Values and properties

| Item | Rule | Status |
|---|---|---|
| Values set | `IfcxParam_Values`. A type node's set holds every type-scoped input after defaults; an instance's set holds every instance-scoped input after defaults and, for an instance with no type node such as a generated child, every input after defaults. A value that a [standard property](#standard-properties) takes is not in it. A node gets the set when it holds any exported key or the set is not empty: through `HasPropertySets` on a type, `IfcRelDefinesByProperties` on an instance | settled for the name ([ADR 0012](adr/0012-ifc4-export.md)); the rest confirmed |
| Inputs after defaults | the first source that the [resolution table](../spec/value-resolution.md#resolution-table) names: for an instance-scoped input the occurrence's own key, then that of its type node; for a type node the key of its composed node, so also one that it inherits; else the input's default from the pinned definition (embedded or cached). The `inputsHash` of the record is compared with the same keys. A type-scoped key on an occurrence with a type, or an `ifcxparam::ref` that is not that of the type (`typeOverride`), is an export error; a `{q, u}` default in SI by [lowering](../spec/grammar-and-lowering.md#lowering) rules 1 and 2 (exact decimal rounded once; `deg` through the fixed factor); an unset input without a default is omitted | confirmed |
| Property names | the input id, or the names of its [bare references](#standard-properties) | confirmed |
| Unresolved definition | the stored value keys only, typed from the JSON value alone since the inline schema is not trusted (number `IfcReal`, boolean `IfcBoolean`, string `IfcLabel`, any other value omitted), and the loss reported | confirmed |
| `properties` outputs, property cells, publisher keys | into the values set of the node that holds the key, named by the key's last segment (`bsi::ifc::prop::Width` gives `Width`, `org.example::prop::NominalDiameter` gives `NominalDiameter`); `bsi::ifc::prop::TypeName` is not repeated | confirmed |
| Their measure types | a property cell takes its column `type`; a `properties` output takes its expression's type in the pinned definition; both through the value-type table below; a key no pinned definition types is typed from the JSON value as for an unresolved definition | confirmed |
| Name clash | two properties with one name in one set is an export error | confirmed |

| Value type | IFC4 ADD2 TC1 | IFC4.3 ADD2 | Status |
|---|---|---|---|
| `length` | `IfcLengthMeasure` | same | confirmed |
| `angle` | `IfcPlaneAngleMeasure`, radians | same | confirmed |
| `area`, `volume`, `mass` | `IfcAreaMeasure`, `IfcVolumeMeasure`, `IfcMassMeasure` | same | confirmed |
| `power`, `temperatureDifference` | `IfcPowerMeasure`, `IfcThermodynamicTemperatureMeasure` (kelvin); a reader sees an absolute temperature, since neither schema has a difference measure | same | decided |
| `pressure`, `time`, `voltage`, `current` | `IfcPressureMeasure` (pascal), `IfcTimeMeasure` (second), `IfcElectricVoltageMeasure` (volt), `IfcElectricCurrentMeasure` (ampere) | same | confirmed |
| `volumetricFlow` | `IfcVolumetricFlowRateMeasure` (an `IfcDerivedUnit` of m3/s, `VOLUMETRICFLOWRATEUNIT`) | same | confirmed |
| `dimensionless` | `IfcReal` | same | confirmed |
| `integer`, `boolean` | `IfcInteger`, `IfcBoolean` | same | confirmed |
| `string` | `IfcLabel`; `IfcText` over 255 code points | same | confirmed |
| `{"enum"}` | `IfcLabel` holding the member id | same | confirmed |
| `material` | `IfcLabel` holding the material node's `code`. An `IfcPropertyReferenceValue` could point at the `IfcMaterial`, but it is outside both Reference Views and IDS 1.0 cannot check it. A `{uri}` default with no material node is omitted and reported. When another material node of the file has the same code and a different `uri`, that is reported: the code alone does not say which one is meant | same | decided |
| `path`, `layerSet`, `profileSet` (1.2) | not written, and reported | same | decided |
| slot | `IfcLabel` holding `<id>@<version>` of the slot value | same | confirmed |
| expression of a dimension no value type has | an export error | same | confirmed |
| quantities | no `IfcElementQuantity` and no `Qto_` set; `area`, `volume`, `mass` go to the values set | same | confirmed |

ADR 0012 settles IFC measure types in SI units; the type names above are confirmed.

### Standard properties

An `ifcProperty` on an input or a property names the standard property that the value is
([Properties and IFC attributes](spec-sketch.md#properties-and-ifc-attributes)). This section says where an
exporter writes such a value, and is decided ([Annex C](spec-sketch.md#annex-c-open-items) item 178).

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
charger takes its voltage from the grid.

## Catalog fields

Catalog fields go to `IfcxParam_Catalog` on the type, through `HasPropertySets`,
so a catalog field never clashes with an input or property; some also go to
`Pset_ManufacturerTypeInformation`. Names and IFC types are confirmed.
`IfcURIReference` is a member of `IfcSimpleValue` in IFC4.3 ADD2 and not in IFC4 ADD2 TC1, so URIs
are `IfcLabel` there.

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

The type also gets `Pset_ManufacturerTypeInformation`, whose names and data types are the same in both
schemas: `Manufacturer`, `ArticleNumber`,
`GlobalTradeItemNumber` from `gtin`, `ModelLabel` from `ifcxparam::row`. An absent field
writes no property, and the set is not written when it would be empty (confirmed).

Localised text is one `IfcPropertyTableValue`: `DefiningValues` the BCP 47 tags as `IfcLabel`,
sorted, `DefinedValues` the texts as `IfcText` (confirmed).

### Accessories

Each accessory in the type node's `ifcxparam::catalog` `accessories` is a part of every occurrence of
that type ([Annex C items 69 and 174](spec-sketch.md#annex-c-open-items)).

| Item | Rule | Status |
|---|---|---|
| Type | one `IfcDiscreteAccessoryType` for each type node and accessory, `Name` the accessory id, `Tag` its `articleNumber`, `PredefinedType` `NOTDEFINED`; no representation map and no material; declared by the project as every exported type is | confirmed |
| Its catalog fields | `ArticleNumber`, `GTIN` and `CatalogText` from `articleNumber`, `gtin` and `text`, in an `IfcxParam_Catalog` and a `Pset_ManufacturerTypeInformation` of that type, as [above](#catalog-fields); `Manufacturer` is the type node's, and `ModelLabel` is not written | confirmed |
| Occurrence | one `IfcDiscreteAccessory` for each occurrence and accessory, linked to that type by one `IfcRelDefinesByType`, `Name` the accessory id, `Tag` `$`, `PredefinedType` `$`; in the occurrence's `IfcRelAggregates` with its generated children, never contained | confirmed |
| Geometry | none: `Representation` `$`, `ObjectPlacement` identity relative to the occurrence. The accessory's geometry, if any, is in the body of the occurrence | confirmed |
| Label | the package's `label` of the accessory is not on the type node and is not exported | confirmed |

## Placement and geometry

| Item | Rule | Status |
|---|---|---|
| Matrix | `usd::xformop` `transform` is row-vector: rows 0 to 2 are the images of x, y, z, row 3 the translation | confirmed |
| Placement | `IfcLocalPlacement` relative to the placement of the parent node's entity (spatial node or parent element), since `usd::xformop` is parent-relative; a synthesized storey does not change this; an element whose parent is the project has `PlacementRelTo` `$`; a hosted occurrence as in [Hosted openings](#hosted-openings-v11-direction); `Location` row 3, `RefDirection` row 0, `Axis` row 0 × row 1 | confirmed |
| Non-rigid | rows 0 to 2 not orthonormal within 1e-9: export error for that occurrence | confirmed |
| Mirrored | determinant −1: placement as above, no map (see Maps), points written with z negated and each triangle's index order reversed; applied top-down: when an element is mirrored after its own negation, each of its generated children and child elements first has z negated in rows 0 to 3 of its transform, which flips whether it is mirrored; "mirrored" in Maps and ports means after this negation; a spatial node with determinant −1 is an export error that stops the export | confirmed |
| Digest check | each baked node checked before export; a failure withholds that geometry and is reported | settled ([ADR 0012](adr/0012-ifc4-export.md)) |
| Broken indices | a baked mesh whose indices are not triangles of its points is withheld and reported as an error, also when its digest is right: the validation service does not find it | decided |
| Body | each baked child an `IfcTriangulatedFaceSet` (indices + 1, `Closed` `$`, no normals); split parts (`Body.<part>`) are items of one representation, sorted by child name | settled for the face set; the rest confirmed |
| Representation type | `Tessellation` for a representation of face sets (on a map, or on an occurrence without one); `MappedRepresentation` for an occurrence representation that holds an `IfcMappedItem` | confirmed |
| Swept solids | what an [evaluating exporter](#evaluating-exporters) may write in place of face sets: an extrusion or a block as `IfcExtrudedAreaSolid`, a revolution as `IfcRevolvedAreaSolid`. The profile is an `IfcArbitraryClosedProfileDef`, or with holes an `IfcArbitraryProfileDefWithVoids`; its curves are `IfcIndexedPolyCurve`, with `IfcArcIndex` for arcs. The representation, and that of a shape aspect, then has the type `SweptSolid` | decided |
| Body with a boolean | a representation in which one record is a boolean of two or more operands, or a supplied mesh, is written as its mesh as a whole, also by an evaluating exporter: one `IfcTriangulatedFaceSet` per baked mesh, type `Tessellation`, and no solid of the operands. An evaluating exporter names each such product in its report. The Reference View allows `Tessellation`, `SweptSolid` and `MappedRepresentation` for a [body](https://standards.buildingsmart.org/MVD/RELEASE/IFC4/ADD2_TC1/RV1_2/HTML/schema/templates/body-geometry-general.htm), and no type that mixes the first two. `IfcBooleanResult` waits for a decision on the model view | decided |
| Maps | decided once per type for all identifiers: when every occurrence of the type uses the same baked node paths for every identifier and none is mirrored, one `IfcRepresentationMap` per identifier on the type, `MappingOrigin` the object origin, used through `IfcMappedItem` with an identity operator; otherwise every identifier per occurrence | settled for the shared-body criterion ([ADR 0012](adr/0012-ifc4-export.md)); the rest confirmed |
| Two views of one identifier | only one is written, the one for `MODEL_VIEW`, else the first by child name; the others are reported | decided |
| Shape that is missing | a child name in the record's `outputDigest` with no baked node in the file is reported as an error, like a digest that fails | confirmed |
| Mesh that is not baked | an element with no derived record, such as a plain wall, can carry a mesh itself or on children with no `ifcxparam::baked`. A child whose name stands for a representation, such as `Body.lining`, `Clearance.use` or `Void`, is taken like a baked one. Any other is an item of its `Body`; when that has several, the child name is the part. On an instance with a record such a mesh is reported and not written, since it is not the output of the definition; so is one whose indices are not triangles of its points | decided |
| Transform of such a mesh | a mesh on a child can have a transform of its own, and there is no entity to place. The transform is applied to its points, `x` × row 0 + `y` × row 1 + `z` × row 2 + row 3, before a mirrored element negates z; when its determinant is negative each triangle's index order is reversed once more. It need not be rigid; one with determinant 0 is reported and the mesh is not written | decided |
| Clearance | one `Clearance` representation with one closed face set per envelope (`Closed` `.T.`); per envelope an `IfcShapeAspect` with its own `IfcShapeRepresentation` (`Clearance`, `Tessellation`, that one face set), `Name` the envelope id, `Description` its kind from the pinned definition (else `$`), `ProductDefinitional` FALSE, `PartOfProductDefinitionShape` the map or the occurrence shape; ISO 16757-2's overall space is derived on export from the product's `Body` and the other envelopes, with no envelope kind of its own (Annex C item 82) | confirmed |
| Body parts | an `IfcShapeAspect` per `Body.<part>`, `Name` the part name, `ProductDefinitional` TRUE, holding that part's items; both schemas link a constituent to its aspect by equal names | confirmed |
| Clearance in IFC2x3 | dropped and reported | settled |

## Ports

| Item | Rule | Status |
|---|---|---|
| Entity | `IfcDistributionPort` nested by `IfcRelNests`, `RelatedObjects` ordered by port id; `Name` the port id; `PredefinedType` `domain`, `FlowDirection` `flow`, `SystemType` `system` or `$`; an enumeration error ([Enumeration values](#types-and-occurrences)) in `domain`, `flow` or `system` drops that port only. Every `domain` and `flow` a definition can state is in both schemas; the systems `CATENARY_SYSTEM`, `FIXEDTRANSMISSIONNETWORK`, `MOBILENETWORK`, `MONITORINGSYSTEM`, `OPERATIONALTELEPHONYSYSTEM`, `OVERHEAD_CONTACTLINE_SYSTEM`, `RETURN_CIRCUIT` are IFC4.3 only, so each is an export error for IFC4, as Annex C item 29 decides for other values | settled for the attributes ([sketch](spec-sketch.md#ports)); order and `$` confirmed |
| Ids with a `/` | a port id may hold a `/`, which divides the roles of the [GlobalIds](#identity). Such a port is not written, nor is an [accessory](#accessories) with such an id, and each is reported | decided, Annex C item 184 |
| Source | the derived record's evaluated ports, object frame, SI. The ports of a record that fails the [port digest](../spec/hashes-records.md#port-digest) checks, one with no `portsDigest` among them, are withheld and reported as an error; the occurrence is written | settled |
| On the type | when every occurrence of the type has the same evaluated ports and none is mirrored; `PlacementRelTo` `$`, frame in the object frame (the map origin) | settled for the same-ports condition ([sketch](spec-sketch.md#ifcx-carrier)); the mirrored exclusion and the rest confirmed |
| On each instance | always, so instances can be connected; `PlacementRelTo` the instance placement | confirmed |
| Type ports to instance ports | matched by equal `Name`, the port id. No `IfcRelDefinesByObject`: the schema allows it between ports, but neither Reference View has it | decided |
| Placement | Use the frame's `origin` for `Location`, `axis` for `Axis` and `refDirection` for `RefDirection`. For a [mirrored](#placement-and-geometry) occurrence or generated child, negate the z component of all three. For `SINK` only, then reverse both directions, leaving `Location` unchanged. | decided |
| `IfcxParam_Port` | per port with any of these fields: `Code` `IfcIdentifier`; `ConnectionTypes` `IfcPropertyListValue` of `IfcLabel` (IFC4) or `IfcURIReference` (IFC4.3); `NominalSize` `IfcLabel`; `Size` `IfcPositiveLengthMeasure`; `Height` `IfcPositiveLengthMeasure`, when the port states it; the cable fields `Voltage` `IfcElectricVoltageMeasure`, `VoltageType` `IfcLabel` (`AC`, `DC` or `ACDC`), `Phases` `IfcInteger`, `CrossSection` `IfcAreaMeasure` | confirmed |

IFCX frames point out of the product. The [IFC port placement](https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDistributionPort.htm)
points into the product for a `SINK`. We reverse `RefDirection` along with `Axis` to keep
the height direction. This matters for asymmetric connectors.

Compare the two port frames in a common coordinate system. Derive local Y as
`Axis` × `RefDirection` **after** transforming both directions, including any reflection.
A joined `SOURCE` and `SINK` then have the same exported placement, even when only one
product is mirrored. The exporter uses the same rule for circular ports. A `SOURCEANDSINK`
keeps its outward axis, so two bidirectional ports facing each other retain opposite axes.

## Materials, classification, library reference

| Item | Rule | Status |
|---|---|---|
| Material | one `IfcMaterial` per material node that an entity of the file is associated with, `Name` its `bsi::ifc::material` `code`; its `uri` as an `IfcLibraryReference` (`Location` the URI, `Identification` the code) through `IfcExternalReferenceRelationship`. A material node that nothing is associated with, such as that of a `material` input whose part is not drawn, is not written and is reported: rule IFC106 warns of a material that nothing refers to | confirmed; not written, decided |
| Material source | the material nodes the `Body` baked children inherit, else the node's own `material` edge: one that every child has gives `IfcMaterial`; otherwise an `IfcMaterialConstituentSet` with one constituent for each child that has a material, `Name` the part name, so a part without a material stays without one, which is reported; on `IfcWindow`, `IfcDoor` and their types a part not named `Lining`, `Framing` or `Glazing`, the names IFC gives, is reported | confirmed |
| Part at the default material | a part whose record names a URI in place of a node has no `material` edge ([H7](../spec/hashes-records.md#decisions)). Its material is then the node that the element's value for that input names, after [Inputs after defaults](#values-and-properties), if that node has the same `uri`; otherwise the part has none, not that of the element either, and is reported at its baked node. The input is the one the part is named after, and for a `Body` in one piece the one its drawn solids name; an operand of a boolean and a hidden solid do not count. An exporter that reads no records compares with the default of the pinned definition, and writes none where the drawn solids of a `Body` in one piece name several inputs. Where the representation has a `use` that is not `shared`, the part can have a material of the child: it is reported, and a `Body` in one piece is taken as one that names no material. A part with a name always has a material of its own ([Material partition](../spec/hashes-records.md#material-partition)), so it never takes that of the element, also where its definition is not in the file | decided |
| Material target | `IfcRelAssociatesMaterial` on the type when every occurrence has the same materials, otherwise on each occurrence and not on the type; a `material` edge of the type is reported unless every part of every occurrence has exactly that material, or the type has no occurrence and takes it itself; a generated child gets its own | settled for the relationship ([ADR 0012](adr/0012-ifc4-export.md)); target confirmed |
| Classification | per entry: `IfcClassification` (`Name` `system`, `Edition` `version`) shared per system and version; `IfcClassificationReference` (`Identification` `code`, `Location` `uri`, `ReferencedSource` the system's `IfcClassification`) shared per entry; one `IfcRelAssociatesClassification` per type node and entry | settled for the relationship ([ADR 0012](adr/0012-ifc4-export.md)); attributes confirmed |
| Library reference | `IfcLibraryReference` shared per pin: `Location` the `uri` of the type node's `ifcxparam::catalog`, or for an instance without a type node that of the pinned definition when resolved, else `$`; `Identification` `id@version`, `Name` `$`, `Description` `ref.digest`; one `IfcRelAssociatesLibrary` per type node, and per instance that has its own `ifcxparam::ref` and no type node | confirmed |

## What the check changed

| Row | Before | Now |
|---|---|---|
| Header | view strings open; Design Transfer View with openings | the two strings above; no Design Transfer View |
| Spatial placement | `Elevation` in both schemas | IFC4 only |
| Spatial nodes | any nesting | the nestings of rule SPS002 |
| Contexts | a subcontext when used | `Body` always |
| Occurrence attributes | what the key holds | what the type decides is left to the type |
| Deprecated constructs | not named | replaced, written, skipped or an export error, and always reported |
| Reals | `1.E-05` | `0.00001`, `1.E-7` |
| `material` values | `IfcPropertyReferenceValue` | `IfcLabel` |
| Port axis | the frame's `axis` | negated for `SINK`, and `RefDirection` with it |
| Type and instance ports | `IfcRelDefinesByObject` | equal names |
| `IfcxParam_Port` | cable fields open | four properties |

## Skipped nodes

**Whatever is in the file and not in the export is in the report, by node path.** The list of what needs no
report is closed (confirmed):

- nodes with `ifcxparam::definition` or `ifcxparam::mesh`: documents, which the library reference pins;
- baked nodes that an element uses: they are its geometry;
- `ifcxparam::bakeProfile` (the exported identifiers are those baked), `ifcxparam::baked`, `ifcxparam::bind`, the derived
  record except its ports, and `usd::usdgeom::visibility`;
- the [catalog fields](#catalog-fields) that say so.

These are reported (confirmed):

| In the file | In the export |
|---|---|
| a node in the tree with no class, or with a class that is no element, building, storey, site or project, such as `IfcSpace` | not written; the nodes below it are, as in [Placement below a skipped node](#file-project-and-spatial-structure) |
| an edge in `children` or `inherits` that the file has no node for, or that no row of this page reads, such as a type of a storey, a child of a type node, or a material edge of an element whose parts do not all have that material | nothing: the node is written without it |
| a document or a material below another node than the project | the edge is not written; the node itself is as usual |
| an occurrence with no storey ancestor and no element parent | written, in the storey that [Missing levels](#file-project-and-spatial-structure) gives it. The report names that storey, or says that the export made it (Annex C item 186) |
| a node that the tree reaches a second time | written once, at the first place in the tree as the file has it: from the project down, depth first, the children of a node by child name in code point order (Annex C item 186). Its name, its parent, its placement and its storey are those of that place |
| a node that the tree does not reach, and that is no type node, document, material or baked node of an element | nothing |
| a type node with no `ifcxparam::ref`, of its own or inherited | nothing: its occurrences are written without a type. Its children are not theirs, since an `inherits` edge supplies attributes only ([Terms](../spec/value-resolution.md#terms)); an exporter that also reads files that compose children this way may write them on each occurrence (*decided*) |
| a mesh on a node that is no element | nothing |
| an attribute with no row on this page for its node, such as a property of a storey, a key without `::prop::`, or a stored value that is no input of the definition on that side of the type | nothing |

## Evaluating exporters

An evaluating exporter may write [swept solids](#placement-and-geometry), such as `IfcExtrudedAreaSolid`, where a
baked-only exporter writes `IfcTriangulatedFaceSet`; both conform. Between the two exports of
one file, GlobalIds, entity classes, names and attributes, property sets and values,
relationships, placements, ports, representation identifiers and maps are identical; only
representation items and representation types may differ. One exception (*decided*): an evaluating exporter
knows from its records the material of every [part at the default
material](#materials-classification-library-reference), and may associate one where a baked-only exporter cannot
tell it and reports the part.

## Hosted openings (v1.1, direction)

Hosts and openings are [Part 2](spec-sketch.md#hosts-and-cutting) of the sketch. Every row here is
draft, and none was exported. Until v1.1 an exporter writes the stored `Body` of host and filling, leaves out `BodyBase` and
`Void`, and reports it. A window or door's operation type follows IFC handing, the export
target's convention, so no hinge mapping step applies (Annex C item 40).

| Item | Rule |
|---|---|
| Hosted occurrence | a typed child of an element that is not a generated child; contained in its host's storey; when an opening is written it is placed relative to the host at the occurrence transform and the occurrence relative to the opening with an identity placement (unconfirmed); without an opening the occurrence is placed relative to the host; when a hosted occurrence with a `Void` gets no written opening, its host is written as a host with `baseKnown: false`; it gets none when it is an export error or is skipped, is mirrored, or sits in a mirrored host (the last two after the negation in [Mirrored](#placement-and-geometry), and outside the sketch's [placement restriction](spec-sketch.md#hosts-and-cutting)) |
| Opening element | `IfcOpeningElement`, `PredefinedType` `OPENING`; neither contained nor given a material (rule `NoVoidElement`) |
| Roles | on the hosted occurrence: `#opening` (`IfcOpeningElement`), `#voids` (`IfcRelVoidsElement`), `#fills` (`IfcRelFillsElement`); never the `Void` node path, which equal windows share |
| Host with `baseKnown: true` | its `BodyBase` written under identifier `Body`; each filling's `Void` written as the `Body` of its `IfcOpeningElement`; neither `BodyBase` nor `Void` written under its own identifier |
| Host with `baseKnown: false` | its stored `Body`, no `IfcOpeningElement`, fillings without `IfcRelFillsElement`, the loss reported per host ([ADR 0012](adr/0012-ifc4-export.md)) |
| Model view | open until M2: the validation service refuses a file that names the Design Transfer View, and a Reference View body is already cut, so an opening is not subtracted from it again |
