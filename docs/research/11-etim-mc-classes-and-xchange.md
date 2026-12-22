# 11: ETIM MC reference classes and the xChange format

Research date and source access: 2026-12-21, for every link below. Public pages only: no sign-up,
no member material. This note picks the three classes for the
[ETIM MC reference definitions](../adr/0014-importers.md) (M1b) and checks whether the importer can
be built from public material. It writes no definition and changes no spec text. Items marked
**unconfirmed** have no public source that settles them. Where the work needs an answer anyway,
[Readings we work with](#readings-we-work-with) (added 2026-12-22) says which one it takes.

## Bottom line

- **Classes.** Heating: MC000037, expansion vessel with legs. Ventilation: MC000092, non-return
  valve for round duct. Electrical: MC000481, charging device. All three are published, have the
  same version in bSDD and in the ETIM Viewer, and give a pipe, a duct and a cable connection.
- **Importer: yes, it can be written and tested from public material alone.** ETIM xChange V2.0 has
  a public JSON schema with members for MC class, ports and features. It stays untested on a real
  manufacturer's file; none was found in public.
- **An MC row gives values, not a shape.** The class drawing carries the geometry rules, and it
  leaves some out (dome height, leg section). Only a class with a reference definition can be
  imported, as ADR 0014 says.
- **ETIM's sources disagree on the axes.** The Guidelines contradict themselves on the sign of Y, and
  one drawing swaps X and Y. This affects every coordinate feature, so also the charger's cable
  point. The importer needs a stated axis mapping per class; the sign it takes for Y is an
  unconfirmed [reading](#readings-we-work-with).
- **ETIM publishes the model and ETIM MC under ODC-By 1.0.** What that means for codes and names in a
  definition, what notice we owe, and whether a definition is a "derivative", are questions for a
  lawyer, listed below.

## Sources

| Source | What it shows | What could not be seen |
|---|---|---|
| [bSDD ETIM MC 2025][bsdd] | 485 MC classes, 46 connection types (CT), 55 groups; features per PortCode, units, values, EC and IFC relations. Status Preview, licence ODC-By | Which features are optional (all say required), imperial units, feature type "coordinate" (shown as `Real`), links from MC to CT |
| [ETIM Viewer][viewer] | "free, no account needed"; class status, version, feature types, CT links, drawings | Older class versions; MC pages list only the "Dynamic" release |
| [ETIM MC Guidelines 2.0][mcg] | Rules for ports, axes, units, optional features, connection types | |
| [xChange V2.0 package][x20] and [V1.1 package][x11] | JSON schema, guideline, code lists, sample files | |
| [ETIM 11.0 CSV][e11] | Product classes (EC), feature types, units, values | No MC data |
| [Licence page][lic], [ODC-By 1.0][odc] | Terms | |
| Modelling tool, xChange validator, ETIM API | | Behind a login or client credentials; not opened |

The Viewer pages of 313 HVAC, hydronic, electrical and fire protection classes were read: 189 are
"Published", 115 "Under construction", and 9 gave no clear status. 26 link a CT. ETIM
[expects the next MC release in early 2027][news], so the versions below may change then.

## Reference products

Feature types: N number, A code from a value list, L yes/no, C coordinate. Lengths are in mm and
angles in degrees. bSDD class URIs are `https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/<code>`,
Viewer pages `https://viewer.etim-international.com/class/<code>`.

| Trade | | Class and version | Product class (version in bSDD 10.1 / ETIM 11.0) | IFC class and type |
|---|---|---|---|---|
| Heating | first | [MC000037][v37] v2, Membrane pressure expansion vessel vertical with legs - top connection ([bSDD][b37], [drawing][d37]) | EC010958 Membrane pressure expansion vessel (6 / 7) | `IfcTank` `EXPANSION` |
| | fallback | [MC000429][v429] v2, Column radiator ([bSDD][b429], [drawing][d429]) | EC003539 Column radiator (4 / 5) | `IfcSpaceHeater` `RADIATOR` |
| Ventilation | first | [MC000092][v92] v3, Non-return valve round air duct ([bSDD][b92], [drawing][d92]) | EC011281 Non-return valve round air duct (single-walled) (4 / 4) | `IfcDamper` `BACKDRAFTDAMPER` |
| | fallback | [MC000362][v362] v2, Volume-/pressure controller round air duct ([bSDD][b362], [drawing][d362]) | EC010208 Air volume and pressure controller, round (4 / 4); EC010787 Mechanical constant volume controller, round (3 / 3) | `IfcAirTerminalBox`, type depends on the product |
| Electrical | first | [MC000481][v481] v1, Charging device E-Mobility ([bSDD][b481], [drawing][d481]) | EC002883 Charging device for electric vehicles (4 / 5) | `IfcElectricFlowStorageDevice`, see below |
| | fallback | [MC000139][v139] v3, Socket outlet (single) ([bSDD][b139], [drawing][d139]) | EC000125 Socket outlet (10 / 11) | `IfcOutlet` `POWEROUTLET` |

The IFC classes are bSDD's own relations. The predefined types are this note's choice, checked
against [settable-attributes.json](../../spec/settable-attributes.json): each is in both IFC4 and
IFC4X3_ADD2.

Two IFC points need care:

- **Damper.** The IFC4 and IFC4.3 pages describe `BACKDRAFTDAMPER` as manual balancing and
  `BALANCINGDAMPER` as one-way flow ([IFC4][i4damper], [IFC4.3][i43damper]). The two descriptions
  look swapped. The names say the opposite, and this note follows the names.
- **Charger.** [IFC4.3][i43store] has `RECHARGER`, "a device used to put energy into a secondary
  cell or rechargeable battery". [IFC4][i4store] does not, and an enumeration value the target
  schema lacks is an export error ([decision 7](../../spec/settable-attributes.md#decisions)).
  Recommendation: `USERDEFINED` with an `ElementType`, which exports to both.

### MC000037, expansion vessel

Chosen because it exercises one pipe port with three connection shapes (external thread, internal
thread, flange), and has its origin on the floor.

- **PortCode 0:** EF000040 Height H; EF000551 Diameter D; EF010707 Diameter expansion vessel seamed
  joint Dc; EF010709 Distance to flanged rim Hc; EF010706 Outer radius support C (all N, mm);
  EF021399 Vertical positioning, EF022185 With legs (L).
- **PortCode 1, any connection:** EF000443 Connection (A, 11 values, such as EV020238 external
  thread conical BSPT-R, EV020235 internal thread cylindrical BSPP-G, EV000106 Flange); EF022359
  Nominal diameter expansion connection DN1 (A, 43 values in bSDD, such as EV005373 DN 20);
  EF022360 Outer pipe diameter Do1, EF022519 Connection length L1, EF010546 Wall thickness
  connection s1, EF010521 Length gusset/thread Q1, EF010520 Sleeve length P1 (N, mm).
- **PortCode 1, flange:** EF021531 Outer diameter D1, EF021643 Pitch circle k1, EF021780 Diameter
  bolt hole d2-1, EF010525 Thickness b1, EF010527 Diameter sealing edge d4-1, EF010528 Thickness
  sealing edge f1 (N, mm); EF021779 Number of bolt holes n1 (N, no unit); EF010524 Angle to first
  bolt hole a1 (N, degrees).
- **Connection type:** none linked in bSDD or the Viewer.
- **Build:** `revolve` for body, rim and stub; `extrude` for legs and flange; `difference` for bolt
  holes; `union`.
- **For the definition's author:** the front view prints the letter Z below the origin. The
  Guidelines put the letter at the positive end (5.4.2), so read literally +Z would point down. The
  vessel stands on the origin and Z is up in the Guidelines, so this looks like a drafting slip.
- **Where the features are in bSDD.** Read from its API on 2026-12-22: EF010520, EF010521, EF010524,
  EF010525, EF010527, EF010528, EF010546, EF010706, EF010707 and EF010709 are under `etim/etim-mc/2025`,
  all others are under `etim/etim/10.0`.
- **Limits:** the drawing gives no dome height, rim thickness or leg section, and H is not marked
  on it. L1 is drawn open-ended at the connection. We take H as the top of the body and L1 as the length
  from there to the end of the connection, which is [a reading](#readings-we-work-with). For an internal thread the port point sits P1 below that end, but the Viewer
  marks EF010520 "no longer used".

**Fallback, MC000429:** four pipe ports (PortCodes 2, 3, 6, 7), each with EF000443, EF023191
Nominal diameter (EV004591 1/2 inch, EV003502 3/4 inch), EF020208, EF022519, EF010721, EF010819
and EF016476. The body is a `repeat` of blocks from EF001449 Number of elements and EF022510 Length
per element, with EF000040, EF000049 and EF001438 for the whole. Also on PortCode 0: EF009197,
EF010820, EF010822, EF010951, EF021554, EF021555 and EF021750 for feet and brackets. The title
block of its drawing reads MC000428. The panel radiator (MC000176) was passed over: its current
version is under construction.

### MC000092, non-return valve for round duct

Chosen because it gives two duct ports on one axis and every size the shape needs, wall thickness
included.

- **PortCode 0:** EF000015 Outer diameter D, EF006112 Plate thickness s (N, mm).
- **PortCodes 1 and 2:** EF000443 Connection (A, one value: EV020338 Insert end); EF020311 Nominal
  duct diameter DN, EF020279 Insert length IL, EF010038 Rim thickness k (N, mm).
- **PortCode 1 only:** EF020151 Length of connection 1 L1, EF020153 Working length connection 1 Z1.
  **PortCode 2 only:** EF020152 L2, EF020154 Z2 (N, mm).
- **Connection type:** none linked. CT000033 "Duct insert end round" is the nearest by name; no
  public page links it to this class.
- **Build:** one hollow `revolve`, or `extrude` with `difference`. Origin on the axis where Z1 and Z2
  meet, as the drawing (revision of 2024-01-09) labels it, ports on X at Z1 and Z2, pointing outward.
- **Where the features are in bSDD.** Read from its API on 2026-12-22: only EF010038 is under
  `etim/etim-mc/2025`, all others are under `etim/etim/10.0`.
- **Limits:** the drawing suggests L1 = Z1 + IL1, a useful check in the definition. No feature says
  which port is the inlet, so the definition must fix the flow direction. No feature gives the
  diameter of the rim, and none describes the flap.

**Fallback, MC000362:** the same two duct ports plus an operator box, and EF002147 Operation
(EV008252 Hand, EV020675 Electromotor 24 V, EV020676 Electromotor 230 V). PortCode 0: EF000551,
EF001438, EF006112, EF022273, EF010005, EF010006, EF023087, EF023088. Ports: EF000321 or EF000322,
EF020311, EF020279, EF010038, EF020153 or EF020154. It is electrically driven but has no cable
point. The round silencer (MC000088) was passed over: its current version is under construction.

### MC000481, charging device

Chosen because it is a published electrical class with a real position for a fixed cable, which
most electrical classes lack.

- **PortCode 0:** EF000008 Width W, EF000040 Height H, EF000049 Depth D (N, mm); EF010979 Position
  electrical connection CA1 (C, mm; `Real` in bSDD).
- **Other ports:** none. The Guidelines say electrical connections "do not use Connection Type
  Classes" and are "defined by PortCode, Coordinate, Feature and drawing code" (6.9).
- **Port code of the cable point: unconfirmed.** bSDD and the Viewer file EF010979 under PortCode 0,
  which the Guidelines keep for features "not linked to a specific connection point" (6.1). Its
  drawing code points to port 1: in CAn, n is "the corresponding PortCode or feature number", and
  "CA1 refers to the coordinate feature assigned to PortCode 1" (6.4.1). Filing varies by class. bSDD
  has the same feature under PortCode 3, as CA3, for the electric boilers [MC000165][b165] v2 and
  [MC000166][b166] v2; the Viewer's MC000166 v3 has it as CAE with no port.
  See [the reading we work with](#readings-we-work-with).
- **Cable data sits on the product class**, not on the MC: EF003840 Input voltage (range, V),
  EF002991 Voltage type (EV000460 AC, EV000461 DC, EV000509 AC/DC), EF025053 Installation side
  connection model (EV008524 Single phase, EV007010 3-phase, EV000154 Other), EF008200 Connectable
  conductor cross section (range, mm²), EF002136 Nominal connection power (kW).
- **Build:** one `block`, origin at the centre of the base, where the drawing (revision of 2023-07-17)
  labels it: on the base line in the front view and at half the depth in the side view. It is the
  simplest shape of the three.
- **Versions of the product class.** ETIM 11.0 has EC002883 version 5. Compared with its CSV files on
  2026-12-22, the five features above have the same type, unit and values as in version 4. Version 5
  adds EF003532 and EF027041.
- **Where the features are in bSDD.** Read from its API on 2026-12-22: only EF010979 is under
  `etim/etim-mc/2025`, all others are under `etim/etim/10.0`.

**Fallback, MC000139:** `block`, `extrude` and `difference`, and a flush variant that needs a
`cutOut` envelope. All features are on PortCode 0: EF000003 Mounting method (EV000383 Flush-mounted,
EV000384 Surface mounted), EF000010, EF000055, EF000074, EF000218, EF000551, EF008808, EF008809,
EF010886.
EC000125 has EF000002 Nominal voltage and EF000351 Number of phases. It has **no connection point**,
so its cable port would be authored, not read from ETIM. Use it only if the charger's IFC mapping or
its axis mapping cannot be settled.

## Exchange format

**Version and place.** ETIM xChange V2.0: `ETIM xChange_Schema_V2.0-2025-11-27.json`, JSON Schema
draft 2020-12, in a [public ZIP][x20] linked from the [downloads page][dl]. The [format page][fmt]
still calls 1.1 the applicable version. `EtimClassification`, the part that holds MC data, is
identical in 1.1 and 2.0 (compared member by member), so one importer reads both.

**Terms.** The schema's own `$license` is Apache-2.0, "2025 ETIM International"; the licence page
says "Copyright 2024 ETIM International. Licensed under the Apache License, Version 2.0". Apache-2.0
permits redistribution under its conditions. This note copies nothing and recommends that the
importer reference the schema by version and hash (ZIP SHA-256
`002d047aba9d03c645d94e144e421a7a937666ce85c16f97c402dc16d67e27c2`) until the lawyer has answered.

**Members**, under `Supplier[].Product[]`:

| Holds | Member | ifcx-param target |
|---|---|---|
| MC class, version | `EtimClassification[].EtimModellingClassCode`, `.EtimModellingClassVersion` | `classification` |
| Product class | `.EtimClassCode`, `.EtimClassVersion`, `.EtimReleaseVersion` | `classification` |
| Port | `.EtimModellingPorts[].EtimModellingPortcode` (0 = no port) | port `code`, input `portCode` |
| Connection type | `.EtimModellingConnectionTypeCode`, `.EtimModellingConnectionTypeVersion` | port `connectionTypes` |
| Feature | `.EtimModellingFeatures[].EtimFeatureCode` | input or column `uri` |
| Value | `EtimValueNumeric`, `EtimValueCode`, `EtimValueLogical`, `EtimValueRangeLower`/`Upper`, `EtimValueCoordinateX`/`Y`/`Z`, `EtimValueMatrix[]` | `input` cells |
| Article | `ProductIdentification`: `ManufacturerProductNumber`, `ProductGtin[]`, `ManufacturerIdGln`, `ProductValidityDate`, `ProductObsolescenceDate` | roles `article`, `gtin`, `gln`, `validFrom`, `validTo` |
| Text, status, successor | `ProductDetails.ProductDescriptions[]`, `ProductDetails.ProductStatus`, `ProductRelations[].RelationType` = `SUCCESSOR` | roles `text`, `status`, `successor` |

What an importer must handle:

- Numbers are decimal strings with at most four decimals. The file carries **no units**; they come
  from the classification. Imperial values use separate `EFI` codes, sent beside the `EF` ones.
- `ProductStatus` has five values (`PRE-LAUNCH`, `ACTIVE`, `ON HOLD`, `PLANNED WITHDRAWAL`,
  `OBSOLETE`); our `status` has two. A mapping rule is needed.
- An optional MC feature may be "left undefined or set to zero" (Guidelines 5.7.2). So a zero may
  mean that the product lacks the feature, but it does not prove it: a position or an offset can be
  zero. How an importer tells the two apart is **unresolved**; it must not turn every zero into
  unset. The Guidelines mark optional features by parentheses on the drawing code; the three
  first-choice drawings show none, and bSDD calls every feature required. Which of their features
  are optional is **unconfirmed**.
- MC features have no member for the reason a value is missing. The product class features have
  `ReasonNoValue`; the V2.0 guideline says it "is not yet defined for modelling classes". An importer
  cannot tell "not applicable" from "missing", so it reports the feature as absent and no more.
- One CT fits in a port entry. How to send several CTs for one port is **unconfirmed**
  ([the reading we work with](#readings-we-work-with)).
- MC data names no MC release, only the class version.

**What was tried.** The four V1.1 sample files validate with Ajv 8.17.1. The V2.0 sample fails one
`uri` format check in its environmental data, outside the MC part. It holds one MC example
(MC000023 v5, two ports, CT000001 v4). Invented rows for MC000037, MC000092 and MC000481, placed in
that sample, gave no error in `EtimClassification`; a number sent as a JSON number was rejected.
The rows covered a subset of each class's features. The schema checks form only: whether a code
belongs to a class must be checked against bSDD.

**Verdict.** The schema, the samples, bSDD or Viewer class data and the ETIM CSV are enough to write
the importer and test it with invented rows. Still missing is evidence that real files look like
this: which releases they name, whether MC data is filled in, and how optional features are sent.

## Rights

Short quotes; no legal opinion.

- **Model.** The ETIM model and ETIM MC "are made available under the Open Data Commons Attribution
  Licence" ([licence page][lic], also for the next three points).
- **Attribution and notices.** "You pay attribution simply by mentioning the word 'ETIM'"; "even
  nicer" is a text that starts "This application uses the ETIM Classification model". The page also
  sets a condition: "For any use or redistribution of the database, or works produced from it, you
  must make clear to others the licence of the database and keep intact any notices on the original
  database." On the logo: "you may use the logo as displayed on the right".
- **Derivatives.** You are free "To adapt : To modify, transform and build upon the database." ETIM
  also wants "only one copy of the model" worldwide, which "prevents unwanted derivative models,
  deviations or dialects".
- **Translations.** National organisations may "restrict access to their translation files to
  supporting members"; ETIM English is "Open to all".
- **Licence limits.** ODC-By "does not cover any trademarks associated with the Database" (2.3) and
  "does not cover any rights (other than Database Rights or in contract) in individual Contents"
  (2.4). Its sample notice for public use of a produced work is "Contains information from DATABASE
  NAME which is made available under the ODC Attribution License" (4.3) ([ODC-By 1.0][odc]).

Questions for a lawyer:

1. Are a few class, feature and value codes with their names a substantial part of the database, a
   produced work, or neither? Which notice does each need: a definition, the npm package, the
   published standard?
2. Where does the notice go, and does it sit well with our own licences and with output files that
   carry ETIM URIs? Ours are CC BY 4.0 for the specification text and, subject to dependency review,
   MPL-2.0 for the code and example tools; only the example definitions declare Apache-2.0
   ([overview](../README.md#licence), [ADR 0018](../adr/0018-licence-and-output-grant.md)). Since
   2026-12-23 the example files that we made may be passed on. For the inlined copies of the stock schemas, which
   state no licence, the maintainer accepts the risk while IFCX is alpha (ADR 0018).
3. Is a reference definition for an MC class a "derivative" in the licence's sense, or in the sense
   of ETIM's page?
4. The drawings carry ETIM's logo. Does ODC-By cover them, and may a definition's geometry follow
   one?
5. Beyond the logo sentence above, may we use the names "ETIM" and "ETIM MC", the value `etim-mc` for
   `frameConvention`, and the term "ETIM MC reference definition" without implying endorsement?
6. May examples show German or French ETIM names, or only our own translations?
7. The xChange schema is ETIM's, under Apache-2.0. May the importer's repository hold it, or a
   cut-down copy, beside code under another licence (MPL-2.0 for ours), and which notices go with
   it, given the two copyright years?

## Gaps in the spec

Checked against the [spec sketch](../spec-sketch.md) and [spec/](../../spec/). Geometry for all
three first choices builds with v1.0 operators and length, angle, integer, boolean and enum inputs.

| Need | Classes | Today | Recommendation |
|---|---|---|---|
| Pressure (bar) | EC010958 EF020016 Pre-pressure, EF020449 Max. operating pressure | Value type `pressure`; an input's literals take `bar` and `Pa` (item 65) | None needed |
| Voltage (V) | EC002883, EC000125 | Value type `voltage` for inputs and columns; a port's `voltage` can read such an input (item 65) | None needed |
| Pascal, volume flow, dimensionless | EC011281 EF022436 Overpressure (Pa); fans (m³/h) | Value types `pressure`, `volumetricFlow` and `dimensionless` (item 65) | None needed |
| Percentage (%) | EC010958 EF015709 | Value type `dimensionless`; `%` is not a unit, 35 % is written 0.35 | None needed; the importer divides by 100 |
| Current (A) | EC000125 EF000001 | Value type `current` (item 167) | None needed |
| Frequency, °C, dB | EC010958 EF023182 (°C) | Not in item 65; `K` is a difference only | Leave out of the reference definitions, or add as text properties; ask before adding types |
| AC, DC **or both** | EC002883 EF002991 has AC, DC and AC/DC | A `CABLE` port's `voltageType` is `AC`, `DC` or `ACDC` (item 70) | Map AC/DC to `ACDC` |
| Voltage and cross-section as ranges | EC002883 EF003840, EF008200 | Port fields hold one value; no range input | Two inputs per range with `part` (item 166); the nominal voltage is stated, not computed (item 181) |
| Phases | EC002883 has no phase count, only EF025053 | `phases` is an integer 1 to 3 (item 70) | Map the enum in the definition; leave `phases` out for "Other" with `{expr, when}` (item 165) |
| Coordinate feature | MC000481 EF010979 | No `point` input (item 37) | Three length inputs with the same `uri` and the `part` `x`, `y` or `z` (item 166) |
| Axis mapping | MC000481, any class with coordinates | `etim-mc`: Y away from the viewer | A stated mapping per reference definition, see below |
| Enum codes | EF000443, EF022359 | Members hold a `code`, so EV codes fit; expressions cannot read it | None needed |
| Long value lists | EF022359 (43 values in bSDD) | Works | Declare the subset a definition supports; other values are an import error |
| Optional inputs | Flange features, unused for threads | `optional` and `isSet`; a `null` input cell is unset, and a load error where the input has a default (item 168) | No spec change. Declare them without a default, and test them with `isSet`, not through `lookup` (item 60) |
| Same feature on two ports | MC000092 EF020311 | `portCode` on the input | None needed |
| Domes | MC000037 | `revolve` of a polygon, no arcs | Accept facets |
| Closed sets for `domain`, `flow`, `system` | all | Listed 2026-12-22 (item 42) | None: the three classes fit `PIPE` with `HEATING`, `DUCT` with `VENTILATION`, `CABLE` with `ELECTRICAL` |

**The axes.** Guidelines 5.4.2 says Y's "positive direction points away from the viewer", which with
X right and Z up is right-handed and is what `etim-mc` takes. Guidelines 6.4.1, on coordinates,
contradicts itself. It says "Coordinates are interpreted in the right-handed Cartesian system defined
in section 5.4.2", but also "Negative (back) to Positive (front)" for Y, and it reads the +50 in
CA1(+100, +50, -30) as "50 mm forward". With X right and Z up, that is left-handed. The direction
table in 6.4.2 calls [0, 1, 0] "towards the front".

The drawings show three layouts:

- MC000429 puts the wall on +Y, as 5.4.2 says.
- MC000481, read by its view arrow, puts the front on +Y.
- [MC000287][d287] runs depth along +X, out of the wall, and width along Y.

Recommendation: keep `etim-mc` as it is, since 5.4.2 is the section that defines the axes. Each
reference definition states its axis mapping: which ETIM axis, with which sign, gives each of X, Y
and Z. The importer applies that mapping and refuses a coordinate or vector of a class without one.
It must not guess from the values: a check for a non-zero Y would miss swapped X and Y. Values are
read with the front at positive Y, so the mapping of MC000481 turns the sign of Y. That reading is
unconfirmed ([Readings we work with](#readings-we-work-with)). The importer reports it with each point
it maps, and refuses a point whose x or y is not zero until its user accepts the reading.

**An existing example to check.** [wall-basin.json](../examples/wall-basin.json) checks
`tapHoleOffset` against the depth. It gave it the URI of EF011468 "Distance to first tap hole", which
runs along the width on the [MC000287 drawing][d287] (W1). Corrected on 2026-12-22 to the depth offset,
EF011467 "Length to centre tap hole" (Le2). Its waste port also named the connection type CT000001
"Pipe end". Neither bSDD nor the Viewer links a connection type to MC000287, so since 2026-12-22 the
port names none. One point is not changed: the example declares `etim-mc`, with width on X and depth
along -Y, so its axes are not the drawing's.

## Readings we work with

ETIM's public material leaves some points open. The reference definitions and the importer take the
readings below. The maintainer decided on 2026-12-22 to work with them (Annex C items 194 to 197 name those a
user meets). ETIM has confirmed none: all stay **unconfirmed**, and a public ETIM source or a real file may show
otherwise.

| Point | Our reading | Why | If it is wrong |
|---|---|---|---|
| Positive Y of a coordinate or a direction, as a value in product data | Towards the front. The definition's frame stays as 5.4.2 says, Y away from the viewer, so the axis mapping is x = X, y = -Y, z = Z, stated per class. A class whose drawing swaps axes, as MC000287 does, has its own mapping | Whoever fills in values follows the places that show them: the axis list and the example CA1(+100, +50, -30) in 6.4.1, the direction table in 6.4.2 and the drawing of MC000481 all put the front at positive Y. Against it: 6.4.1 also says coordinates use the right-handed system of 5.4.2, which this reading breaks, and the drawing of MC000429, a class without coordinates, has the wall on +Y | The mapping becomes y = Y for every class with coordinates or directions, and points imported before are mirrored front to back and must be imported again. No check finds this: the charger's origin is at the centre of its base, so a mirrored cable point can still lie on the body. `etim-mc` stays as it is either way |
| PortCode of an electrical connection point | The number in the drawing code is the port's code, so CA1 of MC000481 is port 1. The value is read where the class files the feature, for MC000481 under PortCode 0 | 6.4.1 ties CAn to PortCode n; bSDD and the Viewer both file EF010979 under 0. The boilers' CA3 under PortCode 3 fits as well. Against it: 6.4.1 lets n be a feature number too, and a CAE without a number names no port | If files send the feature under another PortCode, the importer reports it as missing until its lookup changes. If the port has another code, the port's `code` in the reference definition changes, which is a new version of the definition |
| Several connection types on one port | A file carries one, the type the product has, and the port's `connectionTypes` gets that one | A port entry of the V2.0 schema has one member for it, and "Each PortCode must point to a specific CT" (6.3.1). A class may link "multiple valid CTs to a single PortCode" (6.3.2), which we take as the choices a product has | If a file repeats the port entry with the same PortCode, the importer has to join the entries. `connectionTypes` is a list, so the format does not change. None of the three first-choice classes links a connection type |
| Inlet of a non-return valve | Port 1 of MC000092 is the inlet, port 2 the outlet | No feature and no arrow in the drawing says so. A port of the definition states a flow, so the definition has to choose, and port 1 is on the left of the drawing | Valves of a maker who numbers the ports the other way are placed the wrong way round, and no check finds it. So the importer asks its user before it takes over the first row, remembers the answer for each manufacturer and ETIM class, and names the reading in its report. A maker who numbers the other way swaps the two flows in their copy of the definition |
| Heights of an expansion vessel | EF000040 of MC000037 runs from the floor to the top of the body, legs included and connection not. EF022519 starts there and ends at the end of the connection, where the port lies | The drawing has a size line at the connection for EF022519 and shows no EF000040. The dictionary calls the first a length and the second a height, and says no more | A maker may mean the height with the connection. The body and the port then come out too high by the length of the connection. Or a maker may mean the body without its legs. The whole vessel then comes out too low by what the legs add. No check finds either, since every such row is a possible vessel. So the importer asks its user before it takes over the first row, remembers the answer for each manufacturer and ETIM class, and names the reading in its report |

## What would complete this

- A public ETIM source, or a real file, that settles the readings above.
- One real manufacturer's xChange file with MC data.
- The next MC release (expected early 2027), to see whether the three class versions stand.
- Decided 2026-12-22: the definitions are published with the ODC-By notice, marked as examples. The lawyer's
  answers come before the v1.0 announcement.

[bsdd]: https://identifier.buildingsmart.org/uri/etim/etim-mc/2025
[viewer]: https://viewer.etim-international.com/
[mcg]: https://www.etim-international.com/wp-content/uploads/2026/01/ETIM-Modelling-Class-Guidelines-2.0.pdf
[news]: https://www.etim-international.com/etim-mc-guidelines-version-2-0-officially-released/
[x20]: https://www.etim-international.com/wp-content/uploads/2025/11/ETIM-xChange_V2.0-2026-04-30.zip
[x11]: https://www.etim-international.com/wp-content/uploads/2025/05/ETIM-xChange_V1.1-2025-05-07.zip
[e11]: https://www.etim-international.com/wp-content/uploads/2026/11/ETIM-11.0-ALL-SECTORS-CSV-METRIC-EI-2026-12-02.zip
[dl]: https://www.etim-international.com/downloads/?_sft_downloadcategory=standardisation-guidelines
[fmt]: https://www.etim-international.com/classification/exchange-format/
[lic]: https://www.etim-international.com/classification/license-info/
[odc]: https://opendatacommons.org/licenses/by/1-0/
[i4damper]: https://standards.buildingsmart.org/IFC/RELEASE/IFC4/ADD2_TC1/HTML/schema/ifchvacdomain/lexical/ifcdampertypeenum.htm
[i43damper]: https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcDamperTypeEnum.htm
[i4store]: https://standards.buildingsmart.org/IFC/RELEASE/IFC4/ADD2_TC1/HTML/schema/ifcelectricaldomain/lexical/ifcelectricflowstoragedevicetypeenum.htm
[i43store]: https://standards.buildingsmart.org/IFC/RELEASE/IFC4_3/HTML/lexical/IfcElectricFlowStorageDeviceTypeEnum.htm
[b165]: https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000165
[b166]: https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000166
[d287]: https://cdn.etim-international.com/drawings/MC000287_3.svg
[v37]: https://viewer.etim-international.com/class/MC000037
[b37]: https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000037
[d37]: https://cdn.etim-international.com/drawings/MC000037_2.svg
[v429]: https://viewer.etim-international.com/class/MC000429
[b429]: https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000429
[d429]: https://cdn.etim-international.com/drawings/MC000429_2.svg
[v92]: https://viewer.etim-international.com/class/MC000092
[b92]: https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000092
[d92]: https://cdn.etim-international.com/drawings/MC000092_3.svg
[v362]: https://viewer.etim-international.com/class/MC000362
[b362]: https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000362
[d362]: https://cdn.etim-international.com/drawings/MC000362_2.svg
[v481]: https://viewer.etim-international.com/class/MC000481
[b481]: https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000481
[d481]: https://cdn.etim-international.com/drawings/MC000481_1.svg
[v139]: https://viewer.etim-international.com/class/MC000139
[b139]: https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000139
[d139]: https://cdn.etim-international.com/drawings/MC000139_3.svg
