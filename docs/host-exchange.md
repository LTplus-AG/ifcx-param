# Host exchange contract (draft)

Status: draft 0, December 2026. It is not part of v1.0. The final contract is planned for M5
([ADR 0014](adr/0014-importers.md)). No loader and no host adapter reads the draft yet.

Every message has `format`, `"ifcx-param-host-exchange/0"` for this draft. A change to which messages
are valid takes a new number. A reader refuses any value it does not know.

A *host* is an authoring tool such as Revit, Archicad or BricsCAD. An *adapter* is a program that
runs with the host, reads its objects through the host's own interface, and writes or reads the
messages below. Adapters are outside this repository. No proprietary file is parsed or written.

The schema is [host-exchange-0.schema.json](../spec/schemas/host-exchange-0.schema.json). It uses the
[definition and package schemas](../spec/wire-schemas.md) by reference and adds no second form of
either.

## From the host

`{format, definition, package, meshes, types, losses}`, all required.
Example: [from-host.json](examples/host-exchange/from-host.json), an invented plenum box.

| Member | Holds |
|---|---|
| `definition` | A definition in source form: inputs, formulas as [expression text](../spec/grammar-and-lowering.md), inline tables, ports. It may have no `representations`. It pins no other document: no table with `package`, no `use` with `ref`, no slot `default`. |
| `package` | A catalog package for that definition, one row per host type. The host's name for the type goes in a `text` column, since a row id is an [id](../spec/wire-schemas.md#unknown-members). |
| `meshes` | Mesh digest to [supplied mesh](spec-sketch.md#supplied-meshes): points in metres, three indices per triangle. The points of a mesh in `types` are in the object frame; those of a mesh a `mesh` op names are in the op's local frame, which `at` and the ops around it place. |
| `types` | Row id to the digest of the mesh the host showed for that type, with every instance-scoped input at its `default`. Two types may share a mesh. |
| `losses` | What the host holds and the message does not, as a list of `{subject, path?, message}`. An empty list states that nothing was lost. |

`subject` is one of the values in [Losses](#losses). `path` is a JSON Pointer into the message, such as
`#/definition/inputs/width`, when the loss is about a part that is there. `message` is text for a
person and may quote a host formula. A reader never parses it.

What the host does not say in this form, the adapter supplies:

* **Ids.** Input ids and row ids are the adapter's own mapping of the host's names. The host's name for
  a parameter goes in the input's `label`.
* **Language.** A name the host does not tag takes the language the adapter was told, else `und`.
* **`class`.** It comes from the adapter's mapping of the host's category. Without one, the adapter asks
  its user.
* **`id`, `version`, `licence`, `outputGrant`.** The notes describe nothing in a host object that
  gives the definition's `id` and SemVer `version`, or the package's `licence` and `outputGrant`. The
  adapter asks its user.

## To the host

`{format, definition, documents, meshes?, values}`, all required but `meshes`.
Example: [to-host.json](examples/host-exchange/to-host.json), an invented floor box with a pinned
lookup package and one supplied mesh.

| Member | Holds |
|---|---|
| `definition` | A definition in canonical form, so every formula is an [AST](../spec/wire-schemas.md#expression-positions). |
| `documents` | Document digest to canonical document: every definition and package that is pinned in the message. It may also hold catalog packages for the definition, and no other document. |
| `meshes` | As in the message from the host. Left out when the message names no supplied mesh. |
| `values` | Input id to value, for one product. An input left out takes its default, or is unset without one. |

Values have the form a node [stores](spec-sketch.md#stored-values): a quantity is a number in SI
(metres, radians), an enum member its id. A material is `{uri}`, because a message has no material
nodes. A slot value is `{definition, digest, values?}`, and its `values` take the same forms.

The adapter evaluates the definition with an ifcx-param evaluator, or rebuilds it from the AST with the
host's own means.

## Reading a message

A message is untrusted input. A receiver checks these itself, whether it uses an ifcx-param evaluator
or not. Before it parses the message, or does anything recursive with it:

* **Size.** The message's bytes are within the limit below.
* **Nesting.** The message nests at most 602 deep. A receiver counts this without recursion.
* **Duplicate names.** No object in the message has two members of one name, `values`, `types`,
  `meshes` and `documents` included. Parsers differ in which copy they keep.

After parsing and before the schema:

* **Parts.** The definition, the package, each document, each mesh, the number of meshes and of losses,
  and each loss message are within the limits below. The definition, the package, each document and
  each mesh nest at most 600 deep ([`limitJsonDepth`](../spec/limits.md#the-table)). A schema validator
  can collect an error for every value of a large part.

After the schema and the rules under [What the schema does not check](#what-the-schema-does-not-check):

* **Package against definition.** Each `input` column names an input, each of its cells is a literal of
  that input's type and within its `range`, `step`, `allowed` or `steps`, and a table's `catalog` is
  the package's [family](spec-sketch.md#tables-and-data-packages).
* **Values against inputs.** Each value has the [stored form](../spec/value-resolution.md#stored-values)
  of its input's type, an enum value is a member, and a number passes the
  [range, step and allowed test](../spec/value-resolution.md#range-step-and-allowed). A slot value's
  `values` are tested against the inputs of the definition it names.
* **Text.** Every string is [data](spec-sketch.md#trust-and-strings). Loss messages, labels and names can
  hold markup, control characters and bidirectional marks, so they are escaped before they are shown.

In both directions:

* Formula text is parsed only by the ifcx-param parser, under the [resource
  limits](../spec/limits.md). Text outside the expression language is refused.
* An adapter never pastes formula text, strings or ids from a message into a host expression or
  script. It builds the host's formula from the AST.

### Provisional limits

These hold for draft 0 only. The [resource limits](../spec/limits.md) for documents apply as well.

| Limit | Number |
|---|---|
| The message, in UTF-8 bytes | 67,108,864 (64 MiB) |
| Each document and each mesh, in RFC 8785 bytes | 4,194,304 (4 MiB), as [`limitEmbedded`](../spec/limits.md#the-table) |
| `meshes` | 10,000 members |
| `losses` | 10,000 entries |
| A loss `message` | 4,096 characters |

The number of documents and types is bounded by the message's bytes. A product range that passes 64 MiB
is sent as several messages, each with one package of the family.

### What the schema does not check

The [rules for definitions and packages](../spec/wire-schemas.md#what-the-schemas-do-not-check) apply
as everywhere. In addition:

* The package's `for` is the definition's `id`.
* Every key of `meshes` and `documents` is the [digest](../spec/hashes-records.md#document-digests)
  of its value's RFC 8785 bytes.
* Every mesh index names a point, and the index count is a multiple of 3.
* `types` has one entry for each row of the package and no other.
* `meshes` holds every supplied mesh the message names. A name is any string value with the form of a
  mesh digest, outside `losses` and other than the digest of a pin: a literal in a `mesh` op's
  expression, an entry of `types`, or an input default, table cell or value that chooses the mesh. A
  source definition is [lowered](../spec/grammar-and-lowering.md#lowering) first, so that a digest in
  formula text is found, in a branch that is not taken too.
* A message from the host holds no pin, since it has no `documents` to resolve one.
* A loss `path` leads to a part of the message.
* Every pin in a message to the host is in `documents`, with that id and version. A pinned
  package's `for` is the id of the definition that pins it.
* Every member of `documents` is pinned in the message, or is a package whose `for` is the
  definition's `id`.
* Every key of `values` is an input of the definition.

`spec/tools/check.mjs` checks these, the limits, the nesting and the duplicate names on the two
examples and on mutation cases. It lowers a source definition, but does not apply the load rules to a
canonical definition, a document or a package. It does not check values, or a package against the
definition's inputs or its `catalog`.

## Losses

| `subject` | Used for |
|---|---|
| `constraint` | geometric constraints, reference planes, locks, values read back from geometry |
| `hosting` | how the object attaches to or cuts another |
| `identity` | the host's own ids and versions of parts and parameters |
| `logic` | a formula, script or rule with no expression text |
| `material` | materials a mesh does not separate, or that have no dictionary URI |
| `nesting` | nested parts, and slots that swap them |
| `parameter` | a parameter whose kind or constraint no input has |
| `port` | connector data no port member holds |
| `representation` | 2D symbols, detail levels, view-dependent output |
| `type` | types or parameter sets that are not sent, such as a type the host cannot regenerate, whose row and article data are then left out |

These losses are the same for every host. The message has one mesh per type and a [supplied
mesh](spec-sketch.md#supplied-meshes) takes one material, so parts with different materials are
joined (`material`). A material is named by an https dictionary URI, so one without a URI cannot
be sent (`material`). The message has no place for nested definitions, so a nested part is only in the
parent's mesh (`nesting`). A plan symbol has no member (`representation`).

## Checked against the host notes

This compares the messages with the research notes on [Revit](research/01-revit-families.md),
[GDL](research/02-gdl-pythonparts.md) and [BricsCAD](research/03-bricscad-autocad.md). It is a
desk check. No adapter was written and no host was run. Claims those notes mark unverified are
marked here too.

### Revit

Fits: type and instance parameters become inputs with `scope`, formulas become `derived`, types and
type catalog rows become package rows. An embedded lookup table (`size_lookup`, unverified) becomes
an inline table. The adapter writes the unit of every constant, because Revit guesses it.

A connector becomes a port only when the adapter can write its `frame`. Positions live in the
constraints between planes and dimensions (1.4), so a connector that moves from type to type has
no formula to send. The adapter measures it in each type and sends the coordinates as extra length
inputs with a value in each row, or in an inline table. The rule that moves it is lost
(`constraint`), and between types the port does not follow. A connector it cannot measure is
left out (`port`).

| Not carried | Note | `subject` |
|---|---|---|
| Reference planes, labelled dimensions, locks | 1.4 | `constraint` |
| `exp`, `ln` and `log` in a formula | 1.5 | `logic` |
| `^` with an exponent that is not an integer literal from 0 to 16, all that [`pow`](../spec/builtins.md#catalogue) takes | 1.5 | `logic` |
| Shared parameter GUIDs; an input's `uri` must be an https URI | 1.6 | `identity` |
| Nested families and Family Type parameters | 1.7 | `nesting` |
| Detail levels, subcategories, symbolic lines, visibility by view | 1.8 | `representation` |
| Hosting set by the template, voids that cut the host | 1.9 | `hosting` |
| Flow configuration and links between connectors; a connector whose position cannot be measured | 1.10 | `port` |
| The rule that moves a connector from type to type | 1.4, 1.10 | `constraint` |
| Type catalog rows that are not loaded, since they have no mesh | 1.3 | `type` |

### Archicad (GDL)

Fits: Length, Angle, Real, Integer, Boolean and String parameters (list unverified) become inputs, a
Real a `dimensionless` one; a closed `RANGE` on a length, angle, real or integer becomes `range` and
`step`; `VALUES{2}` becomes an enum with `code` and `label`; a Material parameter becomes a
`material` input when the adapter has a dictionary URI for it. The note describes no table of types
for a library part, so the adapter chooses which parameter sets to send as rows. It describes no
connectors either.

| Not carried | Note | `subject` |
|---|---|---|
| Scripts, including migration scripts; only a plain calculation the adapter can restate becomes `derived` | 1.1, 1.2, 2 | `logic` |
| Rules that depend on the parameter edited last (`GLOB_MODPAR_NAME`) | 1.3 | `logic` |
| Pen, Fill, Line type and Profile parameters, and arrays (list unverified) | 1.3 | `parameter` |
| Material parameters without a dictionary URI (list unverified) | 1.3 | `material` |
| Open range bounds, and `CUSTOM` entry beside a list | 1.3 | `parameter` |
| Hotspots | 1.4 | `parameter` |
| 2D script and stored symbol; output that changes with view, scale or story | 1.6, 1.8 | `representation` |
| Macro calls | 1.7 | `nesting` |
| Main ID and Revision ID | 1.7 | `identity` |
| Parameter sets the adapter leaves out | none | `type` |

### BricsCAD

Fits: exposed parameters become inputs, expressions over parameters become `derived`, design table
configurations become package rows. The note describes no connectors.

| Not carried | Note | `subject` |
|---|---|---|
| 2D and 3D constraints | 2.2 | `constraint` |
| Geometry-driven parameters | 2.1 | `constraint` |
| Logarithms in an expression | 2.1 | `logic` |
| `^` with an exponent that is not an integer literal from 0 to 16 | 2.1 | `logic` |
| `%`, which the note lists and does not define | 2.1 | `logic` |
| Local parameters of arrays | 2.1, 2.5 | `parameter` |
| Nested blocks with linked parameters | 2.5 | `nesting` |
| Visibility states and flip parameters | 2.5 | `representation` |
| Reference curves that align a block to a wall, subtractor solids for openings | 2.5, 2.6 | `hosting` |

### What a host may not take

The message to the host has no `losses`; the adapter reports these to its user.

* Revit formulas have no string operations and no `<=` or `>=`, and an array has at least two members
  (1.5, 3.3).
* GDL has no declared dependency graph (1.3), so an adapter would write the evaluation order into
  a script.
* BricsCAD's note lists arithmetic, trigonometry, roots, rounding, min and max, logarithms and
  constants, and no conditional or lookup (2.1). An adapter may have to send evaluated values.

## Limits of the draft

* The page has no rule yet for a mesh that nothing in the message names, for triangles without area, or
  for a mesh in millimetres sent as metres; all three are open until M5.
* How closely a type's mesh must agree with the definition's own geometry, when it has some, is open
  until M5.
* A mesh digest that a formula puts together, as with `concat`, is not found by the rule for `meshes`
  above. A reader finds it missing only when it evaluates.
