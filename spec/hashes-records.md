# Hashes and records

M0 deliverables 10 and 11 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is normative for v1.0 in the sense the [spec sketch](../docs/spec-sketch.md) gives Part 1;
rows for later releases name members only, and Part 2 of the sketch defines the host records. It
fixes the bytes behind every ifcx-param hash, the stamp in the derived record, the baked node and
embedded document paths, the procedural record schema and the material partition, and gives worked
records for the basin and the elbow. The schema is [schemas/record-1.schema.json](schemas/record-1.schema.json).
Points decided after the first draft are under [Decisions](#decisions); points still open are in
[Annex C](../docs/spec-sketch.md#annex-c-open-items). MUST and the error kinds are used as in the
sketch's conventions.

## Preimages

Every ifcx-param hash is SHA-256 over the RFC 8785 bytes of a stated preimage, written
`sha256-` and 64 lowercase hex digits. The bytes are UTF-8.

* **Numbers** are binary64 values written as RFC 8785 writes them, which is ECMAScript's shortest
  round trip: `1.0` is `1`, `1E2` is `100`, `-0` is `0`. A stored `-0` therefore hashes as `+0`,
  as it reads ([Types and numerics](types-numerics.md#decisions) T3). A preimage never holds a
  value that is not finite: every place one could arise is an earlier error.
* **Strings** are written as they are held, with RFC 8785's escapes; nothing is normalised at
  hashing time. Documents are NFC from lowering, and node paths and keys are taken as the file
  writes them.
* **Members** are sorted by their names' UTF-16 code units, so `"😀"` sorts before `"｡"`.
  A member that is absent is not written; no rule here writes `null` for absence unless it says so.

`vectors/hashes.json` holds these rules as byte cases (section `encoding`).

## Document digests

| Hash | Preimage | Used for |
|---|---|---|
| document digest | the canonical document's bytes as stored | pins: `ref`, a slot value's and a `use` op's `digest`, a lookup package's `digest`, `ifcxparam::catalog` `digest` |
| mesh digest | the supplied mesh's bytes as stored ([Supplied meshes](../docs/spec-sketch.md#supplied-meshes)) | a `mesh` op's `digest`, the embedded mesh node path |
| evaluation digest | the evaluation projection of a canonical definition (below) | `sourceHash` `definition` and `uses` |
| package evaluation digest | the evaluation projection of a data package (below) | `sourceHash` `packages` |

**Document digest.** A canonical document is stored as its RFC 8785 bytes, so its digest is the
SHA-256 of the stored bytes, which equal the RFC 8785 bytes of the parsed document. Bytes that are
not canonical are a load error ([step 3](../docs/spec-sketch.md#steps)) and have no document
digest. An embedded document's bytes are the UTF-8 bytes of its `ifcxparam::definition` string.
The same holds for a supplied mesh and its mesh digest; bytes that are not canonical are
unresolved, as [Supplied meshes](../docs/spec-sketch.md#supplied-meshes) says.

**Evaluation digest.** The projection is the canonical definition with metadata removed at these
locations only:

* the top-level members `version`, `licence`, `outputGrant`, `disclaimer`, `migrations`, `flex`,
  `label`, `description`, `manufacturer`, `uri`, `classification` and `frameConvention`;
* `label` and `code` of each enum member;
* `label`, `description`, `ui`, `displayUnit` and `ifcProperty` of each input;
* `displayUnit` and `ifcProperty` of each property in the top-level `properties` and in an op's
  `properties`, a property written `{expr, displayUnit}` becoming its bare expression, and one with a
  `when` `{expr, when}`. An `ifcProperty` tells an exporter where a value goes and changes neither the
  value nor the geometry, so a change to one re-bakes nothing; the document digest covers it, as it
  covers every byte (Annex C item 177);
* `message` of each check;
* in an inline table, each column whose role is not `input` or `lookup`, with its cells (a
  property column's `displayUnit` with them);
* every other `label` and `description` member, wherever it stands; a map key that is an id, such
  as an input id in a `use` op's `values`, is not such a member and stays (Annex C item 45).

Every pin, at any depth, reduces to its id, the pin's `<id>` with its `@<version>` dropped: a
`use` op's `ref` becomes `{definition: "<id>"}`, a slot default, a slot value in a table cell or a slot value, also one inside
another slot value's `values` (ruled 2026-12-07, maintainer), keeps `definition` as the id and
drops `digest`, and a lookup table keeps `package` as the id and drops `digest`. The resolved evaluation digests enter `sourceHash` through `uses` and `packages`, so a
metadata-only repin never changes `sourceHash`. `label` and `description` members are
metadata everywhere, an id-keyed map's keys excepted (Annex C item 45): the vector "every metadata
location" drops an op's, a derived value's, a check's, a table's and a representation entry's, and
keeps a derived value named `label`, an input named `description` and a table column named `label`.
A slot default and a slot value in a table or package cell hold scalar literals only, else they do not load, so a nested slot value, and a pin inside
one, arises only in a stored slot value; the vectors "holder" hold one. The vector "a slot value in an input cell, its pin reduced to the id" holds two in cells.

**Package evaluation digest.** The projection is the canonical package without `version`,
`licence`, `outputGrant`, `migrations`, `label`, `description` and `accessories`, and without every
column whose role is not `input` or `lookup`, with its cells. Each row keeps its id even when no
cell remains: the vector "catalog columns and accessories removed, an emptied row kept" ends with `"r2": {}`.
A slot value in a cell keeps `definition` as the id and drops `digest`, as in a definition: the
vector "a slot value in a package's input cell, its pin reduced to the id".

## Stamp

The stamp is `inputsHash`, `sourceHash`, `bakeProfileDigest` and `dependencies` in the [derived
record](#derived-record).

### inputsHash

The preimage is `{"v": "ifcx-param-inputs/1", "attributes": A}`. `A` holds, from the composed
node, `ifcxparam::ref`, `ifcxparam::row`, and the value and slot keys of the pinned definition's
`definitionKey` that name a declared input of their kind (a slot key a slot input, a value key any
other input); from v1.2 also the `bind::` keys of its declared
contexts ([Context](context.md#later-releases)). Absent keys are omitted, each value is the
composed attribute value whole, and no other key enters `A`. Any other key with the value, slot or
bind prefix is a validation error. The composed node is the type node's attributes with the
occurrence's own over them ([Composition](value-resolution.md#composition)).

So `A` sees where nothing came from: the same value inherited from the type node or held by the
occurrence gives one `inputsHash`, and an input left at its default (no key) gives a different
`inputsHash` from the same value written as a key, while `sourceHash` is equal for both. That holds
for a slot input too: the literals of its `default` are in stored form in `sourceHash`, so
`{"q": "110", "u": "mm"}` there and `0.11` in a slot key are one value. Two slot values differ in
`sourceHash` when their `values` have other members, also where the evaluation is the same: a
nested input written at its default is a member, and one left out is not. A
mismatch is a recheck trigger, not an error: an evaluating writer MUST recompute `sourceHash`; if
it is unchanged, the writer refreshes `inputsHash` without re-meshing; otherwise the object is
stale.

`A` does not cover the project's bake profile, and `sourceHash` does, so a writer that changes the
composed bake profile MUST rebake, or mark stale with the marker reason `stale` ([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 41), every object in a layer it has write authority
over whose effective profile changes. The record has a [digest of the bake
profile](#bake-profile-digest) of its own, so that a reader finds the objects in other layers.

### Bake profile digest

`bakeProfileDigest` is the digest of `{"v": "ifcx-param-profile/1", "bakeProfile": <the effective profile>}`,
the profile as in the `sourceHash` preimage: `{"representations": [...]}` with `Body` and each listed
identifier the definition declares, sorted, and from v1.1 `cutHeight`, in metres, when the project's profile has one and the definition declares a view cut ([Bake profile](../docs/spec-sketch.md#ifcx-carrier)). It is that of
the definition the instance pins, so a generated child has its own (Annex C item 71).

A reader without an evaluator sees by it that an object was baked under another bake profile, which may
have arrived in another layer. It takes the profile from the project node, or `{"representations": ["Body"]}`
when there is none, and the identifiers from the pinned definition: those of its
`representations`, and `Clearance` when `interface.envelopes` has a member. The `cutHeight` of the project's profile counts for a definition that declares a
[view cut](context.md#view-cut) (1.1), and for no other. It compares the digest of that
profile with the record's. When they differ, the instance is
[stale](../docs/spec-sketch.md#instance-status): the reader shows the stored geometry and says that it was
baked under another profile. That is no validation error, and only a new bake gives another record. An exporter
does not write the instance (Annex C item 71; [Types and occurrences](../docs/export-ifc4.md#types-and-occurrences)).
A change of the project's profile that the definition does not follow, such as `Clearance` for one that
neither declares it nor has envelopes, changes no effective profile and so no digest. When the definition is not to be had, the
reader cannot compare and reports nothing about the profile.

Every record of an instance has the member; a plain host has no definition, and its record none. Were it optional,
a reader could not tell an object baked under the right profile from one whose writer left it out
(Annex C item 71).

### sourceHash

The preimage is `{"v": "ifcx-param-source/1", "language", "definition", "uses", "packages",
"bakeProfile", "values", "context", "cuts"}`, every member present, plus `base` on a cut host:

| Member | Content |
|---|---|
| `language` | the root definition's `language` value, such as `ifcx-param/1.0` |
| `definition` | the root definition's evaluation digest |
| `uses` | each expanded `use` site to the evaluation digest resolved there, not deduplicated; which sites is [H3](#decisions) |
| `packages` | each lookup table evaluation reads to its package evaluation digest, keyed by the table name, prefixed for a nested table by its use site and `/` (Annex C item 48) |
| `bakeProfile` | the effective profile, the object `{"representations": [...]}`, not a list, with `cutHeight` where the definition declares a [view cut](context.md#view-cut) (1.1) ([Bake profile](../docs/spec-sketch.md#ifcx-carrier)) |
| `values` | every declared input of the root after defaults, as below |
| `context` | `handedness`, `normal` or `mirrored`, `normal` by default, present when an expression names it and always for an element produced by a `use`; `$mirrorX: true` only for a generated child reflected in its local x plane (1.1); and every [declared context](context.md#hashes-and-records) that is bound (1.1), with the fields an expression or the `context` of a `use` names, in every branch and every member, evaluated or not, so which are named does not depend on values (Annex C item 61) |
| `cuts` | `[]` except on a [cut host](../docs/spec-sketch.md#hosts-and-cutting), where it lists `{child, void, digest, transform}` sorted by `child` then `void` |
| `base` | on a cut host only (the [record role](#derived-record) with `cuts` and `baseKnown`), an object from the name of each `BodyBase` child to its digest ([The stamp](cuts.md#the-stamp)); absent when the host has no `BodyBase` (`baseKnown: false`) |

For `handedness`, count expressions in the root definition and in every definition reached
through `ref` at any depth, whether the `use` is shared or not. A `use` through `slot` does not
add its candidate's expressions to this test, even when the slot has a default.

`values` maps every declared input id to: a quantity's SI double; an integer, boolean or string as
typed; an enum member's id; a material's bare node path string, never `{ref}` and never a URI,
except where [V5](value-resolution.md#decisions) writes the default URI string; a slot's
`{"definition": "<id>", "values": {...}}` with the pin reduced to its id as above, the slot
value's own `values` in stored form, those of a slot `default` too (a quantity's SI double and
no typed literal), pins reduced as above, and `{}` for the `values` of a slot value
at any depth that has none; and `null` for an unset input without a default. A generated child's
own stamp has its use site's resolved values: the `use` op's bindings, the slot value's `values` and
the child's defaults. So a material that the use site neither binds nor sets is its `default` URI there, and so is any
such URI that a binding passes on, while the child's value key holds the material node. One bound or
set to a material node is that node's path.

The plain host's `sourceHash` is a different preimage, in [Cut hosts](cuts.md#the-stamp).

### dependencies

`dependencies` lists the document digests evaluation read: `definition`, the root's document
digest; `uses`, each use site of `sourceHash` `uses` to the document digest pinned there; and
`packages`, each key of `sourceHash` `packages` to that package's document digest. `uses` and
`packages` are always present, `{}` when empty. `meshes`, the list of distinct mesh digests
step 6 resolved, sorted by code units, is present only when it resolved one. A mesh that is hidden
or stands in an empty boolean is resolved, so it is listed: a bundle packed from the list evaluates
again. One behind a false `when` or in a case that is not selected is not resolved and not listed.
A shared child lists what it reads in its own record, and so do the shared children below it: `uses`, `packages`
and `meshes` list nothing inside a shared child ([H3](#decisions)). Every shared child has a record, since none is
[hidden](ops.md#a-shared-use-is-not-hidden). So the lists of a file together name every document and mesh that its
evaluation read (Annex C item 131).
`dependencies` is a record member, not a hash; a catalog package, which evaluation never reads, is
not in it.

Two `use` sites of one definition at two versions give two entries in `uses`, each with its own
digest; one version at two sites gives two equal entries. A metadata-only release of a nested
definition changes `dependencies.uses` and the parent's document digest, which pins it, and leaves
the parent's evaluation digest and `sourceHash` unchanged (vectors "handle pair").

## Baked nodes and embedded documents

**outputDigest.** The preimage is `{"attributes": <own>, "inherits": <inherits>}`. `<own>` is the
baked node's own attributes in layer-composed form, without its `ifcxparam::baked` marker:
for each attribute the topmost layer's opinion, whole, never merged with a weaker one, and nothing
the node inherits. `<inherits>` is the node's own `inherits` map, `{}` when it has none. Writers
and validators use this one rule. The derived record's `outputDigest` maps each stored child name
to its digest; there is no aggregate. The baked children of an `element` (1.1) are in the record of the instance, each at the name of the
element's child, `/` and its own name, `flight/Body`, and `flight/tread/Body` for an element in another. An opinion addressed through a child path
(`<occurrence>/Body`) changes that use of a baked node only, so the digest is recomputed on the
composed node at each use; where such an opinion changes an attribute, the digest no longer equals
the marker and the check fails at that use. What a layer that removes an attribute contributes is
[H5](#decisions).

**Baked node path.** UUIDv5(identity namespace, `"baked/" + outputDigest`), the digest with its
`sha256-` prefix, so equal content gives one node. UUIDv5 and the identity namespace are those of
[Generated identity](transforms-identity.md#generated-identity).

Where baking a part needed a kernel call ([Geometry calls](ops.md#geometry-calls)), its
`outputDigest` and node path depend on that kernel, also when the call gave an empty result: another
kernel, or another version of it, can give another digest for the same `sourceHash`. The derived
record does not say which kernel ran. `evaluator` names the evaluator only.

**Embedded documents.** An embedded canonical definition or data package is a child of the project
named `definition:<hex>`, the 64 hex digits of its document digest without the prefix, at the path
UUIDv5(identity namespace, `"definition/" + document digest`), the digest with its prefix. An
embedded supplied mesh is named `mesh:<hex>` at UUIDv5(identity namespace, `"mesh/" + mesh digest`).
Any other path or name is a validation error.

A geometry, visibility or transform attribute on a node a baked node inherits is a validation error,
since it would change the baked result outside its digest. A baked mesh whose points are not finite,
or whose triangle indices are not integers within its points, is a validation error. A reader that
uses baked geometry for analysis or export MUST recompute each digest and check the mesh; on a
failure it MUST withhold that geometry from analysis and export and show it with a diagnostic.

## Body key

The body key keys a local result cache by what reaches one representation. It is never stored and
never compared between tools, so a cache MAY use a key that covers more, such as the `sourceHash`
preimage plus `representation`; the bytes below are the reference evaluator's.

The preimage is `{"v": "ifcx-param-body/1", "language", "definition", "uses", "packages",
"representation", "values", "context", "cuts"}`, plus `slots` when present (below): the `sourceHash` members with `bakeProfile`
replaced by `representation`, the identifier (`Body`, `Clearance`), and `uses`, `packages`,
`values` and `context` restricted to the entries that the representation reads. The entries of an `element` (1.1) have no body key. It leaves out a cut
host's `base`, which the other members determine. The `context` of a mirrored generated child always has `handedness` and `$mirrorX: true`, since its
meshes are reflected whether or not an expression reads it. A representation reads every name its entries'
expressions hold, in every branch, closed over derived values, but for what an `element` holds, which is the geometry of another node; the `Clearance` representation also
reads its envelopes' expressions. Checks do not enter: an instance whose check fails has no
geometry to cache. The restriction is [H4](#decisions).

The body key skips shared uses. For `handedness`, it follows the same representation through
non-shared uses by `ref`. For each slot in `slots` below, it also counts the candidate's reads
using the [`sourceHash`](#sourcehash) rule. This can retain `handedness` in `context` only
if the instance's `sourceHash` already contains it.

A slot read by a non-shared `use` enters the key with its candidate pin and stored `values`,
in the form of the `sourceHash` `values` member. The preimage also holds `slots`, which maps each slot
path to its candidate's evaluation digest, for every such slot and every slot value nested in its
`values`, at any depth, whether or not the branch that would expand it is taken. A slot path is the
slot input's id, and for a nested slot the outer path, `.` and the nested input's id, as
`frame.bracket`; for a slot read inside a definition that a non-shared `use` pins by `ref`, its use
site and `/` come first, as `packages` keys a nested table, as `leaf:left/frame.bracket`. Ids
contain neither `.` nor `/`, so the part after the last `/` is the slot path. A slot that a slot
candidate reads and the slot value sets is keyed by its nested path, as `frame.bracket`, not under
the use site that expands the candidate (ruled 2026-12-11). The path
of a candidate's slot that the slot value does not set is open
([Annex C](../docs/spec-sketch.md#annex-c-open-items) item 120). Members are sorted by code units, as every preimage object
is ([Preimages](#preimages)). `limitSlotBytes` bounds the bytes of `slots` over
the keys of an instance ([SlotBytes(d)](limits.md#the-static-recurrence); Annex C item 141). `slots` is absent when the representation reads no slot through `slot`,
so the bytes of a key without one are unchanged. The key then changes with the slot, and two
versions of one candidate that evaluate differently get different keys ([H6](#decisions)).
Repinning a nested slot from `bracket@1` to `bracket@2` changes `slots` even when the slot sits in
an untaken branch and `values` and `uses` are unchanged. The basin's `Body` key leaves out `tapHoleOffset`, so
two basins that differ only there share a `Body` key and have different `sourceHash` values.

## Derived record

`ifcxparam::derived` on an instance. One core schema descriptor serves every role
([Wire schemas](wire-schemas.md#core-schema)); the role table fixes the members, and
[record-1.schema.json](schemas/record-1.schema.json) `#/$defs/derived` encodes it. A record that
lacks a member its role requires, or holds one its role does not list, is a validation error. So is one
that holds a member of a later release than its `language`, such as `cuts` in a record of 1.0. [Record
shape](#record-shape) gives the code.
v1.0 records have no `tolerance` (Annex C item 20), and the schema rejects one.

| Role | Release | Required | Optional |
|---|---|---|---|
| Occurrence, generated child | 1.0 | `inputsHash`, `sourceHash`, `bakeProfileDigest`, `dependencies`, `outputDigest`, `evaluator`, `language`; `ports` and `portsDigest`, both exactly when the definition declares `interface.ports` | `context` (1.0), `outputs` (1.1) |
| Cut host ([Hosts and cutting](../docs/spec-sketch.md#hosts-and-cutting)) | 1.1 | as an occurrence, plus `cuts`, `baseKnown` | as an occurrence |
| Plain host | 1.1 | `sourceHash`, `outputDigest`, `cuts`, `baseKnown`, `evaluator` | none |

| Member | Value |
|---|---|
| `inputsHash`, `sourceHash` | digests ([Stamp](#stamp)) |
| `bakeProfileDigest` | the digest of the effective bake profile ([Bake profile digest](#bake-profile-digest)) |
| `dependencies` | `{definition, uses, packages, meshes?}` ([dependencies](#dependencies)) |
| `outputDigest` | each stored child name to its outputDigest; from 1.1 on also those of the baked children of its elements, `flight/Body`, never those of a shared child, which has a record of its own |
| `evaluator` | `<name>@<semver>`, as `ifcx-param@0.2.0`, naming the evaluator and its version; informational, in no hash (Annex C item 21) |
| `language` | the pinned definition's `language`; [Release](../docs/spec-sketch.md#definition-documents) gives the rule for later members and keys |
| `ports` | each port whose `when` holds to its evaluated form in the object frame: the frame and each quantity in SI, unrounded; `domain`, `flow` and `system` in their [closed sets](../docs/spec-sketch.md#closed-sets-of-a-port), `voltageType` one of `AC`, `DC` and `ACDC`, `size` and `height` above zero; a record with a port value outside these is invalid; an optional field the definition omits, or whose own `when` is false, is absent |
| `portsDigest` | the digest of `ports` ([Port digest](#port-digest)) |
| `context` | the `sourceHash` `context` object, present exactly when it is not empty. The flag `$mirrorX: true` requires `handedness`, even when a 1.1 parent generates a 1.0 child. An object under that key remains an ordinary context value as in 1.0 |
| `outputs` (1.1) | each [output](context.md#outputs-of-a-host) to its value in stored form, present exactly when the definition declares `interface.outputs`; in no hash |
| `cuts` (1.1), `baseKnown` (1.1) | [Cut hosts](cuts.md#the-stamp). `cuts` that are not in the order given there, or have a pair of `child` and `void` twice, are outside the type |

### Record shape

Decided 2026-12-22 (maintainer, [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 190). A reader checks a derived record
from the record alone, before its ports. The first member at fault, in name order by UTF-16 code units, is
the validation error `recordShape` of the node, with `attribute` `ifcxparam::derived` and `pointer` `/<member>`.
A missing member is in its place in that order. `pointer` names nothing within the member, and is empty when the
record is no object. A member is at fault when

* the record lacks it and its role requires it, `cuts` and `baseKnown` each requiring the other;
* no record of an instance has it;
* it is of a later release than the record's `language`;
* it is outside the type that the table above and the [record schema](schemas/record-1.schema.json) give.

`ports` and `portsDigest` are not looked at here: [Port digest](#port-digest) has their codes. When `language`
itself is missing or names no release from 1.0 on, the members are those of 1.0. Two records are not checked
for their shape:

* one whose `language` is of a release the reader does not know. That release may have members the reader
  cannot judge, in a port too, so of the port codes only `portDigest` applies: the digest covers whatever the
  ports hold. So no later release, 2.0 included, gives `ports`, `portsDigest` or the preimage another meaning. One
  that needs to names a new member;
* one of a plain host (1.1), which has `cuts` and neither `language` nor `inputsHash`. Both port codes apply.

A record has at most one of `recordShape`, `portShape` and `portDigest`. None of them keeps an instance from
being evaluated: a reader shows the object, does not use its ports and reports the error, and a new
evaluation replaces the record. A reader that knows the members of 1.0 only treats a record of 1.1 as the first of the two.

### Port digest

Decided 2026-12-22 (maintainer, [Annex C](../docs/spec-sketch.md#annex-c-open-items) item 146). `portsDigest` is
the digest of `{"v": "ifcx-param-ports/1", "ports": <the record's ports>}`, the ports as the record stores them.
`ports` is `{}` when the definition declares ports and every one is absent, and has a digest then too. A
writer writes both members together. No other digest covers `portsDigest`: `sourceHash` hashes what the
ports are evaluated from, not the ports.

A reader that has no evaluator, or cannot resolve the definition, connects objects by the stored ports.
Before it uses them it checks the [shape](#record-shape) of the record and then its ports, from the record alone, and the first of these to fail is a validation error of
the node, with `attribute` `ifcxparam::derived` and `pointer` within the record:

1. `portShape`: `ports` is an object, and each port, in id order, an object with `domain`, `flow`,
   `frame` and, on a port that is not `CABLE` or that has a `height`, `size`. The frame has `origin`,
   `axis` and `refDirection`, each three finite numbers, and the two directions pass the evaluator's
   test [`frameAxis`](transforms-identity.md#frames): each has a length, and they are at right angles within its bound. Every other member has the type and the values
   the row `ports` above and the record schema give, `phases` is 1 to 3, and the cable fields stand only
   on a `CABLE` port. A member no port has is an error. `pointer` names the first member at fault in name
   order, by UTF-16 code units, a missing one in its place, as `/ports/waste/size`, and nothing within
   that member. It names the port when the port is no object, and `/ports` when that is none.
2. `portDigest`: `portsDigest` is absent, is not the digest of the ports, or stands in a record without
   `ports`. `pointer` is `/portsDigest`.

Both codes concern the stored ports only and never keep an instance from being evaluated. A record with
neither member passes. A reader does not use the ports of a record that fails. It still
shows the object, and it reports the error. The digest finds an edit made by accident or by a tool that
does not know ifcx-param. It does not show who wrote the record, since whoever edits a port can also
write its digest, nor that the ports are those of the definition, which only an evaluation finds.

## Procedural records

A procedural record is what an op emits for the bake to mesh
([ADR 0005](../docs/adr/0005-geometry-ops-emit-procedural-tier.md)); a canonical record is its RFC
8785 bytes. An evaluator passes on bit-identical canonical records
([ADR 0013](../docs/adr/0013-conformance-and-second-implementation.md)). Records are internal to
the evaluator: files store baked meshes and curves. [record-1.schema.json](schemas/record-1.schema.json)
`#/$defs/record` is the schema; its layout is as [H1](#decisions) decides, and a later alignment with IFC5 draft PR #93 takes a new record schema version.

Every record has these members:

| Member | Value |
|---|---|
| `record` | `extrude`, `revolve`, `boolean`, `mesh` or, from 1.1, `line`, `arc` or `polyline` |
| `path` | the [field path](evaluation.md#field-paths) of the op that emitted it, its pointer naming the op: `#/representations/0/ops/1`, `#/interface/envelopes/functional`, `leaf:left#/representations/0/ops/2` |
| `frames` | the frames enclosing the op, innermost first, which place it except on a boolean ([Composition](transforms-identity.md#frames)): its own `at`, then the `at` of each enclosing `group`, `switch` and `repeat`, then those of each enclosing non-shared `use` and the frames around it, out to the object frame. A boolean's operands place its result, so its own `frames` places nothing, though each is still evaluated and validated (H2). Each is the evaluated `at`, unnormalised and unrounded: `{origin}`, or `{origin, axis, refDirection}`; an `at` without `origin` writes `[0, 0, 0]`, and an `at` gives both `axis` and `refDirection` or neither, one alone being a load error (Annex C item 72). An op or enclosing op without `at` adds no frame. A `place` or `mirror` (1.1) gives its `at` to what it draws, and a `mirror` its plane before that, as `{"mirror": {"x": c}}` with the evaluated length c, or with `y` or `z`. The records of a mirrored generated child end with `{"mirror": {"x": 0}}` ([Mirror planes](transforms-identity.md#mirror-planes)). |
| `material` | on a solid or `mesh` op that has one: its value as stored, `{"ref": "<node path>"}`, or `{"uri": ...}` where V5 gives the default URI |
| `part` | the part the [partition](#material-partition) assigns: the id of the material input that `material` names, also when the op has a `part`; absent on a solid with neither, which takes the object's material. A solid with a `part` and no `material` is a load error (Annex C item 47), and so is a `material` that is not a bare reference to a material input (Annex C item 147) |

And by kind:

| Op | Record | Members |
|---|---|---|
| `block` | `extrude` in block form | `block`: `{x, y, z}`, each the evaluated interval [lower, upper] |
| `extrude` | `extrude` | `profile`, `depth` |
| `revolve` | `revolve` | `profile`, `angle` in radians |
| `difference`, `union` | `boolean` | `operation` (`difference` or `union`), `operands`: the record of each op `of` names, in `of` order, an empty one left out ([H2](#decisions)) |
| `mesh` | `mesh` | `digest`, the mesh digest |
| `line` | `line` | `class`, `style`, `from`, `to` |
| `polyline` | `polyline` | `class`, `style`, `points`, `closed` including its default |
| `arc` | `arc` | `class`, `style`, `center`, `radius`, `start`, `end` |

Curve records keep their local pairs and angles in radians. A planar frame writes its
origin with a trailing zero. Reflections remain frames until [sampling](ops.md#curves).
The `curves` cases of records.json supply a source document and either a load error path,
an evaluation code and path or the records, partition and baked values for both 2D identifiers.

A block-form record carries the six bounds exactly as evaluated and is told from an extrude of a
rectangle by having `block` and no `profile`, as [Solids](ops.md#solids) requires: its mesh is
built from the bounds. A profile record is `{"profile": <op name>, ...}` with every member written,
`origin` included when it was defaulted (`[0, 0]`): `rectangle` `x`, `y`; `rectangleHollow` `x`,
`y`, `wall`; `circle` `radius`; `circleHollow` `radius`, `wall`; `polygon` `points`, the outline as
[Outlines](ops.md#outlines) gives it, without a last point equal to the first and counter-clockwise.

A profile op with its own `at` adds the member `frame`, of any profile kind: the evaluated `at` in
the form of an entry of `frames`, unnormalised and unrounded, `{origin}` or
`{origin, axis, refDirection}`, an `at` without `origin` writing `[0, 0, 0]`. It keeps the profile
plane ([Profile frames](transforms-identity.md#profile-frames)). The other members are those the op
gives, not placed by it: a `polygon`'s `points` are counter-clockwise before `frame` applies. The
solid is meshed from the outline that `frame` has placed ([Placed outlines](ops.md#placed-outlines)), with
the triangles of a polygonal cap found before it did ([Cap triangulation](ops.md#cap-triangulation)), and the solid's `frames` does not repeat it. A profile op without `at` writes no `frame`, as an op
without `at` adds no entry to `frames`: an absent frame is not a default to write out, and every
record of a profile without one keeps its bytes (H1, ruled 2026-12-18).

A circle's ring points are not in the record: the evaluator computes them under the
[segment-count rule](ops.md#tessellation).

Values are the binary64 results of evaluation, never rounded; only baked mesh points are rounded
([Numbers](ops.md#numbers)). A `-0` is written `0`; the mesh rules give the same mesh for either
sign, since rounding writes `-0` as `0` and no comparison in them tells the two apart.

An op whose `when` is false emits no record. An op with `emit: false` emits no record where it
stands. An op that a `difference` or `union` names in `of` is consumed: it emits no record where it
stands and enters the boolean's `operands` whatever its `emit` (Annex C item 4). One that a `place` or `mirror`
(1.1) names emits its record once for each that draws it, at that position ([Placed ops](ops.md#placed-ops)). `group`, `switch`, `repeat`, `place` and `mirror`
emit none of their own; their ops' records carry their frames. As an operand, one of these or a
non-shared `use` that gives two or more records enters as one `boolean` record with `operation`
`union`, the op's `path`, the `frames` of a solid in its place, no `material` or `part`, and those
records as `operands`; one record enters as itself (Annex C item 124). An op that
several booleans name enters each of them whole (Annex C item 125). A boolean whose
operands leave it empty emits no record, and `emit: false` on an op that expands others hides
all their records (Annex C item 126). A non-shared `use` emits the nested
definition's records at its position, with its frames appended and with `path` under its use site.
It merges by key: a `use` inside an entry with key K emits the records of the nested entries with
key K, in their order, each one's `when` first. Nested entries of other keys and nested envelopes
are not merged and not evaluated (ruled 2026-12-11).
A shared `use` emits no record into its parent: its generated child is evaluated as its own
instance.

**Record set.** The records of one evaluation are
`{"representations": {<key>: [record, ...]}, "envelopes": {<id>: record}}`, the schema's
`#/$defs/recordSet`. A key is `<identifier>` or `<identifier>@<targetView>`; its list holds the
records of every entry with that identifier and view in the effective profile, in the
[assembly order](ops.md#assembly), and the key is present exactly when its list is not empty.
`envelopes` holds each envelope whose `when` holds, present when the effective profile includes
`Clearance` and at least one envelope is emitted.

## Material partition

Each `element` (1.1) is partitioned by itself, as an instance is, and its baked children stand under its own node.

For curves, group the merged record list by style and class, preserving order in each group.
Each non-empty group, even the only one, gives `<key>.<style>.<class>`, for example
`FootPrint@PLAN_VIEW.door-swing.projection`. The partition entry holds `representation`,
zero-based `records` indices and empty `inherits`. The view cut is part of the effective
profile as before. A Body key reads only the context fields its own geometry depends on.

For solids, a representation's records split into baked children by part
([Baked children](../docs/spec-sketch.md#ifcx-carrier)): a record's `part` names its part. A key
whose records all have one part is stored unsplit under the key; otherwise each part is stored
as `<key>.<part>`, holding that part's records in their order. Each part's baked node inherits its
material node through an `inherits` edge named `material`, the path in the part's `material` `ref`.
Each envelope is the child `Clearance.<id>` with no `material` edge, and each [void](cuts.md#voids) (1.1) the child `Void`, or `Void.<id>` where the definition declares several; its records are under that name in `representations`. A record without `part` comes
from a solid with neither `material` nor `part`: a key whose records all lack `part` is stored unsplit with no
`material` edge, so its baked node takes the object's material. A representation whose own
solids mix split and unsplit is a load error; a mix that arises only through the records a non-shared `use` merges in, its child pinned by `ref` or selected by a slot, is the evaluation error `mixedPartition` at that occurrence (Annex C item 47). `Clearance` is reserved for
envelopes: in a definition that declares envelopes, a representation entry with that identifier and
a part whose baked child name collides with an envelope's are load errors (Annex C item 56). A child name
holds no `/` and names one child, so two entries are load errors at the `targetView`: one whose
`targetView` holds a `/`, and one whose key is the key of another entry, a dot and an id, the form of a part's
name, whether or not that entry has such a part (Annex C item 151). A part whose `material` is the default URI, which
names no node, gets no `material` edge, and the writer reports it with a diagnostic
([H7](#decisions)). The records of one part name one material: a record whose part already
holds another material, `{ref}` against `{uri}` or two different values, is the evaluation error
`partMaterial` at the record's path, the second in the [assembly order](ops.md#assembly), since a
part's baked child inherits one material node (ruled 2026-12-11, Annex C item 47).

Only solids that are drawn count here: an operand and a solid that `emit: false` hides, itself or
through an op around it, join no part and mix no key (ruled 2026-12-22, Annex C item 129). A drawn
boolean is tested for `partMaterial` where it stands, even if it turns out empty (the same item).
At evaluation only records count for `mixedPartition`. An empty boolean contributes none.

## Worked examples

`vectors/records.json` holds the record set and partition of seventeen evaluations: the basin rows
`B600` and `B500` and the elbow DN 25 at 90 deg, as the type nodes of
[catalog-products.ifcx](../docs/examples/catalog-products.ifcx) give their values; the basin `B600`
under the project profile `["Body"]`; the elbow DN 15 at 45 deg; a bracket whose solid has neither
`material` nor `part`; the lever handle evaluated as a flex case (`flex`), so that its
unset material is the default URI; and profiles of every kind with their own frames. These last three store `Body` unsplit with no `material` edge.
Seven more hold booleans: nested ones under frames, with a hidden operand and a later op named by an
earlier `of`; one whose operands `when` leaves out; one in a `repeat` body and in each case of a
`switch`; and three of one definition whose operands are a `group`, a `switch` and a `repeat`, the
`switch` and a block named twice: two or more records each, one each, and an empty first operand.
One has two `cutOut` envelopes, one in no frame and one turned by its `at`, beside a `block`
envelope: each `cutOut` is an `extrude` record of a `circle`, without `material` or `part`.
One has three voids of which one is empty, under a profile of `Body` alone, and one has one void and no `Body`.
The last places three supplied meshes, two of them one mesh: three `mesh` records in frames, unsplit.
`documents` holds the definitions no example carrier embeds, and `meshes` the bytes and digest of each
supplied mesh, which is on the pin list.

**Basin `B600`**, profile `["Body", "Clearance"]`. `Body` holds two records, both with part
`material`, so the partition stores one child, `Body`, inheriting the ceramic material node:

```json
{"record": "extrude", "path": "#/representations/0/ops/0", "frames": [],
 "block": {"x": [-0.3, 0.3], "y": [-0.45, 0], "z": [-0.16, 0]},
 "material": {"ref": "a243b7a1-718b-572d-82be-88907b548174"}, "part": "material"}
{"record": "extrude", "path": "#/representations/0/ops/1",
 "frames": [{"origin": [0, -0.225, -0.16], "axis": [0, 0, -1], "refDirection": [1, 0, 0]}],
 "profile": {"profile": "circle", "origin": [0, 0], "radius": 0.016}, "depth": 0.3,
 "material": {"ref": "a243b7a1-718b-572d-82be-88907b548174"}, "part": "material"}
```

The envelopes give `Clearance.installation` and `Clearance.functional`, block-form records without
material; `installation` runs to z `-0.45999999999999996`, the double `-(0.16 + 0.3)` gives. The
child names and `material` edges equal those of the occurrence in the carrier, which
`tools/hashes.mjs` checks. Under the profile `["Body"]` the record set has no `envelopes`.

**Elbow DN 25, 90 deg.** One `revolve` record of a `circleHollow` (radius 0.014, wall 0.0012,
origin `[0.042, 0]`), angle 1.5707963267948966, in the frame with origin
`[-0.042, -0.041999999999999996, 0]`, axis `[0, -1, 0]` and refDirection `[1, 0, 0]`; one child,
`Body`, inheriting the copper material node.

**What these vectors fix, and where trig and meshes stop them.** The basin's records hold no value
computed with trig. The elbow's frame origin holds the setback `radius * tan(angle / 2)`: the
records were built with V8's `Math.tan`, and `records.json` lists each trig argument the records
read with its result. An entry holds `fn`, the arguments `x` and, for `atan2`, `y`, and `result`;
the numbers are strings in JavaScript's `String(number)` form, the shortest that round-trips, with
`"-0"` for negative zero. The Rust conformance runner checks each against the reference library
([Types and numerics](types-numerics.md#elementary-functions)) bit for bit, so the elbow records
are exact under the pinned functions as well. The elbow's port `p2`, which reads `sin` and `cos`, is
in the derived record, not in a record set. No mesh is a vector in these files. Meshes of
representations without a kernel call are conformance values ([O4](ops.md#decisions), Annex C items 96 and 132);
their vectors are in [meshes.json](vectors/meshes.json). The basin `Body` mesh in the carrier follows the mesh rules
([Status of the meshes](ops.md#status-of-the-meshes)), so its `outputDigest` in `hashes.json` is also
that of a new bake.

## Vectors

Resolve a `definition` in [vectors/hashes.json](vectors/hashes.json) by `id@version` among the canonical
`text` entries in `documents`, the `document` objects in `evaluation` and the `ifcxparam::definition`
strings in [catalog-products.ifcx](../docs/examples/catalog-products.ifcx) and
[casement-in-wall.ifcx](../docs/examples/casement-in-wall.ifcx). When a pin names different documents,
`documentDigest` selects one.

The file holds these sections.

| Section | Cases |
|---|---|
| `encoding` | RFC 8785 byte rules: numbers, `-0`, member order, escapes |
| `documents` | document digests of canonical bytes, and a pretty-printed copy that is not canonical |
| `evaluation`, `packages` | a document, its projection, the projection's bytes and digest |
| `meshes` | a supplied mesh's digest, child name and path, and an embedded definition node's |
| `inputsHash` | the type node's and the occurrence's attributes, `A`, bytes and digest; inherited and own values |
| `sourceHash` | the given values and the preimage; bake profiles, nested versions per use site, a slot value, a slot value with a nested slot value whose pin is reduced and one with no `values`, a nested lookup package, two supplied meshes placed by one definition, supplied meshes that are hidden, behind a false `when` and in a hidden `use`, supplied meshes of a definition with two entries under a shared and a non-shared `use`, a generated child, a cut host (`cuts`, optional `base`). A generated child names the use that produced it in `useSite`; its `context` states `handedness` whether its definition reads it or not. Its `given` values are those its use site gives, not the keys it stores, so a material left out is the default URI, and one bound to an input at its own default is given as that `{uri}`. `root`, where a case has it, is the instance that holds the use, its definition and given values, and evaluating it generates the child with the same `sourceHash`; with a `useSite` of `a/b` it is the instance whose child at `a` holds the use `b`. The slot value of a case may be left at the slot `default`, whose `values` set a length. `bakeProfile`, where a case has it, is the project's: the preimage states the effective profile of the root definition only, and a definition below it may declare more. The case is evaluated under it, and without it under the profile its preimage states |
| `outputDigest` | layers of opinions, the composed preimage, digest and path; the marker and inherits rules |
| `bakeProfileDigest` | the bake profile of a project and a definition, the effective profile's preimage and digest; a reader needs no evaluator for it |
| `portsDigest` | a derived record's ports with their preimage and digest; and records that fail the check of the [port digest](#port-digest), each with the `expect`ed `code` and `pointer` |
| `derivedRecord` | derived records whole: those a reader takes, and those it refuses for their [shape](#record-shape) or their ports, each with the `expect`ed `code` and `pointer` |
| `bodyKey` | the given values, representation and restricted preimage; a slot read through `slot` with `slots` for it and a slot nested in its value ([H6](#decisions)); values that only a profile's own frame reads |
| `dependencies` | the record member for each kind of read, and the supplied meshes step 6 resolves where some are hidden, one is not reached, and some belong to a shared child or to an entry that is not read. A `sourceHash` case may select a document by `documentDigest` when several documents have the same pin. Supplied mesh bytes and their pins come from the `meshes` cases. Each dependency case names, in `source`, the `sourceHash` case whose evaluation read those documents (added 2026-12-11) |
| `scenarios` | pairs of cases whose digests must be equal or differ: a metadata-only repin of the root, of a nested definition and of a nested slot candidate, nested versions per use site, a metadata-only package release, a nested slot value with no `values` against one with `{}`, bake profiles, inherited values, the body key, a slot default against the same slot value as a key, a default material against a material node at a use site, set or passed on by a binding, and a nested slot candidate in an untaken branch, which changes the body key and not `sourceHash` |

Each case that states `preimage` (or `json`, or `text`) and `bytes` is checked from the file alone;
the cases taken from the example carriers equal the stamps there. [vectors/records.json](vectors/records.json)
holds the worked examples above and the trig values they read. A record set with `elements` has the child of each `element` under its name, with its `class`, its `material`, its `frames` and a record set of its own. Numbers are JSON numbers; their
binary64 values are what JSON parsing gives.

## Checks

From `spec/`, after `npm ci`, `node tools/hashes.mjs` recomputes every preimage's bytes and digest
from the vector files, checks the scenarios and the partitions, checks that the files equal what the
example tools and [tools/emit.mjs](tools/emit.mjs) build and that the stamps equal the carriers',
and runs mutation cases that must be caught; `--write` regenerates the files.
`node tools/check.mjs ../docs/examples` validates every derived record in the example carriers and
every record set in `records.json` against the record schema, with mutation cases.
`cargo test -p ifcx-param --test conformance` checks every preimage with the crate's RFC 8785
canonicaliser and the trig values with the reference library. The Node check rebuilds the outputDigest preimages,
layer composition and each layer's marker itself, and checks the evaluation and package preimages
against their documents through the generator's projections. The cases' inputsHash, sourceHash
and bodyKey preimages are built with the generator's code, much of it shared with the example
tools; the scenarios and the example selftest check some of the rules behind them, but no
independent implementation does. The check reuses the generator's UUIDv5 paths,
and cargo checks no paths. The carriers, built by the same tools, are no independent check of that
shared code. A second implementation (ADR 0013) is that check.

## Decisions

The maintainer decided each item on 2026-12-07; H6 has a later ruling, dated in its row. Each is in
[Annex C](../docs/spec-sketch.md#annex-c-open-items) with the number given.

| Id | Annex C | Point | Decision |
|---|---|---|---|
| H1 | 106 | The procedural record layout: member names, frames carried as evaluated `at` values innermost first rather than one composed matrix, defaults written out, the polygon outline normalised in the record, `path` as the locator, `material` in its stored form, the record set's keys, and a shared `use` emitting nothing into its parent | as [Procedural records](#procedural-records) says. Ruled 2026-12-18 (maintainer): a profile op's own `at` is the member `frame` of its profile record, not resolved into the outline and not added to `frames` (Annex C item 54); it is absent when the op has no `at`. ADR 0005 says profile records reuse the 2D profile shapes of IFC5 draft PR #93; the member names here have not been compared with it, and an alignment takes a new record schema version |
| H2 | 107 | Boolean records: which frames place each operand, and whether a `difference` or `union`'s own `at` and enclosing frames apply to its result | each operand record carries its own op's full chain to the object frame, as for any record; the kernel combines the operands in the object frame and applies no further frame, so a frame the boolean shares with an operand applies once. The boolean record's `frames` is written as for any record but places nothing: neither a boolean's own `at` nor a frame that encloses the boolean but no operand moves the result. An `of` names only ops in the boolean's own entry and scope ([O2](ops.md#decisions)) |
| H3 | 108 | Which use sites `sourceHash` `uses` and `dependencies.uses` list | every expanded `use`, shared or not, whose generated-identity address runs from this instance through non-shared uses only, keyed by its use site; none inside a shared child, whose own stamp lists those, and from 1.1 on those inside an `element`, its step first, `flight/bracket`; as the window in [casement-in-wall.ifcx](../docs/examples/casement-in-wall.ifcx) lists `handle:sash1` and `handle:sash2` |
| H4 | 109 | What the body key restricts to | names the representation's expressions hold in every branch, closed over derived values, envelopes for `Clearance`, checks left out |
| H5 | 110 | The layer-composed form when a later layer removes an attribute of a baked node, since the IFCX alpha's removal encoding is unsettled (Annex C item 12) | the removed attribute is absent from `<own>`; no vector holds one |
| H6 | 116 | A slot that a non-shared `use` reads through `slot`, which no expression names | the body key takes the slot value: its candidate pin and stored `values`, in the `sourceHash` `values` form, and, in the `slots` member, the evaluation digest of every candidate in the slot value, nested ones included, keyed by slot path (ruled 2026-12-07, maintainer). A slot a candidate reads and the slot value sets is keyed by its nested path (`frame.bracket`), not under the use site that expands the candidate; the use site prefix is for a definition a non-shared `use` pins by `ref` (`leaf:left/frame.bracket`) (ruled 2026-12-11). The reference emitter computes the key for a non-shared `use` through `slot`; it does not follow a `ref`, and it throws for a candidate's slot the slot value does not set (Annex C item 120) |
| H7 | 117 | A part whose `material` is the default URI | its baked child inherits no `material` node, and the writer reports it, as the export mapping does for a `{uri}` default |

H2 sets aside three alternatives. Operand chains measured from the boolean, with the kernel
applying the boolean's chain to the result, fail when `of` names an operand that the frames
enclosing the boolean do not also enclose, since no chain then runs from the boolean to it.
Applying the boolean's chain on top of full operand chains applies the shared enclosing frames
twice. The third, full operand chains with only the boolean's own `at` applied to the result,
conjugated by the boolean's enclosing chain, applies no frame twice; it is not taken, since no
example needs a boolean's `at` to move anything.
