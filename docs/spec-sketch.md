# ifcx-param spec sketch

This is a design sketch, not yet a specification, but it governs where documents differ, except
where a file under [spec/](../spec/README.md) replaces one of its sections. It fixes the names,
keys, hash preimages and rules the [ADRs](adr/README.md) use and shows them on worked examples. The
M0 deliverables not yet under spec/, among them the remaining conformance vectors, are open; the M0 [milestone](implementation.md#milestones) has no date. Written
deliverables live under [spec/](../spec/README.md); a section whose text moved there keeps its
heading here and links to it. An ADR records a decision and its reasons. Full example files are in
[examples/](examples/README.md).

**Conventions.** Part 1 is the proposed normative text for v1.0, except its examples and its rows
for later releases ([Release](#definition-documents)). Example files are illustrative; the core
schema descriptors they carry are copies of the [core schema](../spec/wire-schemas.md#core-schema).
Parts 2 and 3 are design direction and the annexes are
informative. Every rule in Part 1 names its consequence, one of the [error kinds](#error-kinds).
Duties on writers, readers, validators and exporters use MUST and MUST NOT as in BCP 14 (RFC 2119,
RFC 8174) when, and only when, they appear in capitals. Placeholders and undecided rules are listed
in [Annex C](#annex-c-open-items).

## Releases

The Release columns of this sketch's tables give the release of each construct
([Release](#definition-documents)); the [README](README.md#releases) summarises the releases in
plain words. Part 2 covers v1.1; Part 3 gives direction for v1.2 and v1.3. A document declares its
release in `language` ([Definition documents](#definition-documents)). Annex A holds worked
examples, Annex B observations about other implementations and Annex C the open items.

## Glossary

| Term | Meaning |
|---|---|
| definition | A JSON document that describes one parametric object: inputs, logic, geometry, interface. |
| data package | A JSON document that holds one table's rows outside a definition (`kind: "package"`). |
| source form | A document with expressions written as text that starts with `=`. Authors write this. |
| canonical form | A document with expressions as AST nodes, serialised as RFC 8785 bytes. Published and pinned. |
| lowering | The fixed translation from source form to canonical form ([Lowering](#lowering)). |
| document digest | SHA-256 of a canonical document's bytes. A pin names a document by `id@version` plus this digest. |
| procedural record | A geometry record an op emits, which the bake meshes: by the [mesh rules](../spec/ops.md#meshes), or through a kernel for a boolean. |
| canonical record | A procedural or derived record serialised as RFC 8785 bytes under the [record schema](../spec/hashes-records.md#procedural-records). |
| segment-count rule | The rule that fixes how many segments each curved op's mesh has ([Tessellation](#tessellation)). |
| evaluation digest | SHA-256 of a definition without the metadata listed under [Hashes](../spec/hashes-records.md). |
| type node | The IFCX node for one product type: class, pin, values, catalog fields. |
| occurrence | A placed instance that inherits a type node and carries the baked geometry. |
| instance | An occurrence or a generated child: the unit that is stamped. Errors in a generated child belong to its top-level instance ([Error kinds](#error-kinds)). |
| derived record | `ifcxparam::derived` on an occurrence: hashes, dependencies, ports, evaluator. |
| stamp | The hashes `inputsHash` and `sourceHash`, the digest of the bake profile and the dependency list in a derived record ([Hashes](../spec/hashes-records.md)). |
| stale, failed, pending, not evaluable, current, unverified | Instance statuses ([Instance status](#instance-status)); `stale` and `failed` are also stored markers. |
| cut pending | See [Hosts and cutting](#hosts-and-cutting). |
| baked node | A node holding evaluated geometry, addressed by the digest of its content. |
| bake profile, effective profile | The representation identifiers a project stores, such as `Body` and `Clearance`; the part of them one definition declares ([Bake profile](#ifcx-carrier)). |
| use site | The name path of a nested definition inside its parent, repeat keys included (`handle:sash1`). |
| port | A typed connection frame on an object, such as a drain outlet. |
| envelope | A box of space an object needs, such as room to operate or maintain it, or the round cut-out a recessed product needs ([Envelopes](#envelopes)). |
| supplied mesh | A triangle mesh the publisher supplies, named by its mesh digest and placed by the `mesh` op ([Supplied meshes](#supplied-meshes)). |
| flex case | A stored test: input values plus the derived values and check results they must produce. |
| frame convention | The declared origin and axes of the object frame, for example `etim-mc`. |
| `handedness` | The reserved context, `normal` or `mirrored` ([Mirroring](#use-and-slots)). |
| value key | The attribute on a node that holds one input's value ([Stored values](#stored-values)). |
| pinned node | A node whose composed attributes hold `ifcxparam::ref`: a type node, an occurrence that inherits one, or a generated child. |
| candidate | The definition a slot value names, tested against the slot input's `requires`. |
| static cost bound | The weighted cost of a definition, computed at load ([Limits](../spec/limits.md#the-static-recurrence)). |
| per-file limit | A limit in a Per file row of [Limits](../spec/limits.md#watchdogs-and-per-file-limits). |
| watchdog | A non-deterministic limit: memory, kernel steps or wall time ([Limits](../spec/limits.md#watchdogs-and-per-file-limits)). |
| diagnostic | A message a tool reports to its user ([Error kinds](#error-kinds)). |
| file bundle | The IFCX files being composed, with the documents they embed. |
| content-addressed cache | A local store of documents keyed by their document digest. |
| writer, evaluating writer | A tool that writes IFCX files holding ifcx-param keys; an evaluating writer also evaluates definitions. |
| reader, evaluating reader | A tool that reads such files; an evaluating reader also evaluates definitions. An ifcx-param reader is a reader that applies this sketch's rules. |
| loader | The part of a reader or writer that resolves, checks and loads documents ([steps](#steps) 1 to 3). |
| validator | A tool that checks a file against this sketch's rules and reports what breaks them. |
| exporter, viewer | A tool that writes IFC from a file ([export mapping](export-ifc4.md)); a reader that displays a file. |
| kernel | The geometry library that computes the mesh of a `difference` or `union`. |
| party, layer | A party is a person or organisation that writes files; a layer is one IFCX file in a composed stack. A party's own layers are those it writes; the writer of an instance's layer is the party whose layer holds its derived record or, when no layer holds one, the party that writes the topmost layer with an opinion on the instance's node. |

# Part 1. ifcx-param v1.0

Rows and members marked 1.1 or later are described in Parts 2 and 3. A document that declares
`ifcx-param/1.0` and uses one is a load error ([Release](#definition-documents)), so a v1.0
implementation can skip them.

## Error kinds

A failing rule in Part 1 has one of these consequences. A watchdog or a per-file limit is not an
error; it leaves instances pending ([Limits](../spec/limits.md#watchdogs-and-per-file-limits)).

* A *load error* means the document cannot be used at all: a loader rejects it, and nothing that
  pins it is evaluated.
* An *evaluation error* fails one instance, and none of its outputs is written ([step 9](#steps)). An
  error while evaluating a generated child is an evaluation error of the top-level instance that
  generates it. The [error code registry](../spec/error-codes.md) lists the evaluation errors, and
  [Evaluation order and diagnostics](../spec/evaluation.md) says how they propagate.
* A *validation error* means a file or a node breaks a carrier rule, and a validator reports it
  against that file or node. An instance whose node fails a validation rule that value resolution
  or evaluation checks is not evaluable: a reader
  shows its stored body with a diagnostic, and the file is not rejected
  ([Annex C](#annex-c-open-items) item 52).
* A *lint warning* is reported; nothing fails.

One failure has one kind. A load error never depends on a node's values, except `meshUnresolved`
for a supplied mesh whose digest is computed from values ([E2](../spec/evaluation.md#decisions)),
which leaves only the instance that places the mesh not evaluable
([Supplied meshes](#supplied-meshes)). A validator that
evaluates reports an evaluation error of a node as a validation error of that node. An evaluation
error or a rejected value while expanding a type node is a validation error of that type node
([step 7](#expanding-a-type-node)). A file that breaks a writer MUST is a validation error unless
the rule states another kind.

Every failure but a failed check, which raises none ([Flex cases](#flex-cases)) and whose `failed` marker carries `checkFailed`, has a code in the
[error code registry](../spec/error-codes.md);
[Evaluation order and diagnostics](../spec/evaluation.md) says which failure an instance reports
and how a tool locates it. No carrier key holds a diagnostic in v1.0.

## Definition documents

Every document declares `form` (`"source"` or `"canonical"`), `kind` (`"definition"` or
`"package"`) and `language` ([Release](#definition-documents)), and is identified by `id` and
`version`. A `form` or `kind` outside these values is a load error. A definition's members fall
into layers. [Hashes](../spec/hashes-records.md) lists the metadata the evaluation digest leaves out.
Every member but these five is optional, `class`, `inputs` and `representations` included
([Annex C](#annex-c-open-items) item 72).

| Layer | Members | Release |
|---|---|---|
| Identity | `form`, `kind`, `id`, `version`, `language`, `class`, `manufacturer`, `uri`, `classification`, `frameConvention`, `licence`, `outputGrant`, `disclaimer` | 1.0 |
| Parameters | `enums`, `inputs`, `tables` | 1.0 |
| Context | `context` ([Context](../spec/context.md)) | 1.1 |
| Logic | `derived`, `checks`, `datums` (1.1) | 1.0 |
| Output | `representations`, `interface` (`anchors`, `ports`, `envelopes`, `outputs` (1.1), `voids` (1.1), `label`, `description`), `properties`, `ifc` | 1.0 |
| Metadata | `migrations`, `flex`, `label`, `description` | 1.0 |

The id is `<dns-name>/<path>` (lowercase; DNS labels `[a-z0-9-]`, path segments
`[a-z0-9][a-z0-9-]*`), and `version` follows Semantic Versioning 2.0.0; any other id or version is a
load error. `licence` and `outputGrant` are optional on a definition and required on a data package
([Data packages](#tables-and-data-packages)); a data package that lacks either, or a document in which either
is `null`, is a load error. Their values are defined in
[ADR 0018](adr/0018-licence-and-output-grant.md) and move into this text as a closed set after the
M1b legal review ([Annex C](#annex-c-open-items) item 27).
`manufacturer` names the publisher as it should appear on schedules. `uri` is a URL at which this
version can be fetched. Both are expected for publication, and a definition without them
gets a lint warning; they travel to every type node and export, and writing a type node from a
definition that lacks either is a validation error. `classification` is a list of
`{system, code, version?, uri?}`, copied to type nodes and exported with
`IfcRelAssociatesClassification`; ETIM product classes (EC) and modelling classes (MC) are different
systems (`ETIM`, `ETIM MC`). `disclaimer` is a localised text shown with the product; a localised
text is an object keyed by BCP 47 language tags. Every id (inputs, enum members, ops, derived
values, tables, enums, checks, ports, envelopes, anchors, datums (1.1), contexts (1.1) and table
rows) matches `[A-Za-z][A-Za-z0-9_]*` and is not `true` or `false`; any other id is a load error.
So the elbow's `DN` enum and the basin's `B600` row are valid
([Annex C](#annex-c-open-items) item 46). Inputs, derived values, tables, enums, datum
names (1.1) and context names (1.1) share one namespace, the shared namespace; a duplicate is a load
error. Op ids live in their own namespace; a duplicate op id is a load error.

**Release.** `language` is `ifcx-param/1.0`, `ifcx-param/1.1`, `ifcx-param/1.2` or
`ifcx-param/1.3`, in definitions and data packages alike; a missing or other value is a load error.
A construct's release is the Release column of the table that lists it, or the release in
parentheses after its name, such as `datums` (1.1); anything else Part 1 lists is 1.0. Every member
list is closed in every release. A document that uses a construct of a later release than it
declares, or one that no list allows, is a load error, whichever loader reads it. A document that
declares a later release than its constructs need gets a lint warning. A loader that implements
release N MUST reject a document that declares a later release (a load error) and loads one that
declares N or an earlier one under N's rules. In the [IFCX carrier](#ifcx-carrier), a record member or a key on an instance
whose release is later than the record's `language` is a validation error; the rule reads values on
nodes, never the schema descriptors a file carries.

## Expression forms

**Source form.** In a field that accepts expressions, a string that begins with `=` is expression
text; any other value is a typed literal. A literal string that must begin with `=` is written as an
expression: `"= \"=x\""`.

**Canonical form.** An expression position holds an AST node, an object whose only members are
`op` and `args`, or an object of a shape a [Member kinds](#member-kinds) row allows there (a frame,
its `rotate`, a mirror plane), each member in turn as that row says. Expression text or a typed
literal there is a load error. Typed literals appear only in literal-only members, written as in
source form: a quantity stays `{q, u}` ([Stored values](#stored-values)).

| Typed literal | Meaning |
|---|---|
| `{"q": "900", "u": "mm"}` | quantity; `q` is an exact decimal string (`-?[0-9]+(\.[0-9]+)?`: no exponent, no `+`), `u` a unit ([Units](../spec/types-numerics.md#units)), `1` for a dimensionless number |
| `2`, `true`, `"text"` | integer, boolean, string (NFC, code-point semantics) |
| `{"enum": "DN", "member": "dn25"}` | enum member |
| `{"uri": "…"}` | material reference by dictionary URI; only in a material input's `default` or a flex case's `values` |
| `{"definition": "<id>@<version>", "digest": "sha256-…", "values"?: {…}}` | slot value; only in a slot input's `default` or a flex case's `values`; `values` maps nested input ids to typed literals |
| `[0, -1, 0]` | a list; in an expression position it lowers to one `list` node ([rule 9](../spec/grammar-and-lowering.md#lowering)) |

Every AST node has one shape, `{"op": <name>, "args": [...]}`. Leaves are `lit` and `ref`. Operators
use their symbol as `op` (`+ - * / < <= > >= == != && || !`, `neg` for unary minus); functions use
their name ([Builtin catalogue](../spec/builtins.md#catalogue)); a list is `list`. A string in expression text uses JSON string
syntax and escapes ([lexical grammar](../spec/grammar-and-lowering.md#lexical-grammar)).

### Operators

The operator table, with precedence and associativity, is in
[Text grammar and lowering](../spec/grammar-and-lowering.md#operators).

### Typing

Moved to [Types and numerics](../spec/types-numerics.md): types, promotion, unification, operator
signatures and integer results.

### Lowering

Lowering is a pure function from source to canonical form. The text grammar and lowering rules 1
to 11 are in [Text grammar and lowering](../spec/grammar-and-lowering.md#lowering), which keeps
the rule numbers this sketch cites. Lowering writes every string of a document in NFC; a lone
surrogate anywhere is a load error, and so is an id or key that is not NFC. A structural member
holding expression text or an AST node is a load error ([Member kinds](#member-kinds)).

### Builtins

Moved to the [Builtin catalogue](../spec/builtins.md): every builtin with its release, overloads,
argument rules and result, `lookup` and `format` included.

### Numbers

Moved to [Types and numerics](../spec/types-numerics.md#binary64-arithmetic): binary64 arithmetic,
signed zero, `pow`, and the reference maths functions with their conformance vectors.

## Member kinds

Moved to [Wire schemas](../spec/wire-schemas.md#member-kinds): which members of each document
part are expression positions, structural or literal-only. The schemas there encode the table.

## Values, types and units

| Value type | Dimension | IFCX `dataType`, `quantityKind` | Release |
|---|---|---|---|
| `length`, `angle` | `{"m": 1}`, `{"rad": 1}` | `Real`, `Length`; `Real`, `Plane angle` | 1.0 |
| `area`, `volume`, `mass` | `{"m": 2}`, `{"m": 3}`, `{"kg": 1}` | `Real` with `Area`, `Volume`, `Mass` | 1.0 |
| `power`, `temperatureDifference` | `{"kg": 1, "m": 2, "s": -3}`, `{"K": 1}` | `Real` with `Power`, `Thermodynamic temperature` | 1.0 |
| `pressure`, `time` | `{"kg": 1, "m": -1, "s": -2}`, `{"s": 1}` | `Real` with `Pressure`, `Time` | 1.0 |
| `current` | `{"A": 1}` | `Real` with `Electric current` | 1.0 |
| `dimensionless`, `volumetricFlow`, `voltage` | `{}`, `{"m": 3, "s": -1}`, `{"kg": 1, "m": 2, "s": -3, "A": -1}` | `Real`, no `quantityKind`: IFCX has no kind for these | 1.0 |
| `integer`, `boolean`, `string` | none | `Integer`, `Boolean`, `String` | 1.0 |
| `{"enum": "<name>"}` | none | `String` holding the member id | 1.0 |
| `material` | none | `Object` `{ref: String}` holding a material node path ([Inputs](#inputs)) | 1.0 |
| `{"slot": {class, requires}}` | none | `Object` `{definition, digest, values?}` ([`use` and slots](#use-and-slots)) | 1.0 |
| `path`, `layerSet`, `profileSet` | none | specified in M3 ([Annex C](#annex-c-open-items) item 37) | 1.2 |

A quantity type's literal is `{q, u}`. Which units an input's literals take, and how a ratio or a
percentage is written, is in [Units of an input's literals](../spec/types-numerics.md#units-of-an-inputs-literals):
a `dimensionless` input's 0.35 is `{"q": "0.35", "u": "1"}`.

Inputs take these types; derived values and table columns take all but `material`, slots, `path`,
`layerSet` and `profileSet`. `point`, `vector`, `frame`, `list` and `record` are types of
expressions only: no input, derived value or column declares one.

### Stored values

Every quantity literal converts to its SI double by [lowering rules 1 and 2](../spec/grammar-and-lowering.md#lowering), wherever
it appears: in expressions, defaults, `range` bounds, steps, row cells and flex `values`. Values on
nodes are stored in SI, angles in radians. A *value key* is the attribute
`ifcxparam::value::<definitionKey>::<inputId>` that holds one input's value on a node; a slot
value sits under `ifcxparam::slot::<definitionKey>::<inputId>` ([key table](#ifcx-carrier)).
The `definitionKey` is derived from the definition id: reversed DNS labels joined by `.`, then
`::`, then the path segments joined by `.`; `example.org/sanitary/wall-basin` gives
`org.example::sanitary.wall-basin`. A stored value is a number for a quantity; an integer or
boolean as typed; a string in [NFC](../spec/value-resolution.md#stored-values); an enum member's id;
a point or vector as an Array of 3 Real; a frame as `{origin, axis, refDirection}`; a material as
`{ref: "<material node path>"}`; and a slot value as `{definition: "<id>@<version>", digest, values?}`.

### Units

Moved to [Types and numerics](../spec/types-numerics.md#units): the named units, compound units,
temperatures and the `deg` constant.

### Unset

Moved to [Value resolution](../spec/value-resolution.md#unset-and-optional-inputs): when an input
is unset, what reading one gives, and `isSet`.

### Enums

`enums` maps a name to its members, each a string id or `{id, code?, label?}`. Lowering writes every
member as an object, so `"dn15"` and `{"id": "dn15"}` give one canonical document. `code` is the
external value the member stands for, such as a catalog code (`"22"`), written where an export needs
a code. A new version may add members; removing or renaming one needs a migration and a new input
id.

## Definition members

### Inputs

An input has `type`, and optionally `default`, `range`, `step`, `allowed`, `steps`, `optional`, `scope` (`type` or
`instance`, default `type`), `schedulable`, `uri`, `portCode`, `part`, `displayUnit`,
`ifcProperty` ([Properties and IFC attributes](#properties-and-ifc-attributes)), `label` (localised),
`description` and `ui`. `ui` holds `enabled` and `visible`, and `group` and `order` for grouping and
ordering inputs in an editor; no other member ([Annex C](#annex-c-open-items) item 24). Values are stored in SI ([Stored values](#stored-values)); `displayUnit`
only sets how an editor shows them, and has the dimension of the type
([The unit a value is shown in](../spec/types-numerics.md#the-unit-a-value-is-shown-in)). A
`step` is positive; zero or a negative step is a load error, and so is one whose SI value rounds
to 0 ([Range, step and allowed](../spec/value-resolution.md#range-step-and-allowed)). A `default`, `range` bound or `step`
that is not a literal of the input's type is a load error. Only quantity and integer inputs take
`range`, a list of two bounds, and `step`; either on another input, or a `range` of another shape,
is a load error, and so is an angle input that writes some of its `range` bounds and `step` in `deg`
and others not. Range bounds are inclusive. A `range` whose first bound is greater than its second,
or a `default` outside its range or off its step (the step test below), is a load error. An input without a default that is not `"optional": true` is a load error. A
schedulable input without `uri` is a load error; its identity on schedules is `(uri, portCode?, part?)`:
`portCode` tells apart two inputs with the same `uri`, such as the drain diameter of port 1 and
port 2. `part` does so where one property gives several inputs: `min` or `max` for an end of a range, `x`, `y`
or `z` for a coordinate of a point. Another `part` is a load error ([Annex C](#annex-c-open-items) item 166).

A `uri` says that the input holds the same value as the property it names, in that property's meaning. A length
or a coordinate is measured in the definition's own frame, so an importer whose source has another origin or
other axes converts it first. An input that holds only a part of the property's value says so with `part`; one that
holds something else, such as the middle of a range, has no `uri` for it.

Input types are the rows of the [value-type table](#values-types-and-units); any other type
is a load error.

**Step test.** Range bounds are compared in SI. A stored SI value v is on its step when the exact
value base + k × step, rounded once to binary64, equals v. Base is the range's lower bound, or 0
without a range; k is the integer nearest to (v − base) / step, that quotient computed in binary64
from the SI doubles of v, base and step. When that quotient lies exactly midway between two
integers, or v − base or the quotient is not finite, v is not on its step. Each binary64
operation is correctly rounded, so every implementation finds the same k; where v, base or v − base
is large in step units, that rounding can make an exact multiple fail. The binary64 quotient is rounded once to the nearest integer k,
and the exact base + k × step once to binary64 ([Annex C](#annex-c-open-items) item 38). Base and step enter the
exact sum in SI, each as its exact decimal times its unit's exact factor, so they may use
different units. In `deg`, the exact sum is taken in degrees and converted by
[lowering rule 2](../spec/grammar-and-lowering.md#lowering). Integer inputs compare integers. [Step 4](#steps) applies this test
to stored values. With step 0.2 m and no range, 1.4 m is on its step: k is 7, and 7 × 0.2 taken
exactly is 1.4, which rounds to v, while 7 × 0.2 in binary64 is 1.4000000000000001.
[Testing a step exactly](#testing-a-step-exactly) shows how a check can compare a step in integers.

**Allowed values and segmented steps.** A `length` input may instead declare
`allowed`, a non-empty list of literals of its type, or `steps`, a non-empty list of segments
`{range, step}`, each member as for the input. An input declares at most one constraint form:
`range` and `step` (either or both), `allowed`, or `steps`. Any other combination is a load error,
and so is `allowed` or `steps` on an input of any other type, a duplicate in `allowed`, or
a segment whose lower bound is below the previous segment's upper bound. A value is allowed when
it equals a member of `allowed` in SI, or when it lies in a segment's range and is on that
segment's step by the step test, with the segment's lower bound as base. Two segments may share a
bound. With the segments below, 550 mm and 700 mm are allowed and 650 mm is not. A `default` that
is not allowed is a load error, and [step 4](#steps) tests stored values. Every range and step
test in this document also rejects a value that `allowed` or `steps` does not allow, with step 4's
codes.

```json
"steps": [ { "range": [{"q": "300", "u": "mm"}, {"q": "600", "u": "mm"}], "step": {"q": "50", "u": "mm"} },
           { "range": [{"q": "600", "u": "mm"}, {"q": "1200", "u": "mm"}], "step": {"q": "100", "u": "mm"} } ]
```

**Materials.** A material `default` is a `{uri}` literal naming the material by dictionary URI. A
writer MUST resolve it to a material node and write the value key `{ref: "<material node path>"}`
on the node that holds the input's other values: the type node for a type-scoped input, the
instance for an instance-scoped one, and a generated child for its own inputs. A material input
therefore always has a value key. A material node carries `bsi::ifc::material` `{code, uri}`, where
`uri` is the dictionary URI and `code` its last path segment (`CERAMIC`). Its path is the writer's
choice, any path unique in the file. `inputsHash` and `sourceHash` hold that path, so they compare
within a file and its layers, not across writers. No value key holds the URI. In a `sourceHash` it
stands in one place, the `values` of a generated child: a material input that the child's use site
neither binds nor sets is there as its `default` URI, and so is any such URI a binding passes on,
though the child's value key holds the node (V5 of [Value resolution](../spec/value-resolution.md#decisions)). Elsewhere the URI stays in the
definition and so in its digests.

### Tables and data packages

A table has typed `columns`, `rows` keyed by a row id, and optionally `keys`, the ordered list of
lookup key column ids. A column's `role` is one of:

| Role | Meaning | Affects evaluation |
|---|---|---|
| `input` | type from the input; writing a row sets that input's value key | through the value only |
| `lookup` | with `type` (a value type); read by `lookup` | yes |
| `property` | with `type`, target `property` key, `uri` and optionally `displayUnit`; writing a row sets that property on the type node | no |
| `article` | the article number; copied to `articleNumber` in `ifcxparam::catalog` | no |
| `gtin`, `gln` | GS1 trade item and location numbers, copied to `catalog` | no |
| `status` | `active` or `discontinued`, copied to `catalog` | no |
| `successor` | the row that replaces a discontinued row: its id, or `<package id>#<row id>` in another package | no |
| `validFrom`, `validTo` | ISO 8601 dates of availability | no |
| `text` | a localised description, copied to `catalog.text` | no |

The columns of an inline table and of a data package may mix these roles. A table has at most one
column of each role from `article` to `text`, since each gives one field of its row; a second is a
load error ([Annex C](#annex-c-open-items) item 137), and so is a second `property` column with the
same target `property`. A `property` column whose target is a key this specification gives a node itself, or a property
of the definition, is a load error too (item 170): any `ifcxparam::` or `usd::` key, any `bsi::`
key but `bsi::ifc::prop::<name>`, `bsi::ifc::prop::TypeName` and the keys of the definition's `properties`. In a catalog package each accessory has
columns of its own beside those of the product (Accessories, below). A cell of an `input` column is a literal of the input's type, for a material
its `{"uri"}` and for a slot a slot value as its `default` is, and passes the input's `range`,
`step`, `allowed` or `steps`; a cell of no column is a load error.

A row id follows the id grammar ([Wire schemas](../spec/wire-schemas.md#unknown-members)), so it is
not an article number or GTIN that starts with a digit or holds a hyphen. A publisher puts the
number in the `article` or `gtin` column and gives the row an id such as `B600` or
`r4005176123456`. Another row id is a load error at the row.

A `status` cell other than `active` or `discontinued`, a `validFrom` or `validTo` cell that is not
an ISO 8601 date, and a `successor` row id that names no row of its own table, are load errors. A
cell may be `null`, and a cell a row leaves out reads as `null`. In an `input` column whose input has a
`default` either is a load error (code `load`) at the cell: the publisher writes the value, also where it is
the default ([Annex C](#annex-c-open-items) item 168). Of an input without a default it writes no
value key, so the input is unset
([Unset and optional inputs](../spec/value-resolution.md#unset-and-optional-inputs)). A table whose products
leave a value open to the occurrence has no column for that input.

`lookup(table, keys, column, mode)` takes one key value per entry of `keys`, in that order, and may
read only columns whose role is `lookup`, key columns included; reading any other column is a load
error, and so is `lookup` on a catalog table (one declared with `catalog`, below) or on a table with
no `lookup` column. Inputs reach
evaluation through value resolution ([step 4](#steps)), never through `lookup`. In v1.0 evaluation
reads no `property` column, so a catalog property cannot change geometry or a derived value. The result type is
known at load. Key tuples are unique within a table; a duplicate is a load error. `exact` compares
with `==`, an evaluation error if no row matches. A `nearest` or `range` lookup on a table whose `keys` is not one numeric column is a load
error. `nearest` returns the row with the least `abs(key - k)`, the smaller key on a tie; `range`
returns the row with the greatest key `<= k`, an evaluation error if none. A row whose key cell is
`null` is skipped by every mode and takes no part in the check for duplicate key tuples. A
`nearest` or `range` lookup on a table with no row whose key cell is set is an evaluation error
([Builtin catalogue](../spec/builtins.md#lookup), [Annex C](#annex-c-open-items) item 103). A
`lookup` that reads a `null` cell in its column returns unset; using that value is the evaluation error `unsetCell` at that field path, and v1.0 has no
way to test for it ([Annex C](#annex-c-open-items) item 60).

**Data packages.** A data package is a canonical document with `form: "canonical"`,
`kind: "package"`, `id`, `version`,
`for` (the definition id), `language`, `licence`, `outputGrant`, `columns`, `rows`, for a lookup
package `keys`, and optionally `migrations`, `label`, `description` and, for a catalog package,
`accessories`. A data package in source
form, or without `for`, is a load error. A column type `{"enum": "<name>"}` in a package names an enum of the `for` definition. A package is
loaded by itself and, a catalog package, against the definition version of the type node that pins it
([Data packages](../spec/evaluation.md#data-packages), [Annex C](#annex-c-open-items) item 136).
Who pins it depends on what reads it:

* **Lookup package.** The definition declares `{"package": "<id>@<version>", "digest"}`. Only
  packages whose `lookup` columns evaluation reads are pinned here.
* **Catalog package.** The definition declares `{"catalog": "<package id>", "mustMatchRow"?}`. The
  type node pins the exact version in `ifcxparam::catalog` (`package`, `digest`). It pins one
  package, so a definition has at most one catalog table; a second is a load error
  ([Annex C](#annex-c-open-items) item 137). Evaluation
  never reads a catalog package. With `mustMatchRow`, a type node whose input values differ from the
  named row of the pinned package is a validation error. Without it they may be those of no row the
  package holds only where an occurrence is to complete them, and never those of another row
  ([Annex C](#annex-c-open-items) item 155). A type node that pins no package is a validation error under a
  definition with a catalog table ([Annex C](#annex-c-open-items) item 154).

A change to an `input` cell under `mustMatchRow` needs new type values, and so new hashes. A table
with `input` columns enforces itself: a type node whose input values match no row of it is a
validation error, whether or not the node names a row, and so is an occurrence whose own values make a
combination no row has ([Annex C](#annex-c-open-items) items 83 and 153). When the type node gives no
value for an instance-scoped input of the table, its occurrences are checked in its place (item 157).
Of a catalog split across packages, the check reads the one the type node pins. An occurrence whose values are those of
another row than its type node names is a validation error too, and the object keeps its last valid geometry: a tool that
resizes it to another size of the catalogue gives it the type of that row (item 155). A size the type node leaves open is
free. The rules are in
[Tables that check themselves](../spec/value-resolution.md#tables-that-check-themselves).

**Accessories.** An optional accessory, such as a basin's waste set, carries its own article
number and GTIN, which may differ per row, so they are table columns. A catalog package may declare
`accessories`, a map from an accessory id to `{input, label?}`, where `input` names a boolean,
type-scoped input of the `for` definition that selects the accessory; an `input` that names no such
input is a load error. A column of the role `article`, `gtin` or `text` states the accessory it belongs
to as `accessory`, and one without that member belongs to the product:

```json
"columns": {
  "article":    { "role": "article" },
  "overflowNo": { "role": "article", "accessory": "overflow" }
},
"accessories": { "overflow": { "input": "withOverflow" } }
```

Each accessory has exactly one `article` column, and at most one `gtin` and one `text` column. A
column that names no accessory of its package is a load error at its `accessory`, in an inline table
always, and an accessory without an `article` column one at the accessory
([Annex C](#annex-c-open-items) item 172).

A type node written from a row selects the accessory when its value for that input, the default
included, is true. A writer then writes it into `ifcxparam::catalog` `accessories`, a map from
accessory id to `{articleNumber, gtin?, text?}`, with the cells of the row. A `null` article number
means that the row does not offer the accessory, and selecting it is the validation error
`accessoryNotOffered` (item 173). It is tested after the tables have matched the values of the type node, so
`rowNoMatch` comes first, and before they are matched with the values of an occurrence. A row
whose own cell sets the accessory's input to `true` while its article number is `null` cannot be
written with its own values, and is a load error at the article cell. A row that gets the `true` from the
input's default loads, since a value given beside the row can switch the accessory off. A reader checks the
selection and the `accessories` of a stored type node [against its
row](../spec/value-resolution.md#catalog-fields-of-a-row). Evaluation never reads `accessories`; the
accessory's geometry, if it has any, comes from ops whose `when` reads the same input. The
[export mapping](export-ifc4.md#accessories) writes each selected accessory as a part of the
occurrence, with a type of its own. Selecting one by an instance-scoped input or an enum member is
open ([Annex C](#annex-c-open-items) item 69).

**Splitting.** A catalog larger than the table limits ([Limits](../spec/limits.md#the-table)) is
published as several packages with the same `for`, split along a column the publisher chooses, such
as a product series. A type node pins the one package that holds its row. The definition's
`catalog` member names the package family: a package is in it when its id is the family's, or
starts with the family's id and a `/`, so `example.org/a/basin-old` is not in
`example.org/a/basin`. Another package is the load error `catalogFamily` ([Annex C](#annex-c-open-items) item 136). Any package in the family may hold rows, and the type node's pin picks the one, so
adding a package changes no definition pin ([Annex C](#annex-c-open-items) item 9).

### Derived values and checks

A derived value is `{type, expr}`; one whose expression's type does not unify with `type`, or
unifies to another type ([Types and numerics](../spec/types-numerics.md#promotion-and-unification), [Annex C](#annex-c-open-items) item 105), is a load error. A check is `{expr, severity, message}` with severity `error`
or `warning`; any other severity is a load error. A check, `when`, `ui.enabled` or `ui.visible`
expression that is not boolean is a load error.

### Frame convention

`"frameConvention": "etim-mc"` declares the ETIM MC frame: X to the right, Y away from the viewer, Z
up; a surface-mounted object has its origin at the mounting surface, and an object with several
connectors at the intersection of their centrelines. Where the drawing of an ETIM class labels an origin, the
definition takes that one for all its products, such as chargers for a wall and chargers on a post, whose origin is
on the base ([Annex C](#annex-c-open-items) item 181). Evaluated defaults that do not match it get a
lint warning. `etim-mc` is the only value in v1.0; any other value is a load error
([Annex C](#annex-c-open-items) item 44).

The lint evaluates the definition at its defaults and gives at most one warning; it gives none when
the defaults do not evaluate ([Annex C](#annex-c-open-items) item 140):

* L1: when the centrelines of all ports, two or more, meet in one point, the origin should be that
  point. A centreline is the line through the origin of a port's `frame` along its `axis`.
* An origin within the tolerance of every one of them passes, so when they are one line, as in a
  straight coupling, it may be anywhere on it.
* L2: otherwise the origin should lie on a boundary plane of the bounds of the `Body`, shared
  children included. After a `difference`, whose bounds may be larger than the solid, there is a
  warning only when the origin lies outside them on every axis, since the cut solid may have a
  boundary plane inside them.

Lengths compare within 0.5 mm: catalogues round them to whole millimetres, so a smaller offset is
rounding in the data. Directions within 0.1 deg are parallel, since where such lines cross says
nothing. The lint cannot see which side is the front, so a definition with its front at the back
passes, nor the directions of the axes, whether the plane it finds is the mounting surface, or any
size but the default one. The planes are unbounded, so an origin beside a face but in its plane
passes.

## Geometry

### Representations

`representations` is a list of `{identifier, targetView?, when?, ops}`; entries with the same
identifier and view merge in list order. When two layers each give an entry with one identifier
and view, the last layer's entry replaces the whole entry, as IFCX layers compose
([Annex C](#annex-c-open-items) item 25). An `identifier` is one of these; any other is in no
release:

| Identifier | Release |
|---|---|
| `Body`, `Clearance` | 1.0 |
| `FootPrint`, `Annotation` | 1.1 |
| `Axis` | 1.2 |

Frames, how an op's `at` places it and how frames compose, are in
[Transforms and generated identity](../spec/transforms-identity.md#frames).

### Ops

Moved to the [Op catalogue](../spec/ops.md): every op with its release, members, defaults and id
rules, `when`, `switch`, the records each emits, the outcome of each geometry call and the geometry
errors.

### Supplied meshes

A `mesh` op places a supplied mesh: triangles the publisher supplies, such as a moulded basin
that no op could generate. Its `digest` is an expression of type string whose value is the mesh
digest, `sha256-` and 64 lowercase hex digits; any other value is an evaluation error. A literal
names one mesh for the definition; an expression that reads a string input lets a catalog row
choose the mesh through an `input` column.

* **Not deformed.** No input reshapes a supplied mesh. The op has no size member and its `at` is
  rigid, so inputs can only choose the mesh, place it and switch it with `when`.
* **Union only.** A `difference` operand, in any position of `of`, that is a `mesh` op or contains
  one is a load error ([step 3](#steps)). Containment looks at the ops an operand holds or names in
  `of`, at any depth, in every representation of the definition being loaded, and counts every
  `switch` case, every `repeat` body and every op regardless of `when`. It follows a non-shared `use`
  with `ref` into the entries of its definition with the record-set key of the entry that holds the
  `use`, the ones it merges in (item 128). A supplied mesh in another representation of that
  definition is no error, since the cut never meets it, and a definition that does not load gives its own load
  error at the `ref` and none for the cut (item 51). A supplied mesh that only a slot value
  brings to a `difference` operand is an evaluation error of the instance ([step 7](#steps),
  [Annex C](#annex-c-open-items) item 51). A v1.1 host cut of a body that holds a supplied mesh is
  open. A shared `use` in an operand is a load error, or the evaluation error `sharedOperand` when
  only a slot value brings it (item 128). In a `union`, at any depth of nested unions, a
  supplied mesh skips the kernel's boolean: its triangles are appended to the result of the other
  operands (item 124), in nested unions to that of the outermost one (item 134).
* **Bytes.** A supplied mesh is the object `{"points": [[x, y, z], …], "faceVertexIndices": […]}`,
  points in metres in the op's local frame and three indices per triangle. Its mesh digest is
  SHA-256 over its RFC 8785 bytes. It travels in the file bundle as an embedded mesh node
  ([Embedded documents](#ifcx-carrier)) or in the content-addressed cache, and is resolved by digest
  as [step 2](#steps) resolves documents. A conformance run resolves supplied meshes, and the data
  packages that carry mesh bytes, from the file bundle only, never a local cache, against a fixed, declared pin list, so `meshUnresolved` is the
  same on every machine. A vector file declares both in two optional top-level members shared by
  all its cases: `pins`, the mesh digests on the list (absent, none), and `meshes`, each digest to
  its mesh object or its bytes as a string, standing for the file bundle
  ([Vectors](../spec/evaluation.md#vectors), ruled 2026-12-11, [Annex C](#annex-c-open-items) item
  51). The mesh object has exactly the members `points` and `faceVertexIndices`. Bytes that are not
  canonical, do not match the digest, are not of that shape (another member, a point that is not
  three numbers, an index count that is not a multiple of 3), hold no triangle, since a `mesh` op
  has no empty result, or hold a point that is not finite or an index that is not an integer
  within the points count as unresolved (ruled 2026-12-11). An instance that places an unresolved mesh is [not evaluable](#instance-status), and
  its stored body stays shown; this holds also when step 6 computes the digest. A mesh digest MUST
  be on the locally provisioned pin list, as a document's digest is. A literal digest that is not,
  anywhere in the document, untaken branches included, is `notPinned` at load. A digest chosen
  by value that is off the list is `meshUnresolved` at step 6. Both make the affected instance
  not evaluable. A malformed literal instead gives the evaluation error `meshDigest` at step 6
  (ruled 2026-12-11, [Annex C](#annex-c-open-items) item 51). A data package may carry mesh bytes. A supplied mesh carries no normals and takes one material. It need not be closed: it is placed as it is,
  and a tool SHOULD warn of one that is not, since a volume or a section taken from it may be wrong
  (decided 2026-12-22, [Annex C](#annex-c-open-items) item 51). A `mirror` (1.1) reflects it like any other mesh (provisional). How the
  export mapping writes a reflected one is open.
* **Stamp.** The digest string reaches `sourceHash` like any other value: through the evaluation
  digest when it is a literal, through `values` when an input carries it, and through `packages`
  when a lookup reads it. The record's `dependencies` lists it under `meshes` ([Hashes](../spec/hashes-records.md)).
* **Bake.** Each point is transformed by the op's frame and rounded as [Meshes](#meshes) says;
  triangles keep their order and their index order. The intake limits for a baked mesh apply to an
  embedded mesh node, and the bake limits to the placed mesh ([Limits](../spec/limits.md#the-table)).

### `repeat`

A repeat whose body contains `use` or `element` and has no `key` is a load error; a
keyless repeat is for plain geometry only. A `count` outside `0..max` is an evaluation error. Two equal `repeat` keys within one repeat are an evaluation error,
so every expanded use site and generated child has its own address. A validator MUST identify
generated children from the definition's `use` and `element` op ids, not from the form of the name.
A key built from the index alone gets a lint warning unless the repeat says `"keyKind": "ordinal"`; `param_check` gives it.
A key is built from the index alone when its expression, after closing over derived values, reads
no name but the index variable ([Annex C](#annex-c-open-items) item 26).
When an evaluation no longer produces a key, the writer MUST delete that child in its own layer and
report the deletion as a diagnostic. `count` is an integer, `max` an integer literal and `key` a
string. A value of another type is a load error, for a computed `count` or `key` too. A wrong type is never an evaluation error; at evaluation a
computed value is checked for range, key format and duplicate keys ([Annex C](#annex-c-open-items) item 58).

### `use` and slots

`use` inserts another definition. It has a required `id` and exactly one of `ref`
(`{definition: "<id>@<version>", digest}`) and `slot` (the name of a slot input); both or neither is a
load error. `values` binds the
nested inputs with expressions in the parent scope; the op's `at` places it. Through `slot` the
candidate is known only at evaluation, so each `values` member names an input of the slot's
`requires.inputs` and types as that input; any other id is a load error (ruled 2026-12-11). A nested
enum input takes an enum of the parent whose ids are all members of the nested enum
([Structure](../spec/ops.md#structure)). `shared: true` makes the result
a child element with its own class, pin, values and baked `Body`; otherwise its geometry merges into
the parent's representations. A slot input's `type` is
`{"slot": {"class": "<IFC class>", "requires": {"inputs"?: {<input id>: <value type>}, "ports"?: [<port id>, …]}}}`:
the class and the inputs and ports a candidate must have. A slot value whose definition has another
class, or lacks one of those inputs with that type, one of those ports or an enum member that a `use`
of the slot can pass, is a validation error of the node that holds it. Its
value is `{definition, digest, values?}`. A slot input is type-scoped unless it says
`"scope": "instance"`.

**Nested value precedence** moved to [Value resolution](../spec/value-resolution.md#resolution-table).

**Generated children carry output, not overrides.** A shared child has no type node. The writer MUST
store the resolved value of every input of its definition on the child, so a reader sees them
without evaluating. A writer MUST NOT edit them directly; it edits the parent or its slot value.

**Mirroring** a `use` with a `mirror` op (1.1) passes the other `handedness`, `mirrored` for a use that reads `normal`; the child's placement
and mesh are in [Mirror planes](../spec/transforms-identity.md#mirror-planes)
([ADR 0010](adr/0010-composition-iteration-and-generated-identity.md)). `handedness` is a reserved
context, a string `normal` or `mirrored`, in the [shared namespace](#definition-documents); any
other name `handedness` there is a load error. It reads as a bare name in any definition and is
`normal` unless a mirroring `use` produced the element.

## Interface and output

`interface.anchors` maps an id to `{point}`. Anchors are not stored; they name points for
authoring tools.

### Ports

`interface.ports` maps a port id to
`{frame, domain, flow, system?, code?, connectionTypes?, nominalSize?, size?, height?, voltage?, voltageType?, phases?, crossSection?, when?}`. A port whose
`when` is false is absent. By convention the frame's `axis` points out of the object. Where the source of a product's data gives a
point and no direction, as an ETIM coordinate does, the direction is the choice of the definition's
author, and nothing on the port marks it as one ([Annex C](#annex-c-open-items) item 181). `domain` maps
to `IfcDistributionPort.PredefinedType`, `flow` to `FlowDirection`, `system` to `SystemType`. Each takes
a [closed set](#closed-sets-of-a-port) of values. `code` is the manufacturer's port code (ETIM PortCode). `connectionTypes`
lists connection type URIs (ETIM CT classes in bSDD). `nominalSize` is the trade size as a string
(`"1 1/4 inch"`, `"DN 50"`, or the elbow's `"= sizeLabel"`); `size` is the evaluated diameter, or the
width of a rectangular port when the optional `height` is set ([Annex C](#annex-c-open-items) item 78).
A `size` or `height` of zero or below is `portSize`: a load error for a literal, an evaluation error for
a computed value, on a port of any domain (item 143).

For a `SOURCE` and a `SINK` to align, their outward frames in a common coordinate system
have the same origin, opposite axes and the same height direction. Compute that direction as
`axis` × `refDirection` after transforming both directions. The [IFC export](export-ifc4.md#ports)
turns the `SINK` half a turn about this shared direction.

The derived record repeats the evaluated ports in the object frame (SI values), so a reader can
connect objects without an evaluator. A reader that reads an object only as baked first checks the shape
of each port and that the record's `portsDigest` is the digest of its ports ([Port
digest](../spec/hashes-records.md#port-digest), [Annex C](#annex-c-open-items) items 10 and 146). It does
not use ports that fail.

**Optionality.** A port without `frame`, `domain` or `flow`, or without `size` when `domain` is not
`CABLE` or `height` is set, is a load error (code `load`) at the missing member. The other fields are optional; an optional field the definition omits is
absent from the evaluated port. So is one written `{expr, when}` where its boolean `when` is false:
`"phases": {"expr": "= if(phases == Phases.single, 1, 3)", "when": "= phases != Phases.other"}` leaves
`phases` out for the rows of a catalogue that do not state it, and does not evaluate the `expr` for them.
`frame`, `domain`, `flow`, `system` and a `size` the port needs do not take this form, a load error
(code `load`) at that member. An `{expr, when}` without one of its two is one too, at the member it lacks ([Annex C](#annex-c-open-items) item 165).

A `derived` value has no such form: it always has a value or fails. So an expression over an input that may be unset
goes into the port or the property itself, with its `when`, and not into `derived`:
`"voltageType": {"expr": "= if(supply == Supply.ac, \"AC\", \"DC\")", "when": "= isSet(supply)"}`.

**Cable fields.** A port whose `domain` is `CABLE` may carry `voltage`, the nominal voltage, a
quantity in `V`; `voltageType`, a string that says AC or DC; `phases`, the number of phases, an integer; and `crossSection`, the conductor
cross-section, an area usually written in `mm2`. Each is optional. On a port of another domain
each is a load error, and so is a `voltage` or `crossSection` of another dimension or a `phases`
that is not an integer or a `voltageType` that is not a string. A `phases` outside 1 to 3 is an evaluation error. The derived record stores them in SI (V, m²).
These fields align with ETIM's voltage, phase and cross-section features
([Annex C](#annex-c-open-items) item 70).

**AC or DC.** `voltage` is nominal and does not say which. `voltageType` does: `AC`, `DC`, or `ACDC` for
a port that takes both, the three values of ETIM's EF002991 (AC, DC, AC/DC). It is an expression, since
the value can differ between the rows of a catalogue. A literal outside the set is a load error (code
`load`), a computed one the evaluation error `portVoltageType`. A port without `voltageType` does not
say, which is not the same as `ACDC`. It needs no `voltage` beside it. An enum
member is not a string, so an enum input is mapped:
`= if(supply == Supply.AC, "AC", if(supply == Supply.DC, "DC", "ACDC"))`. The name and the values are those of
item 70.

**Ranges.** A port holds one nominal `voltage` and one `crossSection`, never a range. A product stated
for a range, as ETIM's input voltage (EF003840) and connectable conductor cross-section (EF008200) are,
has two inputs for it, the least and the greatest value (item 70). The nominal voltage is an
input of its own, stated and not computed: the middle of 380 V to 415 V is 397.5 V, and the network has
400 V. Where the maker states none, the port leaves `voltage` out (item 181). A charger for
220 V to 240 V with terminals for 2.5 mm² to 16 mm², which states the greatest conductor on its port:

```json
"inputs": {
  "voltageMin": { "type": "voltage", "default": { "q": "220", "u": "V" } },
  "voltageMax": { "type": "voltage", "default": { "q": "240", "u": "V" } },
  "voltageNominal": { "type": "voltage", "optional": true },
  "conductorMin": { "type": "area", "default": { "q": "2.5", "u": "mm2" } },
  "conductorMax": { "type": "area", "default": { "q": "16", "u": "mm2" } }
},
"checks": {
  "voltageOrder": { "expr": "= voltageMin <= voltageMax", "severity": "error", "message": { "en": "The least voltage is above the greatest." } },
  "conductorOrder": { "expr": "= conductorMin <= conductorMax", "severity": "error", "message": { "en": "The least conductor is above the greatest." } }
},
"interface": {
  "ports": {
    "mains": {
      "frame": {}, "domain": "CABLE", "flow": "SINK", "system": "ELECTRICAL",
      "voltage": { "expr": "= voltageNominal", "when": "= isSet(voltageNominal)" },
      "voltageType": "AC", "phases": 1, "crossSection": "= conductorMax"
    }
  }
}
```

#### Closed sets of a port

`domain`, `flow` and `system` are structural strings, never expressions. A value outside its set is a
load error (code `load`), and so is a `keyKind` of a `repeat` other than `ordinal`
([Annex C](#annex-c-open-items) item 42). The values are the members of the IFC enumerations as the files
[Settable IFC attributes](../spec/settable-attributes.md#schemas) pins write them, in upper case;
[common-1.schema.json](../spec/schemas/common-1.schema.json) has the same sets. The maintainer decided the lists
on 2026-12-22.

| Field | IFC enumeration | Values | Left out |
|---|---|---|---|
| `domain` | `IfcDistributionPortTypeEnum` | `CABLE`, `CABLECARRIER`, `DUCT`, `PIPE` | `WIRELESS` (IFC4.3 only; it has no size), `USERDEFINED`, `NOTDEFINED` |
| `flow` | `IfcFlowDirectionEnum` | `SOURCE`, `SINK`, `SOURCEANDSINK` | `NOTDEFINED` |
| `system` | `IfcDistributionSystemEnum` | the 42 of both schemas and the 7 of IFC4.3 only, below | `USERDEFINED`, `NOTDEFINED`; a port with no system leaves the member out |

* In IFC4 and IFC4.3: `AIRCONDITIONING`, `AUDIOVISUAL`, `CHEMICAL`, `CHILLEDWATER`, `COMMUNICATION`, `COMPRESSEDAIR`, `CONDENSERWATER`, `CONTROL`, `CONVEYING`, `DATA`, `DISPOSAL`, `DOMESTICCOLDWATER`, `DOMESTICHOTWATER`, `DRAINAGE`, `EARTHING`, `ELECTRICAL`, `ELECTROACOUSTIC`, `EXHAUST`, `FIREPROTECTION`, `FUEL`, `GAS`, `HAZARDOUS`, `HEATING`, `LIGHTING`, `LIGHTNINGPROTECTION`, `MUNICIPALSOLIDWASTE`, `OIL`, `OPERATIONAL`, `POWERGENERATION`, `RAINWATER`, `REFRIGERATION`, `SECURITY`, `SEWAGE`, `SIGNAL`, `STORMWATER`, `TELEPHONE`, `TV`, `VACUUM`, `VENT`, `VENTILATION`, `WASTEWATER`, `WATERSUPPLY`.
* In IFC4.3 only: `CATENARY_SYSTEM`, `FIXEDTRANSMISSIONNETWORK`, `MOBILENETWORK`, `MONITORINGSYSTEM`, `OPERATIONALTELEPHONYSYSTEM`, `OVERHEAD_CONTACTLINE_SYSTEM`, `RETURN_CIRCUIT`. Exporting one to IFC4 is an export error
  ([export mapping](export-ifc4.md#ports)).

### Envelopes

An envelope is a box of space an object needs. `interface.envelopes` maps an id to one solid op
with a structural `kind`: `installation`, `operation`, `maintenance`, `functional` or `cutOut`.
An envelope of the first four kinds is a `block`. A `cutOut` is the round opening a recessed
product needs in the surface it is mounted in, such as a downlight in a ceiling: an `extrude`
whose `profile` is a `circle`, extruded along local z. Any other op, profile or kind is a load
error. Besides `kind` and the op's own members (a block's `x`, `y` and `z`; an extrude's `profile`
and `depth`), an envelope takes the common op members `id`, `when`, `at`, `label` and
`description`, and no other. Each is baked as `Clearance.<id>` ([Bake profile](#ifcx-carrier)) by the
[mesh rules](../spec/ops.md#solids-1) of its op, invisible and without a kernel; no envelope is
subtracted from anything.
v1.0 cuts no host: a `cutOut` is stored and exported like the other envelopes, and the host is
unchanged. From v1.1 a [void](../spec/cuts.md#voids) cuts the host ([Hosts and cutting](#hosts-and-cutting)), and a v1.1
definition declares a void instead of a `cutOut` envelope: a `cutOut` beside a void is a load error
([Annex C](#annex-c-open-items) items 68 and 206). Each kind takes the ISO 16757-2 clause 5.3 definition of
the space type it maps to: `installation` to installation, `functional` to minimum operation,
`operation` and `maintenance` to access ([Annex C](#annex-c-open-items) item 81). Placement and
transportation has no kind in v1.0. The ISO overall space, one primitive that encloses the product
and every other space, is derived on export, not declared ([Annex C](#annex-c-open-items) item 82).
`cutOut` is not mapped.

### Properties and IFC attributes

`properties` maps a property key to an expression, or to `{expr, displayUnit?, ifcProperty?, when?}`, where
`displayUnit` is metadata like an input's ([Hashes](../spec/hashes-records.md)) and has the dimension of the expression. A property whose boolean `when` is false is
not evaluated and has no key on any node, and a flex case that expects a value of it fails ([Annex C](#annex-c-open-items) item 165). A writer MUST put the property value on the type
node when every input it and its `when` read, directly or through derived values or datums (1.1), is type-scoped
and it reads no context, `handedness` included; otherwise on each instance. A key is one that a `property` column may have
([Tables and data packages](#tables-and-data-packages)), and any other is a load error at the property
(item 170). `TypeName` is set as
[Expanding a type node](#expanding-a-type-node) says.

`ifcProperty`, on an input or a property, names the standard IFC property that the value is, as `{"set":
"Pset_ElectricalDeviceCommon", "name": "RatedCurrent"}`. An exporter writes the value there and not among
the definition's own values ([Standard properties](export-ifc4.md#standard-properties)). It is metadata and
changes no value, evaluation digest or IFCX key. `set` begins with `Pset_`, `name` is not empty and
does not begin with `=`, and there is no other member. Any other `ifcProperty` is a load error, a `Qto_` set
included, and so is a second input or property of the definition with the same `set` and `name`. The
`properties` of an `element` op (1.1) count by themselves, since its child is a node of its own. A loader does
not know the IFC property sets, so it reports no unknown name ([Annex C](#annex-c-open-items) items
177 and 178).

`ifc.type` sets attributes of the exported IFC type entity and `ifc.occurrence` those of the
occurrence, each value an expression. Only attributes on the closed per-class
[allowlist](../spec/settable-attributes.md) are settable: identity, placement, representation and
relationship attributes never are. Any other attribute is a load error. An enumeration value that is not a member
of the schema enumeration is a load error when it is a literal and an evaluation error when it is
computed; a value that is a member in any schema covering the class loads, and an export to a
target schema that lacks it is an export error ([Annex C](#annex-c-open-items) item 29). An
exporter skips an allowlisted attribute the target schema lacks, with a diagnostic.

A writer MUST store the evaluated attributes in `ifcxparam::ifc` with the value `{"type":
{<attribute>: <value>}}` on a type node (`ifc.type`, evaluated with the type node's values) and
`{"occurrence": {<attribute>: <value>}}` on an instance (`ifc.occurrence`, or for a child an
`element` op (1.1) produces, that op's `ifc`), leaving out `label` and `description`. The key is present
exactly when the definition declares that member ([Layering](#ifcx-carrier)); a missing, extra or different key is a validation error; on any
other node the key is a validation error. A shared `use` child has no type node, so it holds its
definition's `ifc.type` itself, as the `type` member of its own `ifcxparam::ifc`
([Annex C](#annex-c-open-items) item 33). An `ifc.type` expression that reads an instance-scoped
input or a context, directly, through derived values or through a datum (1.1), is a load error
([Annex C](#annex-c-open-items) item 63). An exporter MUST read IFC
attributes only from this key.

## Generated identity

Moved to [Transforms and generated identity](../spec/transforms-identity.md#generated-identity): a
generated child's address, use site, child name, path and GlobalId, with their exact bytes.

## IFCX carrier

Files use the header of the TypeSpec model (`ifcxVersion`, `dataVersion`) and UUID paths.

Keys use the neutral prefix `ifcxparam::`. LTplus-AG controls its namespace and migrations until
the submission to buildingSMART in M6, which ships a key rename migration
([ADR 0001](adr/0001-ifcx-extension-namespace.md), [Annex C](#annex-c-open-items) item 11). Value keys, the `definitionKey` and the forms of stored values are defined
in [Stored values](#stored-values).

| Key | Schema | Release | Meaning |
|---|---|---|---|
| `ifcxparam::value::<definitionKey>::<inputId>` | generated | 1.0 | one input value |
| `ifcxparam::slot::<definitionKey>::<inputId>` | generated | 1.0 | one slot value |
| `ifcxparam::bind::<definitionKey>::<contextName>` | generated | 1.2 | a non-parent context binding `{node: {ref: "<path>"}, anchor?}` ([Context](../spec/context.md#later-releases)) |
| `ifcxparam::ref` | core | 1.0 | the pin: `{definition: "<id>@<version>", digest}` |
| `ifcxparam::row` | core | 1.0 | the row a writer expanded |
| `ifcxparam::catalog` | core | 1.0 | on a type node: `{manufacturer, uri, disclaimer?, articleNumber?, gtin?, gln?, status?, successor?, validFrom?, validTo?, text?, accessories?, package?, digest?}` |
| `ifcxparam::classification` | core | 1.0 | on a type node: the definition's `classification` list |
| `ifcxparam::ifc` | core | 1.0 | evaluated IFC attributes: `{type}` on a type node, `{occurrence}` on an instance ([IFC attributes](#properties-and-ifc-attributes)) |
| `ifcxparam::derived` | core | 1.0 | the derived record |
| `ifcxparam::baked` | core | 1.0 | marks a baked node: `{outputDigest}` |
| `ifcxparam::bakeProfile` | core | 1.0 | on the project node: `{representations, cutHeight? (1.1)}` |
| `ifcxparam::definition` | core | 1.0 | an embedded canonical document as one string |
| `ifcxparam::mesh` | core | 1.0 | an embedded supplied mesh as one string ([Supplied meshes](#supplied-meshes)) |
| `ifcxparam::stale` | core | 1.0 | `{status: stale \| failed, reason}`, the marker ([Instance status](#instance-status)) |

**Types and occurrences.** An occurrence inherits its type
through the edge named after its class: drop `Ifc`, lower-case the first letter, append `Type`
(`IfcSanitaryTerminal` gives `sanitaryTerminalType`). Baked part nodes, not occurrences, inherit
their material node ([Baked children](#ifcx-carrier)). The derived record and the baked children sit on each occurrence; equal bakes share one baked node
by content path. A type node is a node an occurrence inherits through a `*Type` edge, or a node with
no `*Type` edge of its own that has a `*Type` class, `ifcxparam::row` or
`ifcxparam::catalog`. A type node that carries a derived record or baked children is a
validation error. The composed node
reads the type node's attributes first and the occurrence's over them. How a writer fills a type
node is in [Expanding a type node](#expanding-a-type-node).

**Catalog fields.** A writer MUST write `ifcxparam::catalog` with `manufacturer` and `uri` from
the definition on every type node written from a definition. `disclaimer`,
`ifcxparam::classification` and each role field are present exactly when the definition or the
row supplies a value, and a `null` cell supplies none; `accessories` is present exactly when the
type node selects at least one ([Accessories](#tables-and-data-packages)). A missing, extra or
different field is a validation error; those of the row are `catalogField` in [value
resolution](../spec/value-resolution.md#catalog-fields-of-a-row) (item 175). `property` cells are written to
their target property on the type node, and one that is missing or holds another value than its cell is
`catalogField` too (item 176). An occurrence may give a publisher's property its own value, but its own
`ifcxparam::row` or `ifcxparam::catalog`, or another `TypeName`, is `typeOverride`. An exporter MUST keep
every field through the [export mapping](export-ifc4.md#catalog-fields).

**Ports in export.** An exporter MUST write ports on the IFC type only when every occurrence of that
type has the same evaluated ports; the [export mapping](export-ifc4.md#ports) states what each
occurrence carries.

**Layering.** A writer MUST state the layer order explicitly. Every rule on whether a key is present
on a node reads the node's own attributes, before composition. A later opinion replaces an attribute
value whole, never merging its members. A child name containing `/`, which addresses a path, is a
validation error. A writer MUST NOT let two `inherits` edges of one node supply the same attribute.
An opinion addressed through a child path (`<occurrence>/Body`) changes that use of a baked node
only, so `outputDigest` is checked on the composed node at each use. An ifcx-param reader MUST NOT
show the children of a removed node. A writer MUST NOT write `null` into a typed attribute.

**Core schema.** Published once by ifcx-param as [core-1.ifcx](../spec/schemas/core-1.ifcx)
([Wire schemas](../spec/wire-schemas.md#core-schema)). Two files that carry a descriptor for the
same key carry the same or another [published version](../spec/wire-schemas.md#schema-versions), each
of them valid, so files federate in either order. `derived` is one Object schema
that requires only `sourceHash`, `outputDigest` (child name to digest) and `evaluator`; the members
each role requires and allows are in [Derived record](../spec/hashes-records.md#derived-record). An `ifcxparam::` key the key table above does not
list is a validation error.

**Generated schema.** Produced from the pinned definition, one descriptor per input, by the
projection in [Wire schemas](../spec/wire-schemas.md#generated-schema). The pinned definition gives an
input's type, never the descriptor.

**Schemas in files.** A file inlines every schema it uses, the stock `bsi::` and `usd::` entries
included, and its `imports` is empty; a non-empty `imports` is a validation error. When two layers
inline different schemas for one key, the last layer wins. This rule and the publisher-key rule
below are the author's position as an IFCX contributor, not a decision of the IFCX group, and the
group has published no statement of either. ifcx-param's own schemas differ between files only in their
published version, and a reader accepts each version it knows. A loader that works offline or on pinned content MUST NOT
follow an import URL. A writer MUST put a property the stock schemas lack under a publisher key,
never under `bsi::`: the elbow's nominal diameter is `org.example::prop::NominalDiameter`. An inline
core or generated schema that differs from every published version, the generated one as regenerated
from the pinned definitions, is a validation error, except for an added quantity kind, a lint warning
([Schema versions](../spec/wire-schemas.md#schema-versions), item 135);
[Wire schemas](../spec/wire-schemas.md#core-schema) defines "differs". With an unresolved definition, a reader MUST treat the object as baked only and
MUST NOT trust its inline generated schema.

**Baked children.** Names are `<identifier>`, plus `@<targetView>` when the entry has one, plus
`.<part>` when the representation is split. Solids split by part: an op whose `material` is a bare
reference to a material input belongs to the part named after that input. v1.0 has no other
expression that gives a material, so any other `material` is a load error, with a `part` or without
([Annex C](#annex-c-open-items) item 147). A solid without
`material` or `part` takes the object's material; one with a `part` and no `material` is a load error. A representation whose own solids mix split and unsplit is a
load error; a mix that arises only through the records a non-shared `use` merges in, its child pinned by `ref` or selected by a slot, is the evaluation error `mixedPartition` at that occurrence ([Annex C](#annex-c-open-items) item 47). A representation whose solids resolve to one
part is stored unsplit. Each part's node inherits its material node through an `inherits` edge named
`material`, so a part's records name one material; a record whose part holds another is the
evaluation error `partMaterial` (Annex C item 47). A part whose material is a default URI, as in a
generated child whose use site leaves the material at its default, has no such edge, and the writer
reports it (Annex C item 117). Only drawn solids count for both rules, not an operand
or a hidden solid (Annex C item 129). `Clearance` is reserved for envelopes: a `Clearance` representation entry in a
definition with envelopes, or a part whose baked child name collides with an envelope's, is a load error
([Annex C](#annex-c-open-items) item 56). So is a `targetView` that holds a `/`, or that is the `targetView` of
another entry of the same identifier, a dot and an id, since a part of that entry could take the same name
([Annex C](#annex-c-open-items) item 151).

**What is stored.** `Body` is stored when the definition's `Body` representation yields geometry. A
definition whose output is only child elements stores no `Body`. A pinned node other than a type
node that has baked children and no derived record is a validation error; a pinned node without one
has no baked children: its first evaluation failed or has not happened.

**Embedded documents.** A canonical definition or data package travels in a file as a node carrying
`ifcxparam::definition`, a string holding the canonical JSON, a child of the project; an embedded
supplied mesh carries `ifcxparam::mesh`. Their names and paths are in
[Hashes and records](../spec/hashes-records.md#baked-nodes-and-embedded-documents).

**Bake profile.** `{"representations": [<identifier>, …]}` on the project node, for example
`{"representations": ["Body", "Clearance"]}`. Each listed identifier is a row of the identifier
table in [Representations](#representations); any other is a validation error. In v1.0 a bake
profile lists only `Body` and `Clearance`. A file without a bake profile has the profile
`{"representations": ["Body"]}` ([Annex C](#annex-c-open-items) item 49). The effective profile of a definition has the same
shape, the object `{"representations": [...]}`: `Body` plus the listed identifiers it declares,
sorted. A definition with at least one envelope declares `Clearance`. When the effective profile
includes `Clearance`, each envelope is stored as `Clearance.<envelope id>`, a closed mesh whose
`usd::usdgeom::visibility` attribute is the object `{"visibility": "invisible"}` (a `Clearance`
mesh that is not closed is a validation error), and is exported as a `Clearance` representation where
the target schema has that identifier; a project profile of `["Body"]` bakes none. The basin's is
`["Body", "Clearance"]`, the elbow's `["Body"]`.

### Expanding a type node

A writer expands a definition, and optionally a row, into a type node in these steps. The
[example build](examples/tools/README.md) follows them; the type nodes in both example files show
the result.

1. **Class and pin.** `bsi::ifc::class` is the definition's `class` (`IfcSanitaryTerminal`, not a
   `*Type` class); `ifcxparam::ref` pins the definition.
2. **Row.** A type written from a row has `ifcxparam::row` set to the bare row id (`"B600"`)
   and `bsi::ifc::prop::TypeName` set to the same id; a different value is a validation error
   ([`catalogField`](../spec/value-resolution.md#catalog-fields-of-a-row), item 176). A type written without a
   row has no `row` key, and its `TypeName` is the writer's choice (the elbow's is `DN25-90`).
3. **Value keys.** Each `input` cell that is not `null` gives its input's value key, in SI, an enum
   as its member id; a `null` cell gives none. The writer adds the keys of the other type-scoped
   inputs it sets, the key of every material input ([Materials](#inputs)) and the value of each
   slot input it resolves (the window writes its slot default). Inputs without a key read their
   defaults. A type-scoped value given beside the row overrides its cell and must still pass
   [Rows](../spec/value-resolution.md#rows). An instance-scoped value given beside the row leaves the
   cell on the type node. The writer checks it against the tables as the occurrence's own value.
   The `values` of a slot cell are literals
   of the inputs of its candidate: the writer checks each against its input, in the units that input's own literals
   take, before it stores it, as the [carrier checks](../spec/value-resolution.md#slots-and-nested-values) of a slot
   `default` do (Annex C item 169).
4. **Catalog fields**, with the [accessories](#tables-and-data-packages) it selects, as
   [Catalog fields](#ifcx-carrier) says, and `package` and `digest` when the row comes from a catalog
   package. The selection is checked once the values of the type node match the tables. A definition without `manufacturer` or `uri` gives no type node: `catalogField`
   (Annex C item 171).
5. **Property cells.** Each `property` cell that is not `null` is written in SI to its target
   property key.
6. **Evaluation.** The properties that belong on the type node
   ([Properties](#properties-and-ifc-attributes)) and `ifc.type` are evaluated with the type node's
   values: its value keys, the defaults of the other inputs, `handedness` `normal` and no other
   context. Their results are written as the property keys and as `ifcxparam::ifc` `{type}`.
   Checks are not evaluated on a type node; they run on each instance.
7. **Errors.** A type node is not an instance. A value outside its range or off its step, or an
   evaluation error in step 6, is a validation error of the type node ([Error kinds](#error-kinds)),
   and a writer MUST NOT write that type node.

The [resolution vectors](../spec/evaluation.md#vectors) have cases of steps 1 to 5 from a row.

## Hashes

Moved to [Hashes and records](../spec/hashes-records.md): the preimage bytes of the document,
mesh, evaluation and package evaluation digests, `inputsHash`, `sourceHash`, `dependencies`,
`outputDigest`, the body key, and baked node and embedded document paths, with vectors.

## Trust and strings

v1.0 is unsigned: a publisher name in a document is a claim, anyone can publish a definition under
any name, and only locally provisioned digest pins authorise evaluation
([ADR 0011](adr/0011-versioning-distribution-and-resolution.md)).

**Strings are data.** A reader, exporter or viewer MUST NOT interpret a string from a definition,
package or layer as markup, a path, a formula or STEP syntax unless this document or the IFCX
carrier gives that member the meaning, such as an expression or the node path in a `ref`, and MUST encode every string
for its target. A URI member that is not an absolute `https` URI without user information is a load error. A
loader MUST take fetch locations only from local policy, never from model data. A duplicate member
name in a definition or a package is a load error. Anywhere in an IFCX file it is the validation error
`duplicateMember` of the file, which is not rendered; names compare code point by code point after
unescaping, without normalisation ([Annex C](#annex-c-open-items) item 161).

## Evaluation and errors

### Error model

Moved to the [error code registry](../spec/error-codes.md), which lists the evaluation errors with
their codes and steps, and to [Evaluation order and diagnostics](../spec/evaluation.md#evaluation-order),
which says how errors propagate and which one an instance reports.

### Steps

1. **Intake.** The intake limits apply before parsing materialises anything; an over-limit payload
   is a validation error of the file and is not rendered ([Limits](../spec/limits.md#the-table)).
2. **Resolve** each pinned definition and package from the file bundle, then the content-addressed
   cache; a network fetch only as an explicit policy-gated step. A reader MUST NOT evaluate a digest
   that is not on its locally provisioned pin list, every literal mesh digest in the document included, or whose document's id and version differ from
   the reference; the instance is [not evaluable](#instance-status). The pin list is a file in the
   user's configuration, and a definition embedded in the file counts as provisioned only when the
   user opens the file with explicit trust ([Annex C](#annex-c-open-items) item 23).
3. **Load.** Check the digest on the raw bytes, parse with the document depth cap, reject bytes that
   are not in canonical form, typecheck ([Lowering](../spec/grammar-and-lowering.md#lowering) rule 10), reject cycles in `derived`, op references and `use` value
   bindings within the document (a load error; `values` bindings count as edges of the evaluation
   graph, none can close a cycle in v1.0, and M2 specifies them with datums and context,
   [Annex C](#annex-c-open-items) item 59; a cycle through `bind::` keys
   across nodes is a validation error, [Context](#context)), and compute the
   [static recurrence](../spec/limits.md#the-static-recurrence) bounds (`use` depth, `use` occurrences, slots by path, cost, boolean nesting).
   Then apply the [union-only](#supplied-meshes) containment check.
4. **Resolve values and context.** Values as [Value resolution](../spec/value-resolution.md) says:
   composed value and slot keys, defaults, the tests of type-node values and of the instance's own
   values, and slot candidates. Then the reserved `handedness` context, and:
   * **Per-instance charges.** The limits that sum over the expanded tree (the
     [Limits](../spec/limits.md#the-table) rows checked in step 4) are charged with the candidates the
     instance's slot values select; exceeding one is an evaluation error of the instance. A cycle
     between definitions through `ref` is a load error; one that closes through a slot value is
     found here and is an evaluation error of the instance.
5. **Checks** of the root definition, reading derived values. A failed `error` check is an
   evaluation error, so step 9 applies; a failed `warning` check is a lint warning. An error in a
   check's expression fails that check with severity `error`; the other checks are still evaluated.
   A `limitLookup`, `limitListBytes` or `limitValueBytes` that reaches the check that is the failure
   ([canonical order](../spec/evaluation.md#canonical-order) item 2) is reported in its place
   ([Diagnostics](../spec/evaluation.md#diagnostics)).
6. **Geometry** per representation in the effective profile. Expanding a `use` tests the nested
   definition's resolved values as step 4 says and evaluates its checks as step 5 says. Only
   expanded uses are checked: those inside the effective profile and in taken `when` and `switch`
   branches. A `mesh` digest chosen by value is checked against the pin list and resolved here;
   failing either is `meshUnresolved` ([Supplied meshes](#supplied-meshes)).
7. **Mesh** in a cancellable worker, under the [segment-count rule](#tessellation) and the
   [mesh rules](#meshes). Before kernel work on any representation, a supplied mesh in a
   `difference` operand of a procedural record from step 6 is an evaluation error
   ([union only](#supplied-meshes)). A boolean the kernel rejects is an evaluation error. A
   work-budget trip is not a rejection, however the kernel reports it: it leaves the instance
   pending ([Geometry calls](../spec/ops.md#geometry-calls)), also when an evaluation error would
   come after it in the canonical order, since a tool stops at the trip
   ([Annex C](#annex-c-open-items) item 119). v1.0 has no boolean mesh rule: two kernels may disagree
   on a rejection, and a boolean's result decides no conformance pass
   ([Annex C](#annex-c-open-items) item 57).
8. **Cut** hosts (1.1; [Hosts and cutting](#hosts-and-cutting)).
9. **Emit** atomically: baked nodes, derived record, properties, `ifcxparam::ifc` and
   generated children, for the top-level instance and all its generated children or for none.
   After an evaluation error a writer MUST write none of these outputs; it reports the error as a
   diagnostic, and a stored body stays and is shown. The `failed` marker follows the
   [marker rule](#instance-status). [No partial writes](../spec/evaluation.md#no-partial-writes)
   lists what a writer writes after each outcome.

### Instance status

| Status | Stored marker | Meaning |
|---|---|---|
| stale | `stale` | An instance whose stamps no longer match its inputs or its effective bake profile ([Annex C](#annex-c-open-items) items 41 and 71); its stored geometry stays until it is rebaked. |
| failed | `failed`, or none | An instance whose evaluation ended in an evaluation error; it stores no new result. |
| pending | none | An instance that a watchdog, a boolean's work-budget trip or a per-file limit stopped ([Limits](../spec/limits.md#watchdogs-and-per-file-limits)), or that waits for evaluation, or a host to be cut with an [opening that is not finished](../spec/cuts.md#which-host-is-cut-and-when); not an error. |
| not evaluable | none | Never evaluated to a result: its definition or a slot candidate fails to load, is unresolved or is not pinned, its type node is invalid ([Expanding a type node](#expanding-a-type-node) step 7), its node overrides a type-scoped input or fails another validation rule that value resolution checks ([Annex C](#annex-c-open-items) item 52), or its file exceeds an intake limit ([steps](#steps) 1 to 4); or a supplied mesh it places is unresolved, or has a digest step 6 computes that is not on the pin list ([Supplied meshes](#supplied-meshes)). Its stored body is shown with a diagnostic unless the file is over an intake limit. |
| current, unverified | none | `current` only after the reader evaluated the instance locally; `unverified` when it checked only stamps and digests, or skipped the digest check. |

A reader computes every status; a marker is the value of `ifcxparam::stale`. Any party may set
it in its own layer, such as a merge that changes the node's inputs
([Federation and merge](#federation-and-merge)). After a failed first evaluation (no derived record)
a writer that saves the file MUST set it to `failed`, so a reader can tell the instance from one
that waits; after a later failure it may. A reader takes the topmost opinion. A pending outcome
writes nothing ([No partial writes](../spec/evaluation.md#no-partial-writes)), so it neither sets
nor clears the marker, and a `failed` marker from an earlier evaluation stays. A writer clears the
marker on any successful emit in its own layer. Its `reason` is a code of the
[error code registry](../spec/error-codes.md): a `failed` marker carries the code of the error, or the marker reason `checkFailed` when the failure raises none, and a
marker set because the node's inputs or its effective bake profile changed, as by a merge, carries the marker reason `stale`, which names no error ([Annex C](#annex-c-open-items) item 41).

### Flex cases

Flex cases are
`{values, context?, expect: {derived?, checks?, ports?, properties?, error?, geometry?: "none"}}`.
`values` maps input ids to typed literals and sits over the definition's defaults; a key that names
no input fails the case. A material is `{"uri": "…"}` or the bare URI string, which mean the same
value. Each value is
tested against its input's range and step as if the instance held it, whatever the input's scope,
since a case has no type node ([step 4](#steps)); a rejected one gives the code `range`, `step` or
`allowed`.
A case's `context` binds `handedness` and, from v1.1, [declared contexts](../spec/context.md#binding); any other name is
a load error. `expect.derived` maps a derived value id to a typed literal of its type;
`expect.checks` maps a check id to `"pass"` or `"fail"`; `expect.geometry` is `"none"` or absent.
Cases compare bit-exact: an expected quantity is a decimal that converts to exactly the evaluated
double, and `ports` are compared as the derived record stores them. `"none"` holds exactly when
evaluation ends in an evaluation error, a failed `error` check included, or in `meshUnresolved`; an absent `geometry`
expects that evaluation ends in neither. `error` names the code the case must
raise: `range`, `step` or `allowed` for a rejected value, or another evaluation code of the
[registry](../spec/error-codes.md), or `meshUnresolved`, although its kind is load; a conformance run resolves meshes from the bundle only, against a fixed pin list ([Supplied meshes](#supplied-meshes)); an absent `error` expects that no value is rejected and no error code is raised. A failed
`error` check, or an evaluation error that reaches a check and so fails it, raises no code, so a
case that expects one writes `checks: {<id>: "fail"}` and `geometry: "none"` without `error`.
`expect.checks` names the root definition's checks only; a failed check of a nested definition is
expected with `geometry: "none"` alone. Two exceptions
([E1](../spec/evaluation.md#decisions)): when a `limitLookup`, `limitListBytes` or `limitValueBytes` takes the failing
check's place ([steps](#steps) 5 and 6), a failed check's "raises no code" and "alone" do not apply,
and the case writes `error` with the limit's code and `geometry: "none"`; and the `checks` entry of a
root check that one of these limits reaches is open, whatever the rule above says.
`derived`, `checks`, `ports` and `properties` are compared only
when present, and a check or derived value not listed is not compared. After a value rejected in
[step 4](#steps) no derived value or check is computed, so a non-empty `derived` or `checks`
expectation fails the case; after a nested value rejected in step 6 the root's derived values and
checks were computed and are compared. `expect.properties` maps a property key to a typed literal,
and a case evaluates under the bake profile `{"representations": ["Body"]}`
([Annex C](#annex-c-open-items) item 55). A case that a watchdog, a boolean's work-budget trip or a
per-file limit leaves pending gives no result: it is reported as pending and none of its
expectations is compared ([Annex C](#annex-c-open-items) items 64 and 118). When a definition
document is checked on its own, the
runner reports the failing case and the document still loads. In a file, a
failing case is a validation error of the node that embeds the definition
([Embedded documents](#ifcx-carrier)). A publisher runs every case before publishing, and tools run
them on demand; a loader may skip them, as for the definitions a file pins but does not embed
([Annex C](#annex-c-open-items) item 50).

### Tessellation

Moved to the [Op catalogue](../spec/ops.md#tessellation): the segment-count rule.

### Meshes

Moved to the [Op catalogue](../spec/ops.md#meshes): point rounding, the point and triangle order
of each solid, assembly of a representation, and which example meshes follow the rules.

## Resource limits

Moved to [Expression and structure limits](../spec/limits.md): every limit with its counting rule, number, code
and the step that checks it; the watchdogs and per-file limits; the static recurrence behind the static cost
bound; and the boundary vectors.

## Federation and merge

A party MUST write derived records and baked nodes only in its own layers
([ADR 0006](adr/0006-always-baked-geometry.md)), composed by the [layering](#ifcx-carrier) rules.
Instances that another party's type edit makes stale stay stale in storage; evaluating readers
re-evaluate them in memory under budget and show current, pending, failed or not evaluable, other readers show them
unverified; the party that wrote the record rebakes at its next save.

Derived records never conflict in a merge. A merge that changes a node's inputs MUST keep that
node's derived record and set `ifcxparam::stale`. Any layer may write a baked node, since equal
content means an equal path and equal bytes. Re-evaluation that changes an occurrence's output
points that occurrence at a new baked node, masking its reference to the old one in the writer's
layer; it MUST NOT remove the old node, which other occurrences may share. A per-layer operation
MUST NOT remove a baked node: zero references in one layer do not show that no other layer uses it.
Removal is a compaction over the composed stack, which sees every reference. Before compaction a
file may hold baked nodes that no record lists; ifcx-param readers MUST ignore them.

# Part 2. v1.1 hosted openings (design direction)

Part 2 is not normative. Each item names the Part 1 section it extends.

## Context

A context is what a definition reads of the model around it: its host, by the fields it declares, or the height of a plan cut.
[Context](../spec/context.md) specifies `context`, field paths, `isBound`, the `context` of a `use` and `interface.outputs`. In step 4
of [Evaluation](#evaluation-and-errors) contexts are bound after `handedness`, the parent host first, then the view cut.
In v1.2 come the kinds `level` and `joins`, and `bind::` keys for them ([IFCX carrier](#ifcx-carrier)), which enter `inputsHash` like
value keys; a cycle through them across nodes is a validation error.

## Datums

A datum is a named plane normal to x, y or z of the object frame, and in an expression its signed offset, a length
([ADR 0002](adr/0002-declarative-core-and-datums.md)). [Datums](../spec/datums.md) specifies the four forms, where one may
stand and what an editor makes of a labelled dimension. From the window:

```json
"left": { "plane": "x", "at": {"q": "0", "u": "m"} },  "right": { "offset": "left", "by": "= width" },
"mid": { "midpoint": ["inL", "inR"] }
```

In v1.3 a datum can also be a frame, and a plane can lie in one, named by `in`.

## Hosts and cutting

Three stages, in this order, so no cycle arises:

1. **Host evaluation** produces the uncut body, stored as `BodyBase`, and the host's
   [`interface.outputs`](../spec/context.md#outputs-of-a-host) (a wall's `thickness`), recorded in its derived record.
2. **Opening evaluation** reads the host's outputs through context and produces each
   opening's [`Void`](../spec/cuts.md#voids), whatever the bake profile; `Void` is stored as a child but is not part of
   the hashed effective profile.
3. **Cutting** produces `Body` = `BodyBase` minus every hosted `Void` at its
   occurrence-to-host transform (for an opening that is a child of the host, its own
   `usd::xformop`), in sorted child-path order.

[Cut hosts](../spec/cuts.md) specifies the stamp (`base` and `cuts`), when a host is *cut pending*, when a reader may show it as current, and
how a writer recuts. In short: the stamp names what the cut read, a reader compares it with the composed openings without evaluating, and a host
with a known base is recut from `BodyBase`, never from `Body` (with `baseKnown: false`, an added void is cut from the stored `Body`, while a
changed or removed one is refused).

**Uses.** `Body` is authoritative for display, clash and net quantities. `BodyBase` serves
re-cutting, gross quantities and export; it and `Void` are invisible and not clash inputs. A host with `baseKnown: false` has no
`BodyBase`, and export uses the baked-only route ([ADR 0012](adr/0012-ifc4-export.md)).

**Overshoot.** A void overshoots its host by at least 1 mm at each face that would otherwise be
coplanar with a host face. A loader lints it where it can see it, and a void that falls short when
the host is cut is the evaluation error `voidOvershoot` ([Overshoot](../spec/cuts.md#overshoot), [Annex C](#annex-c-open-items) items 62 and 208).

**Placement.** Hosted placements are restricted to upright hosts and openings (rotation
about Z only). IFC export writes the uncut `BodyBase` with `IfcOpeningElement`,
`IfcRelVoidsElement` and `IfcRelFillsElement`, except for a host exported baked-only
([export mapping](export-ifc4.md#hosted-openings-v11-direction)) and a cut pending host, which is
refused ([ADR 0012](adr/0012-ifc4-export.md)).

[The cut](../spec/cuts.md#the-cut) specifies the operands, their order and what is refused before a kernel is called.

Additions to Part 1: cutting is step 8 of [Evaluation](#evaluation-and-errors).

## View cut and authored 2D

The bake profile's `cutHeight` is measured from the occurrence's storey, and a `viewCut`
context gives it as a [plane in the object frame](../spec/context.md#view-cut). Authored 2D ops (`line`, `arc`,
`polyline`) carry `class: cut | projection` and a `style` role
([ADR 0016](adr/0016-2d-symbols-and-representations.md)); `fill` and `textAnchor` remain outside 1.1 ([Annex C](#annex-c-open-items) item 37). [Curves](../spec/ops.md#curves) specifies the 2D members ([Annex C](#annex-c-open-items) item 39). A child
holds curves of one style and one class, so there is one child for each pair of them
([Annex C](#annex-c-open-items) items 28 and 214).

Additions to Part 1: the `at` of a 2D op, or of a group of them, has an `origin` of two lengths.

## Other additions to Part 1

- [Derived values and checks](#derived-values-and-checks): a derived value and an interface
  output are each `{type, expr}`; interface outputs take the [value types](#values-types-and-units).
- [Representations](#representations): `interface.voids` is an id map; each value is one op or
  a list of ops ([Voids](../spec/cuts.md#voids)).
- [Ops](#ops) and [Builtins](../spec/builtins.md#catalogue): the ops `place`, `mirror` and `element` and the builtins
  `switch`, `len`, `at`, `sum` and `flatten`. Their rows and rules are in the catalogues. A `mirror` follows the reflection and winding rules of
  [Transforms and generated identity](../spec/transforms-identity.md#mirror-planes), and an `element` child takes
  the generated-identity path rule ([Annex C](#annex-c-open-items) item 4). An empty `sum` is the
  zero of the list's declared element type; with no declared element type it is a type error,
  which until declared `list` types arrive is every empty `sum` ([Annex C](#annex-c-open-items) item 6).

# Part 3. v1.2 and v1.3 (design direction)

These sections record direction only. Findings against their draft examples are open points in
[examples/README.md](examples/README.md). The join seam, the material partition of a layered body
and branch-to-interior joins are specified in M3 with the wall and railing examples
([Annex C](#annex-c-open-items) item 31).

A path input is a start point and line or arc segments. A join record is
`{end, plane: {point, normal}, mode: miter | butt | through}`; it moves the end of a sweep onto the plane
([ADR 0023](adr/0023-paths-sweeps-layers-and-joins.md)). A frame datum can be derived from expressions,
such as a stair's pitch frame. Drafts: [wall.json](examples/wall.json),
[railing.json](examples/railing.json), [stair.json](examples/stair.json). Properties they use that
the stock schemas lack (`Elevation`, `NumberOfRiser`, `NumberOfTreads`, `RiserHeight`,
`TreadLength`) take publisher keys, as [Schemas in files](#ifcx-carrier) requires.

`get` has args `[value, "<field>"]`; a field after any expression that is not a name, a
parenthesised name included, is `get`. `lambda` is `[variable, body]` and right-associative
(`x => y => x` is `x => (y => x)`); its left side is one name, not a parenthesised one.
`range` and `map` count against the
list length limit. A frame with `rotate` is `{origin, rotate: {axis, angle}}`, and `rotate` may also be an expression.

## Draft for v1.2

Proposed in [ADR 0023](adr/0023-paths-sweeps-layers-and-joins.md), which has the rules, the evidence, the
[decisions](adr/0023-paths-sweeps-layers-and-joins.md#decisions) and what is still open. Rows marked "decided" were decided by the maintainer on 1 January 2027;
the rest is not ruled on. Nothing below is normative.

| Construct | Draft |
|---|---|
| path | `{start, segments, closed?}`; an arc runs through three points of one z; `closed` needs equal end points |
| `length`, `pointAt`, `tangentAt`, `frameAt`, `offsetPath` | distances snap to a corner or end within 1e-9 m; further outside is an error |
| `segments`, `pathOf` | proposed additions: the single segments of a path, and a path from points |
| `range(n, max)`, `map(list, x => body, max)` | `max` is a literal; the `sum` of an empty result is zero |
| `sweep` | `profile` or `profiles`, `path`, `joins`; fixed up direction; mitred corners; what would fold, twist or run vertical is an error |
| `sweepLayers` | `layers`, `path`, `height`, `offset`, `joins`; one part per layer with a solid, so none for a `cavity` or a membrane of zero thickness; decided: exterior on the right of travel, since it matches the 1.1 host frame |
| `layerSet` | `{layers: [{name, label?, material?, thickness, function}]}`; decided: `cavity` is a function, so a wall with a gap stays one wall; decided: in IFC4 a set gives its materials only, since the Reference View allows no more |
| `profileSet` | `{profiles: [{name, material, profile}]}` |
| `polyline3` | only in `Axis`, at most one |
| `level` context | `z`, the height of the level in the object's own frame |
| `joins` context | decided: the end of the sweep moves onto the plane, in place of `clips`, which leaves a notch at the corner. Proposed: at most one record per end; unbound reads as an empty list |

## Draft for v1.3

Proposed in [ADR 0024](adr/0024-repeated-elements-and-assemblies.md), with five products
written out in [examples/planned](examples/planned/README.md). Rows marked "decided" were decided by the maintainer on 1 January 2027
([decisions](adr/0024-repeated-elements-and-assemblies.md#decisions)); the rest is not ruled on. Nothing below is normative.

| Construct | Draft |
|---|---|
| `repeat` over `element` | decided: the child's path comes from the op id and the author's keys around it, as for `use`, since no key keeps both identity and place; decided: no value for one single child, since that would be a second way to set values |
| `rotate` | `{axis, angle}`; evaluated to `axis` and `refDirection`; not an expression as a whole |
| frame datum, `in` | a datum `in` a frame is read only where that frame is the innermost one, on its own axis |
| list input | decided: lists of scalars are an input type in 1.3, since irregular grids need them. Proposed form: `{list: <scalar type>, max}` |

# Annex A. Worked examples (informative)

## Worked example: a wall-hung basin

The object frame is `etim-mc` ([Frame convention](#frame-convention)): origin on the wall
face at the rim, centred on the basin.
The occurrence's placement sets the rim height. The definition is classified as ETIM MC
class MC000287 (washbasin, hanging). This is [examples/wall-basin.json](examples/wall-basin.json)
without its labels, `ui` hints and second language:

```json
{
  "form": "source", "kind": "definition",
  "id": "example.org/sanitary/wall-basin", "version": "1.0.0",
  "language": "ifcx-param/1.0", "class": "IfcSanitaryTerminal",
  "classification": [ { "system": "ETIM MC", "code": "MC000287", "version": "3",
      "uri": "https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/class/MC000287" } ],
  "frameConvention": "etim-mc", "manufacturer": "Example Sanitary Ltd",
  "uri": "https://example.org/ifcx-param/sanitary/wall-basin/1.0.0.json",
  "licence": "Apache-2.0", "outputGrant": "ifcx-param-output-1.0",
  "disclaimer": { "en": "Planning geometry. Check the product data sheet before ordering." },

  "inputs": {
    "width": { "type": "length", "default": {"q": "600", "u": "mm"}, "displayUnit": "mm",
               "range": [{"q": "400", "u": "mm"}, {"q": "900", "u": "mm"}], "step": {"q": "10", "u": "mm"},
               "schedulable": true, "uri": "https://identifier.buildingsmart.org/uri/etim/etim/10.0/prop/EF004567" },
    "depth": { "type": "length", "default": {"q": "450", "u": "mm"}, "displayUnit": "mm",
               "range": [{"q": "300", "u": "mm"}, {"q": "600", "u": "mm"}], "step": {"q": "10", "u": "mm"},
               "schedulable": true, "uri": "https://identifier.buildingsmart.org/uri/etim/etim/10.0/prop/EF000049" },
    "bowlHeight": { "type": "length", "default": {"q": "160", "u": "mm"}, "displayUnit": "mm",
                    "range": [{"q": "100", "u": "mm"}, {"q": "250", "u": "mm"}] },
    "wasteDiameter": { "type": "length", "default": {"q": "32", "u": "mm"}, "displayUnit": "mm", "portCode": "1",
                       "schedulable": true, "uri": "https://identifier.buildingsmart.org/uri/etim/etim/10.0/prop/EF020710" },
    "tailLength": { "type": "length", "default": {"q": "300", "u": "mm"}, "displayUnit": "mm",
                    "range": [{"q": "100", "u": "mm"}, {"q": "500", "u": "mm"}] },
    "tapHoleOffset": { "type": "length", "optional": true, "displayUnit": "mm",
                       "schedulable": true, "uri": "https://identifier.buildingsmart.org/uri/etim/etim-mc/2025/prop/EF011467" },
    "material": { "type": "material", "default": {"uri": "https://identifier.buildingsmart.org/uri/fish/midas-materials/26/class/CERAMIC"} }
  },

  "tables": { "sizes": { "catalog": "example.org/sanitary/wall-basin-catalog", "mustMatchRow": true } },

  "derived": { "wasteY": { "type": "length", "expr": "= -depth / 2" },
               "tailBottom": { "type": "length", "expr": "= -(bowlHeight + tailLength)" } },

  "checks": {
    "wasteFits": { "expr": "= wasteDiameter <= depth / 4", "severity": "error",
                   "message": {"en": "Waste outlet too large for the bowl"} },
    "tapHoleOnRim": { "expr": "= !isSet(tapHoleOffset) || tapHoleOffset >= 0 m && tapHoleOffset < depth", "severity": "error",
                      "message": {"en": "Tap hole outside the rim"} }
  },

  "representations": [
    { "identifier": "Body", "ops": [
      { "id": "bowl", "op": "block", "material": "= material",
        "x": ["= -width / 2", "= width / 2"], "y": ["= -depth", {"q": "0", "u": "m"}], "z": ["= -bowlHeight", {"q": "0", "u": "m"}] },
      { "id": "tail", "op": "extrude", "material": "= material",
        "profile": { "op": "circle", "radius": "= wasteDiameter / 2" },
        "at": { "origin": [{"q": "0", "u": "m"}, "= wasteY", "= -bowlHeight"], "axis": [0, 0, -1], "refDirection": [1, 0, 0] },
        "depth": "= tailLength" }
    ] }
  ],

  "interface": {
    "anchors": { "wallCentre": { "point": [{"q": "0", "u": "m"}, {"q": "0", "u": "m"}, {"q": "0", "u": "m"}] } },
    "ports": {
      "waste": { "frame": { "origin": [{"q": "0", "u": "m"}, "= wasteY", "= tailBottom"],
                            "axis": [0, 0, -1], "refDirection": [1, 0, 0] },
                 "domain": "PIPE", "flow": "SOURCE", "system": "DRAINAGE", "code": "1",
                 "nominalSize": "1 1/4 inch", "size": "= wasteDiameter" },
      "supply": { "frame": { "origin": [{"q": "0", "u": "m"}, {"q": "-60", "u": "mm"}, "= -bowlHeight"],
                             "axis": [0, 0, -1], "refDirection": [1, 0, 0] },
                  "domain": "PIPE", "flow": "SINK", "system": "DOMESTICCOLDWATER",
                  "nominalSize": "1/2 inch", "size": {"q": "15", "u": "mm"} }
    },
    "envelopes": {
      "installation": { "kind": "installation", "op": "block",
                        "x": ["= -width / 2", "= width / 2"], "y": ["= -depth", {"q": "0", "u": "m"}],
                        "z": ["= tailBottom", {"q": "0", "u": "m"}] },
      "functional": { "kind": "functional", "op": "block",
                      "x": ["= -width / 2", "= width / 2"], "y": ["= -depth - 550 mm", "= -depth"],
                      "z": ["= tailBottom", {"q": "0", "u": "m"}] }
    }
  },

  "properties": { "bsi::ifc::prop::Width": "= width", "bsi::ifc::prop::Depth": "= depth" },
  "ifc": { "type": { "PredefinedType": "WASHHANDBASIN" } },
  "flex": [ … ]
}
```

The catalog is a separate data
package, [examples/wall-basin-catalog.json](examples/wall-basin-catalog.json), with rows
`B500`, `B600` and `B700` ([Tables and data packages](#tables-and-data-packages)); `B500`
has no tap hole.

The
basin has four flex cases. Width 500 mm and depth 400 mm expect `wasteY`
`-0.2 m` and `tailBottom` `-0.45999999999999996 m`, the double that `-(0.16 + 0.3)` gives.
Depth 300 mm with a 90 mm waste expects `wasteFits` to fail and no geometry. Depth 400 mm
with `tapHoleOffset` 420 mm, and `tapHoleOffset` -10 mm, expect `tapHoleOnRim` to fail.

**By hand, row `B600`.** The bowl is a 0.6 × 0.45 × 0.16 m block, y −0.45 to 0, z −0.16 to 0. The
tail is a 32 mm cylinder at y −0.225 from z −0.16 down to −0.46. The waste port sits at (0, −0.225,
−0.46) pointing down. Volume 0.0432 + 0.000241 = 0.043441 m³. `wasteFits`: 0.032 ≤ 0.1125, pass.
`tapHoleOnRim`: 0 ≤ 0.09 < 0.45, pass. The baked mesh in
[catalog-products.ifcx](examples/catalog-products.ifcx) has these extents and a volume of 0.043440
m³, since the tail is a 32-gon ([examples/README.md](examples/README.md#what-was-run)).

## A canonical expression

`"= wasteDiameter <= depth / 4"` is stored as:

```json
{"op": "<=", "args": [
  {"op": "ref", "args": ["wasteDiameter"]},
  {"op": "/", "args": [{"op": "ref", "args": ["depth"]}, {"op": "lit", "args": [4]}]}]}
```

## Carrier nodes

Abbreviated from [catalog-products.ifcx](examples/catalog-products.ifcx).

```jsonc
{ "path": "f0a59a2d-77de-54d5-8145-ee357aaf21d8",               // type node, row B600
  "attributes": {
    "bsi::ifc::class": { "code": "IfcSanitaryTerminal", "uri": "…" },
    "bsi::ifc::prop::TypeName": "B600",
    "ifcxparam::ref": { "definition": "example.org/sanitary/wall-basin@1.0.0", "digest": "sha256-567f…" },
    "ifcxparam::row": "B600",
    "ifcxparam::catalog": { "manufacturer": "Example Sanitary Ltd", "articleNumber": "WB-600-450",
      "gtin": "9520000006006", "status": "active", …, "digest": "sha256-f34c…" },
    "ifcxparam::classification": [ { "system": "ETIM MC", "code": "MC000287", "version": "3", "uri": "…" } ],
    "ifcxparam::value::org.example::sanitary.wall-basin::width": 0.6,
    "ifcxparam::value::org.example::sanitary.wall-basin::tapHoleOffset": 0.09,
    …, "bsi::ifc::prop::Width": 0.6, "bsi::ifc::prop::Depth": 0.45 } },

{ "path": "039e09fd-5c07-5fb4-887b-a3f57836d52d",               // occurrence
  "inherits": { "sanitaryTerminalType": "f0a59a2d-77de-54d5-8145-ee357aaf21d8" },
  "children": { "Body": "2abb278e-…", "Clearance.installation": "c171ed23-…", "Clearance.functional": "a0b824ec-…" },
  "attributes": { "bsi::ifc::class": { "code": "IfcSanitaryTerminal", "uri": "…" },
    "usd::xformop": { "transform": [[1,0,0,0],[0,1,0,0],[0,0,1,0],[1,0,0.85,1]] },
    "ifcxparam::derived": { "inputsHash": "sha256-26d3…", "sourceHash": "sha256-5a72…",
      "bakeProfileDigest": "sha256-b4de…",
      "dependencies": { "definition": "sha256-567f…", "uses": {}, "packages": {} },
      "outputDigest": { "Body": "sha256-88f0…", "Clearance.installation": "sha256-7849…", "Clearance.functional": "sha256-f2d9…" },
      "ports": { "waste": { "frame": { "origin": [0, -0.225, -0.45999999999999996], "axis": [0,0,-1], "refDirection": [1,0,0] },
                            "domain": "PIPE", "flow": "SOURCE", "system": "DRAINAGE", "code": "1",
                            "nominalSize": "1 1/4 inch", "size": 0.032 }, … },
      "portsDigest": "sha256-e256…",
      "evaluator": "ifcx-param-example-build@1.0.0", "language": "ifcx-param/1.0" } } }
```

The record follows items 20 and 21 of [Annex C](#annex-c-open-items): no `tolerance`, and
`evaluator` as `<name>@<semver>`.

The baked `Body` node `2abb278e-…`, shared by both `B600` occurrences, holds
`usd::usdgeom::mesh`, inherits `material`, and carries `ifcxparam::baked` with
`outputDigest` `sha256-88f0…`.

## Worked example: a casement window

[examples/casement-window.json](examples/casement-window.json) is the v1.1 worked example, declaring
`ifcx-param/1.1`, and [examples/casement-in-wall.ifcx](examples/casement-in-wall.ifcx) its carrier.
Object frame: right-handed, Z up, X along the width, Y from the host's exterior face towards the
interior, origin at the bottom-left of the opening on the exterior face. `opening: left` puts the
hinges on the left seen from the exterior.

The plan's cut classes follow the cut's actual height:

```json
"isCut": { "type": "boolean", "expr": "= isBound(cut) && cut.height > 0 m && cut.height < height" }
```

In the carrier, the type node comes from row `W15H12` of the inline table and carries `Height`,
which reads only the type-scoped `height`. The occurrence
is a child of a plain IFCX wall and has `Body.frameMaterial`, `Body.glazingMaterial`, `Void`
and two generated handles that share one baked `Body`. The window and handle definitions
are embedded, so the file evaluates offline. The bake profile there is `["Body"]`.

## Testing a step exactly

A check can test a step exactly by comparing integers: `mod(round(length / 1 mm), 200) == 0`
holds at 1400 mm, while `round(length / 200 mm) * 200 mm == length` does not, for the binary64
product shown under the step test in [Inputs](#inputs).

# Annex B. Observations about other implementations (informative)

**IFCX alpha reference code.** At commit 1a63082 of the IFCX
development repository: the loader accepts the TypeSpec header and UUID paths, although the
generated OpenAPI file still requires `version` and a path pattern that rejects UUIDs. The
order of `imports` does not give the layer order. Several `inherits` edges apply in member
order, later edges winning. The composer turns the children of a removed node into roots,
rejects `null` in a typed attribute, and carries an old derived record and old geometry over
a changed input unchanged. The validator checks only that a number is a number and an
array's items. The viewer fetches every import URL without an integrity check, and shows
baked nodes that no record lists. The rules in Part 1 do not depend on any of this.

**Example tool.** The examples were produced by a non-conforming [example tool](examples/README.md).
It checks `ifc` attributes against the [allowlist](../spec/settable-attributes.md), and
`check-settable.mjs` checks the values the examples store.

**Window handing.** The casement window's hinge convention is its own. The v1.1 window follows IFC
handing, the convention of the export target; the example moves to it in M2
([Annex C](#annex-c-open-items) item 40).

# Annex C. Open items

Each item names the section it belongs to.

1. Status: the M0 deliverables not yet under [spec/](../spec/README.md) are open and not yet dated ([front matter](#ifcx-param-spec-sketch), [milestones](implementation.md#milestones)).
2. Settled by [Hashes and records](../spec/hashes-records.md) and [record-1.schema.json](../spec/schemas/record-1.schema.json): the procedural record schema, the derived record by role and the hash preimages; the choices that were open are items 106 to 110, 116 and 117, all decided ([Glossary](#glossary), [ADR 0005](adr/0005-geometry-ops-emit-procedural-tier.md)).
3. The npm tool `param_check` has the frame convention lint, as warnings only ([Frame convention](#frame-convention)). Which ports it reads and its tolerances are item 140.
4. Op member defaults and the v1.0 signatures are settled by the [Op catalogue](../spec/ops.md). **Decided 2026-12-07 (maintainer).** An op named in a `difference`, `union`, `place` or `mirror` `of` is consumed: it is not drawn on its own; `emit: false` hides only ops that no `of` names, and an `emit: false` operand still takes part (M1a). What an `element` produces is below. **Provisional since 2027-01-01 (M2).** `place` and `mirror` are specified in [Placed ops](../spec/ops.md#placed-ops) and [Mirror planes](../spec/transforms-identity.md#mirror-planes). **Decided 2027-01-01 (M2).** [`limitDrawn`](../spec/limits.md#counting-placed-ops) allows 1,000,000 visits to ops and boolean operand names per definition across the walks for distinct placement targets, even in unused bodies. Of what was open: an `of` names an op of a list that encloses the `place`, and one in another `repeat` body, `switch` case or `group` is a load error; a boolean brings its operands along, which stand beside the op named or in it; an op that only a `place` or `mirror` names is evaluated where it is drawn and not where it is written; a plane is one entry of `frames`, in the frame of the `mirror`, and `limitFrames` counts it; a plane written as an expression is a load error; a `use` under two planes reads `normal` again; placing one `use` twice, or placing it and using it as an operand, is `duplicateKey` at its `id`, shared or not; `handedness` from a flex case or an instance reflects nothing. The examples of a door and a window name a jamb or a stile in a `mirror` alone, and so draw the reflected one only: they need a `place` of it too, which changes their digests (in the slice for 2D representations, which completes the two products). `element` is specified in [Child elements](../spec/ops.md#child-elements): its `class` is required; it stands only in a `Body` entry, and in a `repeat` it is 1.3; its child has the address a shared `use` there would have, and what it holds is addressed from it; its expressions read the names of the definition, and no `of` crosses its edge; its entries go by the bake profile of the instance, where their identifiers count as declared; it has no pin, no stored value and no derived record, so the record of the instance lists its baked children as `flight/Body`, and it enters no body key; it counts as a `use` in `limitUseCount` and `limitUseDepth`, and weighs as much (item 22).
5. Settled by [Types and numerics](../spec/types-numerics.md#units) and [ADR 0003](adr/0003-expression-language-units-and-geometric-types.md): the named units, the base units and the compound-unit grammar, which the [wire schemas](../spec/wire-schemas.md#identifiers-and-literals) follow; item 100 records the decision.
6. **Decided 2026-12-07 (maintainer).** The signatures of `switch`, `len`, `at`, `sum` and `flatten` are specified in M2; the branches of `switch` unify as those of `if` do. An empty list takes its element type from its declaration (an input, derived value or property); `sum` of an empty list with no declared element type is a type error, a load error. No input, derived value or property can declare a list type before the release that adds declared `list` types (item 37), so until then `sum` of an empty list is always that type error, checked once M2 specifies the signatures. T2 (item 101) now carries this rule: a list literal alone has no element type, and the declaration supplies one ([Builtin catalogue](../spec/builtins.md#catalogue), [Types and numerics](../spec/types-numerics.md#decisions) T2). **Provisional 2027-01-01.** The signatures are in the [builtin catalogue](../spec/builtins.md#switch): `switch` takes literal keys, no two equal, and an optional default, and no match without one is the evaluation error `switchMiss`; `at` counts from 0, an index outside the list is `listIndex`, and the elements unify; `sum` adds left to right; `flatten` takes off one level, and `limitListLength` bounds at load what the calls of one expression give, each element of which Cost counts as a node ([B3](../spec/builtins.md#decisions)).
7. The closed per-class `ifc` attribute allowlist: settled for IFC4 ADD2 TC1 and IFC4.3 ADD2 by [Settable IFC attributes](../spec/settable-attributes.md) and [ADR 0012](adr/0012-ifc4-export.md). **Decided 2026-12-07 (maintainer).** That file's items 2, 3, 5 and 6 stand as written: a wrong value kind is a load error, an `IfcPositiveLengthMeasure` of zero or below is an evaluation error when computed and a load error when literal, both with the code `ifcBound`, `ApplicableOccurrence` is excluded, and spatial element types and IFC4 `ElementedCase` classes are not covered ([Decisions](../spec/settable-attributes.md#decisions), [Properties and IFC attributes](#properties-and-ifc-attributes)).
8. Settled by the [error code registry](../spec/error-codes.md), with [ADR 0013](adr/0013-conformance-and-second-implementation.md) and [ADR 0017](adr/0017-resource-limits.md): codes for flex `error`, the limits and the error model; load error diagnostics, a slot candidate's own bound and the members of a step 4 charge or `slotCycle` are item 92 ([Flex cases](#flex-cases), [Limits](../spec/limits.md#the-table)).
9. **Decided 2026-12-07 (maintainer).** A definition's `catalog` member names the package family, an id prefix every package of a split catalog shares; any package in the family may hold rows, and the type node's pin picks the one, so adding a package changes no definition pin ([Tables and data packages](#tables-and-data-packages)). Whole path segments decide the prefix (item 136).
10. **Decided 2026-12-07 (maintainer).** A reader that reads an object only as baked checks the shape of each port and that the derived record's port digest matches its stamp. The digest is `portsDigest`, a member of the derived record: item 146 gives its preimage and the check ([Ports](#ports)).
11. **Decided 2026-12-07 (maintainer).** LTplus-AG controls the `ifcxparam::` namespace and its migrations until the submission to buildingSMART in M6, which ships a key rename migration ([IFCX carrier](#ifcx-carrier), [ADR 0001](adr/0001-ifcx-extension-namespace.md)).
12. The carrier targets the IFCX alpha encoding and will be redone for the post-alpha encoding ([IFCX carrier](#ifcx-carrier)).
13. A self-contained prose transcription of the reference maths functions. [Types and numerics](../spec/types-numerics.md#elementary-functions) defines `sin`, `cos`, `tan` and `atan2` as the results of the fdlibm port in `rust/param/src/math` at a pinned commit, with its vectors as a necessary, not sufficient, test set; until the transcription exists, that module is the definition ([ADR 0004](adr/0004-numeric-determinism.md)).
14. Settled by the [Op catalogue](../spec/ops.md#tessellation): 32 points per circle and 8 sweep segments per started quarter turn of a revolve ([Tessellation](#tessellation), [ADR 0004](adr/0004-numeric-determinism.md)). Amended, decided 2026-12-22 (maintainer): a circle had 16 points, half as many as a full revolve, so two round parts of one radius did not fit. With 32 their corners are the same numbers around one axis seen from one direction, and otherwise within about 1e-15 m at the size of a building part; a revolve of another angle than 90, 180, 270 or 360 deg in general has other corners ([Tessellation](../spec/ops.md#tessellation)). The other way round, a revolve of 16 segments a turn, would have fitted too and with fewer points, but it would put every revolve up to 1.9% of its radius inside the true surface. ADR 0004 has the numbers.
15. A conformance case for each metered limit: [Limits](../spec/limits.md#vectors) gives boundary vectors for each. Those of `limitListLength` are for its load part, `flatten` (1.1); the cases at evaluation come with the 1.2 builtins ([ADR 0013](adr/0013-conformance-and-second-implementation.md)).
16. Counting rules settled by [Expression and structure limits](../spec/limits.md) and [ADR 0017](adr/0017-resource-limits.md); the counting choices are items 111 to 115. Decided 2026-12-22 (maintainer): v1.0 is released with the numbers as they stand. A limit can be raised after v1.0 and not lowered, since a file within the old one stays valid; no number was tried on a maker's real product yet. The op weights are measured (item 22) and the watchdog values are placeholders ([Watchdogs](../spec/limits.md#watchdogs-and-per-file-limits)). Decided 2026-12-22 (maintainer): `limitFileBytes` is 500,000,000, down from 536,870,912, since the longest string of Node 22 has 536,870,888 characters. Decided 2026-12-22 (maintainer): the kernel-steps watchdog is per instance, and an instance may pass it where the kernel cannot see an instance start and bounds each call by itself ([Watchdogs](../spec/limits.md#watchdogs-and-per-file-limits)).
17. Example digests are illustrative: the example tool does not conform ([Annex B](#annex-b-observations-about-other-implementations-informative)).
18. **Decided 2026-12-07 (maintainer).** Migrations are `rename` for inputs in a definition's `migrations`, and `renameRow` and `removeRow` with `mapTo` for package rows, each an ordered list per version; value transforms may be added later. Specified with the M5 upgrade tool ([Enums](#enums), [Tables and data packages](#tables-and-data-packages)).
19. **Decided 2026-12-07 (maintainer).** `language` values after `ifcx-param/1.3` stay open until the 1.3 release ([Definition documents](#definition-documents)).
20. **Decided 2026-12-07 (maintainer).** v1.0 records have no `tolerance`: records compare bit-exact and a boolean's mesh decides no pass ([IFCX carrier](#ifcx-carrier), [Derived record](../spec/hashes-records.md#derived-record), [ADR 0013](adr/0013-conformance-and-second-implementation.md)).
21. **Decided 2026-12-07 (maintainer).** A record's `evaluator` is `<name>@<semver>`, such as `ifcx-param@0.2.0`; it is informational and in no hash ([IFCX carrier](#ifcx-carrier), [Derived record](../spec/hashes-records.md#derived-record)).
22. **Decided 2026-12-07 (maintainer).** Per-op cost weights are measured with the kernel bench on real content in M1a and settled for v1.0 ([Limits](../spec/limits.md#op-weights)). Decided 2026-12-22 (maintainer): the weights are counted in instructions and not timed, `limitCost` stays 10,000,000, and the weight of `difference` and `union` counts the evaluator's own part, as that of any other op counts its cheapest form, with a stub in place of the kernel. `limitOutput` and the kernel's own budget bound the kernel's work. Provisional since 2027-01-01: `place` and `mirror` weigh 1, as a `group` does, and an `element` 13, as a `use` does, until the bench measures them. Both weigh 1, since a boolean of two blocks costs the evaluator less than the two blocks alone ([research note 13](research/13-op-cost-weights.md)).
23. **Decided 2026-12-07 (maintainer).** The locally provisioned pin list is a file in the user's configuration; a definition embedded in the file counts as provisioned only when the user opens the file with explicit trust; the index that carries yanks comes in M5 ([Evaluation and errors](#evaluation-and-errors), [ADR 0011](adr/0011-versioning-distribution-and-resolution.md)).
24. **Decided 2026-12-07 (maintainer).** `ui` holds `enabled`, `visible`, `group` and `order`, and no other member ([Inputs](#inputs)).
25. **Decided 2026-12-07 (maintainer).** When two layers each give a representation entry with one identifier and view, the last layer's entry replaces the whole entry ([Representations](#representations)).
26. **Decided 2026-12-07 (maintainer).** A `repeat` key counts as built from the index alone when its expression, after closing over derived values, reads no name but the index variable; the test is syntactic (M2) ([`repeat`](#repeat)).
27. **Decided 2026-12-07 (maintainer).** The `licence` and `outputGrant` values move into the normative text as a closed set after the M1b legal review; until then [ADR 0018](adr/0018-licence-and-output-grant.md) defines them ([Definition documents](#definition-documents)).
28. **Decided 2026-12-07 (maintainer).** A 2D child holds curves of one style; curves of several styles go into one child per style (M2); item 214 splits them by class too ([View cut and authored 2D](#view-cut-and-authored-2d)).
29. Enumeration membership tables for `ifc` values per target schema: published in [Settable IFC attributes](../spec/settable-attributes.md#the-json-list). **Decided 2026-12-07 (maintainer).** A value that is a member of the enumeration in any schema covering the class loads; an export to a target schema that lacks it is an export error ([Properties and IFC attributes](#properties-and-ifc-attributes)).
30. Settled by the [Op catalogue](../spec/ops.md#meshes) and [Transforms and generated identity](../spec/transforms-identity.md#reflection-and-winding): point rounding, the point and triangle order of each solid in its local frame (a tilted extrusion included), the full-turn revolve seam, assembly without union, the revolve direction, the order of arithmetic in a transform, and the two indices a mirrored triangle swaps. A boolean's mesh stays kernel-specific (item 57) ([Meshes](#meshes), [ADR 0005](adr/0005-geometry-ops-emit-procedural-tier.md)).
31. **Decided 2026-12-07 (maintainer).** The join seam, the material partition of a layered body and branch-to-interior joins are specified in M3 with the wall and railing examples; branch joins may be cut if M3 runs long ([Part 3](#part-3-v12-and-v13-design-direction)). Decided by the maintainer on 1 January 2027: a join moves the end of a sweep onto a plane, in place of `clips`, since `clips` leaves a notch at the corner. Decided with it in [ADR 0023](adr/0023-paths-sweeps-layers-and-joins.md#decisions): the exterior on the right of travel, `cavity` layers, and in IFC4 the materials of a set only. Its other rules, branch joins among them, stay proposed.
32. **Decided 2026-12-07 (maintainer).** The rows marked draft in the [export mapping](export-ifc4.md), including GlobalIds for entities with no IFCX node and the model view a file with openings declares, are confirmed at the start of M1d against the export acceptance bar, with the IDS and IfcOpenShell checks; until then they stay draft (done 2026-12-22 for v1.0, with the choices of item 182); opening placement is confirmed in M2, since openings are v1.1 ([Generated identity](#generated-identity)).
33. **Decided 2026-12-07 (maintainer).** A shared `use` child, which has no type node, holds its definition's `ifc.type` itself, as the `type` member of its own `ifcxparam::ifc` ([Properties and IFC attributes](#properties-and-ifc-attributes)). **Clarified 2026-12-11 (maintainer).** After ports and properties the child evaluates `ifc.occurrence`, then `ifc.type`, each in name order.
34. **Decided 2026-12-07 (maintainer).** Steps 2, 6 and 7 of [Expanding a type node](#expanding-a-type-node) stand as written.
35. **Decided 2026-12-07 (maintainer).** The orthogonality test on evaluated frame axes accepts axes orthogonal within a fixed bound in ulps instead of exactly. **Decided 2026-12-22 (maintainer).** The bound is 2^-44, 256 ulps of 1, counted against the product of the two axes' lengths, so it is an angle of about 3.3 × 10^-12 deg; the [research note](research/12-frame-axis-bound.md) derives it and lists the alternatives ([Representations](#representations), [Frames](../spec/transforms-identity.md#frames)).
36. Settled by [Wire schemas](../spec/wire-schemas.md#core-schema): the core schema is [core-1.ifcx](../spec/schemas/core-1.ifcx), the generated-schema projection is [generated-1.json](../spec/schemas/generated-1.json), and an inline schema differs from the regenerated one when the two are different JSON values; item 135 covers later versions ([ADR 0001](adr/0001-ifcx-extension-namespace.md)).
37. **Decided 2026-12-07 (maintainer).** Each construct below is specified by the milestone that adds it: M2 for 2D and hosts, M3 for paths and sweeps; until then no release allows them, or their meaning is not fixed. They are: `fill` and `textAnchor` and their members; an optional derived `section` and whether it is an op; what the members of `sweep`, `sweepLayers` and `polyline3` mean, and the members of path, layer set, profile set and join records; the member kind of a `use` op's `context`; the signatures of `range`, `map` and the path functions; a lambda as a lambda's body; field paths on names other than contexts (a `layerSet` input, a lambda variable, a list element, all read by the wall draft); `layerSet` and `profileSet` as types of derived values and columns; `point`, `vector`, `frame`, `list` and `record` as declared types; what the representation identifiers `FootPrint`, `Annotation` and `Axis` hold; the release that lifts the upright-only hosted placement ([Hosts and cutting](#hosts-and-cutting)); and how the carrier's release rule applies where no record gives a `language`: a plain host, and a project node's `bakeProfile.cutHeight` in a file that mixes releases ([Release](#definition-documents), [IFCX carrier](#ifcx-carrier)). For the 1.2 constructs a proposal is in [ADR 0023](adr/0023-paths-sweeps-layers-and-joins.md), of which its [decisions](adr/0023-paths-sweeps-layers-and-joins.md#decisions) 1, 2, 6 and 8 (side of the layers, joins, air layers, IFC4 export) were decided by the maintainer on 1 January 2027; the rest stays proposed.
38. **Decided 2026-12-07 (maintainer).** The [step test](#inputs) rounds the quotient (v − base) / step once to the nearest integer k and compares base + k × step, rounded once to binary64, with v; so 1.4 m at step 0.2 m is on its step. This replaces reading the decision as "integer quotient only". A quotient exactly midway between two integers is not on its step ([Inputs](#inputs), [Evaluation and errors](#evaluation-and-errors) step 4).
39. **Decided 2026-12-07 (maintainer).** The members of the 1.1 2D ops (`from`, `to`, `center`, `radius`, `start`, `end`, `points`, `closed`) are specified in M2 against the 2D shapes of IFC5 draft PR #93 that [ADR 0005](adr/0005-geometry-ops-emit-procedural-tier.md) references ([Ops](#ops), [View cut and authored 2D](#view-cut-and-authored-2d)).
40. **Decided 2026-12-07 (maintainer).** The v1.1 window's hinge convention follows IFC handing, the convention of the export target ([Annex B](#annex-b-observations-about-other-implementations-informative)).
41. **Decided 2026-12-07 (maintainer).** A writer clears `ifcxparam::stale` on any successful emit in its own layer; its `reason` is a code of the [error code registry](../spec/error-codes.md); the registry adds the marker reason `stale`, which names no error, for a node whose inputs or effective bake profile changed and that has not been re-evaluated (ruled 2026-12-07, maintainer). Ruled 2026-12-07 (maintainer): a `failed` marker whose failure raises no code carries the new registry code `checkFailed`, a marker reason with no kind; such a failure is a failed `error` check at either level or an error that reaches a check ([IFCX carrier](#ifcx-carrier), [Instance status](#instance-status)).
42. **Decided 2026-12-07 (maintainer).** Port `domain`, `flow` and `system` and a `repeat`'s `keyKind` take closed value sets; any other value is a load error. The sets, decided 2026-12-22 (maintainer): 4 values of `domain`, 3 of `flow`, 49 of `system`, 7 of them IFC4.3 only and an export error for IFC4, and `ordinal` for `keyKind`. `WIRELESS`, `USERDEFINED` and `NOTDEFINED` are in none. A later release may add a value ([Closed sets of a port](#closed-sets-of-a-port), [`repeat`](#repeat)).
43. **Decided 2026-12-07 (maintainer).** A table's `columns` maps a column id to `{role, type?, property?, uri?, displayUnit?}`, and an `input` column is named by its input's id, as the [wire schemas](../spec/wire-schemas.md) take it ([Tables and data packages](#tables-and-data-packages)).
44. **Decided 2026-12-07 (maintainer).** `etim-mc` is the only `frameConvention` value in v1.0; any other value is a load error ([Frame convention](#frame-convention)).
45. **Decided 2026-12-07 (maintainer).** Every `label` and `description` is metadata, wherever it stands, and none enters the evaluation digest; the vector `every metadata location` in `spec/vectors/hashes.json` pins it ([Member kinds](#member-kinds), [Hashes](../spec/hashes-records.md)).
46. **Decided 2026-12-07 (maintainer).** Every id matches `[A-Za-z][A-Za-z0-9_]*` other than `true` and `false`, which keeps the elbow's `DN` and the basin's `B600`; a `repeat` index may not equal an enclosing repeat's ([Definition documents](#definition-documents), [Lowering](../spec/grammar-and-lowering.md#lowering)).
47. **Decided 2026-12-07 (maintainer).** A solid's `material` is a bare input reference or its op has a `part`, else a load error; a solid with neither `material` nor `part` takes the object's material; a representation whose own solids mix split and unsplit is a load error. Ruled 2026-12-07 (maintainer): a solid with a `part` and no `material` is a load error (code `load`). Ruled 2026-12-07 (maintainer): the load check covers the definition's own solids; a mix that arises only through the records a non-shared `use` merges in, its child pinned by `ref` or selected by a slot, is the evaluation error `mixedPartition` at that occurrence. Ruled 2026-12-11: the records of one part name one material; a record whose part already holds another, `{ref}` against `{uri}` or two different values, is the evaluation error `partMaterial` at its path ([Material partition](../spec/hashes-records.md#material-partition)). Ruled 2026-12-22 (maintainer): only drawn solids count, for the split and for `partMaterial`; an operand and a hidden solid do not (item 129).
48. **Decided 2026-12-07 (maintainer).** A nested lookup package is keyed in `dependencies.packages` and `sourceHash` `packages` by its use site, `/` and the table name, as `bend/dims` ([Hashes and records](../spec/hashes-records.md#sourcehash)).
49. **Decided 2026-12-07 (maintainer).** A file without `ifcxparam::bakeProfile` has the profile `{"representations": ["Body"]}` ([IFCX carrier](#ifcx-carrier)).
50. **Decided 2026-12-07 (maintainer).** A publisher runs every flex case before publishing and tools run them on demand; a loader may skip them, as for definitions a file pins but does not embed ([Flex cases](#flex-cases)).
51. Supplied meshes. **Decided 2026-12-07 (maintainer).** A mesh digest MUST be on the locally provisioned pin list; a data package may carry mesh bytes; an instance whose mesh digest step 6 computes and finds unresolved is not evaluable; a supplied mesh takes one material and carries no normals; a supplied mesh reaching a `difference` operand is a load error where load can see it and the step 7 evaluation error otherwise. Ruled 2026-12-07 (maintainer): a digest chosen by value that is not on the pin list is `meshUnresolved`, checked at step 6, and only the instance that places the mesh is not evaluable; a literal digest not on the list, anywhere in the document, an untaken branch included, is still `notPinned` at load. Ruled 2026-12-07 (maintainer): a flex case may name `meshUnresolved` as its expected error, with `geometry: "none"`; conformance runs use a fixed, declared pin list and resolve supplied meshes from the file bundle only, never a local cache, so every machine agrees. Ruled 2026-12-11 (maintainer): a vector file that needs them declares them in two optional top-level members, as `definitions` in `resolution.json`: `pins`, an array of mesh digests (absent means empty), and `meshes`, a map from digest to the mesh object `{points, faceVertexIndices}`, standing for the file bundle; every case in the file shares them, and format strings stay unchanged ([Vectors](../spec/evaluation.md#vectors)). Ruled 2026-12-11 (maintainer): bytes not of the documented shape, exactly `{points, faceVertexIndices}` (another member, a point that is not three numbers, an index count that is not a multiple of 3), are `meshUnresolved` at step 6; so is a mesh with no triangles, since a `mesh` op has no empty result; a literal that is not a mesh digest is `meshDigest` at step 6 and never `notPinned`; and a `meshes` value in a vector file may also be a string holding the bytes as they stand, so non-canonical bytes and a point that is not finite (`1e999`) can be written. Decided 2026-12-22 (maintainer): the load rule for a `difference` counts a supplied mesh only in the entries of a nested definition that the `use` merges in, and says nothing of a nested definition that does not load, whose own error the parent reports. **Decided 2026-12-22 (maintainer):** a supplied mesh need not be closed, and `param_check` and `param_preview` warn of one that is not. **Provisional since 2027-01-01 (M2):** a `mirror` reflects one as it does any mesh, and swaps two indices of each triangle ([Reflection and winding](../spec/transforms-identity.md#reflection-and-winding)). Open: how the export mapping writes one, reflected or not; and whether a host cut (1.1) may subtract from a body that holds a supplied mesh ([Supplied meshes](#supplied-meshes)).
52. **Decided 2026-12-07 (maintainer).** An instance whose node fails a validation rule that value resolution or evaluation finds is not evaluable: a reader shows its stored body with a diagnostic, and neither skips the node nor rejects the file ([Error kinds](#error-kinds), [Steps](#steps), [`use` and slots](#use-and-slots)).
53. **Decided 2026-12-07 (maintainer).** `when`, the op member `material`, an op's `at` and `part` are geometry arguments, so an error reaching them stops evaluation; an error that reaches only `ui.enabled` or `ui.visible`, or only an envelope the effective profile leaves out, does not fail the instance ([Evaluation order](../spec/evaluation.md#evaluation-order)). **Clarified 2026-12-11 (maintainer).** Step 7 meshes the parent first, then shared children in use-site order. Expanded uses, including shared children, count against the top-level instance’s limits.
54. How frames compose is settled by [Transforms and generated identity](../spec/transforms-identity.md#frames). **Decided 2026-12-07 (maintainer).** A profile op's own `at` applies first, in the profile plane, before the `extrude` or `revolve` frame, innermost first as other frames ([Representations](#representations)). **Ruled 2026-12-18 (maintainer).** The evaluated `at` is stored as a frame member of the profile record, not resolved into outline points and not added to the solid's `frames`. The member is `frame`, in the form of an entry of `frames`, absent when the profile op has no `at` ([Hashes and records](../spec/hashes-records.md#procedural-records) H1). The frame keeps the profile plane, or it is the evaluation error `profileFrame` ([Profile frames](../spec/transforms-identity.md#profile-frames)); which tests read the placed outline is in [Placed outlines](../spec/ops.md#placed-outlines). **Ruled 2026-12-18 (maintainer).** The cap of a polygonal outline is triangulated before the profile op's `at` places it ([Cap triangulation](../spec/ops.md#cap-triangulation)) and once, on the outline as given: an `at` that turns the profile over maps the triangles to the reversed points and does not clip again, so neither rounding nor a flip can leave a valid outline without an ear.
55. **Decided 2026-12-07 (maintainer).** A flex case's `expect.properties` maps a property key to a typed literal, and a case evaluates under the bake profile `{"representations": ["Body"]}`, as the resolution vectors do ([Flex cases](#flex-cases)). **Decided 2026-12-22 (maintainer).** In `expect.derived` and `expect.properties` a bare JSON number is an integer, never a quantity: a dimensionless 0.35 is `{"q": "0.35", "u": "1"}`. A bare number that is no safe integer, an AST node, `null` or a list there is a load error at the value, and a `{q, u}` with a member missing, unknown or malformed is one at that member; a bare integer for a quantity fails the case. An expected quantity takes every unit of its dimension ([Units of an input's literals](../spec/types-numerics.md#units-of-an-inputs-literals)).
56. **Decided 2026-12-07 (maintainer).** `Clearance` is reserved for envelopes: a `Clearance` representation entry beside envelopes, or a part whose baked child name collides with an envelope's, is a load error ([IFCX carrier](#ifcx-carrier)).
57. **Decided 2026-12-07 (maintainer).** v1.0 has no boolean mesh rule: two kernels may disagree on whether a boolean fails, and a boolean's result decides no conformance pass ([Steps](#steps), item 30, [ADR 0013](adr/0013-conformance-and-second-implementation.md)).
58. **Decided 2026-12-07 (maintainer).** A `repeat`'s `count` is an integer, `max` an integer literal and `key` a string; a value of another type is a load error, even when computed (ruled 2026-12-07, maintainer); at evaluation a computed value is checked only for range, key format and duplicate keys, never for type ([`repeat`](#repeat)).
59. **Decided 2026-12-07 (maintainer).** `use` value bindings count as edges of the evaluation graph, so a cycle through them is a load error; none can close in v1.0 ([Evaluation order and diagnostics](../spec/evaluation.md#the-graph)), and M2 specifies them with datums and context ([Steps](#steps), [`use` and slots](#use-and-slots)). **Provisional since 2027-01-01 (M2).** Datums and derived values are one graph, and no binding closes a cycle through a datum either. [Datums](../spec/datums.md#decisions) lists what it settles beyond ADR 0002: exactly one form for a datum, the order of operations of a midpoint and a mirror image, the axis rule for a bare reference in a frame that is not turned, and no form for an axis. [Context](../spec/context.md#decisions) lists what it settles beyond ADR 0008: the name of a context alone only in `isBound` and in a `use`, a host of another class as unbound, a view cut that no `use` passes on, and fields of an enum that no `ref` passes on.
60. **Decided 2026-12-07 (maintainer).** A `lookup` that reads a `null` cell in its column returns unset. Ruled 2026-12-07 (maintainer): using that value is the evaluation error `unsetCell` at that field path, and v1.0 has no way to test for it (`isSet` takes only an input name) ([Tables and data packages](#tables-and-data-packages)).
61. **Decided 2026-12-07 (maintainer).** `sourceHash` `context` holds every context and field an expression names, untaken branches included, independent of values ([Hashes](../spec/hashes-records.md)). **Provisional since 2027-01-01 (M2).** A `use` that passes a context on names every field of it, and `interface.outputs` enter no hash ([Context](../spec/context.md#hashes-and-records)).
62. **Decided 2026-12-07 (maintainer).** From v1.1 a void overshoots its host by at least 1 mm at each face that would otherwise be coplanar with a host face, checked as a load-time lint and as an evaluation error, as [ADR 0004](adr/0004-numeric-determinism.md) and [ADR 0013](adr/0013-conformance-and-second-implementation.md) proposed ([Hosts and cutting](#hosts-and-cutting)).
63. **Decided 2026-12-07 (maintainer).** `ifc.type` may not read an instance-scoped input through a datum, as for direct reads and reads through derived values ([Properties and IFC attributes](#properties-and-ifc-attributes), [Datums](#datums)). In effect since M2, with datums ([Datums](../spec/datums.md#in-an-expression)).
64. **Decided 2026-12-07 (maintainer).** Instances evaluate in node-path order, so the instances left pending after a per-file limit are fixed. Ruled 2026-12-07 (maintainer): only top-level instances do; generated children keep their evaluation order, index order for a `repeat`, and count towards the per-file instance limit; a shared child's generated children are evaluated in index order at its first use site in definition order within each top-level instance, and a later use site there reuses them only when everything the child reads is identical to the first site's (values, slot values and context bindings such as `handedness`); reuse covers the evaluation result only, and each placement takes its own node paths and GlobalIds; every use site that places them counts towards the per-file instance and vertices-baked limits, reused or not; a flex case interrupted by a per-file limit gives no result ([Limits](../spec/limits.md#watchdogs-and-per-file-limits), [Flex cases](#flex-cases)). Ruled 2026-12-18 (maintainer): a reused placement also charges the per-instance limits (`limitLookup`, `limitRecords`, `limitOutput`) at every use site, reused or not, so reuse is never visible in a result. Decided 2026-12-22 (maintainer): the per-instance limits added since, `limitFrames`, `limitRecordText` and `limitValueBytes`, are charged in the same way (items 144 and 158 to 160), and a failed or not evaluable instance keeps its charges against the per-file limits. Decided 2026-12-22 (maintainer), three more points of [Limits](../spec/limits.md#watchdogs-and-per-file-limits): a file's flex cases charge it in the caller's order; a top-level instance counts as evaluated when its evaluation starts, a generated child after its bindings, value tests and table checks; and step 7 counts `limitOutput` bytes mesh by mesh, next to the vertices ([Counting a mesh](../spec/limits.md#counting-a-mesh)). **Provisional since 2027-01-01 (M2).** An instance that reads its host is evaluated after it, and is pending while the host has no current result ([Host](../spec/context.md#host)).
65. **Decided 2026-12-07 (maintainer).** M1b adds value types for a dimensionless number, pressure, time, volumetric flow and voltage, each with a typed literal ([Values, types and units](#values-types-and-units), [Units](../spec/types-numerics.md#units)). Names and units, decided 2026-12-22 (maintainer): `dimensionless`, `pressure`, `time`, `volumetricFlow` and `voltage`; a dimensionless literal has the unit `1`, and a volumetric flow input takes `m3/s`, `m3/h` or `l/s` ([Types and numerics](../spec/types-numerics.md#decisions) T5). Ruled 2026-12-07 (maintainer): `IfcTendon` `FrictionCoefficient` and `PreStress` become settable in M1b, once the dimensionless and pressure types exist; `FrictionCoefficient` keeps the 0..1 bound of `IfcNormalisedRatioMeasure`, an evaluation error when computed and a load error when a literal, both with the registry code `ifcBound` ([Settable attributes](../spec/settable-attributes.md#decisions) decision 4).
66. Settled by [Transforms and generated identity](../spec/transforms-identity.md#generated-identity): the parent path is the nearest enclosing node's path as written, and each step adds its op id and then its repeat keys, outermost first ([Generated identity](#generated-identity), [ADR 0010](adr/0010-composition-iteration-and-generated-identity.md)).
67. **Decided 2026-12-07 (maintainer).** A hollow profile's `wall` of zero or below is an evaluation error, as for other invalid sizes ([Ops](#ops)).
68. **Decided 2026-12-07 (maintainer).** A v1.1 definition declares a void instead of a `cutOut` envelope: `cutOut` becomes a void in 1.1 ([Envelopes](#envelopes)).
69. **Decided 2026-12-07 (maintainer).** An accessory's article number and GTIN are table columns, so they may differ per row; the [export mapping](export-ifc4.md#catalog-fields) writes each accessory as an `IfcRelAggregates` child with its own type information. Items 172 and 173 have the columns. Open: selecting an accessory by an instance-scoped input or an enum member, which the decision does not address ([Tables and data packages](#tables-and-data-packages)).
70. **Decided 2026-12-07 (maintainer).** The cable port fields align with ETIM's voltage, phase and cross-section features; `voltage` is nominal, with a field added in M1b that says AC or DC; `phases` is 1 to 3; the voltage value type is item 65 ([Ports](#ports)). Decided 2026-12-22 (maintainer): the port keeps one nominal `voltage` and one `crossSection`; a range is two inputs of the definition. The AC or DC field is `voltageType` with `AC`, `DC` and `ACDC`, on `CABLE` ports only: a literal outside the set is a load error (`load`), a computed value the evaluation error `portVoltageType`, and a port that leaves it out does not say. A row that does not state the type leaves the member out (item 165); it never goes in as `ACDC`. Records store the name and the values, so they are final.
71. **Decided 2026-12-07 (maintainer).** The stamp records the bake profile's digest, which a reader compares on read. **Decided 2026-12-22 (maintainer).** v1.0 defines it: `bakeProfileDigest` is the digest of `{"v": "ifcx-param-profile/1", "bakeProfile": ...}` over the effective profile, as the `sourceHash` preimage has it. **Decided 2026-12-22 (maintainer).** It is required in every record of an instance, since a reader could not tell a missing one from a right one, and no v1.0 has been announced whose records lack it. A digest that differs makes the instance stale and is no validation error ([Bake profile digest](../spec/hashes-records.md#bake-profile-digest)). **Decided 2026-12-22 (maintainer).** Such an instance is an export error, as one marked `stale` is, and so is one whose record has no `bakeProfileDigest`; an exporter needs no evaluator to find either ([Types and occurrences](export-ifc4.md#types-and-occurrences)).
72. **Decided 2026-12-07 (maintainer).** Every document member beyond `form`, `kind`, `id`, `version` and `language` (and a data package's required members) is optional, `class`, `inputs` and `representations` included, and so is every frame member, as the [wire schemas](../spec/wire-schemas.md#required-members) take them; this can be tightened before v1.0 ([Definition documents](#definition-documents)). Ruled 2026-12-07 (maintainer): every frame, an `at`, a port `frame` or a datum `frame` (1.3), gives both `axis` and `refDirection` or neither; one without the other is a load error (code `load`) ([Frames](../spec/transforms-identity.md#frames)).
73. **Decided 2026-12-07 (maintainer).** A source document may hold an AST node in an expression position, as the [wire schemas](../spec/wire-schemas.md#expression-positions) accept ([Expression forms](#expression-forms)).
74. **Decided 2026-12-07 (maintainer).** `label`, `description` and `message` are localised texts everywhere, as the [wire schemas](../spec/wire-schemas.md#identifiers-and-literals) take them ([Member kinds](#member-kinds)).
75. **Decided 2026-12-07 (maintainer).** The three table forms (inline `columns` and `rows`, a pinned lookup `package`, a `catalog`) exclude one another, and an inline table may take `mustMatchRow`, as the [wire schemas](../spec/wire-schemas.md#required-members) take them ([Tables and data packages](#tables-and-data-packages)).
76. **Decided 2026-12-07 (maintainer).** The generated schema of an `ifcxparam::bind::` key (1.1), including the type of `anchor`, is specified in M2 with datums and context ([IFCX carrier](#ifcx-carrier), [Context](#context)). **Provisional since 2027-01-01 (M2).** No context of v1.1 is bound by such a key, so it is of v1.2; its value is `{node: {ref}, anchor?}` with `anchor` the id of an anchor, a string ([Later releases](../spec/context.md#later-releases)).
77. **Decided 2026-12-07 (maintainer).** A wire schema takes a new version only on a breaking change; additive releases stay on version 1, which covers `ifcx-param/1.0` to `ifcx-param/1.3` ([Wire schemas](../spec/wire-schemas.md#use)).
78. **Decided 2026-12-07 (maintainer).** A port gains an optional `height`; when it is set, `size` is the width, which covers rectangular ducts ([Ports](#ports), [research note 10](research/10-iso-16757-comparison.md)). Ruled 2026-12-18 (maintainer): a port with `height` and no `size` is a load error (code `load`), on a `CABLE` port too, reported at the missing `size` as item 72's frame pair is.
79. **Decided 2026-12-07 (maintainer).** Operating-point properties (pressure drop, flow noise, octave-band levels) are out of v1.0, to be revisited after the ISO 16757 comparison ([Values, types and units](#values-types-and-units), [Builtin catalogue](../spec/builtins.md#lookup), item 65, [research note 10](research/10-iso-16757-comparison.md)).
80. **Decided 2026-12-07 (maintainer).** Only an `article` column reaches `ifcxparam::catalog` `articleNumber`; a computed article number is held in generated rows, not set by an expression ([Tables and data packages](#tables-and-data-packages), [research note 10](research/10-iso-16757-comparison.md)).
81. **Decided 2026-12-07 (maintainer).** Each envelope kind takes the ISO 16757-2 clause 5.3 definition of the space type it maps to; the examples are fixed to match in M1b, among them the basin's `installation` envelope, which today holds the product's own extent, and its `functional` envelope, which holds the user's space in front and so is access space under those definitions ([Envelopes](#envelopes), [research note 10](research/10-iso-16757-comparison.md)).
82. **Decided 2026-12-07 (maintainer).** The ISO 16757-2 overall space is derived on export, and v1.0 adds no envelope kinds, so placement and transportation has none ([Envelopes](#envelopes), [research note 10](research/10-iso-16757-comparison.md)).
83. **Decided 2026-12-07 (maintainer).** A table with `input` columns enforces itself: input values that match no row are a validation error, without a check repeating the table (M1b). **Decided 2026-12-21 (maintainer).** It covers an occurrence's own instance-scoped overrides: an occurrence whose own values match no row is a validation error, and the object keeps its last valid geometry. The code is `rowNoMatch`; items 153 to 155 and 157 settle the rest ([Tables that check themselves](../spec/value-resolution.md#tables-that-check-themselves), [research note 10](research/10-iso-16757-comparison.md)).
84. **Decided 2026-12-07 (maintainer).** `get` has no call form in expression text; `get(...)` is a load error ([Text grammar and lowering](../spec/grammar-and-lowering.md#decisions) G1).
85. **Decided 2026-12-07 (maintainer).** A literal whose exact value rounds past the largest finite binary64 is a load error ([Text grammar and lowering](../spec/grammar-and-lowering.md#decisions) G2).
86. **Decided 2026-12-07 (maintainer).** `null` in an expression position is a load error ([Text grammar and lowering](../spec/grammar-and-lowering.md#decisions) G3).
87. **Decided 2026-12-07 (maintainer).** No release adds a record literal to expression text; records come from member shapes and contexts ([Text grammar and lowering](../spec/grammar-and-lowering.md#decisions) G4).
88. **Decided 2026-12-07 (maintainer).** Rows in value resolution follow the [Rows](../spec/value-resolution.md#rows) rules ([Value resolution](../spec/value-resolution.md#decisions) V1, [Tables and data packages](#tables-and-data-packages)).
89. **Decided 2026-12-07 (maintainer).** An upgrade applies the definition's input migrations, version by version in ascending order, then the package's row migrations, each list in its order ([Value resolution](../spec/value-resolution.md#decisions) V2; the format is item 18; [ADR 0011](adr/0011-versioning-distribution-and-resolution.md)).
90. **Decided 2026-12-07 (maintainer).** V3, V4 and V5 of [Value resolution](../spec/value-resolution.md#decisions) stand as written, and `childValue` compares a default URI with the URI of the shared child's material node ([IFCX carrier](#ifcx-carrier), [Inputs](#inputs), [Flex cases](#flex-cases)). Clarified 2026-12-11: an optional material with no default that a flex case or use site leaves out is unset, so a solid that reads it is `unsetInput`; a flex case has no `missingMaterial`.
91. **Decided 2026-12-07 (maintainer).** E1 of [Evaluation order and diagnostics](../spec/evaluation.md#decisions) stands; a shared child's outputs evaluate after its geometry; a mesh coordinate that is not finite is reported at its op in step 7; other gaps follow the step order. Ruled 2026-12-11: a `revolve` evaluates every member, `material` included, before O7's `revolveAngle` and `revolveProfile` tests, so an expression error in any member comes before them ([Canonical order](../spec/evaluation.md#canonical-order)). Open: how O7 meets an expression error raised in an `extrude`, or inside a profile against that profile's own O7 tests (an `extrude`'s, a `revolve`'s or one on its own), which member a non-finite coordinate names and whether step 7 moves the coordinates O7 orders in step 6, and what `expect.checks` records for a root check a `limitLookup` or `limitListBytes` reaches ([Steps](#steps)).
92. **Decided 2026-12-07 (maintainer).** E2 of [Evaluation order and diagnostics](../spec/evaluation.md#decisions) stands as written: code `load`, kind `load`, a candidate over its own bound fails to load; a loader reports every load error of a document, sorted by field path ([Error kinds](#error-kinds)); amended 2026-12-18 by item 123.
93. **Decided 2026-12-07 (maintainer).** An `extrude` or `revolve` whose profile's `when` is false gives an empty result, like any op whose `when` is false ([Op catalogue](../spec/ops.md#decisions) O1). Ruled 2026-12-11: a `revolve`'s `angle` is still tested then, as an `extrude`'s `depth` is.
94. **Decided 2026-12-07 (maintainer).** An `of` names ops in its own representation entry and scope only; one in another entry, one inside a `repeat` body or a `switch` case named from outside it, or a profile is a load error, and so is an empty `of` ([Op catalogue](../spec/ops.md#decisions) O2).
95. **Decided 2026-12-07 (maintainer).** A self-intersecting polygon is an evaluation error, found by an O(n²) segment test that `limitPoints` bounds ([Op catalogue](../spec/ops.md#decisions) O3). Ruled 2026-12-11: any contact between two edges counts, tested after the zero-area test and before ear clipping, with vectors; the work is charged to the kernel-steps watchdog ([Outlines](../spec/ops.md#outlines)).
96. **Decided 2026-12-07 (maintainer).** Meshes made under the mesh rules for representations without a boolean are conformance values, as records are; this amends [ADR 0013](adr/0013-conformance-and-second-implementation.md) ([Op catalogue](../spec/ops.md#decisions) O4).
97. **Decided 2026-12-07 (maintainer).** A profile op outside a `profile` member is a load error ([Op catalogue](../spec/ops.md#decisions) O5).
98. **Decided 2026-12-07 (maintainer).** The rules M0 added stand: the polygon errors, dropping a closing point, the empty-operand rules, O7's scoping, the composed frame storage, and keeping collapsed triangles ([Op catalogue](../spec/ops.md#decisions) O6); the order in which frames apply to points is in item 54.
99. **Decided 2026-12-07 (maintainer).** An `extrude` or `revolve` reports its errors in the reference tool's order (depth, profile, outline, ear clipping, rounding last), and an orientation or signed area that overflows while every point is finite is an error ([Op catalogue](../spec/ops.md#decisions) O7). Ruled 2026-12-11: an extent bound catches an orientation overflow, whatever order a tool tests in (O7). Ruled 2026-12-11: a full-turn `revolve` builds no caps, so it clips no cap and a `rectangle` profile whose cap would have no ear revolves; its profile's own conditions, a `polygon`'s ear clipping among them, and the `revolve`'s other conditions in O7's order still apply ([Cap triangulation](../spec/ops.md#cap-triangulation)). Clarification 2026-12-11 (#57): a required rectangle cap with no ear fails in step 6 at `profile` with `capTriangulation`, after the other O7 tests. A block reports that code at the op after checking its intervals. An orientation of a rectangle or block cap overflows to NaN only when the cap's width or height does, so that is `nonFinite` at the same path, tested before the ears.
100. **Decided 2026-12-07 (maintainer).** The named unit set and compound-unit grammar of [Types and numerics](../spec/types-numerics.md#units) stand, `min` included (so `l/min` is a unit), with named units only in an input's `default`, `range`, `step`, `allowed` and `steps` ([Types and numerics](../spec/types-numerics.md#decisions) T1; T5 adds `1` and three compounds for the types of item 65). Amended 2026-12-11: expression text also writes a compound unit after a numeral ([lowering rule 6](../spec/grammar-and-lowering.md#lowering), ADR 0020 D15).
101. **Decided 2026-12-07 (maintainer).** A list's type is the sequence of its element types, so two lists unify only at equal length, and `lookup`'s keys argument is a `list` node ([Types and numerics](../spec/types-numerics.md#decisions) T2).
102. **Decided 2026-12-07 (maintainer).** A `-0` in a stored value, a table cell or a context binding reads as `+0` ([Types and numerics](../spec/types-numerics.md#decisions) T3).
103. **Decided 2026-12-07 (maintainer).** `roundTo` of two integers is exact and its binary64 integral quotient otherwise is not range-checked; a `nearest` lookup compares rounded distances, a rounded tie picking the smaller key; a `nearest` or `range` lookup on a table with no set key is an evaluation error ([Builtin catalogue](../spec/builtins.md#decisions) B1).
104. **Decided 2026-12-07 (maintainer).** `concat` normalises its result to NFC, so a `concat` result is NFC like every string literal ([Builtin catalogue](../spec/builtins.md#decisions) B2).
105. **Decided 2026-12-07 (maintainer).** A derived value whose expression type unifies to a type other than its declared type is a load error ([Types and numerics](../spec/types-numerics.md#decisions) T4).
106. **Decided 2026-12-07 (maintainer).** The procedural record layout stands as [Hashes and records](../spec/hashes-records.md#decisions) H1 says; records are versioned (`record-1`), so aligning with the 2D profile shapes of IFC5 draft PR #93 later can bump the schema ([ADR 0005](adr/0005-geometry-ops-emit-procedural-tier.md)).
107. **Decided 2026-12-07 (maintainer).** Every operand record carries its full chain to the object frame and no frame moves a boolean's result, neither its own `at` nor one enclosing it but no operand; the variant that applies the boolean's own `at` is not taken ([Hashes and records](../spec/hashes-records.md#decisions) H2, item 4).
108. **Decided 2026-12-07 (maintainer).** `sourceHash` `uses` and `dependencies.uses` list every expanded `use` whose address runs from the instance through non-shared uses only, shared ones included, and none inside a shared child ([Hashes and records](../spec/hashes-records.md#decisions) H3).
109. **Decided 2026-12-07 (maintainer).** The body key restricts to the names a representation's expressions hold in every branch, closed over derived values, for `Clearance` also its envelopes' expressions, checks left out ([Hashes and records](../spec/hashes-records.md#decisions) H4).
110. **Decided 2026-12-07 (maintainer).** An attribute that a later layer removes from a baked node is absent from the `outputDigest` preimage ([Hashes and records](../spec/hashes-records.md#decisions) H5).
111. **Decided 2026-12-07 (maintainer).** Dimension exponents are bounded by `limitExponent`, the crate's 32-bit bound, on every dimension load reads or typing computes ([Limits](../spec/limits.md#decisions) L1).
112. **Decided 2026-12-07 (maintainer).** The names in one compound unit are bounded by `limitUnitNames`, counting every name ([Limits](../spec/limits.md#decisions) L2).
113. **Decided 2026-12-07 (maintainer).** The digits of a numeral or a `q` are bounded by `limitDigits`, which stays 400 ([Limits](../spec/limits.md#decisions) L3).
114. **Decided 2026-12-07 (maintainer).** The static recurrence stands as written, a string `lit` charged by its length, with `limitRepeat` on `repeat` `max`; a bound on the walks' work follows with calibration ([Limits](../spec/limits.md#decisions) L4), as item 141. **Decided 2026-12-22 (maintainer).** In Cost each name in an `of` counts 1, and an iteration of a `repeat`, a representation entry and a port count at least 1 each ([The static recurrence](../spec/limits.md#the-static-recurrence)).
115. **Decided 2026-12-07 (maintainer).** The limit table rows whose scope or number M0 set stand as written, with JSON nesting counted on canonical form ([Limits](../spec/limits.md#decisions) L5).
116. **Decided 2026-12-07 (maintainer).** When a non-shared `use` reads a slot through `slot`, the body key takes the slot's candidate pin and stored `values`, in `sourceHash` form. Ruled 2026-12-07 (maintainer): the key also takes the evaluation digest of every candidate in the slot value, nested ones included ([Hashes and records](../spec/hashes-records.md#decisions) H6). Ruled 2026-12-11: a slot that a slot candidate reads and the slot value sets is keyed by its nested path (`frame.bracket`), not under the use site that expands the candidate; the use site prefix is for a definition a non-shared `use` pins by `ref`; item 120 holds the open case.
117. **Decided 2026-12-07 (maintainer).** A part whose `material` is the default URI inherits no material node, and the writer reports it, as the export mapping does for `{uri}` defaults ([Hashes and records](../spec/hashes-records.md#decisions) H7).
118. **Decided 2026-12-07 (maintainer).** A flex case that a watchdog or a boolean's work-budget trip leaves pending gives no result: it is reported as pending, and none of its `derived`, `checks`, `ports` and `properties` is compared ([Flex cases](#flex-cases)).
119. **Decided 2026-12-07 (maintainer).** An instance whose boolean trips its work budget before an evaluation error in the [canonical order](../spec/evaluation.md#canonical-order) is pending; a tool stops at the trip ([Evaluation order](../spec/evaluation.md#decisions) E3).
120. The body key slot path of a slot that a slot candidate reads through `slot` and its slot value does not set in `values`: it resolves from the candidate input's `default` or a binding and has no nested path such as `frame.bracket`. The reference emitter throws for it ([Hashes and records](../spec/hashes-records.md#body-key), H6).
121. **Ruled 2026-12-11.** A `use` by `ref` binds a nested slot input only with a bare reference to a slot input of the parent, which passes the parent's slot value in effect whole, over the nested `default`; any other binding of a slot input is a load error, and an unset parent slot is `unsetInput` at the binding ([Value resolution](../spec/value-resolution.md#slots-and-nested-values)).
122. **Ruled 2026-12-18 (maintainer).** A name in a definition document or data package has at most 256 characters, counted as code points; a longer one is the load error `limitName`. A name is every member name of every object and each string that declares an id. A longer key of an instance's values is `undeclaredKey` ([Limits](../spec/limits.md#names) L6, [ADR 0017](adr/0017-resource-limits.md)).
123. **Ruled 2026-12-18 (maintainer).** A load report holds the first 1,000 errors in field path order and the total, each path cut past 4,096 characters, and a cut never makes a failed load ok. A document whose load would pass the peak-memory watchdog is pending ([Load report](../spec/evaluation.md#load-report), [Limits](../spec/limits.md#decisions) L7, [ADR 0017](adr/0017-resource-limits.md)).
124. **Decided 2026-12-22 (maintainer).** A `group`, `switch`, `repeat` or non-shared `use` that an `of` names stands for the records it draws: their `union` in order when they are two or more, a `boolean` record at the op's `path` and in its frames, the record itself when there is one, and an empty operand when there is none. A supplied mesh skips the kernel at any depth of nested unions ([Op catalogue](../spec/ops.md#solids), [Hashes and records](../spec/hashes-records.md#procedural-records), item 94).
125. **Decided 2026-12-22 (maintainer).** Several booleans may name one op, each with its own copy of its records; an `of` that names one op twice is a load error. Every record a boolean holds counts towards `limitRecords`, a copy whole and before it is made ([Op catalogue](../spec/ops.md#solids), [Limits](../spec/limits.md#counting-records)).
126. **Decided 2026-12-22 (maintainer).** A boolean its operands leave empty emits no record, and `emit: false` on an op that expands others hides everything it expands, while the op may still be an operand ([Hashes and records](../spec/hashes-records.md#procedural-records), items 4 and 98). In 1.0 `emit: false` on a shared `use` is a load error at the `emit`, and so it is on an op that holds one, at any depth; a shared `use` is switched off with `when`. **Provisional since 2027-01-01 (M2).** In 1.1 a `place` or `mirror` can draw it, and it is no error then. One that nothing draws stays a load error in every release, so no hidden child reads anything that a record would have to list ([A shared use is not hidden](../spec/ops.md#a-shared-use-is-not-hidden)). One that only a slot value brings there is the evaluation error `sharedHidden`, since load cannot see it.
127. **Decided 2026-12-22 (maintainer).** Booleans nest at most 256 deep, the load error `limitBooleanDepth`, or the evaluation error of that code in step 4 through a slot value; a `use` counts what its definition nests, and a composed operand one more for its `union` ([Limits](../spec/limits.md#the-static-recurrence), [ADR 0017](adr/0017-resource-limits.md)).
128. **Decided 2026-12-22 (maintainer).** A shared `use` in an operand is a load error: named, held at any depth, or merged in by a non-shared `use` with `ref`, whose entries with the same record-set key load reads for this and for a supplied mesh in a `difference` (item 51). One that only a slot value brings into an operand is the evaluation error `sharedOperand`, in step 6, at the `of` that names the operand ([Op catalogue](../spec/ops.md#solids)).
129. **Ruled 2026-12-22 (maintainer).** Only drawn solids count for the material split and for `partMaterial`: they join a part and make a key split or unsplit; an operand and a hidden solid do not. This narrows item 47, which spoke of all solids of a representation. Decided 2026-12-22 (maintainer): each op is evaluated where it stands in the list, an operand whatever becomes of its boolean, and `partMaterial` is tested on a drawn boolean where it stands, also when it turns out empty ([Material partition](../spec/hashes-records.md#material-partition), [Canonical order](../spec/evaluation.md#canonical-order), item 47).
130. **Decided 2026-12-22 (maintainer).** A cycle of op references is one load error, at the `of` that closes it in document order ([The graph](../spec/evaluation.md#the-graph)).
131. **Decided 2026-12-22 (maintainer).** `dependencies.meshes` lists every supplied mesh step 6 resolves, a hidden one and one in an empty boolean included, since a bundle packed from the list must evaluate again; one behind a false `when` or in a case that is not selected is not resolved and not listed ([dependencies](../spec/hashes-records.md#dependencies)). A shared `use` is never hidden in 1.0 (item 126), so every shared child has a record of its own that lists what it reads, and the lists of a file together name every document and mesh.
132. **Decided 2026-12-22 (maintainer).** Bake passes a boolean's operands to the kernel placed and not rounded, passes an inner result on as it is and rounds the outermost result once. Each boolean of the record set is one kernel call, without its empty operands and its supplied meshes; no call is made for a `difference` whose first operand is empty, which stays empty, nor for any other boolean with at most one operand left. The one left is the result, as if drawn in the boolean's place, so a host without a kernel can bake it, and the meshes of a representation that needs no kernel call are conformance values. A result with an index outside its points or a point that is not finite is `kernelBoolean`. A `kernelBoolean` on the `union` that an op named by an `of` stands for is at that op, which has no `of`. `meshDifference` is tested over the whole instance before its first call, as [step 7](#steps) says; the canonical order said per representation ([Numbers](../spec/ops.md#numbers), [Geometry calls](../spec/ops.md#geometry-calls), [Status of the meshes](../spec/ops.md#status-of-the-meshes), [Diagnostics](../spec/evaluation.md#diagnostics)).
133. **Decided 2026-12-22 (maintainer).** The points of every operand and of every result the kernel returns count against the vertices of `limitOutput` and of the file, beside those that are baked, and the triangles of every such result at 6 bytes each against the bytes of `limitOutput`, so both bound the work and the memory of the booleans ([Counting a mesh](../spec/limits.md#counting-a-mesh), [ADR 0017](adr/0017-resource-limits.md)).
134. **Decided 2026-12-22 (maintainer).** The triangles of the supplied meshes in nested unions follow the kernel's result of the outermost boolean, in the order of the records, each mesh placed and rounded once. The other reading appends them to the result of the inner `union` that names them, which gives them to the outer call and so to the kernel, against item 124 ([Assembly](../spec/ops.md#assembly)).
135. **Decided 2026-12-22 (maintainer).** The pinned definition gives an input's type, never the schema descriptor. A published version of the core schema or of the generated-schema projection is never edited, and version 1 of each is published with v1.0. A descriptor equal to any published version is valid, each key by itself; one equal to none is the validation error `schemaDiffers`. For `volumetricFlow` and `voltage` only, version 1 plus a `quantityKind` is valid with a lint warning, unless the kind is empty or one that version 1 gives another type. The last rule does not apply to the core schema. A writer inlines the newest version it knows; in a file meant for v1.0 readers, version 1 of both schemas or an input's descriptor that the last rule accepts ([Schema versions](../spec/wire-schemas.md#schema-versions), [ADR 0001](adr/0001-ifcx-extension-namespace.md), item 36).
136. **Decided 2026-12-22 (maintainer).** A data package loads in two steps: by itself, then, a catalog package, against a definition version. In the second its id is the family's or starts with the family's id and a `/`, else the load error `catalogFamily`, which a definition without a catalog table gives for every package; its `language` is no later than the definition's, which holds for a pinned lookup package too, at the table that pins it; every string and member name is in NFC, for a pinned lookup package again at that table; and each cell of an `input` column, as in an inline table, passes its input's range, step, `allowed` or `steps`, so a publisher finds a size the definition refuses before release ([Data packages](../spec/evaluation.md#data-packages), item 9).
137. **Decided 2026-12-22 (maintainer).** A definition has at most one catalog table, since a type node pins one package, and a table at most one column of each of the roles `article`, `gtin`, `gln`, `status`, `successor`, `validFrom`, `validTo` and `text`, inline or in a package; the columns of an accessory count on their own (item 172). A second of either is a load error, for a catalog table at each after the first in name order, for a column at the `role` of each later one. Two `property` columns of a table do not name one target property: a load error at the `property` of each later one, since both would set one property of the type node ([Tables and data packages](#tables-and-data-packages)).
138. **Decided 2026-12-22 (maintainer).** A cell of an `input` column may hold a slot value, a typed literal as a slot `default` is. It and a material's `{"uri"}` give the type node its value and are not compared with it ([Rows](../spec/value-resolution.md#rows)). The load checks the form of a slot cell only, since the candidate may not be there: a writer checks its `values` against the candidate when it expands the row (item 169), and the carrier checks of the type node read the stored value. In the evaluation digest of a definition or package its pin reduces to the id, as every pin does ([Evaluation digest](../spec/hashes-records.md#document-digests)). A row id follows the id grammar of item 46, inline and in a package.
139. **Decided 2026-12-22 (maintainer).** A `cutOut` envelope bakes as the `extrude` of a `circle` it is, 66 points and 128 triangles, closed, with the circle's 32-point ring that every other circle has (item 14). The polygon lies inside the circle, so the drawn opening is up to 0.5% of the radius smaller than the declared one. It counts against the limits as any other mesh ([Envelopes](#envelopes), [Counting a mesh](../spec/limits.md#counting-a-mesh)).
140. **Decided 2026-12-22 (maintainer).** The frame convention lint reads L1 only when the centrelines of all ports meet in one point, not when some of them do, since two lines of a larger object can cross by chance. Ports that share one centreline have no such point, and an origin on that line passes. Lengths compare within 0.5 mm and directions within 0.1 deg. A vessel whose ports all meet inside it and whose origin is on the floor gets a warning, which its author may ignore ([Frame convention](#frame-convention)).
141. **Decided 2026-12-22 (maintainer).** The work that slot values and nested definitions cause is bounded before it is done, beside the occurrences that Uses(d) counts. Three bounds do that ([The static recurrence](../spec/limits.md#the-static-recurrence), [Body key](../spec/hashes-records.md#body-key), [ADR 0017](adr/0017-resource-limits.md)). `limitSlotBytes`, 16,777,216 bytes: a body key lists each slot under every path of non-shared uses that leads to it, in any branch and whatever a `max`. It sums the bytes of the paths, and 77 for each, over the body keys of the root and of every shared placement, at load and in step 4; of the representation identifiers the greatest counts. `limitUseCount`, 4,096, on the [nodes](../spec/limits.md#nodes-in-step-4) of step 4: a definition with the slot values passed to it. `limitNodeOps`, 1,000,000, on what those nodes hold: ops, inputs and values. The last two stop the instance before a node is added, so ahead of its validation errors. A charge of step 4 names no slot key when the slot values the instance gives, nested ones included, times the ops that `limitNodeOps` counts, are more than 1,000,000, which bounds the work of finding the key ([Diagnostics](../spec/evaluation.md#diagnostics)). The numbers are on the strict side, as a looser one can follow after v1.0. Open: whether an instance past `limitUseCount` or `limitNodeOps` that also has a candidate that does not load reports the one or the other, which depends on the order of the walk.
142. **Decided 2026-12-22 (maintainer).** Each placement of a `use`, shared or not, resolves the inputs of its definition again and reads every member of the slot value it passes, and a shared one also reads its data packages. So every placed use pays in Cost for the inputs and the `packages` of its definition, and in step 4 also for the members of its slot value ([The static recurrence](../spec/limits.md#the-static-recurrence), [ADR 0017](adr/0017-resource-limits.md)). The [prices](../spec/limits.md#op-weights) are measured on shared placements: 1 for an input, 11 for a data package and 3 for a member ([research note 13](research/13-op-cost-weights.md)). A placement that is not shared reads less and pays the same. Not counted: how long an id or a value is, which `limitValueBytes` bounds where a shared placement writes it (item 144), and the other ops of the definition, which an evaluator need not go over for each placement.
143. **Decided 2026-12-22 (maintainer).** A port `size` or `height` of zero or below is an error with the code `portSize`: a load error for a literal, an evaluation error at the member for a computed value, as `ifcBound` is for a positive measure. It holds on a port of any domain; an absent port has no size to test. The record schema takes no such value either ([Ports](#ports)).
144. **Decided 2026-12-22 (maintainer).** `limitValueBytes`, 16,777,216 bytes per instance, bounds the RFC 8785 bytes of `sourceHash` `values` over the placements of shared uses, reused or not ([The table](../spec/limits.md#the-table), [ADR 0017](adr/0017-resource-limits.md)). Each placement writes and hashes them, so their length is work and storage. The bytes are charged before they are written, so an over-long value is noticed first. A type node meters none, since it has no `sourceHash` preimage. A per-file limit of 100 times as many, 1,677,721,600 bytes, bounds them over all instances and flex cases, as for cost and `lookup` units ([Watchdogs and per-file limits](../spec/limits.md#watchdogs-and-per-file-limits)). A charge that passes `limitValueBytes` charges the file one byte more than the instance had left, since a tool stops counting there.
145. **Decided 2026-12-22 (maintainer).** `limitString`, 4,096 code points, also bounds the node path or URI of a material, wherever it comes from: a value of the instance, a cell, a slot value or a `default` ([The table](../spec/limits.md#the-table), [ADR 0017](adr/0017-resource-limits.md)). Each procedural record holds a copy of it. The error is `limitString` where the material is read, at the op's `material` or the `use`'s member of `values`, as `unsetInput` is. A material that nothing reads gives no error, as for any string.
146. **Decided 2026-12-22 (maintainer).** The port digest of item 10 is `portsDigest` in the derived record, present exactly when `ports` is: the digest of `{"v": "ifcx-param-ports/1", "ports": ...}` over the ports as stored. It has a preimage of its own because no digest of the stamp covers the evaluated ports, so "matches its stamp" means that the record's `portsDigest` is the digest of its `ports`. A reader without an evaluator checks the shape of the ports and then the digest, and reports the first fault as `portShape` or `portDigest`. The directions of a stored frame pass the evaluator's own `frameAxis` test. It does not use ports that fail, still shows the object and reports the error. Neither code keeps an instance from being evaluated. A record that 0.4.0 wrote has ports and no `portsDigest`, so it fails until it is evaluated again. The digest finds accidental edits only: it proves neither who wrote the record nor that the ports are those of the definition ([Port digest](../spec/hashes-records.md#port-digest)).
147. **Decided 2026-12-22 (maintainer).** Item 47 allows a `material` that is no bare reference when the op has a `part`. v1.0 has no such expression: no builtin takes or gives a material, and a derived value cannot be of that type. So a `material` is always a bare reference to a material input, and any other one is a load error, with a `part` or without. A `part` beside a material is allowed and names nothing, since the input names the part. To choose a material by value, an author writes two ops with opposite `when`, or lets the catalogue row set the material input. An expression that gives a material can come in a later release, and `part` then names its part ([Common members](../spec/ops.md#common-members), [Procedural records](../spec/hashes-records.md#procedural-records)).
148. **Decided 2026-12-22 (maintainer).** A profile op takes every common member but `emit`. `emit` says whether an op is drawn where it stands, and a profile never is: only the solid that holds it is. So an `emit` on a profile, `true` or `false`, is a load error, in a `cutOut` envelope too ([Common members](../spec/ops.md#common-members)).
149. **Decided 2026-12-22 (maintainer).** A frame written as one expression, as an `at` or a port `frame`, belongs to 1.2. No type of 1.0 or 1.1 is a frame and no expression gives one, so in those releases it is a load error at that member, whatever the expression, a list of three lengths included. `frameAt` (1.2, item 37) is the first builtin that gives a frame ([Frames](../spec/transforms-identity.md#frames)).
150. **Decided 2026-12-22 (maintainer).** The binding of a nested enum input has as its type an enum of the parent, every member id of which is a member id of the nested enum, and it passes the id of its member. Enum names are local to a document, so a parent has no way to write a member of the nested enum. The enums compare as a whole and not by the value passed, so a definition that loads cannot pass a member its nested definition does not know, and by ids alone, since labels and codes may change in a patch release. Anything else, a string that spells a member included, is `load` at the binding. The nested `default` is read only where nothing binds the input, and an enum input has no `allowed` list. Through a slot the candidate is known later: one whose enum lacks a member of an enum that a `use` of the slot binds is `slotRequires`, like one that lacks the input ([Structure](../spec/ops.md#structure), [Slots and nested values](../spec/value-resolution.md#slots-and-nested-values)).
151. **Decided 2026-12-22 (maintainer).** Item 56 settles only the child names of envelopes. A baked child name is `<identifier>`, `@<targetView>` and `.<part>`, and a part is a material input's id, which has no `/` and no dot. So only a `targetView` can bring a `/` into a name, and two names are equal only where the `targetView` of one entry is that of another with the same identifier, a dot and an id: `Body@plan` split by an input `oak` and an entry `Body@plan.oak`. Both are `load` at the `targetView`, read from the entries alone. The second rule also refuses a definition whose entries never do clash, because the clash can depend on a `when`, a nested definition or a slot value. An error that only some values raise would come late, and a rule can be loosened after v1.0 but not tightened ([Material partition](../spec/hashes-records.md#material-partition)).
152. **Decided 2026-12-22 (maintainer).** A type node that pins a data package takes its row from that package only: the rows of inline tables and of other packages of the family are not searched, and `mustMatchRow` is read from the definition's catalog table. The package is resolved and loaded whether or not the node names a row. One that does not resolve or load leaves the occurrences not evaluable, and its load errors are reported alone. An `ifcxparam::catalog` with only one of `package` and `digest`, or with a value that is no pin or no document digest, is `valueType` ([Rows](../spec/value-resolution.md#rows), [Data packages](../spec/evaluation.md#data-packages)).
153. **Decided 2026-12-22 (maintainer).** How a table checks itself (item 83). The resolved values of all inputs with an `input` column count, defaults included, and any row may match. Materials and slots are not compared, which narrows the ruling of 2026-12-21: an occurrence with a material of its own that no row has is valid and gets no warning. A warning can follow after v1.0. An occurrence is checked when it holds an own key of a compared input, when its type node leaves one open (item 157), or when it has no type node. Each inline table checks itself. A key with another error keeps its tables unchecked, and a row code all of them. An inline table of a nested definition is checked when step 6 expands the `use`, where a miss is an evaluation error; a nested catalog table is not checked, as a `use` pins no package. A flex case's own values are not checked. Decided separately, 2026-12-22 (maintainer): a placed `use` pays in Cost for each inline table of its definition that compares an input, and for each input the table compares ([Op weights](../spec/limits.md#op-weights)): added after v1.0, the price could take a valid definition past `limitCost`, while it can be lowered at any time. It assumes that a reader finds the row without reading every row ([Tables that check themselves](../spec/value-resolution.md#tables-that-check-themselves)).
154. **Decided 2026-12-22 (maintainer).** Under a definition with a catalog table, a type node that pins no package is the validation error `catalogMissing`, else leaving out the pin would switch the check off without a trace. So is an occurrence without a type node. The check reads the pinned package only, so a result does not depend on which packages a reader has; a row only another package of the family holds needs a type node that pins it. The row a type node names is one of its package, so under such a definition it cannot name a row of an inline table ([Tables that check themselves](../spec/value-resolution.md#tables-that-check-themselves)).
155. **Decided 2026-12-22 (maintainer).** An object whose resolved values are those of another row than the one its type node names is a validation error, `rowMismatch`, not a warning: its order number would be that of another product. It keeps its last valid geometry, and the message names the row that would fit, so a tool can offer to change the type. It holds for every object whose type names a row, with and without `mustMatchRow`, and for the type node itself. An instance-scoped input that the type node leaves open is not affected: when only such inputs differ, the object is valid, with a warning that has no code ([Tables that check themselves](../spec/value-resolution.md#tables-that-check-themselves)).
156. **Decided 2026-12-22 (maintainer).** Text is in NFC wherever a file holds it. In two places text that is not is the error `notNfc`: a validation error at a stored string value, one in a slot value's `values` included ([Stored values](../spec/value-resolution.md#stored-values)), and a load error in an embedded document, at the first such string or member name in each of its members ([The graph](../spec/evaluation.md#the-graph)). What a type node copies from its row, as `TypeName`, a property or a member of `ifcxparam::catalog`, has no check of its own: a copy not in NFC differs from the row and is `catalogField`, and without a row nothing reports it. Before, such a file gave `rowNoMatch`, `rowMismatch` or `lookupMiss` for text that looks right, or an `==` that was false without a diagnostic. Readers never normalise what is stored, or two readers would disagree on one file; the strings of a source document are put in NFC when it is lowered. A node path is taken as the file writes it.
157. **Decided 2026-12-22 (maintainer).** A type node that gives no value for an instance-scoped input a table compares is not checked by that table. Each of its occurrences is checked instead, with all the values it resolves to, and carries the error. Otherwise an object whose own value completes a row would be refused because the defaults are none. A value of the type node that no row has still never gets through on a placed object. The input may be optional, so a type node that leaves out an optional instance-scoped one is not checked either ([Tables that check themselves](../spec/value-resolution.md#tables-that-check-themselves)).
158. **Decided 2026-12-22 (maintainer).** `limitFrames` bounds the frames that place records: 64 on one record or placed shared child, and 250,000 per instance over its records, operand copies included, and its placed shared children ([Counting frames](../spec/limits.md#counting-frames), [ADR 0017](adr/0017-resource-limits.md)). Each frame is work for every vertex it places, and the record form lists every frame on every record. Both are tested before a frame or a record is added, and an `at` that moves nothing counts. The numbers are on the strict side, as a looser one can follow after v1.0. The booleans of a scope count in document order, each after the ops it holds and names, whether or not an op's `when` holds, which decides whether `limitRecords` or `limitFrames` is reported ([Counting records](../spec/limits.md#counting-records)). No per-file limit counts frames, since Cost and the vertices baked bound that work per file.
159. **Decided 2026-12-22 (maintainer).** `limitRecordText`, 33,554,432 bytes per instance, bounds the text on its records: the RFC 8785 bytes of the values of `path`, `material` and `part`, on every record that `limitRecords` counts, copies included ([Counting record text](../spec/limits.md#counting-record-text), [ADR 0017](adr/0017-resource-limits.md)). A member that a record lacks counts nothing. Each record holds its own copy of these strings, and a `path` grows with the use sites around it, so the count of records does not bound them. The text is counted before a record is kept, after `limitRecords` and `limitFrames`. A shared child's paths start at the child, so it counts the same at every use site. No per-file limit counts text, since the Cost of an instance bounds that work per file.
160. **Decided 2026-12-22 (maintainer).** `limitValueBytes` (item 144) also counts the RFC 8785 bytes of each key of `uses` and `packages` in the `sourceHash` preimages of the instance and of the shared children it places ([Counting values and use sites](../spec/limits.md#counting-values-and-use-sites), [ADR 0017](adr/0017-resource-limits.md)). A use site is written and hashed as the values are, and it grows with the uses and the repeats around it. A key of `uses` counts for every `use` that is expanded, shared or not, before the definition is evaluated there; one of `packages` where its table is first read. A check can be the first to read it, so `limitValueBytes` takes the place of a failing check as `limitLookup` does ([Canonical order](../spec/evaluation.md#canonical-order)). The number stays, per instance and per file, and no preimage or digest changes.
161. **Decided 2026-12-22 (maintainer).** A member name that occurs twice in one object is a validation error of the file, `duplicateMember`, anywhere in an IFCX file and not only in an extension attribute. JSON parsers differ on which of the two values they keep, so two readers could show two models. Names compare after unescaping, by code point and without normalisation. Intake does not judge the names inside an embedded text: whoever parses it refuses a repeated one, a definition with a load error and a supplied mesh, which is then not canonical, as unresolved ([Trust and strings](#trust-and-strings)).
162. **Decided 2026-12-22 (maintainer).** `limitEmbedded`, `limitMesh` and `limitStructure` count what the file holds, before composition: every entry, attribute, embedded string and mesh, also where a later entry of the same path replaces it. The number per node of `limitMesh` is on each mesh value by itself. Every element of a `points` list counts one, whatever it is; an embedded text that is not JSON has none ([Counting at intake](../spec/limits.md#counting-at-intake)).
163. **Decided 2026-12-22 (maintainer).** `limitJsonDepth` on an embedded supplied mesh is a validation error of the file, found at intake as `limitEmbedded` is, by brackets outside strings whether or not the text is JSON; on a definition or package it stays a load error of the document ([Limits](../spec/limits.md#the-table)).
164. **Decided 2026-12-22 (maintainer).** An IFCX file that is not valid UTF-8, or that starts with a byte order mark, is the validation error `fileEncoding` of the file, found at intake ([Counting at intake](../spec/limits.md#counting-at-intake)). RFC 8259 requires UTF-8 and lets a reader ignore the mark, so readers differ, and a decoder that puts U+FFFD for a byte it cannot read shows a text the file does not hold. Refusing both can be loosened later. Still open, each without a vector: the attribute key of a baked curve, whose points `limitMesh` counts; and the length of an escaped lone surrogate in an embedded string ([Intake vectors](../spec/limits.md#intake-vectors)).
165. **Decided 2026-12-22 (maintainer).** An optional member of a port that is an expression, and a property, may be written `{expr, when}`, a property with its `displayUnit` beside them. Where `when` is false the `expr` is not evaluated and the member is not in the record, or the property on no node. Without it a definition for a catalogue cannot say that one product does not state its phases: no value of `phases` or `voltageType` means that, and a second port with its own `when` changes the port's id with the product. The record needs no change, since a reader already takes a port without these members. `frame`, `domain`, `flow`, `system` and a `size` its port needs refuse the form with `load`. The `ifc` attributes do not take it yet ([Ports](#ports), [Properties and IFC attributes](#properties-and-ifc-attributes)).
166. **Decided 2026-12-22 (maintainer).** An input may have a `part`, from the closed set `min`, `max`, `x`, `y`, `z`, and an input's identity on schedules is `(uri, portCode?, part?)`. One ETIM feature can fill several inputs, a range its two ends and a coordinate three lengths, which had one identity and so could not be schedulable. Two inputs with the same identity are still no load error. A `uri` means that the input holds the same value as the property, in the definition's own frame, so an importer converts from another origin. A `point` input (item 37) can later take the place of the three ([Inputs](#inputs)).
167. **Decided 2026-12-22 (maintainer).** The value type `current`, dimension `{"A": 1}`, for inputs, derived values and table columns. Its literals take `A`. The rated current is what tells the products of an electrical catalogue apart, and it had no type. IFCX has the quantity kind `Electric current`, so its descriptor has one from version 1 on. IFC has `IfcElectricCurrentMeasure`. A port gets no field for it, and frequency gets no type ([Values, types and units](#values-types-and-units), [Units of an input's literals](../spec/types-numerics.md#units-of-an-inputs-literals)).
168. **Decided 2026-12-22 (maintainer).** An empty cell in an `input` column, `null` or left out, is a load error when the input has a default, in an inline table and in a data package. The code is `load`, at the cell, and the message names the row, the column and the way out: write the value. Before, the input silently read its default, so a data sheet that states nothing gave a product with a value nobody stated. An input without a default is unset. No row loses a choice: an empty cell stood for the default and nothing else, so an occurrence could take only values that some row holds, as now. A value that is free for all products has no column. A lint warning may take the place of the error after v1.0, which breaks no file; the reverse would ([Tables and data packages](#tables-and-data-packages), [Tables that check themselves](../spec/value-resolution.md#tables-that-check-themselves)).
169. **Decided 2026-12-22 (maintainer).** A writer that expands a row into a type node holds each member of the `values` of a slot cell to the input it names in the candidate, as a slot `default` is held at load, before it stores the value: a unit the input does not take, a literal of another type and a bare number for a quantity are `valueType`, a member the enum lacks is `enumMember`, and a name of no input `undeclaredKey`, each at the slot input with a `pointer` to the member. A stored value has no unit and no enum name, so after the conversion a mass in place of a length would pass every check. A cell with `values` therefore needs its candidate: one that is not found or read is a load error of that row. The load of the table still checks the form alone, since a bundle need not hold the candidate (item 138, [Expanding a type node](#expanding-a-type-node), [Units of an input's literals](../spec/types-numerics.md#units-of-an-inputs-literals)).
170. **Decided 2026-12-22 (maintainer).** No `property` column writes a key that this specification gives a node itself, or the cell and the writer would each set it: any `ifcxparam::` key, the value and slot keys of the inputs among them, any `usd::` key and `bsi::ifc::prop::TypeName`. Of the other `bsi::` keys it writes only a property, `bsi::ifc::prop::<name>`: the rest, such as `bsi::ifc::class`, `bsi::ifc::material` and `bsi::ifc::presentation::opacity`, give a node its structure and not a property of the product. The one list is the pattern `propertyTarget` of the [common schema](../spec/wire-schemas.md), so it holds for a package by itself. Nor does it write a property the definition declares in `properties`, which step 6 evaluates; a package is held to that against each definition version. Each is `load` at the column's `property`. The keys of a definition's own `properties`, and of an `element` op's, follow the same list, each `load` at the property: step 6 would write them over what the node holds. So a definition without rows cannot compute `bsi::ifc::prop::TypeName` in `properties` either, though no row gives one there; allowing it later breaks no file. A later release that gives a node a new key can meet a column that has it, so publishers use keys of their own domain ([Tables and data packages](#tables-and-data-packages)).
171. **Decided 2026-12-22 (maintainer).** A definition that lacks `manufacturer` or `uri` has no valid type node, since both are required in `ifcxparam::catalog`, so no writer expands a row of it: `catalogField`, a new code, at each one that is missing. The definition itself loads, and its rows can be evaluated, so an author can work on it before it is published ([Catalog fields](#ifcx-carrier), [Expanding a type node](#expanding-a-type-node)).
172. **Decided 2026-12-22 (maintainer).** How an accessory gets its article number per row (item 69): a column of the role `article`, `gtin` or `text` names its accessory in the member `accessory`, and the package's `accessories` maps the accessory's id to `{input, label?}`. Each accessory has exactly one `article` column, and at most one of the other two; the columns of the product count apart. `status`, `successor`, the dates and `gln` are the product's alone. The entry's own `article`, `gtin` and `text`, one number for a whole package, are gone: unknown members, `load` at that member. The alternative, an entry that names its columns (`articleColumn`), would leave a column's role to be read in two places. What a type node stores does not change ([Tables and data packages](#tables-and-data-packages)).
173. **Decided 2026-12-22 (maintainer).** A `null` article number of an accessory means that the row does not offer it. A type node whose values select it, a default of `true` included, is the validation error `accessoryNotOffered` at the input, one for each input. The error comes after `rowNoMatch` of the type node's values and before that of an occurrence's. A package row whose own cell sets the input to `true` beside a `null` article number is `load` at the article cell, checked against the definition version: no value given beside the row is wanted there, and a publisher finds it before release. A row that gets the `true` from the default alone loads, since a value beside the row can switch the accessory off. An accessory without a number could not be ordered, and the error can become a warning later, while the reverse would break files. A GTIN or text beside a `null` article number is no error and is not written ([Tables and data packages](#tables-and-data-packages)).
174. **Decided 2026-12-22 (maintainer).** An export writes a selected accessory as a child `IfcDiscreteAccessory` of the occurrence, without geometry, and one `IfcDiscreteAccessoryType` for each type node and accessory, which carries the article number. Its geometry stays in the body of the product, as its ops are the product's. A class of the publisher's choice for the child can be added later as an optional member ([export mapping](export-ifc4.md#accessories)).
175. **Decided 2026-12-22 (maintainer).** Value resolution compares the members of `ifcxparam::catalog` that come from the row with the row the type node names, the selected accessories included, so a wrong order number stops the instance: it is the product's identity. Each member that is missing, extra or different is `catalogField` with a `pointer` to it, and a type node that names no row has none of them. After an error of the row itself nothing is compared, so one mistake gives one error. It is strict from the start, since an error can become a warning later, while the reverse would break files. The members that come from the definition, `manufacturer`, `uri`, `disclaimer` and `ifcxparam::classification`, stay a rule for writers that value resolution does not check: they do not say which product it is ([Catalog fields of a row](../spec/value-resolution.md#catalog-fields-of-a-row), [Catalog fields](#ifcx-carrier)).
176. **Decided 2026-12-22 (maintainer).** What else says which product a type node is follows the rule of item 175. A `bsi::ifc::prop::TypeName` that is not the id of the row named, and a property of a `property` column that is not its cell, missing and extra ones included, are `catalogField` on that key. An own `ifcxparam::row` or `ifcxparam::catalog` of an occurrence that has a type node is `typeOverride`, equal or not: a reader of the composed occurrence would see another product than the one its type node was checked for. So is an own `TypeName` that differs from the type node's; an equal one is allowed, since other tools write this stock key on occurrences. A different one through another `inherits` edge of the occurrence is `inheritsConflict`, since a reader may take either. An occurrence may still have its own value of a publisher's property. All of it can be loosened later without breaking a file, and could not be tightened ([Catalog fields of a row](../spec/value-resolution.md#catalog-fields-of-a-row)).
177. **Decided 2026-12-22 (maintainer).** An input and a property may have an `ifcProperty`, `{set, name}`, the standard IFC property the value is. Its `uri` names a dictionary entry, which says nothing about the property set, so without it every value ends in the exporter's own set, where no other program looks for a rated current. `set` begins with `Pset_`. A `Qto_` set is refused with `load`, so quantity sets can come later with their own rule. Two values of one definition with the same `set` and `name` are refused too, since one of them would be lost. This also refuses the `min` and the `max` of one bounded property (item 166) beside each other or beside its set point. They can join later without breaking a file: inputs with the `part` `min` and `max` then name the same pair as the input of the set point, and only two values with the same part, or two without one, stay refused. A loader does not check the names against IFC, whose sets differ between versions. The document digest holds an `ifcProperty`, as it holds every byte. The evaluation digest does not, as with `displayUnit`: it changes no value and no geometry, so correcting a name re-bakes nothing. A `property` column of a data package does not take it yet ([Properties and IFC attributes](#properties-and-ifc-attributes), [Digests](../spec/hashes-records.md)).
178. **Decided 2026-12-22 (maintainer).** On export a value with an `ifcProperty` goes to that property and is not repeated in `IfcxParam_Values`, so no file states one value twice. Without one, an input that a property only repeats is written under the property's name, else under its id. A value whose standard property does not fit stays in `IfcxParam_Values` and is reported. That is so when the target schema or the class lacks the set or the property, or its data type does not take the value. An enumerated property takes an equal text only. A bounded property takes the value as `SetPointValue` without bounds: `RatedCurrent` is bounded in IFC4 and in IFC4.3, and a rated current is one value and no limit of a range. IFC describes the set point as a value for operational setting, so IFC does not confirm this reading. The IDS manual asks for a lower or an upper bound and does not mention the set point, and checkers differ, so a user who writes an IDS on such a property may see a failure. Equal bounds are no way out, since IFC asks for an upper bound above the lower one, and a single value has another kind than the standard gives the property. The alternative is to leave every single value out of bounded properties. Inputs with the `part` `min` and `max` can fill the bounds later, beside the set point (item 177). On the way back a reader looks in the standard set first, then under the names of the bare references, then under the id ([Standard properties](export-ifc4.md#standard-properties), [ADR 0012](adr/0012-ifc4-export.md)).
179. **Decided 2026-12-22 (maintainer).** A profile point on the axis of a `revolve` is one point of the mesh, and a side triangle that would have it at two corners is left out, as is a cap triangle with all three corners on the axis ([Solids](../spec/ops.md#solids-1)). Before, the point stood in every ring, so a full turn of a dome held it 32 times and wrote two triangles without area a segment at an edge on the axis and one at an edge that ends there. A kernel had to take such operands, and a reader that computes normals had to skip them. The test is exact, u = 0 in binary64, since no test of a placed outline has a tolerance: a bound would move points, and it would still leave points just below 0, which are `revolveProfile`. A definition writes the 0 itself; one that computes it, as with `cos(90 deg)`, gets 6e-17, a ring around the axis that rounding collapses. An outline that lies on the axis as a whole, which only its own frame can bring about, would have no triangles left and is `revolveProfile` too. No other mesh rule gives a triangle without area before rounding ([Assembly](../spec/ops.md#assembly)). The rule changes the mesh and the `outputDigest` of every `revolve` whose outline touches its axis, so it comes before v1.0. No record, no `sourceHash` and no other mesh changes. A tolerance can follow later, since it changes only meshes with a point near the axis.
180. **Decided 2026-12-22 (maintainer).** When a pass of ear clipping finds no ear in a `polygon`, the clipping starts over once with exact orients ([Cap triangulation](../spec/ops.md#cap-triangulation)). In binary64 a point on the line of the edge that closes an ear can come out just outside it; the ear is then clipped through that point, and the rest of a valid outline has no ear. In a random test over the sizes of a sheet-metal outline of 12 points, 2 to 4 in a thousand failed so, in an `extrude` and in a `revolve`. The first search stays as it was, so every mesh that bakes today is the same. Exact orients from the start would be the simpler rule, but they change the triangles of outlines that bake today. The tests for zero area and for edges that touch stay in binary64: a drawn outline that comes near either is no part, and a refusal can be relaxed later. In a full turn, which has no cap, a `polygon` still clips its ears, since no other test can catch an area whose sign is wrong by rounding.
181. **Decided 2026-12-22 (maintainer).** Three readings from the first [reference definition](../reference/README.md), none of which changes a format. The nominal `voltage` of a port is a value the maker states, in an input of its own, and never the middle of a range; the range stays on two inputs, and v1.0 has no port fields for it. Where a source gives a port's point and no direction, the direction is the choice of the definition's author, and nothing marks it. Under `etim-mc`, the origin is the one that the drawing of the class labels, for all its products, whichever way they are mounted ([Ports](#ports), [Frame convention](#frame-convention)).
182. **Decided 2026-12-22 (maintainer).** Six choices of the [export mapping](export-ifc4.md) where IFC leaves a point open. The `Axis` of a port is the frame's axis, negated for `SINK`, as the documentation of `IfcDistributionPort` says; `RefDirection` is negated with it, which keeps the local Y. **Confirmed 2026-12-27 (maintainer).** Joined source and sink ports share this height direction. A type port and an instance port match by `Name`, without `IfcRelDefinesByObject`, which neither Reference View has. A `material` input is written as the material's code, since a reference to the `IfcMaterial` is outside both views and no IDS can check it; two materials with one code from different dictionaries are reported. A material that nothing is associated with is not written, and reported. A temperature difference is written as `IfcThermodynamicTemperatureMeasure`, the only temperature measure there is. A deprecated class or enumeration value is written as the one replacement that IFC4.3 names, and reported, so that one definition exports to both schemas; without one it is an export error where rule IFC102 refuses it, and is written and reported where only the documentation deprecates it. A deprecated attribute is skipped and reported: the class or value says what the product is, and the attribute is one fact about it. Each can change without a change to an IFCX file. Decided with them, as the page states each: the GlobalId of a node whose path is no UUID in lower case, a mesh with broken indices, swept solids, a body with a boolean, one identifier in two views, a mesh that did not come from a definition, a part at its default material, the children of a type node, the names `IfcxParam_Values` and `IfcxParam_Catalog`, and that paths, layer sets and profile sets are not exported before release 1.2.
183. **Decided 2026-12-22 (maintainer).** An export is accepted by pinned versions of buildingSMART's checks ([validation pin](export-acceptance.md#validation-pin)). Errors count and warnings do not, but a warning that is not on the list with a reason stops the check, so a new one is read by a person once. The [EN 17549-2 subset](export-acceptance.md#the-en-17549-2-subset) is written from public sources, since the standard is not free, and holds only what both formats share. The export does not claim to follow that standard: it is a model view of its own, by its contents list with proxies in place of specific classes and without units for the whole file.
184. **Decided 2026-12-22 (maintainer).** Four more rules of the [export mapping](export-ifc4.md). An IFCX header without an `id` gives a project named `model` and a file named `model.ifc`, and this is reported: both schemas require a name for the project. An occurrence whose record names a release of the language that the exporter does not know is written without geometry and ports, and this is reported, since nobody can check the record. A port or an accessory whose id holds a `/` is left out, and this is reported: the `/` divides the roles that GlobalIds are made from, so the id could give the GlobalId of another entity. An attribute that no row of the mapping names may have a value: the check of an export notes it and does not refuse it.
185. **Decided 2026-12-22 (maintainer).** The diagnostic of a failed check that an evaluation error reached, such as a division by zero, carries the `code`, `path` and `at` of that error beside `check` ([Diagnostics](../spec/evaluation.md#diagnostics)). Before, it was the diagnostic of a check that is false, so a tool could not tell the two apart. Only the diagnostic changes: the check fails as before, the `failed` marker carries `checkFailed` (item 41), and a flex case expects `checks` and no `error`. No file holds a diagnostic.
186. **Decided 2026-12-22 (maintainer).** Where the [export mapping](export-ifc4.md) takes the first storey, building or site of a file, the children of a node count by name in code point order: of `2`, `10` and `-1` the first is `-1`, then `10`. A node that is not written, such as a space, counts with its own name on the way to what is below it. Names of digits have no rule of their own, so `10` before `2` is accepted. JSON gives the members of an object no order, and another tool may write the file again with its members in another one. By name, an occurrence lands in the same storey after every rewrite and in every language. The order in which the file names the children was not taken for that reason. An occurrence that the file puts in no storey is reported with the storey it is written in, so a writer that needs a certain one puts it there. A node that the tree reaches twice is written at the first place by the same order of names, in the tree as the file has it. Only the storey of such an occurrence, the site of a building made for one, and the place of a node reached twice depend on this, and it can change without a change to an IFCX file.
187. **Decided 2026-12-22 (maintainer).** What `childValue` compares, which V5 (item 90) left open but for the default URI. The child's `ifcxparam::ref` is checked too, since the values mean nothing under another definition; a wrong one is reported alone. Every value or slot key of the definition counts: a missing, an extra and a different one, so a value at its default must be stored, as [`use` and slots](#use-and-slots) says. A child that the file lacks has no diagnostic, because a layer without it may still be composed with one that has it. The error does not keep the parent from being evaluated: the child's keys are never read, and a new bake replaces them ([Generated children](../spec/value-resolution.md#generated-children)). A comparison can be dropped later without making a file invalid.
188. **Decided 2026-12-22 (maintainer).** Three faults of `inherits` edges have codes: `typeAmbiguous` for two `*Type` edges, `inheritsMissing` for an edge to a node that is not there, and `limitInherits` for edges more than 8 deep, a cycle included. Before, the crate said `unsupported`, which claims that the file is valid. Each leaves the instance not evaluable, and nothing else is reported with them, since a missing node or a second type could supply any key. Two `*Type` edges to one node are an error as well: a reader that allowed them would first have to compare the paths. A missing node counts on any edge, not only on the `*Type` one. The number 8 is the bound the crate had; it can be raised later. `typeAmbiguous` needs an `ifcxparam::ref` in the object's composition, and the other two a key of ifcx-param within reach; the edges of any other object are not looked at ([Composition](../spec/value-resolution.md#composition)).
189. **Decided 2026-12-22 (maintainer).** Where an object stands for a typed literal and is none, the load error is at the member at fault of the literal whose member names it has, and at the object itself when it has those of none or of several ([Literals that are objects](../spec/evaluation.md#literals-that-are-objects)). Before, the crate reported `{"enum": "E"}` at `/q`, as if a quantity had been meant. The path of a load error is part of conformance, and the schemas alone leave it open. Which documents load does not change.
190. **Decided 2026-12-22 (maintainer).** A derived record whose members are not those of its role has the code `recordShape`, with the pointer at the first member at fault in name order, a missing one in its place ([Record shape](../spec/hashes-records.md#record-shape)). The [derived record](../spec/hashes-records.md#derived-record) called this a validation error and gave no code. It comes before `portShape` and `portDigest`, and a record has at most one of the three. A record of a release the reader does not know has only `portDigest`, since that release may have added members to the record or to a port. That binds every later release, 2.0 included, to the preimage of item 146 as long as it uses these two member names; another meaning needs a new name. A plain host's record (1.1) gets the two port codes only. No code keeps an instance from being evaluated, and a new evaluation replaces the record.
191. **Decided 2026-12-22 (maintainer).** A material `ref` whose node is missing is a warning, given once all layers the reader opens are composed ([Material nodes](../spec/value-resolution.md#material-nodes)). It is no error, since the node may come with another layer. It has no code and no effect on geometry, and [`sourceHash`](../spec/hashes-records.md#sourcehash) holds the path as it stands. Before, [ADR 0001](adr/0001-ifcx-extension-namespace.md) named reference resolution among the checks of a reader, and no rule said what a missing node is. One case is an error beside the warning: a generated child whose material is at its default URI is `childValue` when the node is missing, since the URI to compare is in that node (item 187).
192. **Decided 2026-12-22 (maintainer).** The height of a rectangular duct connection is exported as a `Height` of its own in `IfcxParam_Port`, beside `Size`, which is then the width. IFC has a nominal size as one text, and a text cannot be compared with a number ([Ports in the export](export-ifc4.md#ports)).
193. **Decided 2026-12-22 (maintainer).** Each manufacturer gets a copy of a reference definition, with an `id`, a `uri` and a `manufacturer` of its own, and adapts it. It needs no change to the format. The keys of the stored values come from the `id`, so one input has another key at each maker, and products of several makers are compared by classification and `uri`. A correction of our template does not reach the copies. A shared definition would need a manufacturer in each catalogue, and everybody would depend on whoever keeps it. The `id` is in the name of every stored value, so a change after v1.0 would convert every file ([Using one](../reference/README.md#using-one)).
194. **Decided 2026-12-22 (maintainer).** We read a positive Y in the coordinate values of an ETIM MC file as towards the front, against the general sentence on the axes in ETIM's guidelines. ETIM has not confirmed it. If the reading is wrong, imported points are mirrored front to back and have to be imported again, and no check finds it, so the importer reports it as unconfirmed ([Readings we work with](research/11-etim-mc-classes-and-xchange.md#readings-we-work-with)).
195. **Decided 2026-12-22 (maintainer).** An importer refuses an ETIM cable point whose x or y is not zero until the person importing accepts our reading of the axes (item 194). It does not guess, since a mirrored point can still lie on the body ([Reference products](../reference/README.md)).
196. **Decided 2026-12-22 (maintainer).** ETIM does not say which end of a non-return valve is the inlet. The importer asks once for each manufacturer and ETIM class whether port 1 is, remembers the answer and names it in its report ([Duct valve](../reference/README.md#duct-valve)).
197. **Decided 2026-12-22 (maintainer).** We read the height of an expansion vessel in an ETIM file as ending at the short stub on top of the body, and the length L1 of the connection as starting there. ETIM does not say so in words, so the importer asks before the first row and refuses the rows until the answer is yes ([Expansion vessel](../reference/README.md#expansion-vessel)).
198. **Decided 2026-12-22 (maintainer).** A `displayUnit` stands only on a quantity and has the dimension of the value; a `dimensionless` value takes a unit of dimension 1. Anything else is a load error at the `displayUnit`, on an input, on a property and on a `property` column of an inline table or a data package. An `integer` is a count and takes none, not even `1` ([The unit a value is shown in](../spec/types-numerics.md#the-unit-a-value-is-shown-in)). Before, any unit passed, and an editor that trusts it would show a length in `kg`. No example, seed or reference definition breaks it.
199. **Open, after v1.0.** Whether a load checks that each entry of a port's `connectionTypes` is a URI. v1.0 checks only that it is a string ([Ports](#ports)). Recommended: a warning, since a load error would refuse files that load today.
200. **Open, after v1.0.** Which IFC release the class URI of `bsi::ifc::class` names. The writer of the reference crate always writes the bSDD dictionary of IFC 4.3, and the example exporter reads only the code beside it. Recommended: first look at which dictionaries bSDD has for IFC4, then decide whether the URI should follow a release.
201. **Provisional since 2027-01-01 (M2).** `base` in the `sourceHash` of a cut host is an object from the name of each `BodyBase` child to its digest, not one digest: a host with parts has several already in 1.1, and a layered wall in 1.2 ([The stamp](../spec/cuts.md#the-stamp)). A stored `cuts` that is not in the order of the stamp is `recordShape` and makes the host cut pending; no reader sorts it first.
202. **Provisional since 2027-01-01 (M2).** A host is shown as current only when it is not cut pending and none of its openings is stale. Its writer can recut it with the stored void of another party, and then its stamp matches while the void belongs to the host's former thickness ([Is the cut current](../spec/cuts.md#is-the-cut-current)).
203. **Provisional since 2027-01-01 (M2).** With `baseKnown: false` an added void is cut from the stored `Body`; a changed or removed one is refused with `baseUnknown` ([Recutting](../spec/cuts.md#recutting)).
204. **Provisional since 2027-01-01 (M2).** The child of a void is `Void` in a definition that declares one and `Void.<id>` in one that declares several, whatever they draw. An op of a void has no `material` or `part` and is no `mesh`, `use` or `element`; each can be allowed later ([Voids](../spec/cuts.md#voids)).
205. **Provisional since 2027-01-01 (M2).** The solids of a void are united by one kernel call when it is baked, so that its stored mesh is one operand for every writer that cuts with it ([Voids](../spec/cuts.md#voids)).
206. **Provisional since 2027-01-01 (M2).** Item 68 is a load error only for a `cutOut` beside a void. A 1.1 definition with a `cutOut` and no void still loads, since 0.6.0 takes it; read to the letter, item 68 refuses it. Recommended: as written here, with advice from the authoring tools ([Voids](../spec/cuts.md#voids)).
207. **Provisional since 2027-01-01 (M2).** The cut reads the stored meshes of the parts and voids. Each connected solid of a part is cut by one `difference` with the voids whose boxes reach it; a part that none reaches keeps its mesh ([The cut](../spec/cuts.md#the-cut)). Hosts are cut from the inside out. A host that is cut is pending while an opening in it has neither a result nor a `failed` marker, and names it; one that is never cut, or in which no opening is left to cut it, keeps its result, also when a limit stops the file later. An opening that failed is in no stamp, and its host is cut by the others. An opening that the host generates cuts it like one that is an occurrence in it ([Which host is cut](../spec/cuts.md#which-host-is-cut-and-when)). What a cut reads and makes counts towards the vertices of the file.
208. **Provisional since 2027-01-01 (M2).** A void falls short, `voidOvershoot`, when one of its faces lies along a face of the host and is nearer to it than 1 mm at any point where the two are over each other, on either side of it and whatever part it belongs to. Distances are measured along the normal of the host's face and compared with 0.000998 m, 1 mm less the rounding of stored points on two surfaces. Along is a rise of at most 1 in 10, and over is a share wider than 0.00002 m ([Overshoot](../spec/cuts.md#overshoot)). The bound of 1 in 10 is a choice: no number follows from the geometry, since a sloping end leaves a wedge at every angle.
209. **Provisional since 2027-01-01 (M2).** `limitCutBytes` allows 4 MiB per host for the canonical `cuts` array. `limitCutPairs` is 20,000,000 pairs of triangles, a placeholder until it is measured ([Limits](../spec/limits.md#the-table)). To measure: the time of the overshoot test for a pair, near and far, on the slowest target, wasm32; the time and memory of the kernel at the bound, with one opening of many triangles and with many of few; and the triangles and openings of the hosts in real models, such as a facade with some hundred windows.
210. **Provisional since 2027-01-01 (M2).** An opening that is tilted, scaled, sheared or placed by a reflection is `voidPlacement`. Its two axes may differ from unit length by 10^-6, and their dot product from 0 by as much, by [one formula](../spec/cuts.md#the-cut) for every reader. The plane of a view cut has its own test ([View cut](../spec/context.md#view-cut)).
211. **Open (M2).** Three kinds of host are not cut in 1.1, and a writer names each that has an opening. An `element` with an opening in it: the record of an element states no `cuts`, so a reader could not tell whether it is current. A host whose `Body` is drawn by nodes of its own, elements or shared children: one stamp names the cut of one node, and the studs of a wall would need one each. An occurrence of a 1.0 definition: its record is fixed. Recommended: as it is until a case asks for it, since a host can make room for its openings by reading them; the first two then need a stamp for each node ([Which host is cut](../spec/cuts.md#which-host-is-cut-and-when)).
212. **Provisional since 2027-01-01 (M2).** `limitCutWork` allows 40,000,000 units of work per host, counted from the triangles and boxes of its solids and voids before the first kernel call ([Counting the work of a cut](../spec/limits.md#counting-the-work-of-a-cut)). The formula was fitted to times of the reference kernel 41.0.0. To measure before 1.1 is released, with the kernel it is released with: the same cases, voids that are no prisms, and hosts with holes or of several solids. From then on neither number can be lowered. The sum over the hosts of a file is at most 80,000,000 units, under the same conditions, and a program may raise it for its files.
213. **Provisional since 2027-01-01 (M2).** Always use `<identifier>@<view>.<style>.<class>`, with the view and ASCII style rules in [Curves](../spec/ops.md#curves). This keeps names sortable, unambiguous and stable when another style appears.
214. **Provisional since 2027-01-01 (M2).** Cut and projected lines of one style split so a drawing reader can tell them apart without an evaluator.
215. **Provisional since 2027-01-01 (M2).** Keep exact arc arguments in records. Bake linear nonperiodic runs with pinned trigonometry and an arc-only tolerance of 10⁻¹² radians so a degree conversion cannot turn a quarter turn into two or reject a full turn. Add run counts, type and wrap to the inline basiscurves descriptor. A reader of only `points` joins separate jambs with an unwanted line. Compatibility with the imported usd@v1 descriptor is open upstream.
216. **Provisional since 2027-01-01 (M2).** A 2D frame translates in its plane. Store a zero z in the existing frame format. Reverse arc samples after an odd number of mirrors to keep positive sweep without recomputing angles.
217. **Provisional since 2027-01-01 (M2).** Reject coincident ends and repeated vertices after placement and rounding so no line collapses in the bake. Keep the restriction on all repeated vertices since it can be relaxed later. Reject too few points, nonpositive radii and sweeps outside the range of item 215.
218. **Provisional since 2027-01-01 (M2).** Weigh line, arc and polyline at 49, 669 and 55 by analogy with block, circle and polygon. Apply the existing point, text and output limits before retaining or sampling runs so repetition cannot build unbounded geometry.
