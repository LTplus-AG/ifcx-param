# Error codes

Part of M0 deliverable 7 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)),
with [Evaluation order and diagnostics](evaluation.md). Normative for v1.0 in the sense the
[spec sketch](../docs/spec-sketch.md) gives Part 1. This registry settles Annex C item 8: the codes
a flex case's `error` names, the codes of the resource limits, and the codes of the error model. It
also lists the marker reasons of Annex C item 41.

## Rules

* A code names one condition. It matches `[a-z][A-Za-z0-9]*`.
* A published code is never removed, renamed or given to another condition. A later release may
  add codes; a new condition gets a new code.
* Every [diagnostic](evaluation.md#diagnostics) for a failing rule carries one code, except a failed
  check, which carries none ([Flex cases](../docs/spec-sketch.md#flex-cases)).
* The code names the condition; the [error kind](../docs/spec-sketch.md#error-kinds) is carried
  beside it and follows the sketch. The Kind column gives the kind on an instance. The same
  condition on a type node, during [expansion](../docs/spec-sketch.md#expanding-a-type-node), or
  reported by a validator that evaluates, is a validation error with the same code.
  `unsupported` has no kind anywhere ([Not implemented](#not-implemented)).
* A load error carries the code `load` unless a row below names it
  ([E2](evaluation.md#decisions)).
* A flex case's `error` names a code of kind evaluation, or `meshUnresolved` (Annex C item 51).

## Registry

Steps are those of [Steps](../docs/spec-sketch.md#steps); "any" is any step that evaluates an
expression.

### Values

| Code | Kind | Step | Condition | Defined at |
|---|---|---|---|---|
| `range` | evaluation | 4; 6 for a nested value | a value outside its inclusive range, or with `steps` in no segment | [Range, step and allowed](value-resolution.md#range-step-and-allowed) |
| `step` | evaluation | 4; 6 for a nested value | a value off its step, or off its segment's step | same |
| `allowed` | evaluation | 4; 6 for a nested value | a value not in `allowed` | same |

### Expressions

| Code | Kind | Step | Condition | Defined at |
|---|---|---|---|---|
| `nonFinite` | evaluation | any; for a mesh coordinate, [E1](evaluation.md#decisions) | a result that is not finite; a mesh coordinate that is not finite before or after the scaling for rounding, or an outline point that is not finite, a polygon's signed area or extent that overflows ([O7](ops.md#decisions)), a point or a cap's extent that overflows once a profile's own `at` places the outline, and a `rectangle` or `block` cap whose width or height overflows ([Cap triangulation](ops.md#cap-triangulation)) | [Types and numerics](types-numerics.md#binary64-arithmetic), [Op catalogue](ops.md#geometry-calls) |
| `divisionByZero` | evaluation | any | `/`, `div` or `mod` by zero | [Types and numerics](types-numerics.md#operators) |
| `sqrtNegative` | evaluation | any | `sqrt` of a negative | [Builtin catalogue](builtins.md#catalogue) |
| `integerOverflow` | evaluation | any | an integer result past ±(2^53 − 1) | [Types and numerics](types-numerics.md#integers) |
| `roundToStep` | evaluation | any | `roundTo` with a `step` that is not positive | [Builtin catalogue](builtins.md#rounding) |
| `unsetInput` | evaluation | any | reading an unset input outside `isSet`; expanding a `use` of an unset slot input | [Unset and optional inputs](value-resolution.md#unset-and-optional-inputs) |
| `unsetCell` | evaluation | any | using the result of a `lookup` that found its row and read a `null` cell in its column (Annex C item 60) | [Builtin catalogue](builtins.md#lookup) |
| `lookupMiss` | evaluation | any | an exact `lookup` miss; a `range` lookup with no key at or below the value; a `nearest` or `range` lookup on a table with no set key ([B1](builtins.md#decisions)) | [Builtin catalogue](builtins.md#lookup) |
| `switchMiss` | evaluation | any | a `switch` builtin whose first argument equals no key and that has no default (1.1) | [Builtin catalogue](builtins.md#switch) |
| `listIndex` | evaluation | any | `at` with an index below 0 or past the last element (1.1) | [Builtin catalogue](builtins.md#lists) |
| `contextField` | evaluation | any | a read of a field that the binding of a context lacks (1.1) | [Context](context.md#errors) |
| `contextUnbound` | evaluation | any | a read of a field of an unbound context, or a required context that is unbound (1.1) | same |
| `ifcEnumeration` | evaluation | any | a computed `ifc` enumeration value that is not a member | [Properties and IFC attributes](../docs/spec-sketch.md#properties-and-ifc-attributes) |
| `ifcBound` | load for a literal; evaluation for a computed value | 3 for a literal; any for a computed value | an `ifc` attribute value outside its IFC bound, such as a non-positive `IfcPositiveLengthMeasure` or a `FrictionCoefficient` outside 0..1 | [Settable attributes](settable-attributes.md#decisions) decisions 3 and 4 |
| `meshDigest` | evaluation | any | a `mesh` op `digest` that is not a mesh digest | [Supplied meshes](../docs/spec-sketch.md#supplied-meshes) |
| `portPhases` | evaluation | any | a port `phases` outside 1 to 3 | [Ports](../docs/spec-sketch.md#ports) |
| `portVoltageType` | evaluation | any | a computed port `voltageType` outside its closed set; a literal one is `load` (Annex C item 70) | same |
| `portSize` | load for a literal; evaluation for a computed value | 3 for a literal; any for a computed value | a port `size` or `height` of zero or below (Annex C item 143) | same |

### Structure and geometry

| Code | Kind | Step | Condition | Defined at |
|---|---|---|---|---|
| `repeatCount` | evaluation | 6 | a `repeat` `count` outside `0..max` | [`repeat`](../docs/spec-sketch.md#repeat) |
| `duplicateKey` | evaluation | 6 | two equal keys in one `repeat`; placing one `use` or `element` twice (1.1), at its `id` | [`repeat`](../docs/spec-sketch.md#repeat), [Generated identity](transforms-identity.md#generated-identity) |
| `malformedKey` | evaluation | 6 | a `repeat` key outside `[A-Za-z0-9_.-]{1,64}` | [Generated identity](transforms-identity.md#generated-identity) |
| `interval` | evaluation | 6 | an interval whose first bound is not below its second | [Op catalogue](ops.md#ops) |
| `nonPositiveSize` | evaluation | 6 | a size, `radius` or `depth` that is not positive | same |
| `hollowWall` | evaluation | 6 | a hollow profile's `wall` of zero or below, or not below its `radius` or half its smaller side | same |
| `frameAxis` | evaluation | 6; for the frame of a port, with the [outputs](evaluation.md#canonical-order) | an `axis` or `refDirection` whose sum of squares is not a normal finite binary64, or the two not orthogonal within 2^-44 | [Frames](transforms-identity.md#frames) |
| `profileFrame` | evaluation | 6 | a profile op's own `at` that leaves the profile plane: an `origin` with a z, an `axis` with an x or y, or a `refDirection` with a z, at that member | [Profile frames](transforms-identity.md#profile-frames) |
| `arcSweep` | evaluation | 6 | a nonpositive arc sweep or one more than 10⁻¹² radians over a full turn, at `end` | [Curves](ops.md#curves) |
| `curvePoints` | evaluation | 6 | coincident line ends at `to` or too few or repeated polyline points at `points`, comparing placed and rounded coordinates | [Curves](ops.md#curves) |
| `revolveAngle` | evaluation | 6 | a revolve `angle` outside (0, 360 deg] | [Op catalogue](ops.md#ops) |
| `revolveProfile` | evaluation | 6 | a revolve profile reaching x < 0 or lying on the axis as a whole, as its own `at` places it | same |
| `capTriangulation` | evaluation | 6 | a required cap that cannot be triangulated in binary64: at `profile`, the cap of a `rectangle` has no ear, or the outline of a `rectangle` or `polygon` that its own `at` has placed touches itself or has no positive area; at the op, the cap of a `block` has no ear | [Cap triangulation](ops.md#cap-triangulation) |
| `polygon` | evaluation | 6 | a `polygon` with fewer than 3 points, two equal points or zero signed area, one whose outline intersects itself ([O3](ops.md#decisions)), or one where ear clipping finds no ear | same |
| `mixedPartition` | evaluation | 6 | a representation whose records mix split and unsplit solids only through the records a non-shared `use` merges in, its child pinned by `ref` or selected by a slot (Annex C item 47) | [Material partition](hashes-records.md#material-partition) |
| `partMaterial` | evaluation | 6 | a record whose part already holds another material, `{ref}` against `{uri}` or two different values, one of them merged in by a non-shared `use` or not (ruled 2026-12-11) | [Material partition](hashes-records.md#material-partition) |
| `sharedHidden` | evaluation | 6 | a shared `use`, or an `element` (1.1), that a slot value brings under an `emit: false`, at that `emit` (Annex C item 126) | [Op catalogue](ops.md#a-shared-use-is-not-hidden) |
| `sharedOperand` | evaluation | 6 | a shared `use`, or an `element` (1.1), that a slot value brings into an operand of a `difference` or `union`, at the `of` that names the operand (Annex C item 128) | [Op catalogue](ops.md#solids) |
| `slotCycle` | evaluation | 4 | a cycle between definitions that closes through a slot value | [Steps](../docs/spec-sketch.md#steps) |
| `meshDifference` | evaluation | 7 | a supplied mesh in a `difference` operand of a procedural record from step 6, which only a slot value can bring there | [Supplied meshes](../docs/spec-sketch.md#supplied-meshes) |
| `kernelBoolean` | evaluation | 7 | a boolean the kernel rejects, a known degraded result or a failure that leaves it empty included, or for which it returns a mesh with an index outside its points or a point that is not finite; not a work-budget trip | [Op catalogue](ops.md#geometry-calls) |

### Resource limits

One code per row of [Expression and structure limits](limits.md#the-table), which gives each
counting rule and its number (Annex C item 22). The kind follows
that row's Checked column. Watchdogs and per-file limits are not errors and have no code.

| Code | Kind | Limit |
|---|---|---|
| `limitFileBytes` | validation of the file | file bytes |
| `limitEmbedded` | validation of the file | embedded document or supplied mesh string, each or in one file |
| `limitMesh` | validation of the file | points of a baked mesh or curve, or of an embedded supplied mesh, per node or in one file |
| `limitStructure` | validation of the file | `data` entries, attributes or JSON nesting depth of the IFCX file |
| `limitInherits` | validation | depth of the `inherits` edges of an occurrence ([Composition](value-resolution.md#composition); Annex C item 188) |
| `limitUseDepth` | load; evaluation, step 4, through a slot value | `use` nesting depth |
| `limitUseCount` | load; evaluation, step 4, through a slot value | expanded `use` occurrences, or in step 4 the nodes that slot values lead to |
| `limitNodeOps` | evaluation, step 4 | ops, inputs and values that step 4 goes over, on every [node](limits.md#nodes-in-step-4) that slot values lead to |
| `limitSlotBytes` | load; evaluation, step 4, through a slot value | bytes of the slots by path in the body keys of an instance |
| `limitJsonDepth` | load; validation of the file, on an embedded supplied mesh | JSON nesting depth of a document or of an embedded supplied mesh |
| `limitName` | load | characters of a [name](limits.md#names) in a document |
| `limitAstDepth` | load | AST depth |
| `limitAstNodes` | load | AST nodes per definition |
| `limitPow` | load | `pow` exponent |
| `limitDigits` | load | digits of a numeral or a `q` |
| `limitUnitNames` | load | names in one unit string |
| `limitExponent` | load | magnitude of a dimension exponent |
| `limitCost` | load; evaluation, step 4, through a slot value | weighted cost |
| `limitDrawn` | load | [placed ops and boolean operand names](limits.md#counting-placed-ops) per definition (1.1) |
| `limitBooleanDepth` | load; evaluation, step 4, through a slot value | nesting of `difference` and `union` |
| `limitTable` | load | table rows or cells |
| `limitPoints` | load | points of one polygon or polyline |
| `limitRepeat` | load | `max` of one `repeat` |
| `limitListLength` | load for `flatten`; evaluation | elements the `flatten` calls of one expression give (1.1); length of a list built at evaluation (1.2) |
| `limitLookup` | evaluation | `lookup` units |
| `limitString` | evaluation | string length |
| `limitListBytes` | evaluation | aggregate list bytes |
| `limitRecords` | evaluation | emitted records |
| `limitFrames` | evaluation | frames on a record or placed shared child, and per instance |
| `limitRecordText` | evaluation | bytes of the paths, materials and parts of records |
| `limitValueBytes` | evaluation | bytes of the values of shared children, and of use sites |
| `limitOutput` | evaluation | baked output per instance; the points and bytes of one cut (1.1) |
| `limitCutBytes` | evaluation | the canonical `cuts` array of one host exceeds 4 MiB (1.1) |
| `limitCutPairs` | evaluation | pairs of a triangle of a host and one of its voids in one cut (1.1) |
| `limitCutWork` | evaluation | work of the kernel calls that cut one host, counted before the first (1.1) |

### Value resolution

Validation errors of a node, found while resolving values; each but `childValue` leaves the instance not evaluable: its
stored body is shown with a diagnostic (Annex C item 52).

| Code | Condition | Defined at |
|---|---|---|
| `inheritsMissing` | an `inherits` edge names a node that is not there (Annex C item 188) | [Composition](value-resolution.md#composition) |
| `typeAmbiguous` | an occurrence has two or more `*Type` edges (Annex C item 188) | same |
| `inheritsConflict` | two `inherits` edges of one node supply the same resolved key; another edge of an occurrence supplies another `TypeName` than its type node's (Annex C item 176) | [Composition](value-resolution.md#composition) |
| `undeclaredKey` | a value or slot key, or a slot value's `values` member, names no declared input of its family | [Stored values](value-resolution.md#stored-values) |
| `nullValue` | a resolved key holds `null` | same |
| `valueType` | a stored value of the wrong JSON type for its input; an `ifcxparam::ref`, `ifcxparam::row` or `ifcxparam::catalog` of the wrong shape | same |
| `enumMember` | a stored enum value that is not a member id | same |
| `typeOverride` | an occurrence's own key for a type-scoped input, its own `ifcxparam::row` or `ifcxparam::catalog`, or another `TypeName` than its type node's (Annex C item 176) | same |
| `missingMaterial` | a material input that no key supplies, as the resolution table defines it | [Resolution table](value-resolution.md#resolution-table) |
| `rowUnknown` | `ifcxparam::row` names no row | [Rows](value-resolution.md#rows) |
| `rowAmbiguous` | `ifcxparam::row` names a row in more than one table | same |
| `rowMismatch` | a value key that differs from the row the type node names: any under `mustMatchRow`, else one that makes the values those of another row ([Tables that check themselves](value-resolution.md#tables-that-check-themselves) rule 6) | same, or the occurrence |
| `rowNoMatch` | input values that match no row of a table with `input` columns; an evaluation error for a nested definition (Annex C item 83) | [Tables that check themselves](value-resolution.md#tables-that-check-themselves) |
| `catalogMissing` | no package pinned under a definition with a catalog table (Annex C item 154) | same |
| `catalogField` | a type node to be written from a definition without a `manufacturer` or a `uri`, at `/manufacturer` or `/uri` of `ifcxparam::catalog` (Annex C item 171); on a stored type node, a member of `ifcxparam::catalog` that differs from its row, at `/<member>` (Annex C item 175), or its `TypeName` or a property that does, at that key (Annex C item 176) | [Expanding a type node](../docs/spec-sketch.md#expanding-a-type-node), [Catalog fields of a row](value-resolution.md#catalog-fields-of-a-row) |
| `accessoryNotOffered` | an input that selects an accessory whose article number is `null` in the row, when a writer expands it and on a stored type node (Annex C item 173) | [Accessories](../docs/spec-sketch.md#tables-and-data-packages), [Catalog fields of a row](value-resolution.md#catalog-fields-of-a-row) |
| `slotClass` | a slot candidate of another class | [Slots and nested values](value-resolution.md#slots-and-nested-values) |
| `slotRequires` | a slot candidate that lacks a required input or port, or an enum member that a `use` of the slot can pass | same |
| `slotBound` | a slot value that sets an input the `use` binds | same |
| `childValue` | a generated child's stored value or `ifcxparam::ref` that differs from what its use site gives (Annex C item 187) | [Generated children](value-resolution.md#generated-children) |

### Member names in files

Decided 2026-12-22 (maintainer, Annex C item 161). The diagnostic carries `kind` and `code` alone
([Diagnostics](evaluation.md#diagnostics)). In a definition or a package the same is a load error with the
code `load`.

| Code | Kind | Condition | Defined at |
|---|---|---|---|
| `duplicateMember` | validation of the file | two members of one object, anywhere in an IFCX file, with the same name after unescaping | [Trust and strings](../docs/spec-sketch.md#trust-and-strings) |

### Encoding of a file

Decided 2026-12-22 (maintainer, Annex C item 164). The diagnostic carries `kind` and `code` alone
([Diagnostics](evaluation.md#diagnostics)). A reader reports it alone, since without the encoding it can read
nothing else; only `limitFileBytes` comes before it.

| Code | Kind | Condition | Defined at |
|---|---|---|---|
| `fileEncoding` | validation of the file | an IFCX file that is not valid UTF-8, or that starts with a byte order mark | [Counting at intake](limits.md#counting-at-intake) |

### Schemas in files

Decided 2026-12-22 (maintainer, Annex C item 135). The diagnostic carries `attribute`, the key whose descriptor
differs, and no `node` ([Diagnostics](evaluation.md#diagnostics)). An added quantity kind that rule 3 of [Schema
versions](wire-schemas.md#schema-versions) accepts is a lint warning, which has no code.

| Code | Kind | Condition | Defined at |
|---|---|---|---|
| `schemaDiffers` | validation of the file | an inline schema descriptor of an `ifcxparam::` key that equals no published version of the core schema or of the generated-schema projection | [Schema versions](wire-schemas.md#schema-versions) |

### Derived record

Decided 2026-12-22 (maintainer, Annex C items 146 and 190). A reader finds
these from the record alone. The diagnostic carries `node`, `attribute` (`ifcxparam::derived`) and `pointer`
([Diagnostics](evaluation.md#diagnostics)). A record has at most one of them, the first found in the order of
the table.

| Code | Kind | Condition | Defined at |
|---|---|---|---|
| `recordShape` | validation | a derived record that is no object, or with a member other than `ports` and `portsDigest` that is missing, unknown, of a later release than the record's `language` or outside its type | [Record shape](hashes-records.md#record-shape) |
| `portShape` | validation | a stored port with a member missing, unknown or outside its type or closed set, a frame whose directions fail `frameAxis`, or `ports` that are no object | [Port digest](hashes-records.md#port-digest) |
| `portDigest` | validation | a `portsDigest` that is not the digest of the record's `ports`, or one of the two without the other | [Port digest](hashes-records.md#port-digest) |

### Cut hosts

Provisional 2027-01-01 (Annex C item 203). A writer gives it, before it writes anything. The diagnostic carries `node`, the opening
([Diagnostics](evaluation.md#diagnostics)).

| Code | Kind | Condition | Defined at |
|---|---|---|---|
| `openingContext` | validation | a shared opening receives different declared contexts from its parents (1.1) | [Host](context.md#host) |
| `generatedOpening` | validation | a supplied child edge names an opening generated by a product (1.1), reported at the host, the first by path | [Which host is cut](cuts.md#which-host-is-cut-and-when) |
| `voidPlacement` | evaluation | the cut of a host by an opening that does not stand upright in it (1.1) | [The cut](cuts.md#the-cut) |
| `voidOvershoot` | evaluation | the cut of a host by a void with a face on a face of the host, or less than 1 mm from one it lies along (1.1) | [Overshoot](cuts.md#overshoot) |
| `duplicateCut` | validation | a recut with a repeated pair of `child` and `void` in the composed openings (1.1) | [Recutting](cuts.md#recutting) |
| `baseUnknown` | validation | a recut of a host with `baseKnown: false` after a void of its `cuts` was changed or removed (1.1) | [Recutting](cuts.md#recutting) |

### Resolution

The codes below leave the instance [not evaluable](../docs/spec-sketch.md#instance-status), of kind
`load` ([E2](evaluation.md#decisions)): the step 2 outcomes, and `meshUnresolved`, which step 6
also checks when it computes a mesh digest. A slot candidate that resolves but
fails to load reports its own load error's code, of kind `load` too. The members that locate
both are E2 ([Diagnostics](evaluation.md#diagnostics)). The per-instance charges of a slot value
(`limitUseDepth`, `limitUseCount`, `limitSlotBytes`, `limitCost`, `limitBooleanDepth`) and `slotCycle` stay evaluation errors
([Steps](../docs/spec-sketch.md#steps) step 4); a candidate whose own bound exceeds one fails to load (E2).

| Code | Condition | Defined at |
|---|---|---|
| `unresolved` | a pinned definition, package or slot candidate found neither in the file bundle nor in the cache | [Steps](../docs/spec-sketch.md#steps) step 2 |
| `notPinned` | a digest that is not on the locally provisioned pin list, a file in the user's configuration; a definition embedded in a file the user opens with explicit trust counts as provisioned (Annex C item 23); for a supplied mesh, only a digest a literal names (Annex C item 51) | same |
| `pinMismatch` | a resolved document whose id and version differ from the reference | same |
| `meshUnresolved` | a supplied mesh the instance places that is unresolved, or whose digest, chosen by value, is not on the pin list (step 6; Annex C item 51) | [Supplied meshes](../docs/spec-sketch.md#supplied-meshes) |

### Not implemented

Added 2026-12-11 ([ADR 0020](../docs/adr/implementation/0020-authoring-surfaces.md#decisions-d1-to-d17)
D15). This code is not a failure of the document and has no [error kind](../docs/spec-sketch.md#error-kinds):
a tool reports it apart from its diagnostics, with the field path of the member, and does not
count it as a load, evaluation or validation error. A conformance run does not count a case
that meets it as passed.

| Code | Kind | Condition |
|---|---|---|
| `unsupported` | none | the document is valid as far as the implementation checked it, and uses a construct the implementation does not implement yet; rules the implementation did not reach past that construct are unchecked |

A document of `ifcx-param/1.0` meets it nowhere in the reference crate: v1.0 has no construct that the crate
leaves out. In a document of 1.0 each construct below is a [load error](#load), the code `load` at its member,
since it is of a later release ([Release](../docs/spec-sketch.md#definition-documents)). In a document of its own release or a
later one the crate says `unsupported` at the same member. So does a definition or an instance that uses such a document.

| Construct | Release |
|---|---|
| `frame` and `in` of a datum | 1.3 |
| the ops `sweep`, `sweepLayers`, `polyline3`; `clips` on a solid | 1.2 |
| the representation `Axis` | 1.2 |
| the types `path`, `layerSet`, `profileSet`, of an input or a column | 1.2 |
| a frame written as an expression | 1.2 |
| `get`, `lambda` and the builtins `range`, `map`, `length`, `pointAt`, `tangentAt`, `frameAt`, `offsetPath` | 1.2 |
| `rotate` in a frame | 1.3 |

### Load

| Code | Kind | Condition |
|---|---|---|
| `load` | load | any load error no other row names ([E2](evaluation.md#decisions)) |
| `notNfc` | load in a document; validation of a stored value | text that is not in Unicode NFC: a string of a canonical document or a data package, a member name of any document, at the first in each member of the document ([The graph](evaluation.md#the-graph)); a stored string value, or one in a slot value's `values` ([Stored values](value-resolution.md#stored-values)) (Annex C item 156) |
| `catalogFamily` | load | a data package checked against a definition version whose catalog table names another package family, or that has no catalog table: the package id, without its version, is in the family when it is the family's id or starts with that and a `/` (Annex C item 136; [Data packages](evaluation.md#data-packages)) |

### Marker reasons

Registry codes that no diagnostic carries: an [`ifcxparam::stale`](../docs/spec-sketch.md#instance-status)
marker's `reason` holds one of these or an error code. Marker reasons have no kind, so a flex case's
`error` never names one (Annex C item 41).

| Code | Kind | Condition |
|---|---|---|
| `stale` | none | the node's inputs or its effective bake profile changed and it has not been re-evaluated |
| `checkFailed` | none | a failure that raises no error code: a failed `error` check, of the root or a nested definition, or an evaluation error that reaches a check and so fails it; the reason of its `failed` marker |
