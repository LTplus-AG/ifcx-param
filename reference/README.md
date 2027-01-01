# Reference definitions

Definitions of real kinds of product, written to be copied. Everything in them is an example: the
maker, the products, the article numbers and the trade item numbers are invented, and none of it was
tested on real manufacturer data.

| Files | Product | ETIM classes |
|---|---|---|
| [definition](charging-device.json), [catalogue](charging-device-catalog.json), [importer profile](profiles/charging-device.json) | Vehicle charger: a box, with a port where the supply cable enters | EC002883 version 4, MC000481 version 1 |
| [definition](expansion-vessel.json), [catalogue](expansion-vessel-catalog.json), [importer profile](profiles/expansion-vessel.json) | Expansion vessel: a round body with a connection on top, on legs or without, threaded or with a drilled flange | EC010958 version 6, MC000037 version 2 |
| [definition](duct-valve.json), [catalogue](duct-valve-catalog.json), [importer profile](profiles/duct-valve.json) | Non-return valve for a round duct: tubes on one axis, with a port at each end | EC011281 version 4, MC000092 version 3 |

Texts are ours. ETIM appears as codes and dictionary links only, never with its names or
descriptions. Every link was read from the bSDD API on 2026-12-22; each profile repeats its date.
Most features of a modelling class are in the dictionary `etim/etim/10.0`, and only the ones that
ETIM made for modelling are in `etim/etim-mc/2025`. So look each one up, and do not build the link.

**ETIM notice.** The codes in this folder contain information from the ETIM classification model and
ETIM MC, which are made available under the
[ODC Attribution License](https://opendatacommons.org/licenses/by/1-0/). What else that licence asks
of a definition is [not settled](../docs/research/11-etim-mc-classes-and-xchange.md#rights).

**Licence.** The definitions, the catalogues, the importer profiles and the [expected files](#expected-files) are
[CC0 1.0](../LICENSE-CC0-1.0.txt): copy and change them as you like. The definitions still say `Apache-2.0` in `licence`; CC0 applies
all the same. The [schema of the profiles](profiles/schema/etim-profile-0.schema.json) is MPL-2.0. Not covered are the
ETIM codes, to which the notice above applies, and the stock schema entries in the IFCX files
([details](../docs/README.md#licence)).

## Using one

A definition here is a template. A maker who copies one changes in the copy:

- `id`, `uri` and `manufacturer`, `catalog`, and in the catalogue an `id` in the family that
  `catalog` names and a `for` that names the copy;
- `description`, which says that the products are invented. The assumptions it lists stay for as long
  as they hold for the maker's products;
- the property keys that start with `org.example::prop::`, which take a namespace of the maker;
- `licence` and `outputGrant`, which are those of the [examples](../docs/examples/README.md), in the
  definition and in the catalogue.

The keys of the stored values come from the id, so they move with it: the same input has another key
at each maker. Compare products of several makers by their classification and by the `uri` of an
input, not by key.

An input has a default only where the geometry needs its value. Everything else is optional, so a
product with one unknown value still loads, and the port and the properties leave out what the maker
does not state. The defaults are the sizes of one product of the catalogue, so a new object matches a
row.

## The importer profile

`profiles/` holds a draft of what a tool needs to turn an ETIM file into rows. It belongs to the
tool, not to the standard, and its form, a [schema](profiles/schema/etim-profile-0.schema.json), may
change at any time. It names the class versions, the input each feature fills, the unit of each
feature (the file has none), the value codes the definition supports, the features where zero means
not stated, and the mapping of the axes. The `type` of a feature says which members of an xChange
file hold its value.

`definition` names the template by id and version. A profile fits a maker's copy when the copy has the
same classification and, for each feature, an input with the same `uri`, `portCode` and `part`. The
importer matches by these and not by the id, and asks its user which copy to fill.

`required` marks a feature without which a row is refused: its input has a default, and a cell under
such an input may not be empty. `notInClass` lists the inputs that no feature of the class states.
`alsoAccepted` lists other versions of a class in which the features read here are the same. An
importer refuses a version that is not listed.

`ignored` lists features that the importer knows and leaves out, each with a reason. A modelling class has
few features, so every one is in `features` or in `ignored`, and an importer refuses a row with another.
A product class has many that say nothing about the geometry: it reports those and goes on.
`onlyWhen` on a feature names another input and the values of it for which the feature counts, such as
the angle of the bolt holes for a flange. For another value a number that is not zero is reported and
left out. Where the row does not state that input, the feature counts.

A mapping with `"confirmed": false` is our reading of ETIM's drawing, and an importer reports each
coordinate it applies it to. `refuseUnlessAccepted` names the parts of a coordinate where a wrong
reading moves the point sideways or to the other face, and no check would find it. When one of them
is not zero, the importer refuses the row until its user accepts the reading. It remembers the answer
for each manufacturer and ETIM class, and its report says which reading was used. One with
`"confirmed": true` cites its source.

`readings` lists what else the definition takes from the drawing or decides itself, and is empty if there
is nothing. One with `"refuseUnlessAccepted": true` concerns every row, so the importer asks once, before
the first, and remembers the answer in the same way. The importer names the others in its report.

`accept`, in place of the input, lists the values that the definition supports of a feature that fills no
input. An importer refuses a row with another.

## Charging device

- **Class.** `IfcElectricFlowStorageDevice` with `USERDEFINED` and the `ElementType`
  `VEHICLECHARGER`. IFC4.3 has `RECHARGER` for it, IFC4 does not.
- **Frame.** z up from the base, the body centred over it in plan, y away from the viewer. ETIM's
  drawing labels this origin for all chargers, for a wall or on a post. The three axes are unconfirmed
  readings of the drawing. The anchor `wall` is the centre of the back, for placing a wall charger.
- **Cable point.** Three lengths, all set or none. Without them there is no port. They are in the
  frame of the definition, so y has the other sign than in an ETIM file. A point may lie up to 1.1 mm
  outside the body: half a size and a point, both rounded to whole millimetres, are off by up to
  0.75 mm together, and a height and a point by up to 1 mm.
- **Port direction.** The source data gives a point and no direction. We assume that the cable leaves
  upwards where the point is at the top of the body, with the same 1.1 mm, and downwards everywhere else. A cable that
  enters from the rear or from a side is not covered.
- **Port code.** `1`, from the drawing code of the cable point, also an unconfirmed reading.
- **Supply.** Every value is optional. The port leaves `phases` out where they are not stated, and
  where they are neither one nor three. Direct current with one or three phases is an error.
- **Voltage.** The range is two inputs. The nominal voltage is a third, since the middle of 380 V to
  415 V is 397.5 V and not the 400 V of the network. Where the maker does not state it, the port has
  no voltage. With three phases we read each as the voltage between two phases, which ETIM does not
  say.
- **Conductor.** The port's `crossSection` is the largest conductor that fits, not the size of the
  cable that a planner chooses.
- **Nominal voltage and rated current** have no feature in the ETIM class, so an import leaves them
  empty until the maker adds them from the data sheet. Their links are IFC properties.
- **In an IFC file** the rated current and the nominal voltage go to `Pset_ElectricalDeviceCommon`, which
  both versions have. The voltage is the set point of `RatedVoltage`, which IFC4 describes as the voltage a
  device is designed for and IFC4.3 as the range it may run at; the nominal value is true in both. After
  v1.0 the two ends of the range can become its bounds. `NominalSupplyVoltage` does not fit: it belongs to a
  set for a source of supply, and this is the voltage the charger takes.

## Expansion vessel

- **Class.** `IfcTank` with `EXPANSION`, which IFC4 and IFC4.3 both have.
- **Frame.** z up from the floor, the body centred over the origin, y away from the viewer. One leg
  stands at the front, on negative y. The axes and the origin are unconfirmed readings of ETIM's drawing.
- **Height.** ETIM does not say where its height ends, and makers may differ. We read it as the first of these:

  | A maker's height is | What a planner sees |
  |---|---|
  | from the floor to the top of the body, without the connection | the right vessel |
  | from the floor to the end of the connection | body and port too high by the length of the connection |
  | of the body alone, without its legs | the whole vessel too low by what the legs add |

  No check finds a wrong reading, since every such row is a possible vessel. An importer asks its user before
  it takes over the first row, and refuses the rows until the answer is yes. A maker with another height
  recalculates the column, or changes the definition in their copy.

  ETIM's drawing starts the length of the connection on a short stub on the dome, for which it has no size.
  Where a maker's height ends at the dome below it, the port comes out too low by that stub.
- **Connection.** Its length starts at the top of the body, and the port lies at its end and points up. It is
  drawn as a solid pipe. For an inside thread ETIM's drawing puts the port deeper; here it stays at the end,
  so a pipe placed on it ends at the rim of the thread. The port has no field for the kind of thread or for a flange.
- **Port size.** `nominalSize` is the trade size as the maker writes it. `size` is the DN number in millimetres,
  for a size in inches that of the DN it stands for: 1 inch gives 25 mm. A port for a pipe must have a size, so the
  trade size has a default and a row without one is refused.
- **Sizes of our own.** ETIM has no feature for these, so no data sheet confirms them:

  | Size | Value |
  |---|---|
  | Height of each dome | a quarter of the diameter, or 0.4 of the body's height where that is less |
  | Lowest point of the body on legs | 100 mm above the floor |
  | Section of a leg | 60 mm by 30 mm, the long side across the radius |
  | Outside of a leg from the centre, where the maker states none | 0.4 of the diameter |
  | Thickness of the rim | 20 mm |

- **Legs.** Three, and the default, since a floor-standing vessel is the common case. Without legs the floor of the drawing is the
  lowest point of the body, also for a vessel that hangs on a wall. Its height is then that of the body, and
  the project gives the height above the real floor.
- **Dome.** Straight lines through points of an ellipse, so the drawn body is a little slimmer than the real one.
- **Rim.** Drawn when both of its sizes are stated. A real dome may be flatter or higher than ours, so a rim that is
  not on the straight part of the drawn body is a warning.
- **Flange.** The plate is drawn from its diameter and thickness, the raised face from its two sizes and the bolt
  holes from all four of theirs. If a size is missing, its part is left out with a warning. Where the kind of
  connection is not stated, any size of a flange says that it is one. The holes must stay inside 0.995 of the
  diameter, since the plate is drawn with 32 straight sides.
- **Boolean.** The bolt holes are one `difference`, so a baked file of a drilled flange needs an evaluator with a
  kernel. The other products do not. The vessel in
  [expected/](expected) was baked with the kernel of ifc-lite.
- **Overall diameter** is that of the smallest circle around the centre that holds the drawing from above, legs and rim
  included. With our sizes for the legs it can be a little off.
- **In an IFC file** the diameter goes to `NominalLengthOrDiameter` of `Pset_TankTypeCommon`, which IFC describes as the diameter
  of a vertical cylindrical tank. The content goes to `NominalCapacity` in IFC4. IFC4.3 calls it
  `TankNominalCapacity`, so the property that repeats the content has that name. An export finds one of the two in its
  version and leaves the other value among the definition's own. The rest has no standard name. IFC's
  `ChargePressure` reads like the gas pressure, but IFC4 describes it as the operating pressure of the tank.
  `NominalDepth` does not say whether legs count.

## Duct valve

- **Class.** `IfcDamper` with `BACKDRAFTDAMPER`, by the name of the value: the descriptions of
  `BACKDRAFTDAMPER` and `BALANCINGDAMPER` in IFC look swapped.
- **Frame.** x along the duct, port 1 on negative x, the origin on the axis where working lengths 1
  and 2 meet. ETIM's drawing labels it there.
- **Inlet.** Port 1 is the inlet and port 2 the outlet. That is our assumption: the source data does not
  say which way the valve opens. `flow` is fixed in a definition, so a maker who numbers the ports the
  other way swaps the `flow` of `p1` and `p2`, and the labels, in their copy. An importer asks its user
  before it takes over the first row. If the answer is no, it refuses the rows until there is such a copy.
- **Ports.** Each has its own duct size and insertion length, and may differ from the other. It lies
  where the end of the duct comes to rest, at the rim if there is one, and points out of the valve.
- **Lengths.** ETIM states centre to end, centre to rim and insertion length, and the first is the sum of
  the others. The checks `end1` and `end2` allow 1.6 mm: three sizes rounded to whole millimetres are off
  by up to 1.5 mm together, and a limit of exactly 1.5 mm would pass or fail by the last digit of the
  arithmetic. `InstalledLength` is the length between the two duct ends, `TotalLength` the length with
  both insert ends.
- **Diameters.** Insert ends are often made a little smaller than the duct, more so on a large one. So
  `connectionsInside` is a warning and allows 1.6 mm plus a two-hundredth of the duct size. That
  allowance is ours and from no standard.
- **Rims.** Optional. A rim has a width in ETIM and no height. It is drawn 5 mm higher than the duct, our
  choice, so that a planner sees where the duct stops. It then stands out of the stated outer diameter. A
  casing more than 10 mm wider than the duct covers it, and its end shows where the duct stops.
- **Casing.** We read ETIM's outer diameter as that of the casing, as its drawing shows it, and draw the
  casing straight from port to port. Where a maker states the diameter over the rims instead, the casing
  comes out too wide, so a clash check may report too much and never too little.
- **Insert ends.** Drawn in the size of the duct. Real ones are often a little smaller, and the class does
  not say by how much.
- **Parts.** Two insert ends, the casing, and at each port a shoulder one sheet thick that closes the step
  between the two. All are a `revolve`, so their corners stand at the same angles and no gap opens
  between them. The flat sides lie inside the true circle, by
  up to 0.5 % of the radius, which is 4.8 mm at DN 2000.
- **Connection.** Always the insert end, the one value that the modelling class has, so it is no input
  and the profile alone refuses another. The ports name no connection type, since ETIM links none to
  this class.
- **Not drawn.** The flap, which has no feature.
- **In an IFC file** every size stays with the definition's own values. `Pset_DamperTypeCommon` has no duct
  size and no outer diameter. It has a length and a sheet thickness of a frame, and whether the casing is
  that frame is not clear.

## Expected files

[expected/](expected) holds the way of each catalogue from an ETIM file to IFC, ten products each:

| File | What it is | Made by |
|---|---|---|
| `<name>.xchange.json` | the catalogue as an ETIM xChange V2.0 file | `make-xchange.mjs`, which reads the importer profile backwards |
| `<name>.ifcx` | the baked IFCX file: definition, rows, a type and an occurrence for each row, geometry | `param import-etim` and `param batch` of `@ifc-lite/cli` 0.60.0, with `ifcx-param` 0.6.0 |
| `<name>.IFC4.ifc`, `<name>.IFC4X3_ADD2.ifc` | its two exports | the [reference exporter](../docs/examples/tools/README.md) |
| `<name>.ids` | what the exports must state | `make-ids.mjs` |

**These are test files for invented products, and no release of definitions.** The IFC and IDS files do not say so
themselves. Each baked file names the output grant `ifcx-param-output-1.0`, whose text has had no legal review yet
([ADR 0018](../docs/adr/0018-licence-and-output-grant.md)).

The ETIM files are as invented as the catalogues, and no maker wrote them. Importing one gives the rows of the
catalogue with two differences. Names carry the language with its country, `en-GB` and `de-DE`. The nominal voltage and
the rated current of the charging devices are empty, since the ETIM class has no feature for them.

The [commands](../docs/examples/tools/README.md) are in the notes on the tools. The importer asks before some readings, as the profiles say. These files were made with the answer yes to
`axes` for the charging device, `inlet` for the duct valve and `height` for the vessel.

## Checks

CI checks this folder with the scripts of the examples. From `docs/examples`:

```sh
node tools/check-reference.mjs ../../reference
node tools/check-products.mjs ../../reference
node tools/check-lowering.mjs ../../spec/vectors/lowering.json ../../reference
node tools/check-settable.mjs ../../spec/settable-attributes.json ../../reference
```

and from `spec`, `node tools/check.mjs ../docs/examples ../reference` for the wire schemas and the
schema of the profiles.

`check-reference.mjs` runs the flex cases, loads the catalogue against its definition, evaluates every
row and compares the profile with the inputs. It also makes the mesh of every solid of a row or flex
case and compares its extent with `EXPECTED` in the script, where a new definition adds its class and
its extents. For a round body it compares the angles of the corners too. A check that only warns is printed
and refuses no row.

`check-products.mjs` checks the [expected files](#expected-files).

**Not checked:** the sign of an axis that is not confirmed, the links themselves against bSDD, the
anchors, whether the readings and the description are complete, the `alsoAccepted` versions, the values
under `accept`, whether zero means not stated, a feature that should have `onlyWhen`, whether a reading
should refuse a row, the names in `ifcProperty`, the shape of a solid within its extent, gaps between the
parts of a body that is not round, the result of a boolean and a bake in Rust. CI does not bake the expected files again.
