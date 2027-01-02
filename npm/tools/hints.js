/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Repair hints by registry code and, where the place says more than the code, by the schema
// location of the failing member (ADR 0020, D11). The tools keep them until the crate returns
// them. A hint adds no registry code.

/** The id grammar (spec sketch, Definition documents). */
const ID = 'An id is a letter, then letters, digits or _ (`frameWidth`, not `frame-width`), and not `true` or `false`.';
const ROW = 'A row id is a letter, then letters, digits or _, and not `true` or `false`. Put an article number or a GTIN in the `article` or `gtin` column, and give the row an id such as `B600` or `r4005176123456`.';
const TARGET = 'A property column writes one property of the type node, and no other column the same one. Take a key of your own domain, such as org.example::prop::Weight. No column writes an ifcxparam:: or usd:: key, a bsi:: key other than bsi::ifc::prop::<name>, bsi::ifc::prop::TypeName, or a key in the properties of the definition.';
const PROPERTY = 'A property has a key of your own domain, such as org.example::prop::Weight, or bsi::ifc::prop::<name>. No property has an ifcxparam:: or usd:: key, another bsi:: key, bsi::ifc::prop::TypeName, or a key that starts with `=`.';
/** Whether `token` is a key that no property has (`propertyTarget` of the common schema). */
const isReserved = (token) => /^(?:=|(?:ifcxparam|usd)::|bsi::(?!ifc::prop::[\s\S])|bsi::ifc::prop::TypeName$)/.test(token);
const isNoId = (token) => !/^(?!(?:true|false)$)[A-Za-z][A-Za-z0-9_]*$/.test(token);
const LITERAL = 'A default, range, step or allowed value is a typed literal such as {"q": "900", "u": "mm"} (or 3, true, "text", {"enum": "E", "member": "m"}), not expression text. A dimensionless one has the unit 1: {"q": "0.35", "u": "1"}.';
const EXPRESSION = 'Expression text starts with `=`. Write a length with its unit (`= 900 mm`), an integer as `1`, a dimensionless number as `1.0`, and no exponent or leading zero. A name must be a declared input, derived value, table or enum, and both sides of + - and a comparison need one dimension.';
const EXPECTED = 'An expected value is a typed literal such as {"q": "0.76", "u": "m"} (or 3, true, "text", {"enum": "E", "member": "m"}): a quantity as the decimal of the evaluated double in SI, a dimensionless one with the unit 1, {"q": "0.35", "u": "1"}. A bare number is an integer.';
const ACCESSORY = 'An accessory is {"input", "label"} under its id in `accessories`. Its article number, GTIN and text are columns of the package, with a cell for each row: "lampNo": {"role": "article", "accessory": "lamp"}. Each accessory has one `article` column, and may have one `gtin` and one `text` column.';
const DISPLAY_UNIT = 'A displayUnit is the unit an editor shows a quantity in, and has the dimension of the value: "mm" or "cm" for a length, "kPa" for a pressure, "1" for a dimensionless number. Leave it out on an integer, which is a count, and on anything else that is no quantity.';
const IFC_PROPERTY = 'An ifcProperty is {"set", "name"}, the standard IFC property this value is, such as {"set": "Pset_ElectricalDeviceCommon", "name": "RatedCurrent"}. The set begins with Pset_, and no two inputs or properties name the same set and name.';
const DATUM = 'A datum (1.1) is a plane in exactly one form: {"plane": "x", "at"}, {"offset", "by"}, {"midpoint": [a, b]} or {"mirror", "about"}. `at` and `by` are lengths; the other members name datums, which are normal to the same axis and lead to no cycle.';
const PIN = 'Compute the digest with param_pin and put the pinned document in the bundle.';

/** The hint for the code `load` at a location pattern, `*` standing for one token and a last
 * `**` for any rest. The first that matches applies, if its test, where it has one, holds for the
 * last token: two rows with one key tuple are an error at a row too, whose id is a good one. */
const LOAD_AT = [
  ['/inputs/*/default', `${LITERAL} It must pass the input's own range, step or allowed list.`],
  ['/inputs/*/range/**', `${LITERAL} A range is two of them, the lower first.`],
  ['/inputs/*/step', `${LITERAL} A step is positive.`],
  ['/inputs/*/allowed/**', `${LITERAL} Only a length input takes allowed, and no value twice.`],
  ['/inputs/*/steps/**', `${LITERAL} Each segment is {"range": [low, high], "step": ...}, in ascending order, on a length input.`],
  ['/inputs/*/type', 'A type is a quantity ("length", "angle", "area", "volume", "mass", "power", "temperatureDifference", "pressure", "time", "volumetricFlow", "voltage", "current" or "dimensionless"), "integer", "boolean", "string", "material", {"enum": "<name>"} or a slot.'],
  ['/inputs/*/part', 'A part is min, max, x, y or z: the end of a range or the coordinate of a point that this input takes from the property its uri names.'],
  ['/inputs/*/ifcProperty/**', IFC_PROPERTY],
  ['/inputs/*/displayUnit', DISPLAY_UNIT],
  ['/inputs/*', `An input needs a type, and a default unless it is optional. ${ID}`],
  ['/derived/*/expr', EXPRESSION],
  ['/datums/*/**', DATUM],
  ['/datums/*', DATUM],
  ['/derived/*', `A derived value is {"type", "expr"}. ${ID}`],
  ['/checks/*', `A check is {"expr", "severity": "error" or "warning", "message": {"en": ...}}, its expr a boolean. ${EXPRESSION}`],
  ['/enums/*/**', `An enum is a list of members, each an id or {"id", "label"}. ${ID}`],
  ['/accessories/*/input', 'An accessory is selected by a boolean input of the definition whose scope is type.'],
  ['/accessories/**', ACCESSORY],
  ['/columns/*/accessory', ACCESSORY],
  ['/tables/*/columns/*/accessory', 'Only a data package has accessories. Put the rows into a package and name it with a catalog table.'],
  ['/tables/*/rows/*', ROW, isNoId],
  ['/rows/*', ROW, isNoId],
  ['/tables/*/columns/*/property', TARGET],
  ['/columns/*/property', TARGET],
  ['/tables/*/columns/*/displayUnit', DISPLAY_UNIT],
  ['/columns/*/displayUnit', DISPLAY_UNIT],
  ['/tables/*/**', 'A table has columns and rows, or package and digest, or catalog. Every row has a cell for each column, of the type of the column; null is an empty cell. A column of an input that has a default takes no empty cell: write the value, also where it is the default.'],
  ['/rows/*/*', 'A cell is a literal of the type of its column; null is an empty cell. A column of an input that has a default takes no empty cell: write the value, also where it is the default. A row that sets the input of an accessory to true gives the accessory an article number.'],
  ['/representations/*/ops/*/of/**', 'of names ops of the same representation entry by id. Those of a difference or union stand in the same repeat body or switch case, and an op that only a place or mirror names gives no operand to one outside it. Those of a place or mirror stand in the list that holds it or in one around that, never around the place itself, and the operands of a boolean it draws stand beside that boolean.'],
  ['/representations/*/ops/**', 'The plane of a mirror is an object with one of x, y and z, a length: {"x": "= width / 2"}. No expression gives a whole plane.', (last) => last === 'plane'],
  ['/representations/*/ops/**', 'emit is true or false, and a profile has none. false on a shared use, or on an op that holds one, needs a place or mirror that draws it: to leave the use out, set its when.', (last) => last === 'emit'],
  ['/representations/*/ops/**', `An op takes only the members of its kind. ${EXPRESSION}`],
  ['/interface/ports/*/domain', 'A port domain is CABLE, CABLECARRIER, DUCT or PIPE, in upper case.'],
  ['/interface/ports/*/flow', 'A port flow is SOURCE, SINK or SOURCEANDSINK, in upper case.'],
  ['/interface/ports/*/voltageType', 'A port voltageType is AC, DC or ACDC, in upper case, and only on a CABLE port. It is a string, so map an enum input: = if(supply == Supply.AC, "AC", if(supply == Supply.DC, "DC", "ACDC")). ACDC is a port that takes both; leave voltageType out when the product data does not say.'],
  ['/interface/ports/*/system', 'A port system is a member of IfcDistributionSystemEnum in upper case, such as VENTILATION, HEATING, DOMESTICCOLDWATER or ELECTRICAL, but not USERDEFINED or NOTDEFINED. Leave system out when none fits.'],
  ['/interface/ports/*/size', `A port needs a size unless its domain is CABLE and it has no height, and a size it needs takes no {"expr", "when"}. Give the whole port a when instead. ${EXPRESSION}`],
  ['/interface/ports/*/frame/**', `A frame is {"origin", "axis", "refDirection"}, and takes no {"expr", "when"}. Give the whole port a when instead. ${EXPRESSION}`],
  ['/interface/ports/*/*/when', `An optional port member may be {"expr", "when"}: when is a boolean, and the member is left out where it is false. ${EXPRESSION}`],
  ['/interface/*/**', `Only the members of its kind are allowed here. ${EXPRESSION}`],
  ['/properties/*/ifcProperty/**', IFC_PROPERTY],
  ['/properties/*/displayUnit', DISPLAY_UNIT],
  ['/properties/*/when', `A property may be {"expr", "displayUnit", "ifcProperty", "when"}: when is a boolean, and the property is not written where it is false. ${EXPRESSION}`],
  ['/properties/*', PROPERTY, isReserved],
  ['/properties/**', EXPRESSION],
  ['/ifc/**', 'Only the settable attributes of the definition\'s class are allowed here, each a value or expression of the attribute\'s type.'],
  ['/flex/*/expect/derived/**', EXPECTED],
  ['/flex/*/expect/properties/**', EXPECTED],
  ['/flex/*/expect/checks/*', 'An expected check is "pass" or "fail".'],
  ['/flex/*/expect/**', 'The members of expect are derived, properties, ports, checks, error and geometry. geometry is only ever "none": leave it out when the case gives solids. Bounds are no member: compare them with param_preview.'],
  ['/flex/*/**', 'A flex case is {"values", "expect"}. An expected quantity is the decimal of the evaluated double in SI.'],
];

// The parts the fragments are made of.
const V = (q, u = 'mm') => ({ q, u });
const op = (ops) => ({ representations: [{ identifier: 'Body', ops }] });
const block = (members) => ({ op: 'block', x: ['= 0 mm', '= 100 mm'], y: ['= 0 mm', '= 100 mm'], z: ['= 0 mm', '= 100 mm'], ...members });
const extrude = (profile, members) => op([{ op: 'extrude', profile, depth: '= 100 mm', ...members }]);
const square = { op: 'rectangle', x: '= 100 mm', y: '= 100 mm' };
const property = (expr) => ({ properties: { 'org.example::prop::Value': expr } });
/** The language of a fragment that uses what a later release adds. */
const release = (v) => ({ language: `ifcx-param/${v}` });
const integer = (n) => ({ type: 'integer', default: n });
const width = (members) => ({ width: { type: 'length', default: V('600'), ...members } });
const ports = (members) => ({ interface: { ports: { mains: { frame: {}, domain: 'CABLE', flow: 'SINK', size: '= 10 mm', ...members } } } });
const repeat = (members) => op([{ op: 'repeat', count: '= 2', max: 4, index: 'i', body: block(), ...members }]);
const table = (tables, expr) => ({ tables: { sizes: tables }, ...property(expr) });
const sizes = (od) => ({ keys: ['dn'], columns: { dn: { role: 'lookup', type: 'integer' }, od: { role: 'lookup', type: 'length' } }, rows: { R15: { dn: 15, od } } });
const points = (list) => list.map(([x, y]) => [`= ${x} mm`, `= ${y} mm`]);
const flex = (inputs, failing, fixed) => [{ inputs, values: failing }, { inputs, values: fixed }];

/** For each registry code its repair hint and, where a few members show it, a failing and a
 * fixed fragment: members of a definition in source form, and `values` given to param_flex. */
const HINTS = {
  range: ['Give a value inside the input\'s range, or widen the range if the product is made in that size.',
    ...flex(width({ range: [V('400'), V('900')] }), { width: V('950') }, { width: V('900') })],
  step: ['Give a value that is the lower bound plus a whole number of steps, or change the step.',
    ...flex(width({ range: [V('400'), V('900')], step: V('50') }), { width: V('620') }, { width: V('650') })],
  allowed: ['Give one of the values the input\'s allowed list holds, or add this one to it.',
    ...flex(width({ allowed: [V('600'), V('900')] }), { width: V('700') }, { width: V('900') })],
  nonFinite: ['Find the operation whose result overflows, often a product of large values, and bound its inputs with a range.',
    property(`= 1${'0'.repeat(200)}.0 * 1${'0'.repeat(200)}.0`), property('= 1000.0 * 1000.0')],
  divisionByZero: ['Guard the divisor: if(n == 0, ..., a / n), or give its input a range that leaves zero out.',
    { inputs: { n: integer(0) }, ...property('= 1.0 / n') }, { inputs: { n: integer(0) }, ...property('= if(n == 0, 0.0, 1.0 / n)') }],
  sqrtNegative: ['Keep the argument at zero or above: sqrt(max(0.0, x)).',
    { inputs: { n: integer(-4) }, ...property('= sqrt(n)') }, { inputs: { n: integer(-4) }, ...property('= sqrt(max(0, n))') }],
  integerOverflow: ['Compute with dimensionless numbers (1.0) instead of integers, or bound the inputs.',
    property('= 9007199254740991 + 1'), property('= 9007199254740991.0 + 1.0')],
  roundToStep: ['Give roundTo a positive step.',
    { inputs: width(), ...property('= roundTo(width, 0 mm)') }, { inputs: width(), ...property('= roundTo(width, 5 mm)') }],
  unsetInput: ['Read an optional input only where isSet(input) holds, as in if(isSet(a), a, b), or give it a default.',
    { inputs: { offset: { type: 'length', optional: true } }, ...property('= offset') },
    { inputs: { offset: { type: 'length', optional: true } }, ...property('= if(isSet(offset), offset, 0 mm)') }],
  unsetCell: ['Fill the empty cell the lookup read, or look up another row or column.',
    table(sizes(null), '= lookup(sizes, [15], "od", "exact")'), table(sizes(V('18')), '= lookup(sizes, [15], "od", "exact")')],
  lookupMiss: ['Add the row the key asks for, look up a key the table has, or use the mode "nearest" or "range" if the product allows it.',
    table(sizes(V('18')), '= lookup(sizes, [20], "od", "exact")'), table(sizes(V('18')), '= lookup(sizes, [15], "od", "exact")')],
  switchMiss: ['Add a pair for the value the first argument has, or a default as the last argument: switch(n, 1, a, 2, b, c).',
    { ...release('1.1'), ...property('= switch(3, 1, 10, 2, 20)') }, { ...release('1.1'), ...property('= switch(3, 1, 10, 2, 20, 30)') }],
  listIndex: ['Give at an index from 0 to the number of elements less one: at(list, len(list) - 1) is the last.',
    { ...release('1.1'), ...property('= at([10, 20], 2)') }, { ...release('1.1'), ...property('= at([10, 20], 1)') }],
  contextField: ['Read only fields the bound context provides (release 1.1).'],
  contextUnbound: ['Guard the read of an optional context with isBound (release 1.1).'],
  ifcEnumeration: ['Make the expression give a member of the attribute\'s IFC enumeration, in upper case, or USERDEFINED.'],
  ifcBound: ['Keep the attribute inside the bound its IFC type states, such as a positive length.'],
  meshDigest: ['The digest of a mesh op is sha256- and 64 lowercase hex digits. Compute it with param_pin.',
    op([{ op: 'mesh', digest: 'sha256-TODO' }])],
  portPhases: ['Give phases 1, 2 or 3.', ports({ phases: '= 4' }), ports({ phases: '= 3' })],
  portVoltageType: ['Make voltageType give AC, DC or ACDC, in upper case. ACDC is a port that takes both.',
    ports({ voltageType: '= concat("AC", "/", "DC")' }), ports({ voltageType: '= concat("AC", "DC")' })],
  portSize: ['Make the size and the height of a port positive for every allowed input: give the input a range above zero, or hide the port with when.',
    ports({ size: '= 10 mm - 10 mm' }), ports({ size: '= 20 mm - 10 mm' })],
  repeatCount: ['Keep count between 0 and max: raise max, or bound the input count is computed from.',
    repeat({ count: '= 5' }), repeat({ count: '= 4' })],
  duplicateKey: ['Make key differ in every iteration, for example by using index in it. At the id of a use, a place, a mirror or an of draws that one use twice: write a second use, or one in a repeat with a key.',
    repeat({ key: '= "leg"' }), repeat({ key: '= concat("leg", format(i, "0"))' })],
  malformedKey: ['A repeat key holds 1 to 64 characters of A-Z a-z 0-9 _ . and -.',
    repeat({ key: '= concat("leg ", format(i, "0"))' }), repeat({ key: '= concat("leg-", format(i, "0"))' })],
  interval: ['Write the lower bound first, and bound the inputs so that the two never meet.',
    op([block({ x: ['= 100 mm', '= 0 mm'] })]), op([block({ x: ['= 0 mm', '= 100 mm'] })])],
  nonPositiveSize: ['Make the size positive for every allowed input: give the input a range above zero, or hide the op with when.',
    extrude(square, { depth: '= 0 mm' }), extrude(square, { depth: '= 10 mm' })],
  hollowWall: ['Keep wall above zero and below the radius, or below half the smaller side.',
    extrude({ op: 'circleHollow', radius: '= 10 mm', wall: '= 10 mm' }), extrude({ op: 'circleHollow', radius: '= 10 mm', wall: '= 1 mm' })],
  frameAxis: ['Give axis and refDirection together, neither zero, at right angles to each other.',
    op([block({ at: { axis: [0, 0, 1], refDirection: [0, 0, 1] } })]), op([block({ at: { axis: [0, 0, 1], refDirection: [1, 0, 0] } })])],
  profileFrame: ['Keep the profile in its plane: an origin with z 0, an axis of [0, 0, 1], or [0, 0, -1] to turn it over, and a refDirection with z 0. Tilt or lift the solid with its own at.',
    extrude({ ...square, at: { axis: [0, 1, 0], refDirection: [1, 0, 0] } }), extrude({ ...square, at: { axis: [0, 0, -1], refDirection: [1, 0, 0] } })],
  arcSweep: ['Give an end angle greater than start and no more than 360 degrees beyond it.'],
  curvePoints: ['Use different line ends. Give two distinct polyline points or at least three for a closed one. Leave out the repeated closing point.'],
  revolveAngle: ['Give an angle above 0 deg and at most 360 deg.',
    op([{ op: 'revolve', profile: square, angle: '= 400 deg' }]), op([{ op: 'revolve', profile: square, angle: '= 360 deg' }])],
  revolveProfile: ['Move the profile to x >= 0, with part of it at x > 0, for example with its origin: the axis is local y through the origin.',
    op([{ op: 'revolve', profile: { op: 'circle', radius: '= 10 mm' }, angle: '= 90 deg' }]),
    op([{ op: 'revolve', profile: { op: 'circle', radius: '= 10 mm', origin: ['= 40 mm', '= 0 mm'] }, angle: '= 90 deg' }])],
  capTriangulation: ['Make the rectangle, block or section larger than binary64 rounding at its coordinates, or move it nearer the origin, its profile\'s own at included. If a placed polygon still fails, move points that nearly touch another edge further from it.'],
  polygon: ['Give at least three different points that enclose an area, in order around the outline, with no edges that cross.',
    extrude({ op: 'polygon', points: points([[0, 0], [10, 10], [10, 0], [0, 10]]) }), extrude({ op: 'polygon', points: points([[0, 0], [10, 0], [10, 10], [0, 10]]) })],
  mixedPartition: ['Give every solid of the representation a material or part, those of the used definition included, or none of them.'],
  partMaterial: ['Give solids of different materials different part names, or bind the used definition\'s material to the parent\'s.'],
  notNfc: ['Write the text in Unicode NFC, in JavaScript text.normalize("NFC"): one letter with its accent, not a letter and a combining accent. A string of a slot value, a canonical document and a data package are read as they are, and a member name is in every document.'],
  sharedHidden: ['Choose a slot value whose definition holds no shared use, or switch the op off with when in place of emit.'],
  sharedOperand: ['Choose a slot value whose definition holds no shared use, or take the slot\'s use out of the boolean\'s of.'],
  slotCycle: ['Choose a slot value whose definition does not lead back to this one.'],
  meshDifference: ['Take the supplied mesh out of the difference: cut solids only, and place the mesh beside them. When a slot value brings it, choose one whose definition holds no mesh.'],
  kernelBoolean: ['Simplify the operands: let them overlap clearly, with no shared faces.'],
  limitFileBytes: ['Split the IFCX file.'],
  limitEmbedded: ['Make the document smaller than 4 MiB: move tables to data packages, or supply a lighter mesh.'],
  limitMesh: ['Reduce the points of the mesh or curve.'],
  limitStructure: ['Split the IFCX file or flatten its JSON.'],
  recordShape: ['Do not edit a derived record by hand. Evaluate the object again and write its record anew.'],
  portShape: ['Do not edit the ports of a derived record by hand. Evaluate the object again and write its record anew.'],
  portDigest: ['The ports of the derived record were changed after it was written, or an older writer left out portsDigest. Evaluate the object again and write its record anew.'],
  voidOvershoot: ['Let the void reach at least 1 mm past each face of the host it opens, or end at least 1 mm before it: no face of a void may lie on a face of the host (release 1.1).'],
  openingContext: ['Give the opening separate occurrences where host fields or local view cuts differ (release 1.1).'],
  generatedOpening: ['Give this host its own opening occurrence. A generated opening cuts only the product that generates it (release 1.1).'],
  voidPlacement: ['Place the opening upright in its host: turned about z and moved, not tilted, scaled, sheared or reflected (release 1.1).'],
  duplicateCut: ['Keep one entry for each opening path and void name in the composed openings before recutting (release 1.1).'],
  baseUnknown: ['Put the opening back as it was, or give the host an uncut BodyBase: without one a hole can be added and not moved or closed (release 1.1).'],
  fileEncoding: ['Save the file as UTF-8 without a byte order mark.'],
  duplicateMember: ['Give each member of an object its own name. Two spellings of one name, such as `a` and `\\u0061`, are the same name.'],
  schemaDiffers: ['Copy the schema descriptor of the key as published, from core-1.ifcx or, by the type of the input, generated-1.json.'],
  limitUseDepth: ['Nest uses at most 8 deep.'],
  limitUseCount: ['Place fewer uses: lower the max of the repeats around them. When an instance with slot values passes it, pass fewer different slot values down through nested uses.'],
  limitNodeOps: ['Pass fewer different slot values down through nested uses, or use smaller definitions below them: each definition counts its ops and inputs once for every set of slot values it gets.'],
  limitSlotBytes: ['Nest fewer uses of definitions with slots, whatever the max of a repeat around them, place fewer shared uses of them, or shorten the ids of those uses and slots.'],
  limitJsonDepth: ['Flatten the document: shorten long chains of operators with derived values.'],
  limitName: ['Shorten the id or member name to at most 256 characters; put long text in a label or a description.'],
  limitAstDepth: ['Split the expression over derived values.'],
  limitAstNodes: ['Move repeated expressions to derived values, and data to tables.'],
  limitPow: ['Use an exponent from 0 to 16.', property('= pow(2.0, 17)'), property('= pow(2.0, 16)')],
  limitDigits: ['Write the number with at most 400 digits.'],
  limitUnitNames: ['Write the quantity in a named unit.'],
  limitExponent: ['Remove nested pow calls on a quantity with a dimension.'],
  limitCost: ['Lower the max of nested repeats, and compute shared expressions once in derived values.'],
  limitDrawn: ['Reuse the same op in `place` and `mirror` instead of naming separate copies. Each distinct target counts its ops and boolean operand names toward the 1,000,000 limit, even in a repeat with max zero.'],
  limitBooleanDepth: ['Nest booleans at most 256 deep: name more operands in one `of` instead of chaining them.'],
  limitTable: ['Split the table into several data packages.'],
  limitPoints: ['Use at most 10,000 points in one polygon or polyline.'],
  limitRepeat: ['Use a max of at most 10,000.', repeat({ max: 10001 }), repeat({ max: 10000 })],
  limitListLength: ['Flatten fewer elements: the flatten calls of one expression give at most 10,000 in all.'],
  limitLookup: ['Look up once in a derived value instead of in every iteration, or split the table.'],
  limitString: ['Keep strings, and the node path or URI of a material, at 4,096 characters or fewer.'],
  limitListBytes: ['Build fewer or shorter lists, and share one through a derived value.'],
  limitRecords: ['Emit fewer solids: lower the count of nested repeats.'],
  limitFrames: ['Put at most 64 frames on one record or placed shared child (each `at` and each mirror `plane` counts separately, so a mirror with both counts as two), and 250,000 across all records and placed shared children of an instance: combine nested frames into one.'],
  limitRecordText: ['Emit fewer solids or curves, or shorten what each record holds: the material\'s node path or URI, curve style and class, and the use ids and repeat keys on its path.'],
  limitValueBytes: ['Place fewer uses, give shared ones shorter strings, material URIs and slot values, or shorten use ids and repeat keys.'],
  limitCutBytes: ['Shorten opening paths or split the host. Its cuts array may occupy up to 4 MiB in canonical JSON (release 1.1).'],
  limitCutPairs: ['Give the host or its openings simpler solids: a cut compares every triangle of the host with every triangle of its voids (release 1.1).'],
  limitCutWork: ['Give the openings fewer corners, such as fewer segments for a round hole, move openings apart that touch or overlap, or draw the host as several solids side by side, each with some of the openings. Layers do not help (release 1.1).'],
  limitOutput: ['Emit fewer or simpler solids or curves.'],
  inheritsConflict: ['Let only one inherits edge of the node supply the key.'],
  undeclaredKey: ['Use the id of a declared input. param_check\'s document and param_examples show how inputs are named.',
    ...flex(width(), { widht: V('700') }, { width: V('700') })],
  nullValue: ['Leave the key out instead of setting it to null.', ...flex(width(), { width: null }, {})],
  valueType: ['Give a value of the input\'s type: a quantity as {"q": "900", "u": "mm"} in a unit of its dimension. Inside a slot value that is the form in a flex case only: param_flex and param_preview take the number in SI there.',
    ...flex(width(), { width: V('2', 's') }, { width: V('2', 'm') })],
  enumMember: ['Use the id of a member the enum declares.',
    ...flex({ hand: { type: { enum: 'Hand' }, default: { enum: 'Hand', member: 'left' } } },
      { hand: { enum: 'Hand', member: 'middle' } }, { hand: { enum: 'Hand', member: 'right' } }).map((f) => ({ enums: { Hand: ['left', 'right'] }, ...f }))],
  typeOverride: ['Set the value on the type node, or give the input scope "instance". Leave ifcxparam::row, ifcxparam::catalog and bsi::ifc::prop::TypeName to the type node.'],
  missingMaterial: ['Set the material on the type node or the occurrence.'],
  rowUnknown: ['Name a row id the definition\'s table or catalog package holds.'],
  rowAmbiguous: ['Give rows of different tables different ids.'],
  rowMismatch: ['Leave out the values the row sets, or give the same ones: the table says mustMatchRow, or the values are those of another row, whose order number is another one. For the other size, name its row on the type node.'],
  rowNoMatch: ['Give a combination of input values that one row of the table holds, defaults included. A row that only another catalog package holds needs a type node that pins that package.'],
  catalogField: ['Give the definition a `manufacturer` and a `uri`: every type node copies both into ifcxparam::catalog. On a stored type node, write the member that `pointer` names as its row gives it, and leave it out where the row gives none. Without a pointer, the key itself differs: `TypeName` is the row id, and the property of a column is its cell.'],
  accessoryNotOffered: ['The row has no article number for an accessory that this input selects. Set the input to false, choose a row that offers the accessory, or give the row an article number in a new version of the package.'],
  catalogMissing: ['Pin the package the row comes from on the type node: `package` and `digest` in ifcxparam::catalog. An occurrence without a type node cannot pin one.'],
  slotClass: ['Choose a candidate of the IFC class the slot asks for.'],
  slotRequires: ['Choose a candidate that declares every input and port the slot requires, and whose enums have every member of the enums that a use of the slot binds to them.'],
  slotBound: ['Leave out the slot value\'s input that the use op binds already.'],
  childValue: ['Let the evaluator write the generated child, rather than editing its values. A key that is missing or extra counts too.'],
  inheritsMissing: ['Add the node that the edge names, or the layer that holds it, or remove the edge.'],
  typeAmbiguous: ['Give the occurrence one edge whose name ends in Type.'],
  limitInherits: ['Let the edges reach their last node in at most 8 steps, and never lead back to a node on the way.'],
  unresolved: [`The pinned document is not in the bundle under that digest. ${PIN}`],
  notPinned: [`The mesh is not in the bundle. ${PIN}`],
  pinMismatch: ['The digest belongs to another id or version. Correct the reference, then compute its digest with param_pin.'],
  meshUnresolved: [`The bundle holds no mesh of that digest. ${PIN}`],
  unsupported: ['The document is not at fault: this evaluator does not cover the member yet. Leave it, or express the part another way to evaluate it now.'],
  load: ['Correct the member at the path: the message names the rule. Member lists are closed, so a misspelt or misplaced member is an error.',
    { derived: { half: { type: 'length', expr: '= width / 2mm' } }, inputs: width() }, { derived: { half: { type: 'length', expr: '= width / 2' } }, inputs: width() }],
  catalogFamily: ['Give the package the id the definition\'s catalog table names, or that id, a slash and a name of its own. Without a catalog table the definition takes no catalog package.'],
  stale: ['Evaluate the instance again.'],
  checkFailed: ['Change the inputs until the check named by `check` holds. Its message says what it guards.'],
};

/** The tokens of a field path or JSON Pointer: `handle:sash1#/inputs/a` reads as `/inputs/a`. */
const place = (location) => location.slice(location.indexOf('#') + 1).split('/').slice(1);

function matches(pattern, at) {
  const want = pattern.split('/').slice(1);
  const rest = want.at(-1) === '**';
  if (rest) want.pop();
  return (rest ? at.length >= want.length : at.length === want.length) && want.every((t, i) => t === '*' || t === at[i]);
}

/** The repair hint of `code` at `location`; a check that is false has no code. */
export function hintFor(code = 'checkFailed', location) {
  const entry = Object.hasOwn(HINTS, code) ? HINTS[code] : undefined;
  const at = code === 'load' && location !== undefined ? place(location) : undefined;
  return (at && LOAD_AT.find(([pattern, , test]) => matches(pattern, at) && (!test || test(at.at(-1))))?.[1]) ?? entry?.[0];
}

/** `{failing, fixed}`, each absent where a few members cannot show it. */
export function fragmentsFor(code) {
  const [, failing, fixed] = HINTS[code] ?? [];
  return { ...(failing && { failing }), ...(fixed && { fixed }) };
}
