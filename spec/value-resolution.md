# Value resolution

M0 deliverable 6 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is normative for v1.0 in the sense the [spec sketch](../docs/spec-sketch.md) gives
Part 1. It says where each input value of an instance comes from, which carrier rules value
resolution checks, and what each failure is. MUST and MUST NOT are used as in the sketch's
conventions. The error codes are in the [registry](error-codes.md); the order in which failures
are reported and the diagnostic format are in [Evaluation order and diagnostics](evaluation.md).
Points the maintainer decided on 2026-12-07 are under [Decisions](#decisions).

Value resolution is the first part of [step 4](../docs/spec-sketch.md#steps): it runs after the
definition has loaded and before the reserved `handedness` context and, from v1.1, the [declared
contexts](context.md#binding) are bound.

## Terms

* The **instance** is the top-level instance being evaluated: an occurrence. A generated child is
  resolved at its use site, never from its own node ([Generated children](#generated-children)).
* A node's **own** attributes are its attributes after layer composition
  ([Layering](../docs/spec-sketch.md#ifcx-carrier)), before `inherits`. An attribute is
  **inherited** when an `inherits` edge of the node supplies it: each edge supplies the composed
  attributes of the node it targets. The **composed** node holds the inherited attributes with the
  own ones over them.
* The **type node** of an occurrence is the node its `*Type` edge targets
  ([Types and occurrences](../docs/spec-sketch.md#ifcx-carrier)).
* The **resolved keys** of a node are `ifcxparam::ref`, `ifcxparam::row`, `ifcxparam::catalog`
  and the value and slot keys of the pinned definition's `definitionKey`
  ([Stored values](../docs/spec-sketch.md#stored-values)). Value resolution reads no other key, but for
  `bsi::ifc::prop::TypeName` and the properties it [compares with a row](#catalog-fields-of-a-row).
* An input is **unset** when no source in the [resolution table](#resolution-table) supplies a
  value, which happens only to an input without a default, that is an optional one.

## Resolution table

Each declared input of the pinned definition resolves to the first source in its row that
supplies a value. The pinned definition is the one the composed `ifcxparam::ref` names.

| Target | Input | Sources, highest first | Also |
|---|---|---|---|
| Occurrence | instance-scoped | own key; key inherited from the type node; `default` | |
| Occurrence | type-scoped | key inherited from the type node; `default` | an own key is `typeOverride` |
| Type node | any scope | key of its composed node; `default` | |
| Use site | any scope | the `use` op's `values` binding; the slot value's `values` (a `slot` use only); `default` of the nested input | a slot value that sets an input the `use` binds is `slotBound` |
| Flex case | any scope | the case's `values`; `default` | [Flex cases](#flex-cases) |

A key is a source when the node holds it, whatever its value; a key whose value is invalid makes the
instance [not evaluable](#stored-values), it never falls through to the next source. A slot input
resolves the same way, through its slot key. Even an optional material input needs a value key on the carrier
([Materials](../docs/spec-sketch.md#inputs)): its `default` is a dictionary URI, which is not a
value, so a material input that no key in its occurrence's [resolution table](#resolution-table)
row supplies, or a type-scoped one no key of its type node's composed node supplies, is
`missingMaterial`, reported on the type node for a type-scoped input and on the occurrence
otherwise. A material input that a flex case does not set, or that a use site neither binds nor
sets, reads its `default` URI ([V5](#decisions)), or is unset when it has none (an optional one):
a flex case and a non-shared use site have no node, and resolution never reads a
[generated child](#generated-children)'s keys.

Rows and tables are not sources. A row reaches resolution only through the value keys a writer
wrote on the type node when it expanded the row
([Expanding a type node](../docs/spec-sketch.md#expanding-a-type-node) step 3), and `lookup` never
supplies an input value ([Tables](../docs/spec-sketch.md#tables-and-data-packages)). A data
package's rows never override a type node's keys; with `mustMatchRow` they are compared with them
([Rows](#rows)).

An occurrence's own `ifcxparam::ref` that differs from its type node's well-formed one is
`typeOverride` on that key ([V4](#decisions)); an equal one is not. The type-scoped
override rule needs a type node. An occurrence that holds `ifcxparam::ref` but inherits no type node,
and is not a type node either, resolves every input from its own keys, whatever its scope
([V3](#decisions)).

## Composition

The occurrence's `ifcxparam::ref` is read from its composed node, through any edge, as the sketch's
[pinned node](../docs/spec-sketch.md#glossary) says. Every other inherited resolved key is read only
through the type node: a value, slot, row or catalog key that another `inherits` edge of the
occurrence supplies is not a source, though it still conflicts with the type node's. A key inherited
from several levels up is held by the node that has it as an own attribute; every diagnostic on it
names that node.

Composition follows `inherits` edges at most 8 deep, counted from the occurrence. Three faults of the edges
leave nothing to resolve (Annex C item 188):

| Code | The edges | Reported on |
|---|---|---|
| `limitInherits` | go more than 8 deep, on any path from the occurrence; a cycle always does | the occurrence |
| `inheritsMissing` | name a node that is not there | each node in the composition with such an edge, once |
| `typeAmbiguous` | of the occurrence have two or more names that end in `Type`, whether or not they name one node | the occurrence |

Each is a validation error with `node` and no `attribute`, and the instance is not evaluable. A tool SHOULD name the
edge in its message. `limitInherits` stands alone, since the rest of the composition is not known. The other two
are reported together, and with either value resolution stops: it reports nothing else.
A missing node may be the one with the `ref`. So with `limitInherits` or `inheritsMissing`, value resolution
applies to the object when a node at most 8 edges from it, itself included, holds an `ifcxparam::` key. Any other
object is outside value resolution, whatever its edges name.

A writer MUST NOT let two `inherits` edges of one node supply the same attribute
([Layering](../docs/spec-sketch.md#ifcx-carrier)). When two edges of a node in the occurrence's
composition, the occurrence or any node it inherits from, supply the same resolved key, equal
values or not, that node has `inheritsConflict` for that key, and value resolution reads neither
value: it checks neither, and the key is absent from that node's composed attributes. The conflict
is reported even where the node holds the key as its own attribute, which it then reads. A key the
occurrence's type edge and another of its edges both supply is not read by the occurrence; the type
node is still checked on its own composed node. No
`missingMaterial` follows from a key a conflict removed from what the occurrence reads through the
type node, or from the type node's composed node. Without a well-formed composed `ref`, value
resolution stops with the `ref` conflicts,
plus `valueType` on the node that holds the `ref` when there is one and no `ref` conflict names it.
Otherwise conflicts are reported with the other diagnostics.
But for those faults, value resolution applies to an occurrence when any node in its composition holds `ifcxparam::ref`,
a conflict having removed it or not; this is wider than the sketch's pinned node, which needs the
composed attributes to hold it. Any other occurrence is outside value resolution. An own
attribute replaces an inherited one whole; a later layer replaces an attribute whole, never merging
its members.

## Stored values

Each value or slot key of the occurrence's own attributes and of the type node's composed node is
checked against the input it names, in the pinned definition, and reported on the node that holds
it as an own attribute. A key on a node gets at most one diagnostic in all of value resolution,
apart from those on a slot value's `values` members ([Slots](#slots-and-nested-values)) and a
`rowNoMatch` for each table ([Rows](#tables-that-check-themselves)): the first
that applies of `inheritsConflict`, this table, [Rows](#rows) and the type node's
[range test](#range-step-and-allowed). In this table the order is:

| Code | The key |
|---|---|
| `undeclaredKey` | names no declared input, or names an input of the other family: a value key naming a slot input, a slot key naming any other input |
| `nullValue` | holds `null`; a writer MUST NOT write `null` into a typed attribute |
| `valueType` | holds a value of another JSON type than its input's stored form (below) |
| `enumMember` | holds a string that is not a member id of the input's enum |
| `notNfc` | holds, for a string input, a string that is not in Unicode NFC |
| `typeOverride` | is an own key of an occurrence that has a type node, and names a type-scoped input, or is `ifcxparam::row` or `ifcxparam::catalog`, equal to the type node's or not, or is a `bsi::ifc::prop::TypeName` that differs from the type node's (Annex C item 176) |

Stored forms ([Stored values](../docs/spec-sketch.md#stored-values)): a JSON number for a quantity;
for an integer input, an integer within ±(2^53 − 1); `true` or `false`; a string; for an enum, a
string; for a material, an object whose one member `ref` is a string; for a slot, an object with
`definition`, a pin `<id>@<version>`, `digest`, a document digest, and optionally `values`, an
object, and no other member. An `ifcxparam::ref` that is not `{definition, digest}` with a pin and a
document digest, an `ifcxparam::row` that is not a string, and an `ifcxparam::catalog` that is not an
object, or whose `package` and `digest` are neither both absent nor a pin and a document digest,
breaks the [core schema](wire-schemas.md#core-schema); value resolution reports it as
`valueType` on that key, on the occurrence's own keys as on the type node's, and with a malformed
composed `ref` resolves nothing else ([Composition](#composition)). A key left by an input id that a
later version removed is `undeclaredKey`; value resolution never migrates ([Migrations](#migrations)).

Each of these, and every other diagnostic this file names that is neither an evaluation error nor
a load error (the step 2 outcomes and a slot candidate's load errors are load errors:
[registry](error-codes.md#resolution)), is a validation error of the node that holds the key
([Error kinds](../docs/spec-sketch.md#error-kinds)).
The sketch says an invalid type node and a type-scoped override leave the instance
[not evaluable](../docs/spec-sketch.md#instance-status); every other one does too, and a reader shows
the stored body with a diagnostic (Annex C item 52). Value resolution reports all of them, and the instance is not evaluated.

A writer MUST store a string value, a key and a pin in NFC. A reader compares and hashes the text as
it is stored and never normalises it, and a stored string value that is not in NFC, one in a slot value's
`values` included, is the error `notNfc`: it looks the same as a text that it does not equal. Input,
member and row ids, definition keys and pins are ASCII by their grammars, so the rule bears on string
values. A material's `ref` is a node path, so it is written as the file writes that path. An embedded document is
[canonical](evaluation.md#the-graph), so text in it that is not in NFC is the load error `notNfc`
(Annex C item 156).

## Range, step and allowed

A resolved value is tested against its input's `range` and `step`, `allowed` or `steps` by the
[step test](../docs/spec-sketch.md#inputs). Codes: `range` for a value outside its inclusive range
or, with `steps`, in no segment; `step` for one off its step or its segment's step; `allowed` for
one not in `allowed`. A value outside its range and off its step is `range`. Where each value is
tested:

| Value | Tested | Failure |
|---|---|---|
| A `default` | at load | load error |
| A cell of an `input` column | when the definition loads, or its catalog package is checked against it | load error (Annex C item 136) |
| A key of a type node | once, on the type node | validation error of the type node; its occurrences are not evaluable |
| An own key of an occurrence | step 4 | evaluation error of the instance |
| A value inherited from the type node | never again: tested on the type node | |
| A nested value from a binding or a slot value's `values`, the slot `default`'s included | when step 6 expands the `use` | evaluation error of the top-level instance |
| A flex case value | as an own key of an occurrence, whatever the input's scope | the case's `error` |

A `step`, a segment's included, is positive as an exact decimal (the schema's `positiveDecimal`),
and its SI binary64 by lowering rule 2 must be positive too: a step whose SI value rounds to 0,
such as 10^-330 m, is a load error at the `step`, as a zero step is (clarified 2026-12-11).

A binding is evaluated when step 6 expands its `use`, whether or not the nested definition reads
the input it binds: the value test and the child's stored values both need it. An error in a binding
is an evaluation error of the instance.

## Unset and optional inputs

Reading an unset input is the evaluation error `unsetInput`, except as the argument of `isSet`
([`isSet`](builtins.md#isset)), which is false exactly when the input is unset. Expanding a `use` whose `slot` names an unset slot input
reads it, and so is `unsetInput`. An optional input with a default is never unset, so `isSet` of it
is true. An unset input enters `sourceHash` `values` as `null`
([Hashes](hashes-records.md)).

A `null` cell, and one a row leaves out, writes no value key, so the input is unset. Only an input without
a default takes one ([Tables](../docs/spec-sketch.md#tables-and-data-packages)). A `null` cell never stands
for `null` on a node, which is `nullValue`.

## Rows

`ifcxparam::row` names the row a writer expanded into a type node. It changes no resolved value.
Value resolution uses it to check the type node, by these rules ([V1](#decisions))
where the sketch is silent:

1. **Which table.** The row is found in the catalog package the type node pins in
   `ifcxparam::catalog` (`package`, `digest`) when it pins one, and otherwise in the definition's
   inline tables that have `rows`. A row id found in none of them is `rowUnknown`, one found in more
than one table is `rowAmbiguous`, both on `ifcxparam::row`. With a pin no inline table is searched,
   and the package stands for the definition's catalog table, whose `mustMatchRow` holds for it. The
   package loads first, whether or not the type node names a row ([Data
   packages](evaluation.md#data-packages); Annex C item 152).
2. **`mustMatchRow`.** When the table that holds the row declares `"mustMatchRow": true`, each
   `input` column is compared with the type node's composed value key of the input the column
   names: a cell that is not `null` matches a key whose value equals the cell in SI (a quantity's
   double bit for bit, an enum member's id); a `null` cell matches only an absent key. Each input
   whose key does not match is `rowMismatch`, reported on that value key, or on the type node when
   the key is absent. Strings are equal code point by code point, as for
   [`==`](types-numerics.md#operators) and `lookup`. A cell is in NFC, since its document is, and a stored string that is not is an error of its
   own ([Stored values](#stored-values)). A key a conflict removed
   is not compared. Cells of material and slot inputs give the type node its value and are not compared.
3. **No row.** A type node without `ifcxparam::row` is compared with no named row, also under
   `mustMatchRow`; its values must still be those of [some row](#tables-that-check-themselves).

The values of a type node, and those an occurrence resolves to, are also not those of
[another row](#tables-that-check-themselves) than the named one, with or without `mustMatchRow`. A
`rowUnknown`, `rowAmbiguous` or `rowMismatch` on the type node makes it invalid, so its occurrences are
not evaluable.

### Tables that check themselves

A table with `input` columns rejects input values that match none of its rows, whether or not the
type node names one and with or without `mustMatchRow` (Annex C item 83). The rules below are
Annex C items 153 to 155 and 157.

1. **What is compared.** The resolved value of each input that has an `input` column, its default
   included; a material and a slot are not compared, and a table with no other `input` column has
   nothing to check. A `null` cell stands for unset.
   Values compare as under `mustMatchRow`. A table that does not hold the row the type node names has
   only to have some row that matches; of the one that does, rule 6 says more.
2. **Which tables.** Each inline table of the definition, by itself, and the catalog table with the rows
   of the package the type node pins. No other package of the family is read: a row that only another
   one holds needs a type node that pins it. In a definition with a catalog table, a type node that pins
   no package is `catalogMissing` on `ifcxparam::catalog`, and its row is not looked up. So is an
   occurrence without a type node, since only a type node pins a package.
3. **Which nodes.** An occurrence whose own values match no row is a validation error, and its last valid
   geometry stays. The type node is checked with the values its composed node gives, those of
   instance-scoped inputs included. When it leaves *open* an instance-scoped input the table compares,
   giving no value for it, that table does not check the type node, since an occurrence may still complete a
   row (item 157). An occurrence is checked, with all the values it resolves to, when it holds an own key of
   an input the table compares, when its type node leaves one open, or when it has no type node. A type node
   without an occurrence that leaves one open has no error.
4. **The diagnostic** is `rowNoMatch`, one for each table and node, with the `path` `#/tables/<name>`.
   Its `attribute` is the first value key, in input id order, that the node holds itself and the table
   compares, else `ifcxparam::ref`. When the node inherits a compared value, the message SHOULD name the
   node that holds it.
5. **After the other checks.** A table does not check the type node when a key it compares has another
   diagnostic on the type node, or `inheritsConflict` on the occurrence. It does not check the occurrence
   when such a key has another diagnostic on either, or when an own value it compares fails its
   [value test](#range-step-and-allowed), which step 4 reports. A `rowNoMatch`, of this table or another and
   whatever key it names, is no such diagnostic: after one on the type node the occurrence is still checked.
   No table checks either after `rowUnknown`, `rowAmbiguous` or `rowMismatch`.
6. **Another row** (Annex C item 155). The order number of an object comes from the row its type node names, so
   a node whose values are those of other rows of that table is `rowMismatch`. The table checks the type node
   and the occurrence under the conditions of rules 3 and 5, before any other table does. Each compared
   input whose value is not the one of the named row is one error, on its value key: on the occurrence when
   it holds the key itself, else on the node the type node has the key from, or on the type node when no
   node holds it. An object that is resized keeps its last valid geometry. The message names the first
   matching row in name order, so that a tool can offer to change the type to it. An instance-scoped input that the
   type node leaves open is an occurrence's to set and is no error. When only such inputs differ, the
   occurrence is valid, and a reader SHOULD warn, naming the table and that row. The warning has no code.
7. **Nested definitions.** Each inline table of a definition is checked when step 6 expands a `use` of it,
   after the value tests of the use and before anything else of the nested definition. The first that
   matches no row, in name order, is the evaluation error `rowNoMatch` at `#/tables/<name>` under the use
   site. A nested catalog table is not checked, because a `use` pins no package.

A flex case has no node, so its own values are checked against no table; those of its uses are.

### Catalog fields of a row

A type node holds in `ifcxparam::catalog` what its row says of the product
([Catalog fields](../docs/spec-sketch.md#ifcx-carrier)), and beside it the row's name and `property` cells. The
order number is the product's identity, so all of it is compared with the row on every type node
(Annex C items 175 and 176):

1. **What is compared.** The members `articleNumber`, `gtin`, `gln`, `status`, `successor`, `validFrom`,
   `validTo` and `text` with the cells of the product's columns, and `accessories` with those the type node's
   values, defaults included, select in the row
   ([Accessories](../docs/spec-sketch.md#tables-and-data-packages)). The row is the one `ifcxparam::row`
   names, of an inline table or of the package pinned, with or without `mustMatchRow`. A column the table
   lacks and a `null` cell give no member. Nor does a type node that names no row have any.
2. **Name and properties.** Where the type node names a row, `bsi::ifc::prop::TypeName` is the row id, and the
   target property of each `property` column is the cell in stored form, or absent when the cell is `null`.
   Without a row neither is compared.
3. **The diagnostic** is `catalogField` for each member, name or property that is missing, extra or different;
   a stored `null` is there. For a member it is on `ifcxparam::catalog`, with the `pointer` `/<member>`, and
   else on the key that differs, without one. It is on the node that holds the key, or on the type node when
   none does. A difference anywhere in `accessories` is one, at `/accessories`.
4. **An accessory the row does not offer** is `accessoryNotOffered` on the value key of the input that selects
   it, one for each input, or on the type node when the default does. `accessories` is then not compared.
5. **After the other checks.** Nothing is compared when `ifcxparam::row` or `ifcxparam::catalog` has another
   diagnostic on the type node, or `inheritsConflict` on the occurrence, or after `rowMismatch`. After a
   `TypeName` that is there and different nothing else is, since either of the two names may be the wrong one.
   The accessories are not looked at after a `rowNoMatch` of the type node, nor when the value key of an input
   that selects one has another diagnostic.
6. **On an occurrence.** An own `ifcxparam::row` or `ifcxparam::catalog` of an occurrence that has a type node
   is `typeOverride`, whatever it holds, or `valueType` when malformed, and hides no error of the type node.
   An own `bsi::ifc::prop::TypeName` that differs from the type node's is `typeOverride` too, with or without
   a row, unless the type node holds none or its own has another diagnostic; an equal one is allowed. One
   that another `inherits` edge of the occurrence supplies is `inheritsConflict` on the occurrence in the
   same cases, whether or not the occurrence has its own, and an equal one is allowed there too. An
   occurrence may hold its own value of a publisher's property, as IFC lets an occurrence override its type,
   and it is not compared.

`manufacturer`, `uri`, `disclaimer` and `ifcxparam::classification`, which come from the definition, are not
compared here.

Value resolution checks a type node only for an occurrence that has it. An error on a type node that no
occurrence uses is not found by any rule on this page, so no reader may take such a type node as checked.

## Slots and nested values

A slot input resolves to a slot value by the [resolution table](#resolution-table). The slot value
names its candidate, a document resolved and loaded as [steps](../docs/spec-sketch.md#steps) 2 and 3 say.
A candidate is a document: it loads or fails by itself, never depending on a node's values. An
instance whose candidate fails to load, is unresolved or is not pinned is not evaluable, with the
code the [registry](error-codes.md#resolution) gives. That rule and these carrier checks apply whether or
not step 6 expands a `use` of the slot. The carrier checks apply to every slot value of the type
node's composed node and of the occurrence's own attributes that passes
[Stored values](#stored-values), on the node that holds it, whether it is the value that resolves
or one an own key overrides:

| Code | The slot value |
|---|---|
| `slotClass` | names a candidate whose `class` differs from the slot input's `class` |
| `slotRequires` | names a candidate that lacks an input of `requires.inputs` with that exact type or a port of `requires.ports`, or whose enum for such an input lacks a member of an enum that a `use` op naming this slot binds to it, any `use` in the definition, in any branch (Annex C item 150) |
| `slotBound` | has a `values` member that sets an input which a `use` op naming this slot binds, any `use` in the definition, in any branch |
| `undeclaredKey`, `valueType`, `enumMember`, `notNfc` | has a `values` member that names no input of the candidate, or holds a value that is not that input's stored form |

The diagnostic names the slot key, and for a `values` member the JSON Pointer
`/values/<input id>` within it. The key gets at most one of `slotClass` and `slotRequires`, in
that order, and each `values` member at most one diagnostic, in table order. A slot `default` is
not on a node; its checks are load checks of the definition that declares it, outside this file.

At each expanded `use`, the nested inputs resolve by the Use site row of the
[resolution table](#resolution-table), bindings evaluated in the parent scope, and a nested
definition's own uses resolve the same way at their use sites.

A nested enum input takes the id of the member its binding gives, a member of an enum of the parent
([Structure](ops.md#structure)).

A `use` by `ref` may bind a nested slot input. The binding is a bare reference to a slot input
of the parent, as `"= frame"`; any other binding of a slot input is a load error (`load`) at the
binding. It passes the parent's slot value in effect whole, its candidate and `values`, so the
nested slot input's `default` does not apply. Step 4 runs the carrier checks of the passed value
against the nested slot input's type, on the node that holds it, or as load checks of the
`default` that holds it, and names its candidate by the nested slot path (`leaf/frame`). The key
and each `values` member still get at most one diagnostic, the first in table order whichever
slot gives it, and the uses of a candidate it passes count as that key's for a per-instance
charge and `slotCycle` ([Diagnostics](evaluation.md#diagnostics)). A test of
a member of its `values` is reported as one of the parent's slot value would be: on the key that
holds it with its `pointer`, or with `at` the parent's `default` member. When the parent's slot is
unset, the binding is `unsetInput` at the binding when step 6 expands the `use`, as reading any
unset input is (ruled 2026-12-11, [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 121).

## Material nodes

A material is stored as `{"ref": <path>}`, the path of its [material node](../docs/spec-sketch.md#inputs). That
node may be in another layer than the value, so a layer that lacks it is not at fault. Once all layers that a
reader opens are composed, the reader MUST warn of each stored material whose `ref` names no node (Annex C
item 191):

1. **Which.** A value key that holds the stored form of a material, and each such form in the `values` of a slot
   key, at any depth. Neither needs the definition.
2. **Where.** On the node that holds the key as an own attribute, once, however many nodes inherit it. The
   warning names the node, the key and the path in `ref`, and for one in a slot value its JSON Pointer
   within the key's value.
3. **Effect.** None. It is no error and has no code. The value is valid, the instance evaluates to the same
   geometry, and [`sourceHash`](hashes-records.md#sourcehash) holds the path as it stands. A baked part's
   `material` edge to the same path gives no warning of its own. One other check does read the node: a generated
   child's material at its default URI is compared by the URI in that node, so there a missing node is
   `childValue` as well ([Generated children](#generated-children), rule 3).

## Generated children

A generated child carries output, not overrides
([`use` and slots](../docs/spec-sketch.md#use-and-slots)). Value resolution never reads the value or
slot keys stored on a generated child: the child's values are those its use site resolves. A child
whose stored keys differ from the values its use site resolves breaks the writer's MUST, a
validation error `childValue` of the child, which only an evaluating validator finds. An evaluating
writer rewrites them with the child's other outputs ([no partial writes](evaluation.md#no-partial-writes)).
The child of an `element` (1.1) pins no definition and stores no values, so `childValue` is never raised on it.

A validator that evaluates the instance checks each child in the file, at its
[generated path](transforms-identity.md#generated-identity), and the children of that child in turn
(Annex C item 187):

1. **The definition.** The child's own `ifcxparam::ref` is the pin of the definition that the use places. When
   it is missing or another, `childValue` is on that key, and the value and slot keys of this child are not compared.
2. **The values.** The child holds one key for each input that has a value at the use site, one at its default
   included, and none for an unset input. `childValue` is on each value or slot key of the definition's
   `definitionKey` that is missing, extra or different; a `null`, an id that is no input and a key of the wrong
   family are extra. Numbers compare as doubles, and `-0`, which canonical JSON writes as `0`, equals `0`.
3. **A material** compares by the path in `ref`. One whose resolved value is a default URI is stored as a node whose own
   `bsi::ifc::material` has that `uri`, whichever node that is ([V5](#decisions)).
4. **A slot value** compares whole: `definition`, `digest` and `values`, which may be left out when there are none,
   here and in a slot value within `values`.

Other attributes, the keys of another `definitionKey` among them, are not compared here. A child that the file lacks is not
`childValue`, and its own children are then not checked. A use whose `when` is false has no child, so a node at its path is not looked at.
The error is one of the child. It never keeps the instance from being evaluated, and its stored body is still shown.

## Migrations

Value resolution never applies a migration. An instance resolves against the definition version
its composed `ifcxparam::ref` pins, and nothing else. A migration runs only in an explicit upgrade,
which writes its result as a new IFCX layer
([ADR 0011](../docs/adr/0011-versioning-distribution-and-resolution.md)); the upgraded node then
resolves under its new pin as this file says. A key that an upgrade did not migrate, such as one for
a renamed input id, is `undeclaredKey` under the new pin. The migration format is Annex C item 18;
the order in which an upgrade applies migrations is [V2](#decisions).

## Flex cases

Flex cases run without the carrier: no node, no type node and no row, so no check of
[Composition](#composition), [Stored values](#stored-values) or [Rows](#rows) applies, and no
`missingMaterial`. Inputs resolve by the Flex case row of the [resolution table](#resolution-table),
and values are tested as [Range, step and allowed](#range-step-and-allowed) says
([Flex cases](../docs/spec-sketch.md#flex-cases)).

## Decisions

The maintainer decided each item on 2026-12-07. Each is in
[Annex C](../docs/spec-sketch.md#annex-c-open-items) with the number given.

| Id | Annex C | Point | Decision |
|---|---|---|---|
| V1 | 88 | Rows: which table `ifcxparam::row` names when several tables have rows; a row id found in none; a type node without `row` under `mustMatchRow`; what a `null` cell matches; comparing material and slot cells | the [Rows](#rows) rules |
| V2 | 89 | The order in which an upgrade applies migrations (format: item 18) | the definition and a data package are versioned apart, so their migrations form two chains: first the definition's input migrations, version by version from the old pin to the new in ascending SemVer order, then the package's row migrations, version by version from its old pin to its new in the same order; each version's list in its order; then the new layer resolves as this file says |
| V3 | 90 | An occurrence that holds `ifcxparam::ref` and inherits no type node, which is not a type node either | its own keys resolve every input, whatever its scope, as on a node with no type node to override; vectors do not use one |
| V4 | 90 | An occurrence whose own `ifcxparam::ref` differs from its type node's: a re-pin, an error or allowed | `typeOverride` on the occurrence's `ifcxparam::ref`; an equal own `ref` is not an override |
| V5 | 90 | The value of a material input that a flex case does not set, or that a use site neither binds nor sets; and, at a shared use, how `childValue` compares that URI, or one a binding passes on, with the material node path the generated child stores ([Materials](../docs/spec-sketch.md#inputs)) | its `default` URI, or unset when it has none (an optional one; clarified 2026-12-11, as a flex case has no `missingMaterial`); a vector's `values` and `uses` write it, and any such URI a binding passes on, as the URI string, the one place a URI stands for a material; `childValue` compares that URI with the URI of the material node the generated child stores ([Generated children](#generated-children)) |

## Vectors

[vectors/resolution.json](vectors/resolution.json) holds the fixture bundle for this file and for
[Evaluation order and diagnostics](evaluation.md); that file's [Vectors](evaluation.md#vectors)
section defines the format.
