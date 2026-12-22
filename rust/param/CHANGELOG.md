# Changelog

## Unreleased

Changes to make when moving from 0.4.0 to 0.5.0:

- A `Kernel` implements `difference` and `union`, and no longer `extrude` or `revolve`.
- `kernel::Outline`, `kernel::spec_mesh` and `kernel::spec_revolve` are gone. Bake makes these
  meshes itself.
- A host that cancelled a bake from its kernel can now stop evaluation only, through
  `Resolve::exhausted`.
- `BakedChild::attributes` is gone. Read `mesh` and `envelope`, or call `to_attributes()` for the same
  JSON values or `write_attributes(out)` for their RFC 8785 text.
- A flex case may not expect a quantity as a bare number. Write `{"q": "0.35", "u": "1"}` for
  a dimensionless value and `{"q": "2", "u": "m"}` for a length.
- A definition with a port `domain`, `flow` or `system` or a `keyKind` outside its closed set, or a port
  `size` or `height` of zero or below, no longer loads or evaluates, and a stored record with such a port
  is invalid. Correct the definition or the input value, repin the definition if it changed, and evaluate
  again.
- An accessory of a catalog package has its article number, GTIN and text in columns, one value for each
  row. Move `article`, `gtin` and `text` of each entry of `accessories` to a column of that role with
  `"accessory": "<id>"`, fill it in every row that offers the accessory, publish the package as a new
  version, and repin the type nodes that name it.
- A derived record with `ports` needs a `portsDigest`, which 0.4.0 did not write. Evaluate such objects
  again and write their records anew.
- A row of a table, inline or in a data package, whose cell is `null` or left out for an input with a default
  no longer loads. Write the value in the cell, also where it is the default, and repin the package.
- The `ifcxparam::derived` schema descriptor has two new members. The one that 0.4.0 wrote is
  `schemaDiffers` in every file that holds it, with ports or without. Replace it with that of the new
  `core-1.ifcx`.
- `Evaluation::records()` returns an owned `Value`, and `Evaluation::shared_children()` holds `Frames`
  where it held a `Vec<Value>`. Bind the records once and borrow from them. Read frames with `len()` and
  `iter()`.
- A `revolve` whose outline touches its axis bakes another mesh. A file that 0.4.0 wrote stays valid, since
  its `outputDigest` is that of the mesh it holds, and its `sourceHash` still matches. Its mesh shows the
  same surface, with the axis point in every ring and triangles without area there. Evaluating the object
  again gives fewer points and triangles and another `outputDigest`. Bake again where digests are compared.
- A `circle`, a `circleHollow` and a `cutOut` bake with 32 points a ring in place of 16. A file that 0.4.0
  wrote stays valid as it is, and evaluating it again gives another mesh and `outputDigest`, as above. So
  does a boolean with a round operand. An instance holds 15,151 extruded circles within `limitOutput`, where
  0.4.0 took 29,411. A definition past `limitCost` does not load, and that limit counts the `max` of a `repeat`
  and not the iterations used, so give a `repeat` over round solids no higher `max` than it needs.

- **Breaking:** `definition`: every ring of a `circle` and a `circleHollow` has 32 points and no longer 16, as
  many as a full `revolve` has segments, so that round parts of one radius fit (Annex C item 14, amended,
  provisional). The mesh and `outputDigest` of each solid and `cutOut` with such a profile change. So does
  the result of a boolean with a round operand. Records and `sourceHash` do not.
- **Breaking:** `definition`: a point on the axis of a `revolve`, u = 0 exactly, is one point of the baked
  mesh and no longer one in every ring, and no side triangle has it twice (Annex C item 179, provisional).
  A cap triangle with all three corners on the axis is left out too.
  The mesh, its `outputDigest` and the vertices `limitOutput` counts change for such a `revolve`, a dome, a
  cone or a solid cylinder among them. Every other mesh, all records and every `sourceHash` are the same.
  An operand of a boolean that comes from a `revolve` follows, so a kernel gets a mesh closed by its indices.
- **Breaking:** `definition`: a `revolve` whose outline lies on its axis as a whole, which only a profile's
  own frame can bring about, is the evaluation error `revolveProfile`. It baked triangles without area.
- `definition`: a valid `polygon` no longer fails with `polygon` because a point lies within rounding of
  the line that closes an ear. The ear search then runs again with exact signs (Annex C item 180,
  provisional). A polygon that baked before keeps its triangles.

- **Breaking:** `document`, `schema`: a flex case's `expect.derived` and `expect.properties` take a
  quantity as `{q, u}` only (Annex C item 55). Refused from now on:
  - a definition with a value in `expect.properties` that is no literal of a scalar type, such as
    `0.35` or an AST node, or with an `expect.properties` that is not an object: the load error
    `load`, as in `expect.derived` before. `0.35` passed for a dimensionless property of that value.
  - a case that expects a quantity as a bare integer in either, such as `1` for a dimensionless
    value: the definition loads and the case fails with the mismatch at that member. It passed when
    the number was the value.

  An `integer` is a bare number as before. An AST node in `expect.derived` is reported at the value
  and no longer at its missing member `q`.
- `definition`: add `check_schemas` and `SchemaIssue`. It compares the `ifcxparam::` schema
  descriptors of a file with every published version of the core schema and of the generated-schema
  projection. One that equals none is the validation error `schemaDiffers`, a new code. Version 1 plus a
  `quantityKind` that version 1 gives no type is a warning for `volumetricFlow` and `voltage` (`spec/wire-schemas.md`, Schema
  versions; provisional, Annex C item 135).
- **Breaking:** `definition`: a `BakedChild` keeps its mesh packed, as `mesh`, and is hashed and
  written from it. A bake near `limitOutput` built JSON values of hundreds of MiB, which trapped a
  memory-capped wasm module. `to_attributes` builds those values on request. Digests are the same.
- `document`: `digest` hashes the canonical text as it is written and no longer holds it.
- **Breaking:** `kernel`: `block`, `extrude` and `revolve` bake the crate's own mesh rules, and the
  `Kernel` trait serves booleans only: `difference(first, others)` and `union(operands)`, with no
  default bodies (ruled 2026-12-21, ADR 0005). Every baked mesh and digest is the same.
- **Breaking:** `definition`: `BakeError::Rejected` is a rejected boolean, `kernelBoolean`.
  `BakeError::marker` writes that code for it, where it gave `None`.
- **Breaking:** `conformance` (unstable): the deprecated `mesh_rules` is removed.
- **Breaking:** `definition`: a port's `domain`, `flow` and `system` and a `repeat`'s `keyKind` take closed
  sets (Annex C item 42, provisional lists). A definition with another value is refused with the load
  error `load`: `WIRELESS`, `USERDEFINED`, `NOTDEFINED`, a lower-case name or an empty string. A `keyKind`
  other than `ordinal` was `LoadError::Unsupported`.
- **Breaking:** `definition`: a port `size` or `height` of zero or below is `portSize`, a new code: a load
  error for a literal, an evaluation error for a computed value (provisional, Annex C item 143).
- `definition`: a `CABLE` port may state `voltageType`, a string expression that gives `AC`, `DC` or
  `ACDC` (provisional, Annex C item 70). A literal outside the set is the load error `load`, a computed
  value the evaluation error `portVoltageType`, a new code. The derived record stores it.
- `definition`: a `material` that is not a bare reference to a material input is always the load error
  `load`, with a `part` or without (provisional, Annex C item 147). An `if` over two material inputs was
  refused as mistyped before, so the definitions that load are the same.
- **Breaking:** `definition`: `emit` on a profile is the load error `load` at that member, in an envelope too
  (provisional, Annex C item 148). It was `LoadError::Unsupported`.
- **Breaking:** `definition`: a frame written as one expression, as an op's `at` or a port's `frame`, is the load
  error `load` in a document of 1.0 or 1.1 (provisional, Annex C item 149). It was `LoadError::Unsupported`,
  and is from 1.2.
- `definition`: a `use` binds a nested enum input to an expression of an enum of the parent, whose member ids are
  all members of the nested enum (provisional, Annex C item 150). Any other binding of one is the load error
  `load`. A slot candidate whose enum lacks a member of an enum that a `use` of the slot binds is
  `slotRequires`.
- **Breaking:** `definition`: a `targetView` that gives a baked child name with a `/`, or the name that a part of
  another entry could take, is the load error `load` at that member (provisional, Annex C item 151). Such a
  definition loaded and evaluated before, and `bake` failed where the children had records.
  `BakeError::ChildName` is gone, since no definition that loads can raise it.
- **Breaking:** `definition`: a derived record with `ports` also has `portsDigest`, the digest of the ports as
  stored (`spec/hashes-records.md`, Port digest; provisional, Annex C item 146). `hash::ports_digest` and
  `hash::ports_preimage` give it. The `ifcxparam::derived` descriptor of the core schema gains the optional
  `portsDigest` and `bakeProfileDigest`; no record holds the second yet (item 71).
- `definition`: add `check_ports` and `PortIssue`. They check the ports of a derived record and their
  digest without the definition, for a reader that has no evaluator. New codes `portShape` and `portDigest`.
- `definition`: load data packages. `Package::load` loads one by itself, `Package::check` checks it as
  a catalog package of a definition version, and `Definition::catalog` resolves the one a type node
  pins and does both (`spec/evaluation.md`, Data packages). They give a `Catalog`, whose rows are
  indexed by the values of their `input` cells. A package outside the family the definition's
  catalog table names is the load error `catalogFamily`, a new code.
- `definition`: value resolution finds the row of a type node that pins a catalog package in that
  package, and compares it under the `mustMatchRow` of the definition's catalog table
  (`spec/value-resolution.md`, Rows). It was `Failure::Unsupported`. The package is resolved and
  loaded whether or not the node names a row; its load errors are `NodeFailure::Catalog`, a new
  variant with a `CatalogError`. `Definition::evaluate_node_in` takes a `Catalogs`, which keeps the
  packages read, as a `FileRun` does.
- **Breaking:** `definition`: an `ifcxparam::catalog` with only one of `package` and `digest`, or with
  one that is no pin or no document digest, is the validation error `valueType`.
- **Breaking:** `definition`: a table with `input` columns checks itself in value resolution
  (`spec/value-resolution.md`, Tables that check themselves; Annex C item 83). A type node or an
  occurrence whose input values match no row is the validation error `rowNoMatch`, a new code. A type node
  that gives no value for an instance-scoped input of the table is not checked, but each of its
  occurrences is (provisional, Annex C item 157). `NodeError::path` names the table, and
  `NodeError::inherited`, a new field, the node that supplies a compared value the checked node does not
  hold. In an inline table of a nested definition it is an evaluation error, in a flex case too. A type node that pins no package under a definition with a catalog table, and an
  occurrence of one without a type node, is `catalogMissing`, a new code (provisional, Annex C item 154).
- `definition`: `Evaluation::other_row`, an `OtherRow`, is the warning on an occurrence whose values
  match another row than its type node names (provisional, Annex C item 155). It has no code.
- `document`: `Document::type_nodes` gives the rows of the inline tables or of a catalog package, each as
  the type node a writer writes from it (`docs/spec-sketch.md`, Expanding a type node, steps 1 to 5).
  `TypeNodes::row` gives one row and `TypeNodes::all` all of them in id order. A `TypeNode` holds the
  attributes and the values by input id. Values given beside a row are checked with it: `rowMismatch`
  under `mustMatchRow`, and `rowNoMatch` where no row of a table has them. The `values` of a slot cell are
  checked against its candidate, which the resolver finds (provisional, Annex C item 169). A definition
  without a `manufacturer` or `uri` gives `catalogField`, a new code (provisional, Annex C item 171);
  `TypeNodes::values` gives the values of its rows.
- **Breaking:** `definition`: a `property` column whose target is an `ifcxparam::` or `usd::` key,
  a `bsi::` key other than `bsi::ifc::prop::<name>`, or `bsi::ifc::prop::TypeName`, or a property the
  definition declares, is a load error at its `property`, in a package too (provisional, Annex C item 170).
  A publisher gives the column another key.
- **Breaking:** `definition`: a key of the definition's own `properties` follows the same list, and one that
  starts with `=` is refused too. Any other is a load error at the property (provisional, Annex C item
  170). A publisher gives the property another key, such as `org.example::prop::Weight`.
- **Breaking:** `definition`: an entry of a package's `accessories` is `{input, label?}`, and a column of the
  role `article`, `gtin` or `text` names the accessory it belongs to as `accessory`, so the article
  number may differ per row (provisional, Annex C item 172). An `article`, `gtin` or `text` in the entry is
  the load error `load` at that member, and so are an accessory without an `article` column, an accessory
  id outside the id grammar and a column that names no accessory. So is, at the article cell, a row whose
  own cell selects an accessory without an article number (item 173). The second columns of one role
  count for the product and for each accessory on their own.
- `document`: `Document::check_package` checks a data package for a loaded definition before anything pins
  it, in any JSON layout. `TypeNodes::unchecked` names the tables that leave the check of a row's values
  to an occurrence, since an instance-scoped input they compare has no value.
- `document`: `Document::type_nodes` writes the accessories that the values select into
  `ifcxparam::catalog`. One that the row gives no article number is the validation error
  `accessoryNotOffered`, a new code (provisional, Annex C item 173).
- **Breaking:** `definition`: value resolution compares the members of `ifcxparam::catalog` that a row
  gives, such as `articleNumber` and `accessories`, with the row the type node names. One that is
  missing, extra or different is `catalogField`, and an accessory the row does not offer
  `accessoryNotOffered`: the instance is not evaluable (provisional, Annex C item 175). A writer stores
  each member that the row gives, and no other. `NodeError::pointer` and its
  message name the member.
- **Breaking:** `definition`: value resolution compares the `bsi::ifc::prop::TypeName` of a type node
  that names a row with the row id, and the property of each `property` column with its cell. One that
  is missing, extra or different is `catalogField` on that key. An occurrence's own `ifcxparam::row` or
  `ifcxparam::catalog` is `typeOverride`, equal to its type node's or not, and so is an own `TypeName`
  that differs. A different `TypeName` through another `inherits` edge is `inheritsConflict`. The
  instance is not evaluable (provisional, Annex C item 176). A writer stores the name and the properties
  of the row, and leaves both keys to the type node.
- `definition`: an inline table may mix every column role, and an `input` column of a material or slot
  loads. Both were `LoadError::Unsupported`.
- **Breaking:** `definition`: a second catalog table, a second column with one metadata role in a
  table or lookup package, and in an inline table a cell of no column or an `article` cell that is
  no string, are load errors.
- **Breaking:** `definition`: in a table or package, a row id outside the id grammar, a second
  `property` column of one property, and an `input` cell that fails its input's range, step,
  `allowed` or `steps` are load errors; so is a catalog package of a later release than its
  definition, and at its table a pinned lookup package of a later one. A cell of a slot input holds
  a slot value.
- `definition`: `keys` that name one column many times cost no memory for each row.
- `definition`: a load resolves and checks each lookup package once, and the tables that pin it share
  its rows. The load errors are the same, but for a package with a column of an enum whose name a
  table with an error has too: each table that pins the package is now checked as the first of them
  is, so the report may hold more. Such a document did not load before.
- **Breaking:** `definition`: a pinned lookup package with a string or member name not in NFC is a load
  error at the table that pins it, as it is in `Package::load`.
- `definition`: a load keeps the name of each definition it read by its digest and checks later pins
  against it. The load errors are the same.
- `hash::evaluation_projection`: a slot value in a table cell reduces its pin to the id.
- `definition`: value resolution looks for a type node's row in every inline table, as
  `spec/value-resolution.md` says, those with only `lookup` columns included.
- `conformance`: a `Resolution` case may expand a row into a type node.
- `conformance`: a `Load` or `Limits` case may hold a data package, and a `Resolution` or
  `FileLimits` file `packages`.
- `conformance`: `limits.json` runs 123/123 and `file-limits.json` 106/106, with new cases for
  data packages and for
  `limitBooleanDepth`, the cells of `limitTable`, `limitListBytes`, `limitRecords`, `limitRecordText`, `limitValueBytes`, both numbers of `limitFrames` and of
  `limitOutput`, `limitUseDepth`, `limitUseCount`, `limitNodeOps`, `limitSlotBytes` and
  `limitCost` in step 4, and `limitString` on a string read from an input, a slot value or a `lookup` and on a material. A `Limits` case may have a `part`.
- `definition`: `limitCost` counts each op with a measured weight, from 1 for a `group` to 1290 for
  a `circleHollow` profile (`spec/limits.md`, Op weights; provisional, Annex C item 22). Every op
  weighed 1, so a definition with nested repeats of high `max` that loaded may now fail to load.
- `definition`: in `limitCost` every placed `use`, shared or not, also pays for the inputs
  and the data packages of its definition, and in step 4 for the members of its slot value, since
  each placement reads them again. The prices are measured (`spec/limits.md`, Op weights; provisional, Annex C
  item 142).
- `definition`: each operand of a boolean counts in `limitCost`, and an iteration of a `repeat`, a representation
  entry and a port count at least 1 each (`spec/limits.md`, The static recurrence; provisional, Annex C item 114).
- `definition`: what a body key reads of a definition is found once, where it loads, not again for
  each shared placement.
- `definition`: where a charge of step 4 fails, only the quantity it bounds is measured again for each
  slot key that may be at fault.
- `definition`: where one `<id>@<version>` has two digests, the cycle check of each slot candidate asks
  `Resolve::exhausted` at every definition it goes over.
- `definition`: the node path or URI of a material that an op or a binding reads is `limitString` when it is
  longer than 4,096 code points, as a string that an expression reads is (`spec/limits.md`, The table;
  provisional, Annex C item 145).
- `definition`: the body key reads each nested definition once and asks `Resolve::exhausted` on the
  way. Every body key is the same.
- **Breaking:** `definition`: `limitFrames`, a new code, bounds the frames that place records: 64 on one record or
  placed shared child, those of the enclosing uses included, and 250,000 per instance over its records,
  operand copies included, and its placed shared children. An instance past either number fails with
  `Failure::Limit` before the frame or the record is added (`spec/limits.md`, Counting frames; provisional, Annex C item 158).
- **Breaking:** `definition`: `limitRecordText`, a new code, bounds the text on the records of an instance, operand
  copies included, to 32 MiB: the canonical JSON of each record's `path`, `material` and `part`. An instance past it
  fails with `Failure::Limit` before the record is kept (`spec/limits.md`, Counting record text; provisional,
  Annex C item 159).
- **Breaking:** `definition`: an `Evaluation` holds the frames around its records and shared children once,
  not a copy for each. `Evaluation::records` builds the JSON at each call and returns a `Value`, no longer
  a reference. `Evaluation::shared_children` gives each child's frames as the new type `Frames`, a list
  that shares its elements, no longer a `Vec<Value>`. The records, their order and every digest are the
  same.
- `definition`: `Evaluation::frame_count` gives how many frames the records and the shared children list.
- `definition`: `limitValueBytes`, a new code, bounds the values of the shared children an instance places
  and the use sites that key `uses` and `packages`, 16 MiB of canonical JSON in all. The `sourceHash`
  preimages hold them. The bytes are counted before they are written, and an instance past the limit fails
  with `Failure::Limit`. No digest changes (`spec/limits.md`, Counting values and use sites; provisional,
  Annex C items 144 and 160). `expr::EvalErrorCode` has the value `LimitValueBytes`. It takes the place of
  a failing check that reaches it, and a flex case leaves that check open, as with `limitLookup`.
- **Breaking:** `definition`: `FileLimits` has the field `value_bytes`, 1,677,721,600, the most such bytes
  over the instances and flex cases of a file, and `FileLimit` the value `ValueBytes` (`spec/limits.md`,
  Watchdogs and per-file limits; provisional, Annex C item 144).
- `definition`: `limitSlotBytes`, a new code, bounds the slots by path that the body keys of an
  instance can hold, its own and those of its shared children, to 16 MiB, each path's bytes and 77
  more. It is a load error at `#` and, with the slot values in effect, a `Failure::Charge` of step 4
  (`spec/limits.md`, The static recurrence; provisional, Annex C item 141).
- `definition`: an instance whose slot values lead to more than 4,096 distinct pairs of a definition and
  the slot values passed to it fails with `limitUseCount`, before the walk goes on. It fails with
  `limitNodeOps`, a new code, when the ops, inputs and values those pairs hold pass 1,000,000. So the
  work an instance causes is bounded before it is done (`spec/limits.md`, Nodes in step 4; provisional,
  Annex C item 141). `Failure::Charge` then has no `key`.
- `definition`: step 4 loads each definition once, holds each slot value once, writes a slot path only
  for a diagnostic, and asks `Resolve::exhausted` for each definition it measures.
- `definition`: the `values` of a slot value are read once for all the uses that place it, not again for
  each use of the slot, and the read asks `Resolve::exhausted` before each member.
- `definition`, fix: the first `true` of `Resolve::exhausted` holds until the load or evaluation ends, so
  the document or the instance is pending even when a later answer is `false`. The npm package keeps it
  until the next call.
- `definition`: an enum literal of a slot `default` is checked against the members its candidate declares,
  whatever else is wrong with them. A candidate with a member id outside the grammar is now found when an
  instance loads it, no longer as `enumMember` in the definition that holds the default.
- `definition`: a load reads a slot candidate's declarations once and asks `Resolve::exhausted` before it
  checks each slot `default`.
- `definition`: a failed charge of step 4 names no slot key when the slot values the instance gives, nested
  ones included, times the ops that `limitNodeOps` counts, are more than 1,000,000, which bounds the work
  of finding it (provisional, Annex C item 141).
- `conformance`: new kinds `Intake` and `IntakeMedium` for `intake.json`, a second builder of its files
  and not a reader: the 99 small files of 113 cases, and with `IntakeMedium` the ten medium ones.
- `conformance`: a failed instance of `file-limits.json` may state the `slot` its charge names.
- `definition`: finding the slot key a failed charge names asks `Resolve::exhausted` for each key, and
  measures again only what the key reaches.
- `definition`: a `revolve` evaluates its `angle` before its `at`, in name order as every member
  (`spec/evaluation.md`, Canonical order). Where both fail, the failure is that of the `angle`.
- `definition`: a data package nested deeper than 600 is the load error `limitJsonDepth`, not `load`.
- `definition`: a `difference` or `union` loads and evaluates to its procedural record, which holds
  the records of the ops its `of` names (`spec/ops.md`, `spec/hashes-records.md`). It was
  `LoadError::Unsupported`. An operand that is a `group`, `switch`, `repeat` or non-shared `use`
  enters as the `union` of its records, or as the one record it has. `emit: false` keeps the records
  of an op, and of all it expands, out of the record set. An `of` that is empty, names no op of its
  scope or one op twice, or closes a cycle, a supplied mesh in an operand of a `difference`, and a
  shared `use` in any operand, are load errors (`load`) at the `of`. A shared `use` that only a slot
  value brings into an operand is the evaluation error `sharedOperand`, a new code, at the `of`.
- `definition`: add the limit `limitBooleanDepth`: booleans nest at most 256 deep, at load and, with
  the slot candidates in effect, in step 4. `limitRecords` counts the records booleans hold, copies
  included.
- `definition`: `emit: false` on a shared `use` hides its child, which is still evaluated.
  `dependencies.meshes` of the parent lists the supplied meshes that child resolves.
- `definition`: `Evaluation::bake` and `FileRun::evaluate` bake a `difference` or `union` through the
  `Kernel`, one call for each, with the operands placed and unrounded, and round the result once. One
  with a single operand left is that operand, without a call. A
  mesh the kernel returns with an index past its points or a point that is not finite is
  `kernelBoolean`. A supplied mesh in a `union` is appended to the result. One that a slot value brings
  into a `difference` is `meshDifference`, which `Document::flex` and `Document::run_case` report too.
- `definition`: a `cutOut` envelope loads and bakes as `Clearance.<id>`, an `extrude` of a `circle`
  meshed without a kernel. It was `LoadError::Unsupported`.
- `conformance`: a mesh case may have an `envelope`. `meshes.json` is at 114 and `records.json` at 20.
- `definition`: the operands of booleans and all the kernel returns count against `limitOutput`, and
  `Evaluation::exceeds_output_vertices` counts the operands.
- `expr`, `definition`: five more value types for inputs, derived values and table columns:
  `dimensionless`, `pressure`, `time`, `volumetricFlow` and `voltage`
  (`spec/types-numerics.md`, Units of an input's literals). No digest of an existing definition
  changes.
- `expr`: the unit `1` of a dimensionless literal, `{"q": "0.35", "u": "1"}`, as a whole `u` or
  `displayUnit` only. A bare number for a dimensionless input's literal is a load error.
- `expr`: an input's literals of volumetric flow take `m3/s`, `m3/h` or `l/s`. The step test adds
  bases and steps in these units exactly.
- `definition`: `IfcTendon` `FrictionCoefficient` and `PreStress` are settable. A
  `FrictionCoefficient` outside 0..1 is `ifcBound`, a load error as a literal and an evaluation
  error when computed (`spec/settable-attributes.md`, decision 4).
- npm: `ifcx-param-mcp` runs the tools in a worker thread and stops a call after 30 s with a tool
  error. `--time-limit <seconds>` changes the limit. A wasm trap no longer ends the server: the next
  call gets a new thread. Its flex cases stop after two thirds of the limit instead of 120 s.
- npm: `document.typeNode` gives the type node of a row, as `Document::type_nodes` does.
- **Breaking:** npm: `param_flex` and `param_preview` read a `row` as the crate does (`document.typeNode`).
  - `values` that make the row's values those of no row are `rowNoMatch`, without `mustMatchRow` too.
  - A definition with a catalog table takes its rows from packages only, not from its inline tables. A
    package that does not load for the definition gives its load errors: an `input` column that names no input
    was `undeclaredKey` when the row set it and is `load`.
  - An inline table without `input` columns holds rows too, so a row id it shares with another table is
    `rowAmbiguous`. `candidates` lists packages only.
- npm: `param_flex` and `param_preview` warn of a string inside a slot value that is not in NFC, and
  the hints for `lookupMiss` and `rowNoMatch` name that cause. A writer stores strings, keys and pins in
  NFC, and the crate compares and hashes them as stored (`spec/value-resolution.md`, Stored values;
  provisional, Annex C item 156).
- npm: `createTools` takes `casesMs`, the wall time the flex cases of one call have. The default is
  120 s as before.
- `definition`: a frame's `axis` and `refDirection` may be 2^-44 rad (3.3 × 10^-12 deg) from a right
  angle, where `frameAxis` asked for a · r = 0 exactly, so the axes of up to three turns multiplied
  out with `sin` and `cos` evaluate at any angle (`spec/transforms-identity.md`, Validity; provisional,
  Annex C item 35). No frame that evaluated before fails. A profile's own `at` within the
  bound whose `refDirection` leaves the profile plane, such as `axis` [0, 0, 1] with `refDirection`
  [1, 0, 1e-17], now gives `profileFrame` instead of `frameAxis`, at the same path.
- `definition`: an optional member of a port, and a property, may be written `{expr, when}` (provisional, Annex C
  item 165). Where `when` is false the member is not in the evaluated port, and the property is not in
  `Evaluation::properties`. A `size` the port needs refuses the form with the load error `load`. The evaluation
  digest keeps `when`; that of every other definition is as before.
- `definition`, `schema`: an input may have a `part`, one of `min`, `max`, `x`, `y` and `z` (provisional, Annex C
  item 166), for inputs that share a `uri`. Another value is the load error `load`. Like `portCode` it changes no
  result, and it is part of the digests.
- `definition`, `schema`, `hash`: an input and a property may have an `ifcProperty`, `{set, name}` with a `set` that
  begins with `Pset_`, the standard IFC property an exporter writes the value to (provisional, Annex C item 177).
  Another form, or a second value with the same `set` and `name`, is the load error `load`. It is in the document
  digest and not in the evaluation digest, as `displayUnit` is; every other digest is as before.
- `expr`, `definition`, `schema`: the value type `current`, with the unit `A`, for inputs, derived values and table
  columns (provisional, Annex C item 167). `generated-1.json` describes it with the kind `Electric current`. A
  reader without this type refuses a definition that uses it.
- **Breaking:** `definition`: an empty cell in an `input` column, `null` or left out, is the load error `load`
  at the cell where the input has a default (provisional, Annex C item 168). The message names the row, the
  column and the way out. An input without a default is unset, as before.

## 0.4.0 (2026-12-18)

The evaluator of M1a (`docs/implementation.md`). Changes to make when moving from 0.3.0:

- A failed load returns `LoadErrors`, not a `Vec`.
- A struct literal of `ValidationError` needs the new field `pointer`.
- A `Kernel` needs an arm for `Outline::PlacedPolygon`. `Kernel::revolve` has a default body.
- `Definition::load` and `Document::load` resolve no `use`. Pass a `Resolve` to `load_with`.
- Value tests apply: a value outside its input's `range`, `step`, `allowed` or `steps` fails, where
  it evaluated before.
- In a flex case, a root material given as a URI is `{"uri": ...}` in the records, not
  `{"ref": ...}`. The `sourceHash` is the same.
- A name of more than 256 characters is the load error `limitName`.
- The variants of `EvalErrorCode` have a new order, so `<` and `as` casts give other results.

- **Breaking:** `Definition::load` and `load_with` fail with `LoadErrors`, and `Document::load` and
  `load_with` with `LoadErrors<Diagnostic>`, in place of a `Vec`. It reads as a slice and iterates
  as the `Vec` did. It holds the first 1,000 load errors in field path order, `total()` counts them
  all, and a path past 4,096 characters is cut (`spec/evaluation.md`, Load report).
  `LoadErrors::<Diagnostic>::report_within` writes the total in `truncated`.
- `definition`: a name of more than 256 characters in a definition or data package is the load
  error `limitName` (`spec/limits.md`, Names), checked before any other rule.
- `definition`, fix: a canonical document that fails its wire schema reports the first failure in
  each of its declarations and the loader's errors, not the schema's first failure alone. A string
  not in NFC is reported at its own path, not at `#`.
- `definition`: add `Resolve::exhausted`, a watchdog the host sets, `false` by default. Once it is
  true a load fails with the new `LoadError::Pending` and an evaluation with `Failure::Pending`. The
  npm package sets it on wasm memory.
- `document`, fix: `Document::run_case` takes typed literals only, as the spec says
  (`docs/spec-sketch.md`, Flex cases). A bare number for a quantity, 0 included, and a bare member
  id for an enum are `valueType`; they were read as stored values, so `2` for a length passed as
  2 m. The `values` of a slot value are literals too: `{"q": "700", "u": "mm"}` and an enum literal
  were `valueType`. `Document::flex` and `FileRun::flex` take stored values as before.
- `document`: a flex value of a material may be `{"uri": "..."}` as well as the bare URI, in
  `Document::flex` too. Both give the same `sourceHash` and records.
- `definition`, fix: a flex case whose `context` binds a name other than `handedness` or a declared
  context is a load error at that name. It loaded before and failed when run.
- `hash`: `value_digest` and `output_digest` hash the RFC 8785 bytes as they are written and no
  longer build the whole text first, which took up to 96 MiB for a mesh near `limitOutput`. Every
  digest is the same.
- `kernel`: a polygonal cap is triangulated before its profile's own `at` places the outline
  (`spec/ops.md`, Cap triangulation), so a turned section no longer fails with `capTriangulation`
  by rounding alone. A frame that turns the profile over keeps the triangles, with their indices
  mapped to the reversed points, so a flip cannot lose the cap either. `Outline` gains the variant
  `PlacedPolygon`, the placed points and the cap's triangles, for a `rectangle` or `polygon` with
  its own `at`. The methods of `Kernel` keep their signatures, and since `Outline` is
  `non_exhaustive`, a `Kernel` with a wildcard arm compiles unchanged. If that arm rejects the
  outlines it does not know, every `rectangle` or `polygon` with its own `at` then fails at bake.
  Add an arm for `PlacedPolygon`: take `points` as the outer ring and `cap` as it is, never
  triangulate again, and accept an empty `cap` for a full turn. Or return `spec_mesh` and
  `spec_revolve`.
- `definition`: new test of a placed outline that needs a cap: one that touches itself, or whose
  area is not positive, is `capTriangulation` at `profile`. It fails an outline that its frame
  collapses, and it can fail one with points that nearly touch another edge, which baked before,
  when a turn rounds them onto it. A frame that rounds nothing, such as an exact flip or quarter
  turn about the origin, gives no outline that is valid as given `capTriangulation`.
- `definition`: a computed `ifc` enumeration value that is not a member in a schema covering the
  class is the evaluation error `ifcEnumeration` at the attribute, a shared child's `ifc.type`
  included. It evaluated before. A literal one stays a load error.
- `definition`, fix: evaluating a shared child whose `ifc.type` holds an expression typing does
  not cover yet (`len`, `sum`, `switch`) panicked. It is `unsupported` at the attribute, such as
  `u#/ifc/type/ElementType`. The child as a root still loads.
- `definition`, fix: an `ifc` value that is not of its attribute's value kind, literal or
  computed, is a load error (`spec/settable-attributes.md`, decision 2). It loaded before.
- `definition`, `schema`: a port with a `height` and no `size` is a load error at `size`, on a
  `CABLE` port too (Annex C item 78, ruled 2026-12-18). The definition and record schemas state it.
- `conformance`: `load.json` runs 31/31, `limits.json` 57/57 and `resolution.json` 233/233.
- `definition`: the per-file limits (`spec/limits.md`). `FileRun::new` takes `FileLimits`, whose
  default is the spec's numbers. `FileRun::evaluate` evaluates and bakes the top-level `Instance`s
  of a file in node path order, each `Given` as a composed node or as values, and
  `FileRun::flex` charges a flex case to the same budget. `FileRun::stopped` gives the diagnostic,
  a `FileStop`, once a limit is exceeded. Single evaluations charge no file, as before.
- `definition`: bake counts `limitOutput` bytes mesh by mesh, next to the vertices, so an instance
  over 64 MiB fails at the mesh that exceeds it (provisional, Annex C item 64). The instances that
  pass are the same.
- `conformance`: new kind `FileLimits` for `file-limits.json`, 24/24. `identity.json` gains a
  parent path in uppercase, 23/23.
- `definition`: a profile op's own `at` evaluates and bakes. Its record keeps it as `frame` beside
  the unplaced members (`spec/hashes-records.md`, H1); bake places the outline before the sweep,
  so a `Kernel` receives placed outlines. A frame that leaves the
  profile plane is the evaluation error `profileFrame`. `emit` on a profile stays unsupported.
- `conformance`: the profile frame cases run. `meshes.json` is at 111, `records.json` at 12,
  `hashes.json` at 105 and `resolution.json` at 208, all passing. A mesh error case checks a
  `polygon`'s own outline only when its reason is the polygon's.
- `identity`: new module for generated identity (`spec/transforms-identity.md`). `GeneratedChild`
  holds a child's use site, child name, UUIDv5 path and IFC GlobalId, computed from its parent
  path and the `Step`s of its address; `global_id` gives the GlobalId of any UUID path.
  `Evaluation::generated_children` gives those of an instance's shared children by use site.
- `conformance`: `identity.json` runs, 22/22, and so do the three canonical-depth cases of
  `limits.json`, 43/43: the crate already counted a lowered source document again in canonical
  form, and the runner held the cases back. `NotYet::Identity` is gone.
- `document`: add `Document::case_count` and `Document::run_case`, which run a definition's own
  flex cases and compare bit for bit; `Document::to_source`, the source form printed from the
  canonical one; `Document::flex_in` with an evaluation `Context`; and `digest` for a canonical
  document's text. `Flex::to_json` also gives `partition`, `properties` and `ports`.
- `document`: add `Flex::values_json`, `Flex::geometry_json` and `report_within`, which cut each
  list and map at a given size and name what they cut in `truncated`; `run_case` takes the same size.
- `definition`: add `Evaluation::ports`, `Evaluation::properties` and `Handedness::parse`.
- `definition`: add `Evaluation::exceeds_output_vertices`, the vertices of `limitOutput` counted
  without a kernel.
- `definition`: an `ifc` attribute of type `IfcPositiveLengthMeasure` that is zero or below is
  `ifcBound` (`spec/settable-attributes.md`, decision 3): a load error for a literal, an
  evaluation error for a computed value, a shared child's `ifc.type` included.
- `expr`: a `lookup` that reads a `null` cell is the evaluation error `unsetCell` (Annex C item
  60), not `unsupported`. `EvalErrorCode` gains `UnsetCell`.
- `conformance`: every case of `meshes.json` (70) and `transforms.json` (19) runs through load,
  evaluation and bake. `NotYet::Frames` and `NotYet::Geometry` are gone.
- `definition`: add `Evaluation::shared_transform`, the stored `usd::xformop` placement of a
  shared child.
- A `rectangle` or `block` cap whose width or height is not finite fails in step 6 with
  `nonFinite`, where its ears read NaN before (#34).
- `Evaluation::bake` reports a placed point that is not finite before it calls the kernel, so
  `nonFinite` no longer depends on the kernel's mesh.
- `Evaluation::bake` hashes each baked child without copying its attribute tree.
- `definition`: add `Handedness`, `Cut`, `Context` and `Definition::evaluate_in`; propagate
  handedness through root, non-shared `use` and shared child evaluations, record cut-host `cuts`
  and optional `base` on `sourceHash` preimages, and compute per-representation `bodyKey` and
  `bodyKey` preimages via `Evaluation::body_key` and `Evaluation::body_key_preimage`.
- `conformance`: evaluate `bodyKey`, cut-host `sourceHash` (`cuts` and `base`), and generated child
  `handedness` directly in `hashes.json`, reaching `103/103` passing (`0` pending).
- `definition`: support mixed-role inline and packaged lookup tables (`is_lookup_table`), keeping
  only `lookup` columns in keys and `lookup(...)` reads while validating metadata cells per role.
- A private watchdog leaves an evaluation pending before actual lookup scans exceed
  1,000,000,000 units, including work in expanded uses and unread derived values.

- `Bake::shared_children` returns separate bakes in a map keyed by use site. Mesh failures
  follow the parent, then use-site order. Generated children evaluate `ifc.type` last.
- `definition`: a port may have a `height`, a length, which the evaluated port repeats; `size` is
  then the width (Annex C item 78). The wire schemas gain the member.
- `conformance`: `records.json` holds an unsplit key without a part and a part with the default
  URI material, neither with a `material` edge (Annex C items 47 and 117). All 9 cases pass.

- Expanded uses share instance limits. Derived lookups and lists charge on first read.
  `EvalErrorCode` gains `LimitListBytes`.

- A collapsed rectangle cap fails in step 6 with `capTriangulation` at `profile` (#57).
  A full turn has no caps.
- `Evaluation::shared_children` returns placement frames and independent evaluations by use
  site. Each child evaluates all requested entries and its outputs in its own instance.
- `Definition::evaluate_node_with` resolves slot candidates for composed occurrences.
  Struct literals of `NodeError` now require `pointer`, the optional location within a slot.
- Inline lookup tables and pinned lookup packages share one lookup meter per instance.
  Each package read contributes its evaluation digest to the source hash and its document
  digest to the dependency record, prefixed by the use site when nested. Lookup columns
  must name declared types and keys must name columns. Tables past the size limit still
  report invalid cells without allocating evaluation rows.

- `conformance`: a `hashes.json` `dependencies` case is checked against the `sourceHash` case
  its new `source` member names: once that case passes, its evaluation's documents must be the
  case's `dependencies`, else the case waits for what that case waits for. All six cases pass. `NotYet::Resolution` is gone.
  A `dependencies` or `source` member outside `dependencies` fails, as does a `dependencies`
  case with a member besides `name`, `source` and `dependencies`.
- `spec/tools/hashes.mjs`: each `dependencies` case names its `sourceHash` case in `source`, and
  the tool checks the case's `definition`, `uses`, `packages` and `meshes` against what that
  case read. New `sourceHash` case `two supplied meshes, one placed twice`.
- `definition`, fix: a flex case has no `missingMaterial` (`spec/value-resolution.md`, Flex
  cases). An optional material input it leaves out, with no default, is unset, and a solid that
  reads it is `unsetInput`, as the reference tool gives. `Definition::evaluate`, which takes a
  node's values, still reports `missingMaterial`.
- `definition`: the `mesh` op places a supplied mesh (spec sketch, Supplied meshes; Annex C item
  51). `Resolve` has a new default method, `meshes`, giving `Meshes`: the pin list of mesh
  digests and the bytes of each, which the definitions of a load keep for evaluation. A slot
  candidate loaded at evaluation takes the root's, whatever resolver finds it.
  `Meshes::insert` resolves bytes once: canonical RFC 8785 bytes of the digest, exactly the
  members `points` and `faceVertexIndices`, finite points, integer indices within the points,
  three per triangle, at least one triangle; it refuses bytes over
  `limitEmbedded` or `limitJsonDepth`. A literal mesh digest off the pin list is `notPinned`
  at load, in any branch; a literal that is not a mesh digest is `meshDigest` at step 6. At step 6 the `digest` is tested in name order: `meshDigest`, then
  `meshUnresolved` (new `Failure::Load`, kind `load`, not evaluable, no marker) for a digest
  off the list or bytes that do not resolve. The record is `mesh` with `digest`; bake places
  the mesh through the record frames and rounds it without a kernel call, `nonFinite` at the
  op for a point that is not finite. The derived
  record lists the placed digests under `dependencies.meshes`. Booleans stay unsupported.
- `conformance`: `resolution.json` and `load.json` read the top-level `pins`, each a mesh
  digest, and `meshes`, an object whose values are mesh objects or strings of bytes; a value over
  `limitEmbedded` or `limitJsonDepth`, pinned or not, fails every case of the file. The vector
  reader counts brackets outside strings even in malformed mesh bytes. A flex case
  or node case with status `notEvaluable` compares its diagnostics as a set; a flex case is
  `notEvaluable` only for `meshUnresolved`. Hash vectors supply mesh bytes through their `meshes` cases.
- `definition`: value tests apply (`spec/value-resolution.md`, Range, step and allowed). An
  input's `range` and `step`, `allowed` or `steps` load and are checked: only quantity and
  integer inputs take `range` and `step`, only `length` inputs `allowed` and `steps`; a step is
  positive, and so is its SI value (a step that rounds to 0 is a load error, clarified
  2026-12-11); a range is not reversed, an angle writes all or none of its bounds and step in
  `deg`, `allowed` holds no value twice, and a segment starts at or after the previous one's
  end. A `default` that fails its test is a load error at `default`. `evaluate` and `flex`
  test each value given, in input id order, at `#/inputs/<id>`, before derived values; each
  value a non-shared `use` by `ref` binds is tested once every binding has evaluated, at
  `<site>#/inputs/<id>`, read at its binding. Codes: `range`, `step`, `allowed`; a value
  outside its range and off its step is `range`. The step test is exact: k is the nearest
  integer to the binary64 quotient (v - base) / step, and base + k × step is summed exactly
  and rounded once (Annex C item 38); a midpoint quotient, or a difference or quotient that
  is not finite, is off the step.
- `conformance`: `resolution.json` runs its flex and node cases: status, values, `uses`,
  checks, the diagnostic, and a node case's diagnostics as a set, are compared. All 198 cases pass. A node case whose edge targets a node it does not hold, that holds no `ref`, that has
  no `instance`, or that writes a bare real or a real that is not a finite decimal fails, as
  does a case without the `expect` member its status needs, even one that waits, and a failed
  case, flex or node, that expects `checks` when it failed at its inputs, before its checks. An
  expected real of an exact zero, `-0` included, reads as `+0`, as check-resolution.mjs reads
  it.
- `definition`: a stored quantity of `-0` is `+0` in the `sourceHash` preimage's `values` too
  (`spec/types-numerics.md`, T3); evaluation already read it as `+0`.
- `carrier` (new): an occurrence's composition (`spec/value-resolution.md`, Composition).
  `Composition::new` composes the occurrence and its type node through `inherits` edges, eight
  deep, a key two edges supply read from neither; `Composition::pin` reads its
  `ifcxparam::ref`. An occurrence with no `ref` anywhere is `CompositionError::Outside`.
- `definition`: `Definition::evaluate_node` resolves an occurrence's values (Resolution table,
  Stored values, Rows, V1 to V4): the stored-value checks of the type node and the
  occurrence's own keys, the type node's row, the type node's values against their value
  tests, every validation error reported as `NodeFailure::NotEvaluable`. A value an own key
  holds is tested at step 4, in input id order, and a failure names that key
  (`NodeFailure::Value`). List input values and catalog package rows remain unsupported. A definition, or version, other than the one the composition pins is
  `NodeFailure::OtherDefinition`.
- `spec/tools/check-resolution.mjs`: a well-formed `ifcxparam::ref` takes the schema's pin and
  digest patterns, so a version that is not SemVer is malformed (vector `ref-not-semver`); a
  catalog pins a package when it has a `package` member.
- `definition`: `revolve` loads, evaluates and bakes. `angle` is an angle; evaluation takes
  `angle`, `material`, then the profile, then tests `angle` against (0, 360 deg]
  (`revolveAngle`, at `angle`) and every outline point for x < 0 (`revolveProfile`, at
  `profile`), O7's order. The angle is tested even when the profile's `when` is false (ruled
  2026-12-11). The record is `{record: "revolve", profile, angle}`, the angle in radians.
- `kernel`, new: `Kernel::revolve`, with a default body, so an existing kernel keeps
  compiling, and `spec_revolve`, the `revolve` mesh of `spec/ops.md` with the sweep segments
  of Tessellation and the pinned trig. Bake rejects any other revolve mesh, as for `extrude`.
- `definition`: a solid with neither `material` nor `part` loads and takes the object's
  material: its records have no `part`, and its partition entry has no `part` and no
  `material` edge (Annex C item 47). A record-set key whose own solids mix split and unsplit
  is a load error at the first solid that mixes them, through `group`, `switch` and `repeat`;
  a mix that only a non-shared `use` merges in is the new evaluation error `mixedPartition`,
  tested after the last entry of the key, at the `ops` of the entry that mixed it.
- `definition`: an inline table whose columns all have the role `input` or `article`, with no
  `keys`, loads: `mustMatchRow` is a boolean, an `input` column names a declared input and its
  cells are `null` or literals of that input's type. An expression that reads such a table,
  and an `input` column of a material input, are unsupported. Mixed-role tables stay unsupported.
  `Definition::evaluate_node` compares a type node with them (`rowUnknown`, `rowAmbiguous`,
  `rowMismatch`).
- `definition`: slot inputs load. The `slot` type's `requires.inputs` take value types; a slot
  type there is a load error at it. A `default` is a slot value, `{definition, digest,
  values?}`, whose `values` hold typed literals. The resolver supplies the candidate it names,
  which is parsed and read but not loaded, so a cycle through slot defaults does not recurse at
  load; each slot default's candidate resolves once per root load. The load checks of the default against it
  (`spec/value-resolution.md`, Slots and nested values) are `slotClass`, then `slotRequires`,
  at `/inputs/<id>/default`; then for each `values` member in id order one of `slotBound`,
  `undeclaredKey`, `valueType` and `enumMember`, at `/inputs/<id>/default/values/<input id>`.
  A candidate that does not resolve, or resolves to another id or version, is not checked at
  load: evaluation resolves it again. A literal of an enum other than the input's is
  `valueType`. A type of release 1.2 in `requires.inputs` is read as an input's own type
  is: a load error when the document's `language` is earlier than 1.2, and unsupported
  otherwise. An inline table's `input` column of a slot input is unsupported, as
  one of a material input is.
- `definition`, new: `Definition::evaluate_with` and `Document::flex_with`, which find each slot
  candidate through a resolver; `evaluate` and `flex` find none, so an instance with a slot
  value in effect is `unresolved` there. Step 4 (`spec/evaluation.md`, Canonical order) walks
  every definition the expansion can reach, every branch included, with the slot values in
  effect: the instance's own, given in stored form, the slot values inside their `values`, and
  each slot input's `default`. Each candidate loads once per pin per evaluation. One that does
  not resolve, resolves to another definition or fails to load is the new `Failure::Slot` (kind
  `load`) with that code and the slot path of the slot naming it (`frame`, `frame.bracket`,
  `leaf/frame`); so is a failed load check of a `default`, or of a slot value inside one, that
  loading did not check. Its diagnostic carries the instance's slot key that holds the pin as
  `attribute`, with a `pointer` inside it, or else `path` to the member of the evaluated
  definition's `default`; a `default` of a definition a `use` or a slot value reaches gets
  neither. The carrier checks of a slot value the instance gives are validation errors on its
  input, a `values` member's with the new `ValidationError::pointer` and `Diagnostic::pointer`
  (`/values/bracket/values/zz`); a struct literal of either needs the new field. A slot value's
  pin and digest take the wire schema's `pin` and `digest` forms, else it is `valueType`. A
  value set on a slot that is not a slot value leaves the slot unset, so the `default` it
  overrides is not resolved. Then a chain of uses that returns to a definition through a slot
  value is the new `Failure::SlotCycle`, with the slot path of that chain and the instance's
  slot key that selects it, and `limitUseDepth`, `limitUseCount` and `limitCost` count each slot
  use with its candidate (`spec/limits.md`), as the new `Failure::Charge`, whose diagnostic
  carries as `attribute` the one slot key of the instance such that, with that slot's uses
  counted as at load, a charge with that code would pass. A later charge may still fail then,
  under its own key where exactly one qualifies for it. A slot input holds only a presence
  marker, which `isSet` reads; its `sourceHash` `values` member is `{"definition": "<id>",
  "values": {...}}`, its `values` stored as the candidate declares its inputs (a `default`'s
  typed literals in stored form, SI for a quantity, an enum's member id), with every pin inside
  `values` reduced to its id at any depth (Ruling 2), `{}` for a slot value without `values`,
  and `null` when unset. A candidate that loads as unsupported is `Failure::Unsupported` under
  the slot path (`s#/representations/0/ops/0/emit`).
- `definition`: a non-shared `use` by `slot` expands the candidate in effect at its use site
  (`spec/evaluation.md`, step 6): its `at`, then the slot, `unsetInput` at the op's `slot` when
  it is unset, then the bindings, then the value tests of the nested inputs in input id order. A
  nested input takes its binding, else the slot value's `values` member, else its default
  (`spec/value-resolution.md`, Resolution table, Use site); a slot value nested in `values` sets
  the candidate's own slot. A value test of a member of the slot `default`'s `values` fails at
  the nested input with `at` the member, under the site of the definition that declares the
  `default`; one of a slot value the instance gives is the new `Failure::SlotMember`, whose
  diagnostic carries the slot key as `attribute` and the member's `pointer`
  (`/values/knob/values/projection`). The site enters `sourceHash` `uses` with the candidate's
  evaluation digest.
- `definition`: a `use` by `ref` binds a nested slot input with a bare reference to a slot
  input of the parent (`"= frame"`), which passes the parent's slot value in effect over the
  nested `default`; any other binding of a slot input is a load error at the binding (ruled
  2026-12-11, `spec/value-resolution.md`, Slots and nested values). Step 4 checks the passed
  value against the nested slot input and names its candidate by the nested slot path; its key
  and each member get one diagnostic however often it is passed, the first in table order, and
  a charge or `slotCycle` through the candidate names that key. A value
  test of a passed member reports as the parent's: `Failure::SlotMember` on the key that holds
  it, or `at` the parent's `default` member. An unset parent slot is `unsetInput` at the
  binding.
- `conformance`: a `load.json` case may carry a `bundle` of the canonical definitions its uses
  name.
- `definition`: a non-shared `use` by `slot` loads. `slot` names a slot input of the
  definition; a binding of `values` names an input of the slot's `requires.inputs` and types as
  it, since the candidate is known only at evaluation (ruled 2026-12-11, `docs/spec-sketch.md`,
  `use` and slots). A binding of an enum input is
  unsupported, as for `ref`. At load a slot use counts 0 in Uses(d) and its own members in
  Cost(d), and adds no level to Depth(d) (`spec/limits.md`). A use of a slot input that failed
  to load reports nothing more.
- `definition`: `polygon` profiles load, evaluate and bake. `points` is a list of 2D points,
  each a list of two lengths, at most `limitPoints` (10,000) of them, a load error past it.
  Evaluation tests its conditions in O7's order at `points`: fewer than 3 points, two equal
  points (`polygon`), a point or the signed area not finite, an extent e whose 2 × (e × e)
  overflows (`nonFinite`, ruled 2026-12-11 on O7), zero area, the new
  self-intersection test (any contact between two edges, ruled 2026-12-11 on O3) and ear
  clipping (`polygon`). The record holds the outline, its closing point dropped and
  counter-clockwise. The self-intersection test and ear clipping are charged to the
  kernel-steps watchdog, 10,000,000 steps per instance over every use it expands; a trip is
  the new `Failure::Pending` at `points`, which writes no marker; its diagnostic has the new
  `Diagnostic::pending` set and a flex report lists it under `pending`. Ear clipping skips corners already known not to be ears, so it gives the
  text's triangles at a fraction of the work: a comb of 3,000 points takes under half the
  budget.
- `definition`, new: `Resolve`, `Definition::load_with` and `Document::load_with`. A non-shared
  `use` by `ref` loads: the resolver supplies each pinned definition, in either form, and it
  loads before the document that uses it, once per pin however many sites use it. A pin found
  nowhere is `unresolved` and one that resolves to another id or version `pinMismatch`, at
  `ref`; a definition that fails to load is reported at `ref` with its own error's code, and a
  cycle through `ref` is a load error there, found before the depth bound however long it is.
  A cycle is found by `<id>@<version>`, whatever the digests. Each binding of `values` types as
  the nested input it binds; a binding of a nested enum input is unsupported. A shared
  use in a `repeat`'s body requires 1.1 and fails to load in a 1.0
  document. A use with both `ref` and `slot` resolves no pin. Depth(d) past `limitUseDepth` (8)
  and Uses(d) past `limitUseCount` (4,096) fail to load at `#`. Uses(d) and Cost(d) count each
  use whose `ref` names a pin and that has no `slot`, and its definition, also when the pin
  resolves to nothing that loads or the use's other members fail: by the bounds the
  definition's load reached, or as a definition without uses when there is none. A use in the body of a keyless `repeat`, and
  whatever an op that fails to load holds, count nothing. In Depth(d) a pin on a cycle
  counts as a definition without uses, so a deeper chain beside a cycle still fails
  `limitUseDepth`. A nested definition past a limit by its own bounds fails the root with that
  code at `#` rather than at `ref`, unless a `repeat` of `max` 0 or an op that fails to load
  holds the use (Depth aside, which neither changes).
  `Definition::load` and `Document::load` resolve nothing, so a `use` there is now the load
  error `unresolved`, where it was `unsupported`.
- `definition`: a non-shared `use` expands. After its `at` and its bindings in input id order,
  the nested definition's derived values and checks run at its use site, then the ops of its
  entries with the key of the entry holding the `use` (identifier and view), each entry's
  `when` first; nested entries of other keys and nested envelopes are not merged (ruled
  2026-12-11). Unbound nested inputs read their defaults, built once per definition, so a use
  costs its bindings and not its definition's inputs. A material left at its default URI is
  written `{"uri": ...}`, also where a `use` binds it on to another; in a flex case a root
  material, left at its default or given as a URI, is `{"uri": ...}` too, where it was
  `{"ref": <URI>}`. Its part inherits no
  material node (V5, H7); an optional material with no default is `unsetInput` where a solid
  reads it. The records of one part, nested ones included, name one material: a record whose
  part holds another, `{ref}` against `{uri}` or two different values, is the new evaluation
  error `partMaterial` at its path (ruled 2026-12-11). The
  records carry the use's frame and those around it, and `path` under the use site: the use
  id, `:<key>` for each enclosing keyed `repeat`, nested sites joined by `/`
  (`handle:sash1#/representations/0/ops/0`). A nested evaluation error is reported at its
  field path under the site, and a failed nested check as the new `Failure::NestedCheck`.
  `limitRecords` counts the records of the whole instance. `sourceHash` `uses` maps each site
  to its definition's evaluation digest and the derived record's `dependencies.uses` to its
  document digest. A nested definition that names `handedness` puts it in the context. The
  value tests of nested inputs wait for value resolution.
- `definition`: `repeat` loads and evaluates. `count` must type as an integer and `key` as a
  string at load, computed or not (Annex C item 58); `max` is an integer literal up to
  `limitRepeat` (10,000), past which loading fails with `limitRepeat`. The index is bound in
  `key` and `body` only, as an integer. At evaluation the repeat's `at` comes first (E4), then
  `count`, which outside `0..max` is `repeatCount`; then each index in order, its key first: a
  key outside `[A-Za-z0-9_.-]{1,64}` is `malformedKey` and one equal to an earlier key of the
  same repeat is `duplicateKey`, both at `key`. A `use` or `element` in the body of a repeat
  without `key` is a load error at its `op`. `keyKind` takes `ordinal`; any other value is
  unsupported until Annex C item 42 lists the set.
- `definition`: a definition whose Cost(d) (`spec/limits.md`, The static recurrence) passes
  `limitCost` (10,000,000) fails to load with `limitCost` at `#`, next to any other load error.
  A string literal of n code points counts 1 + n / 64 nodes. Every op weighs 1 until the M1a
  kernel weights land (provisional), which bounds nested repeats over ops that emit nothing.
- `definition`, new: `Failure::Limit`, a limit metered per instance, with no path. An instance
  that emits more than 100,000 records fails with `limitRecords`.
- `expr`: `Scope::with_repeat_index` rejects an index equal to an enclosing repeat's
  (`duplicateName`, Annex C item 46), where it replaced it. The scope it returns shares the
  namespace instead of copying it, so a definition with many inputs and many repeats loads in
  memory linear in its size. Two scopes are equal when their names match and their repeat
  indices match in nesting order.
- `definition`: `group` and `switch` load and evaluate (`spec/ops.md`, Structure). The ops of a
  definition load into an op graph, and evaluation expands it into flat records in the
  canonical order, each record's `frames` its own `at` and then each enclosing op's `at`,
  innermost first. A `switch` evaluates its `at` right after `when`, then `on`, then the case
  it selects; a member with no case gives an empty result. Every case is checked at load: a
  case key that is not a member of `on`'s enum, or an `on` of another type, is a load error.
  Op ids are unique through nested ops.
- `definition`: a profile's `when` loads and is evaluated after the solid's `depth` (O1); false
  gives an empty result. A profile op outside a `profile` member is a load error at its `op`
  (O5), where it was unsupported.
- `definition`: loading and evaluating nested ops no longer recurse, so ops nested to the JSON
  depth limit load on a 1 MB stack.
- `jcs`: parsing, writing and cloning a `Value` no longer recurse, and neither does turning a
  source document into canonical form, so a `use` and its definition, each nested to the JSON
  depth limit, load and expand on a 1 MB stack on Windows too. Dropping a `Value` still
  recurses, about 1 KB of stack per level in a debug build, and so does comparing two deep
  `Value`s with `==`, about 1.6 KB per level of objects (961 KB at 600 levels on aarch64
  macOS).
- `conformance` (unstable feature): the `limits.json` document cases run, at load only: a
  document loads as either form, and a load error passes when one of its diagnostics has the
  code the outcome names and the case's own limit did not trip. Cases whose document needs
  `repeat`, `use`, `polygon` or lookup tables wait, and so do a document case that expects an
  evaluation error and the canonical-depth `limitJsonDepth` cases. `NotYet::Loader` is gone.

## 0.3.0 (2026-12-11)

Breaking: `Definition::load` reports every load error; `Stamp` loses `tolerance`; evaluation
digests drop every `label` and `description`; expression text that wrote a unit, an
unspaced `/` or `.` and a name that is also a unit lowers to a different node, whether that name
was a field (`2 m.s`), a declared name or a lambda variable (`1 l/s` or `2 m/(s)` with an
input `s`, `2 m/K.x` with an enum `K`, `map(xs, s => 2 m/s)`); such text whose run is no unit
(`1 deg/s`, `1 m/s/s`, `1 W/m2.K`) no longer loads; `Node` is a struct of a `NodeKind` and a
span; `Error::at` is replaced by `Error::span`; `Error` displays `code at 4..5: message`
(UTF-16 offsets), not `code at byte 4: message`, and an `EvalError` with a span and no path
displays `code at 4..5: message`;
`EvalErrorCode::registry_code` returns a `&'static str`; an expression that reaches an
unsupported construct gives `Failure::Unsupported` where it gave `Failure::Evaluation` (or
`Failure::Check` in a root check); and a wire AST with an enum member under a lambda whose
variable is the enum's name no longer loads (`ErrorCode::ShadowedEnum`);
`LoadError::Invalid`, `Failure::Evaluation` and `Failure::Unsupported` have a new field `source`,
so a pattern that names every field needs `..` (ifc-lite's `rust/wasm-bindings`
`ifcx_param_slice.rs` matches `Failure::Evaluation { code, path, at }`).

- `document`, new: the document API of ADR 0020 (D1, D16). `Document::load` takes a definition
  document as JSON text in source form (`form: source`, `=` expression text and JSON values in
  expression positions, lowered by position) or canonical form (canonicalised first, so any
  bytes load), and fails with every `Diagnostic`. `Document::canonical` gives the canonical
  bytes; for the basin example they equal the reference tools' lowering. `Document::describe`
  lists inputs (type, default, `range`, `step`, `allowed`, `steps`, `displayUnit`, ...), derived
  values, checks and representations. `Document::flex` evaluates with typed-literal values over
  the defaults (a material takes its default URI when left out, V5) and gives the records and
  `sourceHash`, each derived value, every root check's outcome (a failed check no longer hides
  the others) and the diagnostics. `Diagnostic::to_json` and `report` write the spec's
  diagnostic members with a message, and `unsupported` apart from the failures. Known gap: a source
  document meets the canonical schema only once every expression lowers, so a schema failure
  shows only when no other load error remains.
- `definition`, new: `SourceSpan`, where an error sits in a source document's expression text:
  the JSON Pointer of the string (an array item, `/x/1`, or a property's `expr`) and its `Span`.
  `LoadError::Invalid`, `Failure::Evaluation` and `Failure::Unsupported` carry one for a
  definition loaded from source form, from lowering, typing and evaluation alike; canonical
  documents have no text and carry none.

- `definition`: `Definition::load` returns `Err(Vec<LoadError>)`, every load error of the
  document sorted by field path, by the pointer's UTF-16 code units (E2, Annex C item 92); never
  empty. A failure in one member no longer stops the members beside it, and an expression that
  reads a name whose declaration failed is not checked again. Parsing, non-canonical bytes and a
  schema failure still stop loading and are reported alone. `LoadError::Unsupported` now marks
  only the member it names: loading goes on past it. New: `LoadError::path`. Known gap: a
  document the schema rejects reports the first schema failure only.
- `definition`: a solid with a `part` and no `material` is a load error at its `material` (Annex
  C item 47; it was `Unsupported`). An `at` or a port `frame` with only one of `axis` and
  `refDirection` is a load error at the missing one (item 72; it was `Unsupported`). A solid with
  neither `material` nor `part` stays `Unsupported`: it takes the object's material, which the
  slice does not evaluate.
- `definition`: one id grammar, `[A-Za-z][A-Za-z0-9_]*` other than `true` and `false`, for every
  id (Annex C item 46): inputs, enums and their members, derived values, tables, ops, checks,
  ports, envelopes and anchors. Upper-case ids such as `DN` and `B600` now load; a leading `_`
  or a non-ASCII id is a load error. `Scope::declare` and `Scope::declare_enum` apply it to every
  name they declare.
- `definition`: a port `phases` above 3 is `portPhases`, as one below 1 already was.
- `conformance`: `Kind::Load` runs `spec/vectors/load.json`, the load error vectors.
- `expr`: expression text takes a compound unit after a numeral, glued with no whitespace inside
  it: `1 l/s` is one litre per second, `2 W/(m2.K)` one unit, and `1 l / s` divides by the name
  `s` (lowering rule 6, amended 2026-12-11). A `/` or `.` continues the unit only when a whole
  unit part follows, so `2 m/a` still divides and `2 mm.x` is still a field. A run that is not a
  unit (`1 m/s/s`, `1 deg/s`) is the new `ErrorCode::UnknownUnit`. A unit name followed by `(`
  is a call, so `2 m/min(3, 4)` divides by the call. `2 m/K` with an enum `K` now loads, where a
  bare enum name was an error.
- `expr`: `to_text` writes a quantity whose dimension has no named unit of factor 1 with a
  compound unit (`0.005 m3/s`) of base unit names. Among nodes that load, `NoTextForm` remains
  only for a dimension whose printed form passes 64 unit names, which text written with derived
  units can reach (`1 W.W.W.W.W.W.W.W.W.W.W.W.W.W` prints as 66 names).
  ADR 0020 D15 now reads that every AST that loads has a text form when each literal's dimension
  fits in `limitUnitNames` unit names in the printer's form (amended 2026-12-11); literals past
  that keep loading.
- `expr`: an enum member in a wire AST under a lambda whose variable is the enum's name is the
  new load error `ErrorCode::ShadowedEnum`, since text cannot write it.
- `expr`: `EvalErrorCode::Unsupported` maps to the new registry code `unsupported`; every
  `EvalErrorCode` now has one, so `registry_code` returns `&'static str`.
- `definition`, new: `Failure::Unsupported`, for an expression that reaches a construct the crate
  does not implement yet. It was `Failure::Evaluation` with code `evaluation`, or
  `Failure::Check` in a root check.
- `definition`, new: `LoadError::registry_code`, `unsupported` for `LoadError::Unsupported`.
- `expr`: expression-text offsets reach typing and evaluation (ADR 0020 D5). `Node` is now a
  struct: `kind`, the former enum as `NodeKind`, and `span`, the new `Span` of its text, set by
  lowering from text and `None` from JSON; nodes compare by kind only. `Error::span` replaces the
  byte offset `Error::at`, and the new `EvalError::span` follows it: the token or node a lexing
  or parsing error stops at, or the innermost node with a span for a typing or evaluation error.
  Offsets count UTF-16 code units from the leading `=`, as JavaScript and CodeMirror do.
  `lower` errors carry a span where they carried `at`. A `Definition` loaded from canonical JSON
  has no spans; one loaded from source form through `document` reports them as a `SourceSpan`.
- `expr`: typing errors name the unit of a quantity type: `length (m)`, `quantity (m3/s)`, in
  place of `Q(m^1)`.
- `hash`: `evaluation_projection` removes every `label` and `description` member wherever it
  stands, an op's and a derived value's included; an entry of an id-keyed map named `label` or
  `description` (an input, a derived value, a table column or cell) stays (Annex C item 45). A
  definition with such members gets a new evaluation digest and `sourceHash`; the example
  definitions have none, so no determinism pin moved.
- `definition`: `Stamp::tolerance` and the derived record's `tolerance` are gone (Annex C item
  20); `Stamp::evaluator` is `<name>@<semver>` (item 21), which `record-1.schema.json` now checks.
- `definition`, new: `stale_marker`, `Failure::marker` and `BakeError::marker`, the
  `ifcxparam::stale` value a writer sets: `stale` with the marker reason `stale`, or `failed`
  with the registry code, `checkFailed` for a failed check (Annex C item 41).
- Not in the crate yet: a slot value's pins in the `sourceHash` `values` member and the body
  key's `slots` (rulings 2 and 3 of #31). The loader rejects slot inputs and `use`, so neither
  can arise; `spec/tools` implements both, with vectors.

## 0.2.1 (2026-12-07)

An additive API change: the `block` and `extrude` mesh that bake checks is now stable.

- `kernel`, new: `spec_mesh`, the mesh `Kernel::extrude` must return for its arguments, or
  `KernelFailure::Rejected` for a cap with no ear. Bake compares each kernel mesh with exactly
  this, so a kernel can return it unchanged.
- `conformance`: `mesh_rules` is deprecated in favour of `kernel::spec_mesh`.

## 0.2.0 (2026-12-07)

This release adds expression evaluation, hashes and the slice evaluator: a definition in the
slice subset loads, evaluates, bakes through a `Kernel` and writes its derived record. Every
case of `numerics.json` and `builtins.json` passes.

- `kernel`, new: the `Kernel` trait, the proposed seam to a mesher, with `Outline`, `Mesh` and
  `KernelFailure`. Provisional: it has one method, `extrude`, the only kernel op the slice emits;
  `difference`, `union` and clip planes join it with boolean records.
- `definition`: `Definition::load` rejects a `Clearance` representation entry in a definition
  that declares envelopes, at its `identifier` (Annex C item 56).
- `conformance`: `mesh_rules` gives the mesh `spec/ops.md` (Solids) fixes for a `block` or
  `extrude`, the mesh a `Kernel` must return.
- `definition`: `Evaluation::bake` gives the baked children of an evaluation through a `Kernel`:
  one per material partition entry, the solids concatenated in record order, each point placed
  through the record's frames and rounded to 10^-6, with `usd::usdgeom::mesh`, an envelope's
  invisibility, the `material` edge (none for an envelope), the outputDigest and the baked node path. The kernel runs
  in the canonical order: representation entries in definition order, then envelopes in UTF-16
  id order. It fails with `BakeError`: `nonFinite`,
  `LimitOutput` (1,000,000 points or 64 MiB of mesh bytes per instance, the bytes of
  every mesh counted before any is built), a kernel rejection or a kernel mesh other than the one `spec/ops.md`
  (Solids) fixes, points and triangles in that order (no registry code yet, provisional), `Pending` when the kernel stops
  on a watchdog, `ChildName` for a baked child name two partition entries share or a name
  holding `/` (provisional), or `Internal` for a bug in the crate. `Evaluation::derived` writes the derived record of an occurrence
  from a `Stamp` (the composed node's `inputsHash`, the evaluator name, the tolerance): the
  ports are now evaluated and kept, in the object frame and SI, a frame without axes written
  with the object axes and an empty label kept.

- `definition`, new: the slice evaluator. `Definition::load` takes a canonical definition
  document's bytes and types the subset the slice evaluates: inputs other than slots, enums,
  derived values, checks, Body and Clearance entries with `block` and `extrude` ops (rectangle,
  rectangleHollow, circle and circleHollow profiles), frames, block envelopes, ports and
  anchors. A construct of a release later than the document's `language` is a load error, a
  frame with `rotate` included (1.3); anything else outside the subset is
  `LoadError::Unsupported`, which makes no claim that the document is valid.
  `Definition::evaluate` resolves stored values (`undeclaredKey`, `nullValue`, `valueType`,
  `enumMember`, `missingMaterial`), runs the checks, and gives an `Evaluation` with the
  procedural records, the material partition and the `sourceHash` preimage and digest. It fails
  with every validation error of the given values, the first failing check, or an evaluation
  error (`interval`, `nonPositiveSize`, `hollowWall`, `nonFinite` at a profile whose outline
  point is not finite or at `#/inputs` for a value the `sourceHash` preimage cannot hold,
  `frameAxis`, `portPhases`, or the code an expression raises, `evaluation` when it has none),
  in the spec's canonical order: a derived value's error takes effect only
  where an evaluated expression reads it. The ports, the properties and the `ifc.occurrence`
  attributes are evaluated after geometry; the ports are kept for the derived record, the
  others not yet. A slice limit of a decided rule: a solid's
  `material` must be a material input (Annex C item 47). An `at` states `axis` and
  `refDirection` together (item 72, decided). Known gap: the value tests (`range`, `step`, `allowed`,
  `steps`) are not applied, so a value outside them evaluates and gets a `sourceHash`; the
  spec makes such an instance not evaluable. `Definition::load` checks every
  document against the canonical definition JSON Schema first (`spec/wire-schemas.md`, Use): a
  hand-written interpreter for the keywords the schemas use, each `pattern` a small matcher, no
  new dependency. It rejects an `ifc` attribute outside the class's settable-attribute
  allowlist and a literal enumeration value that is not a member in a schema covering the class
  (`spec/settable-attributes.md`; which schema is provisional, open item 7). The crate carries
  copies of the two schemas and of `settable-attributes.json`, which tests keep equal to the
  spec's.
- `hash`: `inputs_hash`, the `inputsHash` of a composed node, or an `InputsHashError`.
- `conformance`: `run_with` takes the definition documents the cases name. The runner computes
  `inputsHash` and, for a definition in the slice subset, `sourceHash` and the worked examples of
  `records.json`; 49 hash cases pass, up from 36, and 5 record cases, up from 2. A case whose
  definition the vectors do not hold, or which needs more than the subset, waits.
- `hash`, new: the digests of `spec/hashes-records.md`. `digest` is SHA-256 over bytes, written
  `sha256-` and 64 lowercase hex digits; `value_digest` takes a value's RFC 8785 bytes, so a
  parsed canonical document's document digest. `evaluation_projection` and
  `package_evaluation_projection` remove metadata at the stated locations and reduce pins to
  ids; `output_digest` hashes a baked node's own attributes, its `ifcxparam::baked` marker left
  out, with its `inherits` map (`output_preimage` gives that preimage). `identity_uuid` is
  UUIDv5 in the identity namespace and `baked_node_path` the baked node path of an
  outputDigest. SHA-256 and SHA-1 (UUIDv5 only) are written here in integer arithmetic; no
  dependency is added.
- `conformance`: the runner checks every digest of `hashes.json` and computes the evaluation and
  package projections, embedded node names and paths, and outputDigest preimages, paths and
  markers from each case's inputs. 36 cases pass, up from 1. A scenario passes when the cases it
  names pass and compare as stated; the `inputsHash`, `sourceHash` and body key cases wait for
  stamps.

- `expr`: `evaluate`, the expression evaluator. It takes a `Typed` tree and `Values`, the values
  of the names in scope (inputs, unset ones included, other names and tables), and gives a `Val`
  or an `EvalError` whose `EvalErrorCode` is a registry code of kind evaluation (`nonFinite`,
  `divisionByZero`, `sqrtNegative`, `integerOverflow`, `roundToStep`, `unsetInput`,
  `lookupMiss`, `limitString`), with a field path the caller sets. `limitString` caps results
  of `concat` and `format`, and strings read from inputs or returned by `lookup`; a value bound
  with `Values::value` (a derived value, `handedness`, a repeat index) is read uncapped. Integer results are exact and range-checked; quantity results are binary64 with no
  `-0`; `sin`, `cos`, `tan` and `atan2` come from `math`; `format` rounds the exact decimal of
  its argument. At the depth limit, `evaluate` itself fits in a 1 MiB stack in a debug build.
  `format` may build a result two code points over the string cap before it rejects it.
- `expr`: `evaluate_metered` and `LookupMeter` meter `limitLookup`: each `lookup` charges
  R × (K + L) units before it scans, and a charge past what is left is
  `EvalErrorCode::LimitLookup`. The limit is per instance, so the caller keeps one meter for an
  instance's expressions; `evaluate` meters nothing.
- `conformance`: the runner evaluates every case of `numerics.json` and `builtins.json`; all 271
  pass, up from 99, and none is left not yet decidable. It also evaluates the `Limits` expression
  cases of `limitString` and `limitLookup`, the latter in their scope with a `limitLookup` meter.
  A `Limits` case's `scope` is shape-checked, and a case expecting an error this crate does not
  raise waits once its expression lowers and types. When its own `scope` fails to declare, a
  load case waits and an evaluation or validation case fails. `NotYet::Evaluator` is removed.
- `expr`: lowering and typing report the last three expression limits under their own codes,
  new `ErrorCode` variants: `DigitsLimit` (`limitDigits`) for a numeral or `q` of more than 400
  digits, `UnitNamesLimit` (`limitUnitNames`) for a unit string of more than 64 unit names on
  both sides of its `/` together, and `ExponentLimit` (`limitExponent`) for a dimension exponent
  outside ±(2^31 − 1) in a `lit` node or a typing result. These were `InvalidValue`,
  `MalformedNode` or `Type`, or not bounded. The old bound of 64 names whose factor is not a
  power of ten on each side of the `/` is gone; the new count is stricter.
- `conformance`: every `Limits` expression case passes, 23 up from 18. The four subnormal
  `rule-1` cases of `lowering.json` are now `limitDigits` load errors, since an exact subnormal
  midpoint cannot be written in 400 digits. `subnormal-near-tie`, 400 digits just below a
  subnormal midpoint, keeps a double-rounding case, and `tie-even-down` and `tie-even-up` add
  ties to even among normal numbers.

## 0.1.0 (2026-12-06)

First release. It covers the load side of the expression language: lowering, typing, printing,
load errors and the values lowering alone decides. Expression evaluation follows in a later
release; until then 172 of the 271 expression suite cases (`numerics.json`, `builtins.json`) are
not yet decidable.

- `expr`: lexer, parser, lowering and printer for expression text (`spec/grammar-and-lowering.md`);
  units, compound units and type rules (`spec/types-numerics.md`, `spec/builtins.md`); error
  codes mapped to the spec's registry (`spec/error-codes.md`).
- `jcs`: the RFC 8785 canonicaliser every hash is taken over, with the spec's JSON nesting limit.
- `math`: the fdlibm reference math library of ADR 0004 (`sin`, `cos`, `tan`, `atan2`).
- `conformance`, behind the unstable `conformance` feature: the runner for the vector files of
  `spec/vectors`. It runs the cases this crate decides and reports the rest as not yet decidable,
  with what each waits for.
