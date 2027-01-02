# Example tools

Scripts that generate and check the [examples](../README.md). They implement the
[spec sketch](../../spec-sketch.md) only as far as the examples need: a provisional lowering,
the example evaluator (a small scalar one using JavaScript's `Math`, whose trigonometry is not
pinned; the pinned one is `spec/tools/trig.mjs`), and an illustrative mesh bake. They are not a conforming evaluator; the reference evaluator is
[`rust/param`](../../../rust/param/README.md). Licence: MPL-2.0, like the repository's code.

They live under `docs/` so the examples folder can be copied and run on its own. CI runs
`verify.mjs` on each IFCX file, `selftest.mjs`, `check-lowering.mjs`, `check-numerics.mjs`, `check-settable.mjs` and `check-export.mjs`,
and `check-reference.mjs`, `check-products.mjs`, `check-lowering.mjs` and `check-settable.mjs` on [reference/](../../../reference/README.md)
(`.github/workflows/ci.yml`, `Docs and examples` job).

| File | Purpose |
|---|---|
| `canon.mjs` | RFC 8785 canonical JSON, SHA-256, UUIDv5, `definitionKey`, IFC GlobalId. |
| `units.mjs` | Named units and compound units, value-type table (dimension, IFCX dataType and quantity kind), exact decimal and quantity conversion. |
| `types.mjs` | The static type of a lowered expression, and the load rules of `ifc` attributes: settable on the class, a literal enumeration value a member, the value of its attribute's kind, a literal within its IFC bound. |
| `settable-attributes.json` | A copy of the [settable-attribute list](../../../spec/settable-attributes.json) for `types.mjs`; `check-settable.mjs` keeps it equal. |
| `lower.mjs` | Tokenizer and parser, lowering by position, the load rules below. |
| `booleans.mjs` | The load rules on `of`, including [`limitDrawn`](../../../spec/limits.md#counting-placed-ops) for placements, and the ids of the ops consumed. `lower.mjs` has no nested definitions, so it does not look into a `use`. |
| `datums.mjs` | The load rules of `datums`: one form, names, parallel axes and the slot of another axis; and the offset of each. |
| `frames.mjs` | The `frameAxis` tests of a frame: a direction has a length, and two are at right angles within the bound. `spec/tools/geometry.mjs` takes them from here. |
| `ports.mjs` | The closed sets of a port's `domain`, `flow`, `system` and `voltageType`, of `keyKind` and of an input's `part`, a copy that `spec/tools/check.mjs` keeps equal to the wire schema's, and `portPhases`, `portSize` and `portVoltageType`; the rule that a required `size` has no `when`; the preimage of a record's `portsDigest` and the check of its ports that needs no definition. |
| `ifc-property.mjs` | The load rules of `ifcProperty`: its shape, and that no two values of one node name the same standard property. |
| `display-unit.mjs` | The load rule of `displayUnit`: it stands on a quantity and has its dimension. `packages.mjs` applies it to `property` columns. |
| `packages.mjs` | The load rules of tables and data packages that the wire schemas do not state: those of a definition's tables, of a package by itself and of a package against its definition ([Data packages](../../../spec/evaluation.md#data-packages)). Its pattern for the key of a `property` column is a copy that `spec/tools/check.mjs` keeps equal to the wire schema's. |
| `records.mjs` | Evaluation projections, hash preimages, baked nodes, the ifcx-param key table. |
| `evaluate.mjs` | The example evaluator: scalars, context, datums and the v1.0 builtins, flex cases, ports, `ifc` attributes. Its evaluation errors carry their code from the [registry](../../../spec/error-codes.md); its flex runner still reports an error reaching a port, a property or an `ifc.occurrence` attribute as `evaluation`. `/` evaluates its left operand before its divisor, as AST order requires ([Evaluation order](../../../spec/evaluation.md#evaluation-order)), so of a failing dividend and a zero divisor the dividend's error is the one raised. It does not expand a `use`, so it runs the root definition's checks only and does not test the values a `use` binds against the nested input's range and step. It evaluates derived values by recursion, so a chain of several thousand derived values loads but overflows the stack when evaluated. |
| `mesh.mjs` | Illustrative mesh helpers and envelope boxes. The elbow and the basin follow the [mesh rules](../../../spec/ops.md#meshes) ([status](../../../spec/ops.md#status-of-the-meshes)). |
| `lib.mjs` | Re-exports the files above; the scripts import from it. |
| `build.mjs` | Lowers every source definition with the [lowering rules](../../../spec/grammar-and-lowering.md#lowering), writes the canonical packages and handle, bakes meshes, writes both IFCX files. |
| `verify.mjs` | Recomputes every digest, path and hash in one IFCX file from that file alone. Exits 1 on any failure. |
| `check-lowering.mjs` | Checks `lower.mjs` against the [lowering vectors](../../../spec/vectors/lowering.json) and round-trips every expression in the examples, and the AST of every vector that lowers, through a printer and back. Exits 1 on any failure. |
| `check-numerics.mjs` | Checks `lower.mjs`, `types.mjs` and `evaluate.mjs` against the [numeric and builtin vectors](../../../spec/types-numerics.md#vectors), each result's type included; a case marked `typing` must lower and then fail typing. Exits 1 on any failure. |
| `selftest.mjs` | Mutation cases on both IFCX files and direct lowering, example evaluator and verifier cases, each named in the file; each must be caught or correctly ignored. Exits 1 on any disagreement. |
| `check-settable.mjs` | Checks every IFC attribute the examples set (`ifc.type`, `ifc.occurrence`, `element` op `ifc`, `ifcxparam::ifc`) against the [settable-attribute allowlist](../../../spec/settable-attributes.md), with the value kind of each literal. Exits 1 on any failure. |
| `check-reference.mjs` | Checks the [reference definitions](../../../reference/README.md): flex cases, each package by itself and against its definition, GTINs and article numbers, every row evaluated, the extent of its solids against a table in the script, and the draft importer profile against the inputs. Exits 1 on any failure. |
| `make-xchange.mjs` | Writes an ETIM xChange V2.0 file for a reference catalogue, from its draft importer profile read backwards. The file is as invented as the catalogue. |
| `check-products.mjs` | Checks the [expected files](../../../reference/README.md#expected-files) of the reference definitions: the ETIM file, the exports and the IDS byte for byte, the baked file with `verify.mjs`, its embedded definition and rows against the catalogue, and the exports with `check-ifc.mjs`. It bakes nothing. Exits 1 on any failure. |
| `export-ifc.mjs` | The reference exporter: one IFCX file to IFC4 or IFC4X3_ADD2, from its baked data alone, by the [export mapping](../../export-ifc4.md). It evaluates nothing and writes no openings. Prints whatever is in the file and not in the export; exits 1 on an export error. |
| `step.mjs` | The ISO 10303-21 writer it uses: strings, reals, instances. |
| `standard-sets.json`, `standard-sets.py` | The standard property sets that the definitions of this repository name, for both schemas, and the script that builds the file from the tables of [ifc-gherkin-rules](https://github.com/buildingSMART/ifc-gherkin-rules), whose [MIT licence](standard-sets.LICENSE.txt) covers them. Two IFC4 properties of `Pset_ElectricalDeviceCommon` have no type there, so no value fits them. |
| `export-cases.mjs` | Edits of the catalog example for what it does not have itself, such as a mirrored occurrence, accessories or a cable port, with the errors and losses an export must report and some text it must or must not hold. |
| `check-export.mjs` | Checks the exporter: the [expected files](../expected) byte for byte, that a second export is the same, that a time stamp changes the header only, and each of those cases. Exits 1 on any failure. |
| `read-step.mjs` | Reads an ISO 10303-21 file into its header and instances. |
| `export-facts.mjs` | What the export of an IFCX file must hold, by GlobalId: a second reading of the export mapping, apart from the exporter's. |
| `check-ifc.mjs` | Checks an exported IFC file, of this exporter or another, against the IFCX file it comes from ([the script](../../export-acceptance.md#the-ids-and-the-script)). Exits 1 on any problem. |
| `make-ids.mjs` | Writes the IDS of an IFCX file for its exports in both schemas, and prints each occurrence whose type the IDS cannot require. |
| `check-ids.py` | Checks IFC files against an IDS with ifctester at a pinned version. Python, not in CI. |
| `broken-exports.mjs` | Faults to put into an export, which the script and the IDS must find. |
| `check-acceptance.mjs` | Checks these checks: no problem in the export of the examples and of every case, each fault found, every change of one parameter of the [expected files](../expected) found, and the expected IDS byte for byte. Exits 1 on any failure. |
| `deprecated.json` | The classes, values and attributes that each schema deprecates and what an export does with each, the lists of [Deprecated constructs](../../export-ifc4.md#deprecated-constructs). |
| `validate-ifc.py` | Runs buildingSMART's checks on IFC files at the [pinned versions](../../export-acceptance.md#validation-pin): schema and EXPRESS rules, header policy, every rule of `ifc-gherkin-rules`, and no value in an attribute that `deprecated.json` lists. Exits 1 on an error, on a rule that did not run to its end and on an unlisted warning. Two rules stop by a fault of their own ([gaps in the pin](../../export-acceptance.md#validation-pin)). Python, not in CI. |
| `validate-ifc-test.py` | Tests what `validate-ifc.py` does with a rule that stops: only the known fault of GEM113 is replaced by a check of its own. Needs neither the rules nor IfcOpenShell. |
| `check-bsi.mts` | Reference validator, single-file load with schema validation on (`LoadIfcxFile(file, true, true)`), nothing fetched. Exits 1 on any validator error. |
| `check-bsi-federate.mts` | Reference `Federate` of two files in both orders, each loaded with schema validation on. Exits 1 if either order fails. |
| `check-ifclite.mjs` | `parseIfcx` of ifc-lite (an open-source IFC toolkit): entities, `DefinesByType` links, meshes. |

## Usage

Node 22 or later. The scripts work in a standalone copy of `examples/`. Run every command
from `examples/`. External inputs (stock schemas, the build log, the reference validator
checkout) go in a directory outside the repository, here `$EXT`.

```sh
EXT=${EXT:-$HOME/.cache/ifcx-param}
# Stock schemas, fetched once. Expected SHA-256:
#   ifc@v5a.ifcx  7ada4aea92eefd97e1bc0e4f18bc280ec869cfe7a443250da8f0e4b429cf047a
#   prop@v5a.ifcx 5bd444faf1b515b20f441b4293bdcc9874a888618017d3822d94b15a794d96c2
#   usd@v1.ifcx   ec9d50cd00e20c8b7fefd0eca1ca0246d2153c93739f6b4e62721f775e58b3cc
mkdir -p "$EXT/schemas"
curl -fsSL -o "$EXT/schemas/ifc@v5a.ifcx" https://ifcx.dev/@standards.buildingsmart.org/ifc/core/ifc@v5a.ifcx
curl -fsSL -o "$EXT/schemas/prop@v5a.ifcx" https://ifcx.dev/@standards.buildingsmart.org/ifc/core/prop@v5a.ifcx
curl -fsSL -o "$EXT/schemas/usd@v1.ifcx" https://ifcx.dev/@openusd.org/usd@v1.ifcx
shasum -a 256 "$EXT"/schemas/*.ifcx

# Generation: rewrites the canonical documents, the patched pins and both IFCX files in place.
# The stock schemas are copied inline; the files carry no imports.
node tools/build.mjs . "$EXT/schemas" "$EXT/build.log"

# IFC export: any IFCX file; --time-stamp sets the one of the header. The second line rewrites expected/.
node tools/export-ifc.mjs catalog-products.ifcx IFC4 "$EXT/catalog-products.ifc" --time-stamp 2026-12-04T00:00:00Z
node tools/check-export.mjs . --write

# The expected files of reference/, here for the duct valve. First the ETIM file with its row ids.
node tools/make-xchange.mjs ../../reference duct-valve "$EXT/duct-valve.xchange.json" "$EXT/duct-valve.rows.json"
# Then the import and the bake, with ifc-lite. --accept is axes for the charging device and height for the vessel,
# and the vessel needs --package-version 1.0.0.
npx @ifc-lite/cli@0.60.0 param import-etim "$EXT/duct-valve.xchange.json" --definition ../../reference/duct-valve.json \
  --profile ../../reference/profiles/duct-valve.json --package-version 2026.1.0 --licence CC0-1.0 \
  --output-grant ifcx-param-output-1.0 --row-ids "$EXT/duct-valve.rows.json" --accept inlet --out "$EXT/imported"
npx @ifc-lite/cli@0.60.0 param batch ../../reference/duct-valve.json \
  --package "$EXT/imported/duct-valve-catalog.json" --out ../../reference/expected/duct-valve.ifcx
# A new bake differs in the time stamp of the header only, which the exports take over. So write these again too.
node tools/check-products.mjs ../../reference --write

# Offline recomputation and mutation tests.
node tools/verify.mjs catalog-products.ifcx
node tools/verify.mjs casement-in-wall.ifcx
node tools/selftest.mjs .
node tools/check-lowering.mjs ../../spec/vectors/lowering.json .
node tools/check-numerics.mjs ../../spec/vectors/numerics.json ../../spec/vectors/builtins.json

# IFC attributes against the allowlist (needs the repository's spec/ folder).
node tools/check-settable.mjs ../../spec/settable-attributes.json .
```

### Load rules in `lower.mjs`

Lowering rejects, besides the expression rules of [Text grammar and lowering](../../../spec/grammar-and-lowering.md)
(a name that is not declared or bound included; `selftest.mjs` turns that check off, since its fixtures
name undeclared inputs freely): a name of more than 256 characters, with the code `limitName`
([Limits](../../../spec/limits.md#names)), before any other rule but the nesting depth; an id outside the id grammar
(a key of a `use` op's `values` and of a `switch`'s `cases` included), a `version` that is
not Semantic Versioning 2.0.0, a URI member that is not an absolute `https` URI, an unknown member
of an input, port, envelope, check, derived value, anchor, interface output, enum member, inline
table, flex case or classification entry (`label` and `description` are allowed on each but a
classification entry), in a document that declares a `language` a `language` this loader does
not implement, reported first, then an unknown document member, reported by name before any other
error, an AST node in `flex`, `migrations`, package `rows` and
inline table row cells, an enum member, a table's `label` or `description` or a free-text document
member (`label`, `description`, `disclaimer`, `manufacturer`, `classification`), an AST node or
expression text in `form`, `kind`, `id`, `version`, `language`, `class`, `uri`,
`frameConvention`, `licence`, `outputGrant`, `context` (but for a declaration's `label` and
`description`) or a package's `for`, `columns` and `keys`, expression text or an AST node in a
structural member of any part and an AST node in a literal-only one, after the sketch's
[Member kinds](../../spec-sketch.md#member-kinds) table, a `classification` that is not a list of
objects, a `flex` that is not a list, a flex case that is not an object, lacks `values` or `expect`,
or has a `context` that is not an object, a `context`, `inputs` or `tables` that is not a map, an
input or an input's `ui` that is not an object, a `use` op's `values` or a `properties` that is not
a map (keys `q` and `u`, or `enum` and `member`, are ids there), a table that is not an object, a
context declaration that is not an object with exactly one of `from` and `kind`, a declared
context named `handedness`, an unknown input type, a derived value, interface output, or `lookup` or `property` column whose
`type` is not a value type, a `step` of zero or below, a `default`, `range` bound or `step` that is
not a literal of the input's type, a `range` that is not two bounds or whose first bound is greater
than its second, a cell of an `input` column that is not a literal of its input's type and
[units](../../../spec/types-numerics.md#units-of-an-inputs-literals), a `default` outside its range or off its step, a `range` or `step` on an input
that is neither a quantity nor an integer, an angle whose `range` and `step` mix `deg` with another
unit, a schedulable input without `uri`, an enum member id outside the id grammar, a port without
`size` outside `CABLE` or with a `height`, an envelope other than a `block` or, for a `cutOut`, an
`extrude` of a `circle`, a field read from a datum, a table, an
enum, a derived value, `handedness`, a `repeat` index in its repeat's `key` and `body`, or an input
of any type but `layerSet` and `profileSet` (pending; a lambda variable is pending and shadows these
names), a `lookup` on a catalog or undeclared table, a `pow` exponent above 16, a
document nested deeper than 600, and an `ifc` attribute that is not in the
[settable-attribute list](../../../spec/settable-attributes.md) for its class, whose literal is no
member of its IFC enumeration, whose value is not of its value kind, or whose literal is outside its
IFC bound. An `ifc` expression whose typing is pending is not checked further. It also rejects an input or op id outside the id grammar, a duplicate op id, a name declared
twice in the shared namespace or one named `handedness`, `true` or `false`, a `repeat` index equal
to a shared name or `handedness`, an input without a default that is not optional, a `use` or
`element` without `id`, a `use` without exactly one of `ref` and `slot`, a keyless `repeat` whose
body holds a `use` or `element`, a `material` that is not a bare reference to a material input, a `part` without a `material`, a `targetView` that gives a baked child name with a `/` or the name of a part of another entry, a cycle among derived values and datums or among op `of` references, an
`ifc.type` that reads an instance-scoped input or a context, directly or through derived values and datums, a
lambda anywhere but as a direct argument of `map` or as a lambda's body (pending), a parenthesised lambda
variable (which shadows an enum name in its body), an object key that is not NFC, an expression deeper than 256 nodes
(`limitAstDepth`), an AST node with an argument that is itself no node, where the op takes one,
a unit of more than 64 names (`limitUnitNames`), a dimension key that is no base unit or whose exponent
is no non-zero integer, or is past 2^31 - 1 (`limitExponent`), expression text or a
literal in an expression position of a document whose `form` is `canonical`, and, on an inline
table or a package, two rows with one key tuple (rows with a `null` key cell take no part), a
`lookup` of a column that is not a `lookup` column, a key list whose length differs from `keys`,
and `nearest` or `range` without one numeric key column, or a key column that is not a `lookup`
column. There it also rejects, as `packages.mjs` finds them, more rows or cells than `limitTable`, a
row id outside the id grammar, a cell of no column, a second column of one metadata role or of one
property, a `property` column whose key the writer sets itself or the definition declares, and an `article`, `gtin`, `gln`, `text`, `status`, `validFrom`, `validTo` or `successor`
cell of another form; a `successor` without a `#` names a row of the same table. It
also rejects a `form` other than `source` and `canonical`, a `kind` other than `definition` and `package`, a package in source form or without `for`, a `null` `licence` or
`outputGrant`, a `repeat` index that is not a name (`true` and `false` included), a `lit` holding
`null` or `{q, u}`. Lowering writes every enum member as an object and rejects one without an `id`. It rejects a
frame with a member other than `origin`, `axis`, `refDirection` and `rotate`, a `rotate` with a
member other than `axis` and `angle`, and a mirror plane that is not exactly one of `x`, `y`, `z`.

Where one expression has several faults, the tools may report another of them than the crate does,
and so another code. Each code names a fault the text has, and both refuse it.

**Release check.** One table in `lower.mjs`, `SINCE`, holds the Release columns of the sketch's
tables ([Release](../../spec-sketch.md#definition-documents)): for each construct, the release that
first allows it. Its kinds are document and package members, `interface` and representation entry
members, representation identifiers, input types, ops and their members, builtins, frame, datum and context declaration
members, context sources, and the names a flex case's `context` binds, plus
three forms: a field path, a shared `use` in a repeat body and an `element` in a repeat body at any
depth, whose releases are in the field-path row of [Builtins](../../../spec/builtins.md#catalogue) and
the `repeat` row of the [Op catalogue](../../../spec/ops.md#structure). In a document that declares a `language`, a `language` other than
`ifcx-param/1.0` to `ifcx-param/1.3` is a load error, and so is a construct with no row or one of a
later release than the declared one, so every member list is closed in every release. A document
that declares a later release than its constructs need gets a lint warning, which `lower()`
returns beside the document. A document with no `language` gets no release check. `verify.mjs`
keeps the releases of derived record members in its own short table, `RECORD_SINCE`, and applies
the same comparison.

The tools do not implement `allowed` and `steps`; lowering rejects both. It takes a `mesh` op, but no
tool here reads a supplied mesh. It takes a `cutOut` envelope, which `build.mjs` and `verify.mjs` do
not bake: they fail on a definition that has one. Lowering checks a package's `accessories`
and the columns that name them. `expandRow` writes the selected ones into `ifcxparam::catalog` and
`verify.mjs` compares them; `build.mjs` does not write them, since no example has one.

Lowering does not check: whether an accessory's `input` names a boolean, type-scoped input of the
package's `for` definition (`verify.mjs` checks it, and the package's `input` cells, per package and definition pair a type node
pins); a missing `form`, `kind`, `id` or `version`, since the self-test lowers document
fragments; a package without `columns` or `rows`; the values a flex case expects, so a bare fraction for a
quantity and an `expect.properties` that is not a map load, and `runFlex` fails the case; the shape of a non-null `default` of a
material, slot or later-release input; the member list and `role` of a table or package column, or that
`rows` and `columns` are maps; that a
derived value, check or interface output has `expr`, an anchor `point`, or a datum one of its
defining pairs; a missing `language`; that a document declares no later release than the loader
implements (the tools implement 1.3); typing: dimensions, operand and argument types, unified `if` branches,
boolean checks, `when`, `ui.enabled` and `ui.visible`, and the dimensions and lengths of frame and
profile lists, in untaken branches too; cycles through `use` value bindings or
across documents; a `switch` case key that is not a member of the enum it switches on; whether the
row a `successor` names in another package exists; that a data package has `licence` and
`outputGrant`; the cap of 100,000 AST nodes per definition; the lookup rules on a table held in a package the definition
pins; byte rules, which belong to intake before `lower()` sees a parsed value: duplicate member
names (see `verify.mjs`), canonical bytes and the document digest; that a `use` op's `values` or
a `properties` keyed exactly
`op` and `args` is an id map, which it reads as an AST node and rejects. A flex case's `error`
takes `range`, `step` or `evaluation` (an error reaching a port or property), stand-ins for the M0
error codes. Its `geometry: "none"` holds after any of them and after a failed `error` check;
any other `geometry` value fails the case. After a rejected value no derived value or check is
computed, so a case that expects a non-empty `derived` or `checks` map then fails.
After any such error no port or property is written, so a case that expects anything but an
absent or empty map for `ports` or `properties` then fails, and none is compared. An expected
`derived`, `checks` or `properties` that is not a map fails the case once, and its keys are not
read. Anything else
thrown while running a case (a builtin the example evaluator lacks, a malformed expected value or
document, an expected property whose type the tools cannot work out, reported as not judged) is a tool error: the case then reports only its tool errors, each with the check, port,
property or derived value where it happened, or `case` when it is none of these, and compares
nothing else.

### What `verify.mjs` checks

It first rejects a file that is not JSON, then one with a duplicate member name anywhere. It then
recomputes, with the preimages in [Hashes and records](../../../spec/hashes-records.md): embedded document
paths and project child names, canonical form and identity fields, and that each embedded document
passes the load rules above unchanged (lowering is a fixed point on it); lookup packages resolved
and their digests in `dependencies.packages` and `sourceHash`; flex cases of every embedded
definition, with the context each case states, and its slot defaults and stored slot keys (on
type nodes and occurrences, overridden selections included) against a candidate the file
embeds: its class, the inputs and ports the slot requires, the enum members its uses pass, and the `values` (names, types, units or stored form, and
no input that a `use` of the slot binds), with the [codes](../../../spec/value-resolution.md#slots-and-nested-values)
`slotClass`, `slotRequires`, `slotBound`, `undeclaredKey`, `valueType`, `enumMember` and `notNfc`; every baked node's `outputDigest`, content path and
non-empty mesh; each entry of the bake profile with a solid op, its own or in a group, baked
on every evaluated occurrence (what only a repeat, a switch, a boolean or a `use` draws is not followed); baked child edges against each record's `outputDigest` map, in both directions;
baked child names within the effective bake profile (`Void` allowed), and a child that takes the name of a
representation, or the id of an op before a `:` or `~`, is one of them (a child under another name is the
writer's own and gives a note); a
derived record on every pinned node except type nodes (a `*Type` edge target, or marked by a
`*Type` class, a row or catalog fields) and failed first evaluations (no record, no baked
children); a baked node no record lists is reported as a note, not a failure, since it may await
compaction; `inputsHash`, `sourceHash` and `bakeProfileDigest`; derived record members by role (occurrence or generated
child, parametric host with both `cuts` and `baseKnown`, plain host), with `outputs`, `cuts`
and `baseKnown` only in records of a definition after v1.0; a record `language` equal to its definition's and `ports`
present exactly when the definition declares ports; the shape of the ports and their `portsDigest`, from the record
alone (`portShape`, `portDigest`); ranges and steps of the values an instance is
evaluated with; the plain wall's `cuts`, `baseKnown` and `BodyBase`; pinned `id@version`, on type nodes
too;
properties, one that reads an instance-scoped input or `handedness` only on the occurrence; the whole port map and, under `Clearance` where the
definition has no representation of that name, a mesh for each envelope whose `when` holds and no other, evaluated with the record's
`context`; classification and catalog fields present exactly when the source supplies them, and no
other catalog field; `TypeName` equal to the row id; `ifcxparam::ifc` equal to the evaluated
`ifc.type` on type nodes and `ifc.occurrence` on instances, and absent where the definition
declares none; no `ifcxparam::` key outside the core keys and the value, slot and bind
prefixes; value and slot keys naming declared inputs of the pinned definition, and no bind key, which is 1.2; `property`
targets; row input values only under `mustMatchRow`; baked meshes with finite 3D points and
triangle indices within the points, and no `usd::` attribute on a node a baked node inherits.
It follows the selected `switch` cases and their `place` and `mirror` references to check
the names the definition's `use` and `element` ops produce (a repeat's keys
evaluated), keys in the key grammar, each pinning its `use`'s `ref` or slot value, their paths, and
each generated child path used once; the stored values of each generated child against those its use site
gives (`childValue`), from which its `sourceHash` is recomputed; and the `material` edge of each
baked part of an instance, absent where the material is a default URI (not where a non-shared `use`,
`place` or `mirror` draws the representation).
A material whose `ref` names no node of the file is a printed warning, not a failure
([Material nodes](../../../spec/value-resolution.md#material-nodes)): the node may be in another layer. Only for a
generated child whose material is at its default URI is there a `childValue` failure beside it.
A malformed file gives failed checks and exit 1, not a crash.

### What `verify.mjs` does not check

- That classification, catalog fields or port codes are true of the product. It checks only
  that they match the definition and the pinned package row.
- On a type node: the range and step of its values.
- That an occurrence does not repeat a property that belongs on its type node.
- Layer composition. It reads one layer and composes over one `*Type` edge; it does not apply
  attribute layers, masks or deletions, so it cannot show that an inherited change leaves a
  baked digest fixed.
- That the `material` edge of a baked part is the material of a solid that is drawn. A solid of the part
  whose own `when` is false, or in a `switch` case not taken, counts too.
- Body meshes against the definition. It checks their digests, paths and that they are not
  empty; only `Clearance` boxes are re-evaluated.
- That a record's `context` matches its host. Re-evaluation uses the context the record states.
- The values in a record's `outputs` against the definition's `interface.outputs`.
- The identifiers a project's bake profile lists.
- Flex cases of the v1.2 and v1.3 drafts, which are not embedded in either file. The wall and the
  railing use functions the example evaluator lacks (`sum`, `map`, `length`); `selftest.mjs` runs
  those of the stair.
- That inline generated schemas match the definitions.
- Typing outside `ifc` attributes: dimensions, enum types and boolean conditions. The example evaluator carries no
  dimensions, so `length < angle`, `A.x == B.x` and `if(1, …)` pass. An integer result is
  range-checked only where literals and declared input and derived types show it is one.
- Load rules beyond those listed above: the arity of builtins whose signature is pending,
  typing, and the [geometry errors](../../../spec/ops.md#geometry-errors).
- Value rules on stored values: enum membership of value keys and instance overrides of type-scoped inputs (composition lets the occurrence
  win). Ranges and steps are checked on instances and in flex cases; a value an occurrence inherits
  is reported on the occurrence, not on its type node.
- That an instance whose first evaluation failed carries the `failed` marker.
- Strings: encoding for export or display, lone surrogates outside embedded documents, bidi
  controls. Two project nodes, two documents with one `id@version`, and the content of
  `ifcxparam::stale`.
- Nested use sites: it does not expand a non-shared `use`. A child named through one (`~` after
  the id of an op) fails with "cannot resolve nested child name", and a non-shared `use` whose
  definition is not embedded or generates children fails with "cannot check generated
  children". No example has one.
- Generated children under a second `repeat` (and on a type node, a generated child edge under a
  conditional ancestor): such a shared `use` or `element` fails with "cannot check generated
  children of ... under a nested repeat or a conditional ancestor". On an instance, conditional
  ancestors (`when` and `switch`) are evaluated by `generatedSites`. No carrier has a nested repeat.
- The value of the record stamp field `evaluator` beyond its form, which the record schema
  checks, and that the `*Type` edge name matches the class.
- `Clearance` visibility.
- Catalog field rules: a type node from a definition that lacks `manufacturer` or `uri` fails,
  as the spec sketch requires, and both must equal the definition's. The row a `successor` names in
  another package is not looked up.
- A slot default whose candidate the file does not embed, and one that a `use` by `ref` passes on
  against the nested slot input.

### Reference validator

Needs a checkout of buildingSMART/IFC5-development. The recorded run used commit 1a63082.
Nothing is fetched: the files have no imports.

```sh
git clone https://github.com/buildingSMART/IFC5-development "$EXT/IFC5-development"
git -C "$EXT/IFC5-development" checkout 1a63082
IFC5_DEV="$EXT/IFC5-development" npx --yes tsx tools/check-bsi.mts catalog-products.ifcx
IFC5_DEV="$EXT/IFC5-development" npx --yes tsx tools/check-bsi-federate.mts catalog-products.ifcx casement-in-wall.ifcx
```

To report more than the first error, `check-bsi.mts` drops the offending attribute and loads
again, at most 500 times. An error it cannot attribute, or whose attribute is already gone,
stops the loop, so no error is listed twice.

### ifc-lite parser

Needs a built `packages/ifcx` from an ifc-lite checkout (`pnpm install` and
`pnpm --filter @ifc-lite/ifcx build` at the root of that checkout).

```sh
IFCX_DIST=<ifc-lite>/packages/ifcx/dist node tools/check-ifclite.mjs catalog-products.ifcx
```
