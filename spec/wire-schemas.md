# Wire schemas

M0 deliverable 2 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file and the schemas in [schemas/](schemas/) are normative for v1.0 in the sense the
[spec sketch](../docs/spec-sketch.md) gives Part 1. Rows for later releases follow the status of
the sketch's Parts 2 and 3: they fix member names and kinds, not meaning. Points this file
relies on are in [Annex C](../docs/spec-sketch.md#annex-c-open-items), decided or open; this file
names their numbers. One schema in that folder is excluded:
[host-exchange-0.schema.json](schemas/host-exchange-0.schema.json) is the draft
[host exchange contract](../docs/host-exchange.md), not part of v1.0 and not normative. MUST and
MUST NOT are used as in the sketch's conventions.

## Files

| File | What |
|---|---|
| [document-1.schema.json](schemas/document-1.schema.json) | Entry point: any definition or data package, dispatched on `kind` and `form` |
| [definition-source-1.schema.json](schemas/definition-source-1.schema.json) | A definition in source form |
| [definition-canonical-1.schema.json](schemas/definition-canonical-1.schema.json) | A definition in canonical form, generated from the source schema |
| [package-1.schema.json](schemas/package-1.schema.json) | A data package, always canonical |
| [common-1.schema.json](schemas/common-1.schema.json) | Identifiers, typed literals, columns, rows and the two expression forms |
| [core-1.ifcx](schemas/core-1.ifcx) | The core schema: the IFCX schema descriptor of every fixed carrier key |
| [generated-1.json](schemas/generated-1.json) | The generated-schema projection: the descriptor of a value or slot key by input type |

The document schemas use JSON Schema draft 2020-12 and are identified by URNs of the form
`urn:ifcx-param:schema:<name>:1`. The core schema and the projection are written in the IFCX
alpha schema language, as the files that carry them are.

## Use

A loader MUST reject a definition or data package that fails `document-1.schema.json`; the
failure is a load error. Passing the schema is necessary, not sufficient: the rules in
[What the schemas do not check](#what-the-schemas-do-not-check) apply as well.

**Versions.** These schemas are version 1. Version 1 covers the documents of every release,
`ifcx-param/1.0` to `ifcx-param/1.3`; a construct's release is checked by the release rule
([Release](../docs/spec-sketch.md#definition-documents)), not by the schema, so a document that
declares `ifcx-param/1.0` and uses `datums` passes the schema and is a load error. A later
release takes a new schema version only when it makes a breaking change; an additive release stays
on version 1 (Annex C item 77).

**Source and canonical.** The two definition schemas differ only in what an expression position
and an enum member hold ([Expression positions](#expression-positions)). The canonical one is
generated: `spec/tools/schemas.mjs` copies the source schema and replaces `$id`, `title`, `form`,
`$defs/expr` and `$defs/enumMember`, and the check fails when the copy is stale.

## Documents

### Required members

A definition requires `form`, `kind`, `id`, `version` and `language`. A data package requires
`form`, `kind`, `id`, `version`, `for`, `language`, `licence`, `outputGrant`, `columns` and
`rows`. Every other document member is optional, `class`, `inputs`, `representations` and every
frame member included, though every frame (an `at`, a port `frame` or a datum `frame` (1.3)) gives `axis` and `refDirection` together or neither, which the loader checks and the schemas do not (Annex C item 72).

Within a part, the schemas follow the sketch's notation: in a shape written with `?` marks, such
as `{system, code, version?, uri?}`, the unmarked members are required. Where the sketch says a
member is optional in words (`key` and `keyKind` of a `repeat`, `values` and `shared` of a
`use`), it is. The parts with required members:

| Part | Required |
|---|---|
| Input | `type`; `default` unless `optional` is `true`; `uri` when `schedulable` is `true` |
| Derived value, interface output | `type`, `expr` |
| Check | `expr`, `severity`, `message` |
| Enum member | `id` |
| Classification entry | `system`, `code` |
| Slot input type | `class`, `requires` |
| Slot value, `use` op `ref` | `definition`, `digest` |
| Representation entry | `identifier`, `ops` |
| Profile ops | `x` and `y`, or `radius`; `wall` on the hollow ones; `points` on `polygon` |
| `block`, `extrude`, `revolve` | `x`, `y`, `z`; `profile`, `depth`; `profile`, `angle` |
| `difference`, `union`, `mesh`, `group`, `switch` | `of`; `of`; `digest`; `ops`; `on` and `cases` |
| `repeat` | `count`, `max`, `index`, `body` |
| `use` | `id` and exactly one of `ref` and `slot` |
| `place`, `mirror` (1.1) | `of`; `of`, `plane` |
| `element` (1.1) | `id`, `class` |
| Port | `frame`, `domain`, `flow`; `size` unless `domain` is `CABLE`, and on any port with a `height` (Annex C item 78) |
| Anchor | `point` |
| Envelope | `kind`, `op`; `x`, `y`, `z` for a block; `profile`, `depth` for a `cutOut` |
| Table | one form: `columns` and `rows`, or `package` and `digest`, or `catalog` |
| Column | `role`; `type` for `lookup`; `type`, `property`, `uri` for `property` |
| Accessory | `input` |
| Flex case | `values`, `expect` |
| Context declaration (1.1) | exactly one of `from` and `kind` |
| Field of `provides` (1.1) | `type`; of its `from`, at least one of `output` and `attribute` |
| Interface output (1.1) | `type`, `expr` |
| `line`, `arc`, `polyline` (1.1) | `class`, `style` and the expressions in [Curves](ops.md#curves) |

For the three 2D ops the loader enforces the required members after the release check.
The shared wire schemas leave them optional so incomplete 1.0 ops retain their release diagnostic.

The later ops `sweep`, `sweepLayers` and `polyline3` require only `op` until M3.

### Closed sets

A port's `domain`, `flow` and `system` and a `repeat`'s `keyKind` each take a value of a closed set, an
`enum` of `common-1.schema.json` (`portDomain`, `portFlow`, `portSystem`, `keyKind`), in a definition and in
the derived record's `ports` ([Closed sets of a port](../docs/spec-sketch.md#closed-sets-of-a-port), Annex C
item 42). A port's `voltageType` has such a set too, `portVoltageType` (item 70). It is an expression, so
in a definition the loader tests a literal and the evaluator a computed value, and the record schema
takes the set. An input's `part` has the set `inputPart` (item 166). The record schema also takes no `size` or `height` of zero or below (item 143); in a definition
the loader and the evaluator test them.

### Unknown members

Every member list is closed ([Release](../docs/spec-sketch.md#definition-documents)): an unknown
member is a load error in every part, and so is one listed for another part. The exceptions,
each tied to an Annex C item whose schema is not yet written, accept in their place any JSON
value but an AST node: `group` and `order` in `ui` (item 24: `ui` holds `enabled`, `visible`,
`group` and `order` and no other member, but the schema does not list the last two yet), the entries of
`migrations` (item 18: `rename`, `renameRow` and `removeRow` with `mapTo`, schema in M5),
the values of a flex case's `context`, which the loader tests ([Binding](context.md#binding)), and the `default` of a `path`,
`layerSet` or `profileSet` input (item 37). `expect.ports` is any object,
since it takes the form of the derived record's `ports` ([Derived record](hashes-records.md#derived-record)).
`expect.derived` and `expect.properties` map an id or a property key to a literal of a scalar type
(item 55): a quantity, an integer, a boolean, a string or an enum member. A bare number that is no
safe integer and an AST node are none, a load error at that value; a malformed `{q, u}` is one at the member at fault. The schemas do not know the value's type, so a bare
integer for a quantity passes them and fails the case.

Map keys are free, except ids, `switch` case keys and the keys of a `use` op's `values`. Every id
(inputs, ops, enum members, derived values, tables, enums, checks, ports, envelopes, anchors,
datums, contexts and table rows), and those keys, follow the id grammar `[A-Za-z][A-Za-z0-9_]*`
other than `true` and `false`, which keeps the elbow's `DN` and the basin's `B600` valid, and a
`repeat` index may not equal an enclosing repeat's (Annex C item 46). The schemas check this
pattern on the ids they constrain; a loader checks every id.

### Identifiers and literals

| Item | Rule |
|---|---|
| `id`, `for`, `catalog` | `<dns-name>/<path>`: DNS labels `[a-z0-9-]` joined by `.`, then one or more `/` path segments `[a-z0-9][a-z0-9-]*` |
| `version` | Semantic Versioning 2.0.0 |
| Pin (`definition`, `package`) | `<id>@<version>` |
| Digest | `sha256-` and 64 lowercase hex digits |
| URI members | absolute `https`, no user information |
| `language` | `ifcx-param/1.0` to `ifcx-param/1.3` |
| Quantity | `{q, u}`; `q` an exact decimal, `u` a named or compound [unit](types-numerics.md#units), or `1` for a dimensionless value; in an input's `default`, `range`, `step`, `allowed` and `steps`, a [unit its type lists](types-numerics.md#units-of-an-inputs-literals); a `step` positive |
| Integer | within ±(2^53 − 1); an integer `step` positive |
| Localised text | an object keyed by BCP 47 language tags, each value a string; `label`, `description`, `message` and `disclaimer` are localised texts everywhere (item 74, decided) |
| `displayUnit` | a named or compound unit, or `1`; of the [value's dimension](types-numerics.md#the-unit-a-value-is-shown-in) |
| `ifcProperty` | exactly `{set, name}`; `set` begins with `Pset_` and goes on, `name` is not empty and does not begin with `=` (Annex C item 177) |

The unit pattern, the units of each declared type and the base units of a dimension follow
[Types and numerics](types-numerics.md#units); `tools/check.mjs` checks them against the example
tools' unit table.

## Member kinds

Moved from the sketch. Each member of a document part is an expression position, structural (a
JSON literal; expression text or an AST node there, at any depth, is a load error) or literal-only
(typed literals; an AST node there is a load error, and a string beginning with `=` is a string). A
member that holds ops or representation entries holds each as its own row says, so the
expressions inside a structural `ops`, `body`, `profile` or `cases` follow the Op row. A group
(`inputs`, `derived`, `checks`, `tables`, `enums`, `context`, `datums`, each map in `interface`, a
table's `rows`) maps ids to parts, each as its row says. Map keys (input, derived, check, port,
case, row and property ids) are names, never expressions. In canonical form an object is allowed
in an expression position only where a row below gives its members (a frame, its `rotate`, a
mirror plane, an optional port member, a property); any other object there is a load error. Member lists are closed
([Release](../docs/spec-sketch.md#definition-documents)). Every part a row below gives members
for, other than a `use` op's `values`, `properties` and its values, a frame and a mirror plane,
may also carry `label` and `description`, both literal-only; the rows do not repeat them. A
definition's members, `interface`'s included, are those of the layer table in
[Definition documents](../docs/spec-sketch.md#definition-documents).

| Part | Release | Expressions | Structural | Literal-only |
|---|---|---|---|---|
| Input | 1.0 | `ui.enabled`, `ui.visible` | `type`, `optional`, `scope`, `schedulable`, `uri`, `portCode`, `part`, `displayUnit`, `ifcProperty` | `default`, `range`, `step`, `allowed`, `steps`, other `ui` members |
| Derived value | 1.0 | `expr` | `type` | |
| Check | 1.0 | `expr` | `severity` | `message` |
| Table, package | 1.0 | | `catalog`, `package`, `digest`, `mustMatchRow`, `keys`, `columns` | row cells, in `rows`, a map of row id to cells |
| Representation entry | 1.0 | `when` | `identifier` ([Representations](../docs/spec-sketch.md#representations)), `targetView`, `ops` (a list of ops) | |
| Op ([Ops](../docs/spec-sketch.md#ops)) | 1.0 | every other member, including `when`, `at`, `material` | `id`, `op`, `of`, `ref`, `slot`, `shared`, `emit`, `index`, `keyKind`, `part`, `kind`, `class`, `style`, `closed`; op-valued `body` (one op or a list), `profile` (one op), `cases`, `ops`, each op as this row | `max` |
| `use` op `values` (an id map) | 1.0 | each value | the keys | |
| `element` op `representations` | 1.1 | a list of representation entries, each as its row | | |
| Frame (op `at`, port `frame`, datum `frame` (1.3)), or an expression (1.2; a load error before, Annex C item 149) | 1.0 | `origin`, `axis`, `refDirection`, each a `list`; `rotate` (1.3), an object of expressions `axis`, `angle`, or an expression | | |
| `mirror` op `plane`: an object with exactly one of `x`, `y`, `z`, each a length. An expression in its place is a load error, as no builtin gives a plane | 1.1 | that member | | |
| Port | 1.0 | `frame`, `size`, `height`, `nominalSize`, `code`, `connectionTypes`, `voltage`, `voltageType`, `phases`, `crossSection`, `when`; the `expr` and `when` of an optional one of them written `{expr, when}` | `domain`, `flow`, `system` | |
| Envelope ([Envelopes](../docs/spec-sketch.md#envelopes)) | 1.0 | `x`, `y`, `z`, `depth`, `when`, `at` | `kind`, `op`, `id`, `profile` (one `circle` op, as the Op row) | |
| Anchor | 1.0 | `point` | | |
| `properties`, `ifc.type`, `ifc.occurrence`, `element` op `ifc` (1.1) | 1.0 | each value, or a property's `expr` and `when` | the keys, a property's `displayUnit` and `ifcProperty` | |
| Document | 1.0 | | identity members other than the literal-only ones; a package's `for` | `flex`, `migrations`, `disclaimer`, `manufacturer`, `classification`, a package's `accessories` |
| Enum member | 1.0 | | | `id`, `code` |
| Flex case ([Flex cases](../docs/spec-sketch.md#flex-cases)) | 1.0 | | | `values`, `expect`, `context`, which binds `handedness`, or a declared context (1.1) |
| Context declaration ([Context](context.md#declaration)) | 1.1 | | every member: `from` (`parent`), `kind` (`viewCut`; `level` (1.2), `joins` (1.2)), `class`, `required`, `provides` (the members inside it, `type`, `from`, `output` and `attribute`, have this row's release), `max` (1.2) | |
| Datum ([Datums](datums.md)) | 1.1 | `at`, `by`; `frame` (1.3) | `plane`, `offset`, `midpoint`, `mirror`, `about`; `in` (1.3) | |
| Interface output | 1.1 | `expr` | `type` | |
| Void, an op in `interface.voids` ([Voids](cuts.md#voids)) | 1.1 | as its op, without `material` | as its op, without `part` | |
| 2D op (`line`, `arc`, `polyline`) | 1.1 | as the Op row | as the Op row | |

The schemas carry this table: an expression position is `$defs/expr`, a structural string is
`structuralString` (a string that does not begin with `=`), and a literal-only member takes the
typed literals of its position.

## Expression positions

**Source form** (`sourceExpr`): a string (expression text when it begins with `=`, otherwise a
string literal), a JSON number, a boolean, a quantity, an enum member literal, a list of these,
or an AST node. A source document may hold an AST node in an expression position, as the
example lowering does (item 73).

**Canonical form** (`astNode`): an object whose only members are `op` and `args`.

* `op` is an operator symbol (other than `=>` and `.`), `lit`, `ref`, `list`, `neg`, `lambda`, `get` or a name in the
  [builtin catalogue](builtins.md#catalogue), of any release.
* `lit` holds one integer, boolean, string or enum member literal, or a number and a dimension:
  an object of base-unit exponents, none zero. A non-integer number without a dimension is not a
  `lit`.
* `ref` holds one or more names `[A-Za-z_][A-Za-z0-9_]*` other than `true` and `false`: a name, then the fields of a field path.
* `lambda` (1.2) holds a name and a node; `get` (1.2) a node and a field name, a name as above.
* `neg` and `!` take one argument; the binary operators take two. Every other node's arguments
  are nodes.

A frame, its `rotate` and a mirror plane are objects of the members their row lists, in both
forms; an expression in their place is a node (canonical) or a source expression. Enum members
are strings or objects in source form and objects in canonical form.

## Core schema

[core-1.ifcx](schemas/core-1.ifcx) is the core schema, version 1: an IFCX alpha file whose
`schemas` hold one descriptor for each fixed key of the
[key table](../docs/spec-sketch.md#ifcx-carrier) (`ref`, `row`, `catalog`, `classification`,
`ifc`, `derived`, `baked`, `bakeProfile`, `definition`, `mesh`, `stale`), with no imports and no
data. A file that uses a fixed key MUST inline that key's descriptor from a published version of the
core schema; one that differs from all of them is a validation error ([Schema versions](#schema-versions)).

Two descriptors are equal when they are the same JSON value: the same members with equal values
and arrays in the same order, so member order and whitespace do not matter. Equal RFC 8785
serialisations are a test of it. The same equality decides whether an inline generated schema
differs from the regenerated one. This settles Annex C item 36.

The descriptors check types only. `derived` is one Object descriptor for every role that requires
only `sourceHash`, `outputDigest` and `evaluator`; which members a role requires is the
[role table](hashes-records.md#derived-record), checked by ifcx-param validation, not by the
descriptor. It has two optional strings that came after 0.4.0: `portsDigest` ([Port
digest](hashes-records.md#port-digest)) and `bakeProfileDigest`, which every record of an instance holds ([Bake
profile digest](hashes-records.md#bake-profile-digest)). Integers, array bounds, enum membership and references are extension checks
([ADR 0001](../docs/adr/0001-ifcx-extension-namespace.md)).

## Generated schema

For each input of a pinned definition the generated schema holds one descriptor: under
`ifcxparam::slot::<definitionKey>::<inputId>` for a slot input, under
`ifcxparam::value::<definitionKey>::<inputId>` for every other input. The descriptor depends only
on the input's type, as [generated-1.json](schemas/generated-1.json) lists:

| Input type | Descriptor `value` |
|---|---|
| `length`, `angle`, `area`, `volume`, `mass`, `power`, `temperatureDifference`, `pressure`, `time`, `current` | `{"dataType": "Real", "quantityKind": <kind>}`, kinds `Length`, `Plane angle`, `Area`, `Volume`, `Mass`, `Power`, `Thermodynamic temperature`, `Pressure`, `Time`, `Electric current` |
| `dimensionless`, `volumetricFlow`, `voltage` | `{"dataType": "Real"}`: IFCX's `QuantityKind` has no kind for them |
| `integer`, `boolean`, `string` | `{"dataType": "Integer"}`, `{"dataType": "Boolean"}`, `{"dataType": "String"}` |
| `{"enum": <name>}` | `{"dataType": "String"}` |
| `material` | `{"dataType": "Object", "objectRestrictions": {"values": {"ref": {"dataType": "String"}}}}` |
| slot | `{"dataType": "Object", "objectRestrictions": {"values": {"definition": {"dataType": "String"}, "digest": {"dataType": "String"}, "values": {"dataType": "Object", "optional": true}}}}` |

**The definition gives the type.** An input's type comes from the pinned definition, never from the
descriptor: the composed `ifcxparam::ref` names the definition, the key names the input, and the input
states its `type`. `dimensionless`, `volumetricFlow` and `voltage` have one descriptor in version 1, so
it could not tell them apart. The descriptor serves readers that do not know ifcx-param. Where it has
no `quantityKind`, such a reader shows the number without a unit and does not guess one. A reader that
knows ifcx-param does not trust the descriptor of an unresolved definition at all
([IFCX carrier](../docs/spec-sketch.md#ifcx-carrier)) (Annex C item 135).

Since an input's type is fixed for its id and enum membership is checked against the pinned
definition, every version of a definition gives the same descriptor for a key, in one version of the
projection. Changing an input's type needs a new id and a `rename` migration. `path`, `layerSet` and `profileSet` (1.2)
have no stored form yet, so no descriptor ([Values, types and
units](../docs/spec-sketch.md#values-types-and-units)); nor has a `bind` key (1.1, item 76,
specified in M2).

## Schema versions

Decided 2026-12-22 (maintainer, Annex C item 135). IFCX may add what a descriptor could not say when it was
published, such as a quantity kind for volume flow or voltage, and a file written before that stays valid.

1. **A published version is never edited.** A change to the core schema or to the generated-schema
   projection is a new file with the next number, such as `generated-2.json`, beside the ones before
   it. Version 1 of each is published with the release of v1.0 and may change until then.
2. **Any published version is valid.** A reader compares each inline descriptor of an `ifcxparam::` key
   with that key's descriptor in every published version it knows. One that equals any of them is valid;
   one that equals none is a validation error of the file, `schemaDiffers`, whose `attribute` is the
   key, unless rule 3 applies. A file stores no version number, since the descriptor identifies itself.
   Each key is compared by itself, so one file, or several layers merged, may mix versions.
3. **An added quantity kind is a warning.** For an input whose type `generated-1.json` lists in
   `mayGainQuantityKind` (`volumetricFlow` and `voltage`), a descriptor that is version 1 with one
   member `quantityKind` added to its `value` is valid and gets a lint warning. The kind MUST be a
   string that is not empty and that `generated-1.json` gives no type: `Length` on a `voltage` input is
   a validation error. The reader checks no more of the kind and reads nothing from it. This lets a v1.0
   reader open a file written once IFCX has these kinds. It covers no other type: `dimensionless` with a
   quantity kind, or `length` with another one, is a validation error.

Rule 3 does not extend to the core schema: an unknown member of a derived record can carry meaning, so a
reader refuses a core descriptor of a version it does not know. An `ifcxparam::` key that is no value,
slot or `bind` key and that no version it knows holds is `schemaDiffers` too. A type or key that a later
version adds is compared with the versions that have it. The type comes from the definition, so a reader
compares no value or slot key of a definition it has not resolved. A value or slot key in `schemas` that
names no input of its family in a resolved definition is harmless and no error; a tool may give a lint
warning. The same holds for a `bind` key (1.1), which has no descriptor yet.

A writer inlines the newest version it knows. In a file meant for v1.0 readers it inlines version 1 of
both schemas, or for an input a later descriptor that rule 3 accepts, since a v1.0 reader refuses any
other.

## What the schemas do not check

These rules stay with the loader or validator, and their consequences are those the sketch
states: duplicate member names and NFC; the release rule; name resolution (an enum literal
naming a declared enum and member, a `ref` naming a declared name, a `slot` naming a slot input,
`of` naming op ids, `keys` naming columns, an `input` column or accessory naming an input); the
shared namespace and unique op ids; a column's `accessory` naming one of the package, and the one
`article` column of each accessory; typechecking and builtin arity; range order, the step test and
`default` within its constraint, duplicates in `allowed` and overlapping `steps`; the `deg` mixing
rule; the union-only containment of supplied meshes; the `ifc` allowlist (item 7) and the
value kind and bound of each `ifc` value; cell values
against their column types, an `input` column's against its input's type,
[units](types-numerics.md#units-of-an-inputs-literals) and value test (the localised-text key pattern also admits objects such as
`{"uri": ...}` in a numeric column); a `successor` naming an existing row; a `displayUnit` standing on a quantity
and [having its dimension](types-numerics.md#the-unit-a-value-is-shown-in); single-valued column roles and `property` targets used twice, and a target that is a property of the definition; unique key tuples
within a table; a `key` on a `repeat` that holds a `use` or `element`; whether a record's `portsDigest` is
the digest of its `ports` ([Port digest](hashes-records.md#port-digest)); and every resource limit,
[`limitName`](limits.md#names) included, which a loader counts after NFC.

## Checking

`spec/tools/check.mjs` validates the examples against these files; [spec/README.md](README.md#checks)
says what it checks and how to run it. CI runs it in the "Docs and examples" job.
