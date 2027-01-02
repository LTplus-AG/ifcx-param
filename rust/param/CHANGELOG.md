# Changelog

## Unreleased

The first constructs of v1.1. A definition that uses one declares `"language": "ifcx-param/1.1"`; a 1.0 document
evaluates to the same bytes as before.

* The builtins `switch`, `len`, `at`, `sum` and `flatten`
  ([builtin catalogue](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/builtins.md)), with the error codes
  `switchMiss` and `listIndex`, and `limitListLength` at load. Cost counts each element that a `flatten` gives.
  A call to `flatten` in an expression the crate cannot type is `unsupported`, including in an anchor, an
  `ifc.type` attribute or a `ui` flag. New in the API: `ErrorCode::ListLengthLimit`,
  `EvalErrorCode::SwitchMiss` and `EvalErrorCode::ListIndex`.
* The ops `place` and `mirror`
  ([placed ops](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/ops.md#placed-ops),
  [mirror planes](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/transforms-identity.md#mirror-planes)), and a shared `use`
  in the body of a keyed `repeat`, which gives a generated child for each key.
  The new load limit [`limitDrawn`](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/limits.md#counting-placed-ops)
  allows 1,000,000 visits to ops and boolean operand names per definition across distinct placement targets.
  A record's `frames` can hold a plane,
  `{"mirror": {"x": ...}}`: a reader of records that takes every entry for a frame with an `origin` has to handle it.
* `datums` ([datums](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/datums.md)): named planes that ops are placed
  between. New in the API: `Flex::datums`, `datums` in the JSON of a flex and of `Document::describe`, both only for a definition
  that declares some.
* The op `element` ([child elements](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/ops.md#child-elements)): a child
  node with a class, geometry, properties and attributes of its own. It is in `Evaluation::children` and in `sharedChildren`, with
  `class` and `material` and no `sourceHash`, and the derived record of the instance lists its baked nodes, `flight/Body`. New
  in the API: `Evaluation::element` and `ElementChild`. `Evaluation::source_hash` and `Evaluation::document_digest` are empty for such a child.
* `context` and `interface.outputs` ([contexts](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/context.md)): a hosted
  product reads the thickness of its wall and the height of a plan cut, and a host gives values to what it hosts. The layer writer
  evaluates a host before what reads it, and refuses an input where an occurrence that reads its host is a child of two
  nodes. New in the API: `Document::context`, `Definition::context_from` with `Surroundings` and `HostNode`,
  `Definition::reads_host`, `Definition::reads_view_cut`, `Definition::evaluate_node_within`,
  `Definition::bake_profile_digest_at`, `Evaluation::outputs`, and `context` and `outputs` in the JSON of a
  description and of a flex.
  **Breaking:** `definition::Context` has the new members `bound` and `cut_height`, so a literal of it needs
  `..Context::default()`, and `Given` has the new variant `NodeWithin`, so a `match` on it needs an arm.
* The contract between a cut host and its openings
  ([cut hosts](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/cuts.md)): what the stamp of a host names, when it is cut pending, when a reader may show it as
  current, and what a recut cuts from what. New: the module `cut`, `conformance::Kind::Cuts` and the codes `baseUnknown` and `duplicateCut`.
  **Breaking:** `definition::Context::base` maps the name of each `BodyBase` child to its digest, where it was one digest. The `sourceHash` of a cut
  host, which is 1.1, changes with it.

* `interface.voids` ([voids](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/cuts.md#voids)): what a product takes away from its
  host, baked as the invisible child `Void`, or `Void.<id>` where a definition declares several, whatever the bake profile. Several solids of a
  void are one kernel `union`. A `cutOut` envelope beside a void is a load error.
* The cut of a host by its openings ([the cut](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/cuts.md#the-cut)). New in the API:
  `cut::cut_host`, `cut::cut_parts`, `cut::HostVoid`, `cut::CutHost`, `cut::CutError` and `Evaluation::derived_cut`, with the error codes `voidOvershoot` and
  `voidPlacement` and the limits `limitCutPairs`, `limitCutWork` and `limitCutBytes`. `limitCutWork` bounds the work given to the kernel: it is counted before the first call
  ([counting the work of a cut](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/limits.md#counting-the-work-of-a-cut)), and its number is provisional.
  **Breaking:** `FileLimits` has the field `cut_work`, 80,000,000 units over the hosts of a file, and is `#[non_exhaustive]`, so a later limit breaks nothing.
  Replace a literal by `let mut limits = FileLimits::default();` and set the fields that differ. `FileLimit` has the variant `CutWork`. `Definition::declares_voids` tells an opening. The layer writer cuts an occurrence by the voids of its children,
  those that are occurrences and those it generates, a host after the openings in it. What a cut reads and makes counts towards the vertices of the file. A
  host that is not cut although it has an opening is an issue. A host that is cut is pending while an opening in it has neither a
  result nor a `failed` marker, with an issue that names the opening; one with an opening that failed is cut by the others. One that is never cut, or in which no
  opening is left to cut it, keeps its result, also when a limit stops the file later. The message at what a limit of the file leaves pending names the limit and
  where it was passed.
* A stored `cuts` that is not in the order of the stamp, or has a pair of `child` and `void` twice, is `recordShape` at `/cuts` for `check_record`, and
  `cut::differences` gives the entry out of place as changed.
* Planar view curves in `FootPrint` and `Annotation`
  ([curves](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/ops.md#curves)): the ops `line`, `arc` and `polyline`,
  with the error codes `arcSweep` and `curvePoints`. Curves partition by view, `style` and `class` and bake as linear
  nonperiodic `usd::usdgeom::basiscurves` runs in `BakedChild::to_attributes` and `write_attributes`. The layer writer's
  bake profile accepts `FootPrint` and `Annotation` alongside `Body` and `Clearance`, and `limitPoints`, `limitRecordText`
  and `limitOutput` bound curve points, text and baked bytes.

## 0.6.1 (2027-01-01)

A patch release without a breaking change. Nothing has to be written anew, and the API is that of 0.6.0.

- Composing an occurrence takes less time and memory where many nodes inherit the same attributes: they share them.
  Results, errors and limits are the same.

## 0.6.0 (2026-12-23)

Rules that were provisional in 0.5.0 are decided, and several are stricter. Stored files need their derived records
written anew. The result of `flex` says what an editor shows, `typeNode` gives the whole type node, and the crate
checks more of a stored file.

New in the repository is a Python package over this crate, in `python/`. It is not on PyPI yet, so this release is the
crate and the npm package.

**Breaking:** marks a change that alters an API, refuses something 0.5.0 took or gives another result, and
says what to do. Every rule named here is decided; the items are those of
[Annex C](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/spec-sketch.md#annex-c-open-items). The
[registry](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/error-codes.md) lists every error code.

### Files written with 0.5.0

A definition loads as before, unless it breaks one of the rules in the table below. Values, slots and type nodes stay
as they are, under the same condition. The stored derived record of an object with a definition holds no
`bakeProfileDigest`, so it has the error `recordShape` until the object is evaluated again. A reader finds this with
`definition::check_record`, which the npm package does not have; `flex` and an evaluation do not look at a stored
record. The stored geometry is still there to show.

### What breaks for a file or a definition

| In 0.5.0 | In 0.6.0 | What to do |
|---|---|---|
| The derived record of an object with a definition was valid without `bakeProfileDigest` | `recordShape` | Evaluate every such object of the file and write its record anew. Inputs and definitions stay |
| Text that is not in Unicode NFC gave `rowNoMatch`, `lookupMiss`, `load` or nothing | `notNfc` | Write text in NFC, and evaluate the objects of a corrected file again |
| An object with the values of another row than its type node names was a warning | `rowMismatch` | Give the object the type of the row that `NodeError::row` names. For a type node, write it again from that row, or name that row on it |
| A `displayUnit` of another dimension than its value, or on a value that is no quantity, loaded | A load error | Correct the unit, or leave it out |
| A file that is not UTF-8 or starts with a byte order mark had no code of its own | `fileEncoding`, checked by the host | Save the file as UTF-8 without a byte order mark |
| `emit: false` hid a shared `use` | A load error, or `sharedHidden` where a slot value brings the `use` | Switch the `use` off with `when` |
| Two `*Type` edges at one node, an edge to a missing node and `inherits` past 8 levels were `unsupported` | `typeAmbiguous`, `inheritsMissing` and `limitInherits` | Correct the edges |
| `limitCost` did not count the inline tables of a placed `use` | It counts them and the inputs they compare | Place fewer copies of a definition with many tables |
| In `limitCost` a `circle` weighed 668 and a `circleHollow` 1290 | 669 and 1339 | Nothing, unless the definition was just within the limit |

A corrected definition or data package has another digest, so it is a new version. Publish it, pin it on the type nodes
and evaluate their objects again.

The sections below have the details.

### Stored files

- **Breaking:** a derived record has a new member `bakeProfileDigest`, the digest of the effective bake profile, and
  one without it is `recordShape` (`spec/hashes-records.md`, Bake profile digest; Annex C item 71). A file written
  with 0.5.0 or older holds none, so `check_record` gives the error for every object with a definition until it is
  evaluated again. `Evaluation::derived` writes the member. `Definition::bake_profile_digest` gives the one an
  instance has under a project's profile, so a reader finds an object baked under another profile without evaluating
  it. `hash::bake_profile_digest` and `hash::bake_profile_preimage` take the effective profile. A writer in JavaScript
  that makes its own records gets it as the `digest` in the result of
  `digest({ v: 'ifcx-param-profile/1', bakeProfile })`, with the effective profile too.
- **Breaking:** text that is not in Unicode NFC has the code `notNfc` (`spec/value-resolution.md`, Stored values;
  Annex C item 156). For a stored string value, or one in the `values` of a slot value, it is a validation error,
  where 0.5.0 gave `rowNoMatch`, `lookupMiss` or nothing. For a string or a member name of a canonical document or a
  data package it is a load error, where 0.5.0 gave `load`.
- **Breaking:** an object whose values are those of another row than the one its type node names is `rowMismatch`, and
  so is such a type node, with or without `mustMatchRow` (Annex C item 155). The new `NodeError::row` is the first row
  that has the values. `Evaluation::other_row`, the warning of 0.5.0, is left for an object that differs only by inputs
  its type node leaves open.
- **Breaking:** `CompositionError::Unsupported` is gone. Two `*Type` edges at one node, an edge to a node that is not
  there and `inherits` past 8 levels are the errors `typeAmbiguous`, `inheritsMissing` and `limitInherits`, in the new
  `CompositionError::Invalid`, which holds an `EdgeError` for each (Annex C item 188).
- `Evaluation::check_children` checks that the generated children in a file store the values their use sites give, and
  gives a `childValue` for each key that is not so. `Diagnostic` has a new member `node`, the path of the node an error
  is on. npm: `document.checkChildren(path, nodes, values, options)`. The Python package has no such function yet
  (`spec/value-resolution.md`, Generated children; Annex C item 187).
- `definition::check_record` checks the stored form of a derived record, `recordShape`, and gives a `RecordIssue` for
  the first member at fault, in name order. `PortIssue` is another name of that type now (`spec/hashes-records.md`,
  Record shape; Annex C item 190).
- `carrier::missing_materials` lists the stored materials whose `ref` names no node, each a `MissingMaterial`. A
  reader warns of them once all layers it opens are composed: it is no error, has no code, and changes no geometry and
  no `sourceHash` (`spec/value-resolution.md`, Material nodes; Annex C item 191). npm: `missingMaterials(nodes)`. The
  Python package has no such function yet.
- For a host that reads files, since the crate reads none: a file that is not UTF-8 or starts with a byte order mark is
  `fileEncoding` (`spec/limits.md`, Counting at intake; Annex C item 164).

### Definitions

- **Breaking:** `emit: false` on a shared `use`, or on an op that holds one, is a load error at the `emit` in a
  document of release 1.0, and `unsupported` in a later one (`spec/ops.md`, A shared use is not hidden; Annex C items
  126 and 131). One that only a slot value brings there is the new evaluation error `sharedHidden`. So `dependencies`
  in the records of a file name everything its evaluation read.
- **Breaking:** a `displayUnit` of another dimension than its value, or on a value that is no quantity, is a load
  error, on an input, a property and a `property` column. An `integer` takes none, not even `1`
  (`spec/types-numerics.md`, The unit a value is shown in; Annex C item 198).
- An object in place of a typed literal that is none, such as `{"enum": "E"}`, is reported at the member at fault of
  the literal whose member names it has, else at the object. It was always reported as if a quantity were meant, at
  `/q`. The document was invalid before too, so only the reported path is new (`spec/evaluation.md`, Literals that are
  objects; Annex C item 189).
- **Breaking:** a check that an evaluation error reaches gives the new `Failure::CheckError`, which holds the error,
  where it gave `Failure::Check` or `Failure::NestedCheck`. Its `Diagnostic` has the `code`, `path`, `at` and `source`
  of the error beside `check`; one of a check that is false has `check` alone. The check still fails, the marker still
  says `checkFailed`, and a flex case still expects no `error` (`spec/evaluation.md`, Diagnostics; Annex C item 185).
  In Rust, match `CheckError` too. In npm, tell a failed check by its `check`, not by a missing `code`.

### Editors and writers

- **Breaking:** npm: `typeNode` evaluates the type node. Its `attributes` have the properties that belong there and
  `ifcxparam::ifc`, so a writer no longer adds them itself. A row can now give `ok: false` where it gave a type node:
  for an error in one of these, or a value outside its range or off its step. `part: 'values'` is as before. In the
  crate this is the new `TypeNodes::evaluated`, and `TypeNodes::row` still leaves the evaluation out.
- The result of `flex` has `ui`, what `ui.enabled` and `ui.visible` of each input come to (`Flex::ui`). An editor no
  longer evaluates expressions to know which inputs to show. An error leaves the member out, a failed check changes
  nothing, and with rejected values, or when a watchdog stops this work or that of the derived values, there is no
  `ui`.
- The result of `flex` has `ifc`, the attributes of `ifc.occurrence`, and a generated child those of `ifc.type` too
  (`Evaluation::ifc`). `describe` lists the properties, each with the type of its value.

### Limits

- **Breaking:** `limitCost` counts, for each placed `use`, the inline tables of its definition that compare an input,
  and the inputs they compare. A document just within the limit may now fail to load. The watchdog on table scans no
  longer counts that work (`spec/limits.md`; Annex C item 153).
- **Breaking:** in `limitCost` a `circle` weighs 669 and a `circleHollow` 1339, as measured with 32 points a ring.
  0.5.0 had 668 and 1290, doubled from a measurement with 16. A definition just within the limit may now fail to load.
  `difference` and `union` still weigh 1, now measured (`spec/limits.md`, Op weights; Annex C item 22).
- `concat`: a text that is not ASCII counts 16 units per code point towards the watchdog on table scans, 1,000,000,000
  units an instance. Past it the instance is pending. One instance can join 62,500,000 such code points; no result
  changes (`spec/limits.md`, Watchdogs and per-file limits).
- Known limit, as in 0.5.0: the kernel-steps watchdog does not count the extra work of the exact signs that the ear
  clipping of an outline takes in integers. A host that opens files it does not trust needs a time limit of its own.
  The count comes before 1.0 (`spec/limits.md`, Watchdogs and per-file limits).
- Bake meshes a `polygon` with the ears that its evaluation found, and a field path is written out only where a failure
  or a pending instance names it. No mesh, digest or diagnostic changes.

### npm package

- **Breaking:** `representations` must be an array of strings. The string `'Body'` gave a result and is a `TypeError`
  now: pass `['Body']`.
- An argument that is no string where a function takes one, such as an object as the `digest` of `typeNode`, is a
  `TypeError`. It was an error inside the wasm module.
- `npx ifcx-param conformance` runs the vector files against this evaluator or against a runner of your own. For it the
  package has a second command, `ifcx-param`, and holds the vectors and a wasm of its own, so it is larger: about 3 MB
  packed and 14 MB unpacked, where 0.5.0 had 1.1 MB and 3.8 MB. The document API does not load that wasm.
- `param_check` and `param_preview` warn of a supplied mesh that is not closed. Such a mesh is allowed (Annex C item
  51).

### Conformance runner and layer writer

- `layer`: a new module behind the feature `layer`, off by default and unstable like `conformance`. It writes an IFCX
  layer: the documents, type nodes, occurrences, generated and baked children and derived records. It builds in a
  checkout of the repository only, since the package of the crate leaves out the stock schemas.
- `Kind::of_file` gives the kind of a vector file by its name, `embedded_documents` the documents in an example file,
  and `run_json` the outcomes of a file as JSON text, for the runners in the npm and the Python package.
- A `sourceHash` case with a `useSite` is evaluated from the values its use site gives, where a material left out is
  its default URI, and one with a `root` through that instance too. The digests that the crate gives are as before;
  two in the example `casement-in-wall.ifcx` and one vector were wrong.
- A material or slot input of a vector is held to the patterns of its URI, pin, digest and the ids of its `values`. A
  `Records` file may hold `meshes`, which its examples place. A part of an intake case may be bytes, `{"hex"}`, and a
  case may expect `fileEncoding`. `hashes.json` has the new list `bakeProfileDigest`.
- `hashes.json` is at 261 cases, `intake.json` at 128, `load.json` at 138, `limits.json` at 125, `resolution.json` at
  501, `records.json` at 21, `file-limits.json` at 112 and `lowering.json` at 257.

## 0.5.0 (2026-12-22)

The crate now makes the mesh of every solid itself and calls a kernel for booleans only. It reads data
packages, writes a type node from a table row and checks stored type nodes against their row. Several
limits are new.

**Breaking:** marks a change that alters an API, refuses something 0.4.0 took or gives another result, and
says what to do. "Provisional" marks a rule that the maintainer had not decided at this release, with its item in
[Annex C](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/spec-sketch.md#annex-c-open-items), which has the
state of each: most were decided on 2026-12-22. The
[registry](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/error-codes.md) lists every error code.

### Kernel and baked meshes

- **Breaking:** a `Kernel` implements `difference(first, others)` and `union(operands)`, both without a default
  body, and no longer `extrude` or `revolve`. `kernel::Outline`, `kernel::spec_mesh` and
  `kernel::spec_revolve` are gone: bake makes the meshes of `block`, `extrude` and `revolve` by the rules of
  `spec/ops.md` (ADR 0005). A solid calls no kernel, so a host that cancelled a bake there can now stop an
  evaluation only, through `Resolve::exhausted`.
- **Breaking:** every ring of a `circle` and a `circleHollow` has 32 points in place of 16, as many as a full
  `revolve` has segments, so round parts of one radius fit (provisional, Annex C item 14). The mesh and
  `outputDigest` of such a solid change, and its records and `sourceHash` do not. A stored file stays valid;
  bake again where you compare digests. An instance holds 15,151 extruded circles within `limitOutput`, where
  0.4.0 took 29,411.
- **Breaking:** a point on the axis of a `revolve`, u = 0 exactly, is one point of the mesh and no longer one in
  every ring, and no triangle has it twice (provisional, Annex C item 179). The mesh, its `outputDigest`
  and the vertices that `limitOutput` counts change for a `revolve` that touches its axis, such as a dome, a
  cone or a solid cylinder. A stored file stays valid; bake again where you compare digests.
- **Breaking:** a `revolve` whose outline lies on its axis as a whole is the evaluation error `revolveProfile`. Only
  the profile's own `at` can bring that about. Move the outline off the axis.
- **Breaking:** a `BakedChild` holds its mesh packed, as `mesh`, and says in `envelope` whether it is one. Its
  field `attributes` is gone. `to_attributes()` gives the same JSON values and `write_attributes(out)` their
  RFC 8785 text, which takes less memory. The digests are the same.
- **Breaking:** `BakeError::Rejected` is a rejected boolean. `BakeError::marker` writes the code `kernelBoolean`
  for it, where it gave `None`.
- A `difference` and a `union` load, evaluate to a record and bake through the `Kernel`, one call for each. A
  `group`, `switch`, `repeat` or non-shared `use` may be an operand, and `emit: false` keeps an op out of
  the record set. A boolean with one operand left needs no call. A shared `use` as an operand does not load; one
  that a slot value brings is `sharedOperand`. A supplied mesh in a `union` is appended to the result. In a
  `difference` it does not load, and one that a slot value brings is `meshDifference`. A mesh that the kernel
  returns with an index past its points or a point that is not finite is `kernelBoolean`. Provisional,
  Annex C items 124 to 134.
- `limitOutput` and `Evaluation::exceeds_output_vertices` count the operands of booleans, and `limitOutput`
  what the kernel returns (provisional, Annex C item 133).
- A `cutOut` envelope loads and bakes as `Clearance.<id>`.
- A valid `polygon` no longer fails because a point lies within rounding of the line that closes an ear
  (provisional, Annex C item 180). A polygon that baked before keeps its triangles.
- A frame's `axis` and `refDirection` may be 2^-44 rad from a right angle, where 0.4.0 asked for exactly 0
  (provisional, Annex C item 35). No frame that evaluated before fails. A profile's own `at` within that
  bound whose `refDirection` leaves the profile plane is `profileFrame` and no longer `frameAxis`.
- A `revolve` evaluates its `angle` before its `at`, so where both fail the error is that of the `angle`.

### Rust API

- **Breaking:** `Evaluation::records()` builds the JSON at each call and returns a `Value`, no longer a reference.
  `Evaluation::shared_children()` gives the frames of a child as `Frames`, no longer a `Vec<Value>`. Bind the
  records once and borrow from them; read frames with `len()` and `iter()`. `Evaluation::frame_count` counts
  them.
- **Breaking:** `FileLimits` has the field `value_bytes`. Add it to a struct literal, or better end the
  literal with `..FileLimits::default()`, since a later release may add another. `FileLimit` has the variant
  `ValueBytes`.
- **Breaking:** `BakeError::ChildName` is gone, since no definition that loads can raise it. Remove its arm.
- **Breaking:** `EvalErrorCode` has the variant `LimitValueBytes` before `Unsupported`, so an `as` cast of
  `Unsupported` gives another number.
- The first `true` of `Resolve::exhausted` holds until the load or evaluation ends. It is asked at more places
  than before.
- A load, an evaluation and a digest hold less memory, and read each pinned document and slot value once.
  Their results are the same.

### Limits

An instance or a definition past a limit fails with the code of that limit. All numbers here are
provisional and in `spec/limits.md`.

- **Breaking:** `limitCost` counts each op with a weight, from 1 for a `group` to 1290 for a
  `circleHollow` profile, where each counted 1. A `use` also counts the inputs, data packages and slot
  values it reads. Each operand of a boolean counts 1, and an iteration of a `repeat`, a representation entry
  and a port count at least 1 each. The limit stays 10,000,000 units, so a definition near it may no longer
  load. The limit counts the `max` of a `repeat` and not the iterations used: give a `repeat` no higher `max`
  than it needs (Annex C items 22, 114 and 142).
- **Breaking:** these limits are new. Split an object that passes one.

  | Code | Allows for each instance | Annex C |
  |---|---|---|
  | `limitFrames` | 64 frames around one record or placed shared child, 250,000 in all | 158 |
  | `limitRecordText` | 32 MiB for the `path`, `material` and `part` of its records | 159 |
  | `limitValueBytes` | 16 MiB for the values of its shared children and its use sites | 144, 160 |
  | `limitSlotBytes` | 16 MiB for the slots by path in its body keys | 141 |
  | `limitNodeOps` | 1,000,000 ops, inputs and values that its slot values lead to | 141 |
  | `limitBooleanDepth` | booleans nested 256 deep | 127 |

- **Breaking:** `limitUseCount` also allows an instance at most 4,096 different pairs of a definition and
  the slot values passed to it (Annex C item 141).
- **Breaking:** `limitString` also holds for the node path or URI of a material that an op or a binding
  reads: 4,096 code points (Annex C item 145).
- **Breaking:** a file may hold 1,677,721,600 bytes of what `limitValueBytes` counts, over all its instances
  and flex cases. Evaluation stops there, as at the other limits per file (Annex C item 144).
- A failed charge names no slot key where finding it would take too much work. `Failure::Charge` then has no
  `key` (Annex C item 141).
- A data package nested deeper than 600 is `limitJsonDepth`, not `load`.

### Definitions

- **Breaking:** a port's `domain`, `flow` and `system` take closed sets (provisional, Annex C item 42).
  `WIRELESS`, `USERDEFINED`, `NOTDEFINED`, a lower-case name and an empty string are the load error `load`.
  Use a listed name, or leave `system` out.
- **Breaking:** a port `size` or `height` of zero or below is `portSize`: a load error for a literal, an evaluation
  error for a computed value (provisional, Annex C item 143). Correct it, or hide the port with `when`.
- **Breaking:** a flex case expects a quantity as `{q, u}` only (Annex C item 55). Write `{"q": "0.35", "u": "1"}`
  for a dimensionless value and `{"q": "2", "u": "m"}` for a length. An expected property that is no literal
  of a scalar type is a load error, and a quantity expected as a bare integer fails the case.
- **Breaking:** a key of `properties` that is an `ifcxparam::` or `usd::` key, a `bsi::` key other than
  `bsi::ifc::prop::<name>`, or `bsi::ifc::prop::TypeName`, or that starts with `=`, is a load error
  (provisional, Annex C item 170). Take a key of your own domain, such as `org.example::prop::Weight`.
- **Breaking:** a `targetView` that gives a baked child a name with a `/`, or a name that a part of another entry
  could take, is a load error (provisional, Annex C item 151). Choose another `targetView`.
- **Breaking:** three members that were `LoadError::Unsupported` are now the load error `load`: an `emit` on a
  profile, a `keyKind` other than `ordinal`, and, in a document of 1.0 or 1.1, a frame written as one expression
  (provisional, Annex C items 42, 148 and 149). No definition that loaded is affected.
- A `material` that is no bare reference to a material input is always the load error `load` (provisional,
  Annex C item 147).
- New value types for inputs, derived values and table columns: `dimensionless`, `pressure`, `time`,
  `volumetricFlow`, `voltage` and `current` (`spec/types-numerics.md`; `current` provisional, Annex C item 167).
  A dimensionless literal has the unit `1`, and a volumetric flow takes `m3/s`, `m3/h` or `l/s`. A reader without
  one of these types refuses a definition that uses it.
- A `CABLE` port may state `voltageType`: `AC`, `DC` or `ACDC`. A computed value outside the set is
  `portVoltageType` (provisional, Annex C item 70).
- An optional member of a port, and a property, may be `{expr, when}`, and is left out where `when` is
  false. A `size` that the port needs takes no `when` (provisional, Annex C item 165).
- An input may have a `part`, one of `min`, `max`, `x`, `y` and `z`, for inputs that share a `uri`
  (provisional, Annex C item 166).
- An input and a property may name the standard IFC property they are, as `ifcProperty`: `{set, name}` with a
  `set` that begins with `Pset_` (provisional, Annex C item 177). It is in the document digest and not in the
  evaluation digest.
- A `use` may bind a nested enum input to an expression of an enum of the parent whose member ids are all
  members of the nested enum. A slot candidate that lacks one is `slotRequires` (provisional, Annex C item 150).
- A member id outside the grammar in a slot candidate's enum is reported when an instance loads the
  candidate, no longer as `enumMember` in the definition that holds the slot's `default`.
- `IfcTendon` `FrictionCoefficient` and `PreStress` are settable. A `FrictionCoefficient` outside 0..1 is
  `ifcBound`.

### Stored files

- **Breaking:** a derived record with `ports` needs a `portsDigest`, the digest of the ports as stored
  (provisional, Annex C item 146). 0.4.0 did not write it, so evaluate such objects again and write their
  records anew.
- **Breaking:** the schema descriptor of `ifcxparam::derived` has two new optional members, `portsDigest` and
  `bakeProfileDigest`. Write that of the new `core-1.ifcx`: `check_schemas` reports the one that 0.4.0 wrote as
  `schemaDiffers`, also in a file without ports.
- `check_ports` checks the ports of a derived record and their digest without the definition, for a reader without
  an evaluator. It gives a `PortIssue` with `portShape` or `portDigest`. `hash::ports_digest` and
  `hash::ports_preimage` give the digest.
- `check_schemas` compares the `ifcxparam::` schema descriptors of a file with every published version
  (provisional, Annex C item 135). One that equals none is `schemaDiffers`. An added `quantityKind` for
  `volumetricFlow` or `voltage` is a warning.
- Text is compared and hashed as it is stored. A writer must store strings, keys and pins in NFC (provisional,
  Annex C item 156).
- For a host that reads IFCX files, since the crate reads none: `limitFileBytes` is now 500,000,000 bytes, where it
  was 536,870,912, and two members of one object with one name are `duplicateMember` (provisional, Annex C
  items 16 and 161).

### npm package

- **Breaking:** `param_flex` and `param_preview` read a `row` as the crate does.
  - `values` that make the row's values those of no row are `rowNoMatch`, also without `mustMatchRow`.
  - A definition with a catalog table takes its rows from packages only, whose id is the `catalog` id or
    starts with that and a `/`. A package that does not load gives its load errors.
  - An inline table without `input` columns holds rows too, so a row id that two tables share is
    `rowAmbiguous`. `candidates` lists packages only.
- **Breaking:** the tools of `createTools` call two new methods of the documents that the evaluator loads:
  `typeNode` in `param_flex` and `param_preview` with a `row`, and `checkPackage` in `param_check` and
  `param_edit` with a data package. A host that passes its own build of the evaluator must build it from
  0.5.0. A later release may call more, so take the tools and the evaluator from one release.
- **Breaking:** `ifcx-param-mcp` stops a tool call after 30 s with a tool error and answers the next one.
  `--time-limit <seconds>` changes that. Flex cases stop after two thirds of the limit, at most 120 s.
- `document.typeNode` gives the type node of a row, and `document.checkPackage` checks a data package before
  anything pins it.
- `param_check` takes a data package too, and checks it for the definition its `for` names, which must be in
  the bundle.
- `param_check` warns of an origin that does not fit the `frameConvention`, and of two properties, or a
  property and an input, that have one name in an IFC export.
- `param_cases` warns of a quantity expected as a bare number, and `param_flex` and `param_preview` of a
  string inside a slot value that is not in NFC.
- `createTools` takes `casesMs`, the time that the flex cases of one call have. The default stays 120 s.
- An exception in the evaluator no longer ends the MCP server.

### Conformance runner

The feature `conformance` is unstable and off by default.

- **Breaking:** the deprecated `mesh_rules` is removed.
- New kinds `Intake` and `IntakeMedium` for `intake.json`. A `Load` or `Limits` case may hold a data package, a
  `Limits` case a `part`, a `Resolution` or `FileLimits` file `packages`, a `Resolution` case a row to
  expand, a mesh case an `envelope`, and a failed instance of `file-limits.json` the `slot` its charge names.

### Tables, data packages and type nodes

- Data packages load. `Package::load` loads one by itself, `Package::check` checks it as a catalog package of
  a definition, and `Definition::catalog` does both for the package a type node pins. They give a
  `Catalog`, which finds the rows of a set of values. A package outside the family that the definition's
  catalog table names is `catalogFamily` (provisional, Annex C item 136).
- Value resolution finds the row of a type node in the package it pins, which was `Failure::Unsupported`.
  `NodeFailure::Catalog` holds the load errors of such a package. `Definition::evaluate_node_in` takes
  a `Catalogs`, which keeps the packages read, as a `FileRun` does.
- `Document::type_nodes` gives the rows of the inline tables or of a catalog package, each as the type node a
  writer writes from it. A definition without a `manufacturer` or `uri` gives `catalogField`
  (provisional, Annex C item 171), and `TypeNodes::values` still the values of its rows.
- `Document::check_package` checks a data package for a loaded definition before anything pins it, in any JSON
  layout.
- An inline table may mix every column role, and an `input` column may be that of a material or a slot. Both were
  `LoadError::Unsupported`. A type node's row is looked for in every inline table.
- `Evaluation::other_row` is the warning on an occurrence whose values are another row than its type
  node names (provisional, Annex C item 155).
- `hash::evaluation_projection` reduces the pin of a slot value in a table cell to its id.
- **Breaking:** a table with `input` columns rejects values that match none of its rows, on a type node and on an
  occurrence, with or without `mustMatchRow`: `rowNoMatch` (Annex C item 83; provisional, items 153 and 157).
  In an inline table of a nested definition it is an evaluation error. A type node that leaves an
  instance-scoped input of the table open is not checked, but its occurrences are. `NodeError::path` names the
  table and `NodeError::inherited` the node that supplies a compared value. Store values of one row, or add
  the row.
- **Breaking:** a type node that pins no package under a definition with a catalog table is `catalogMissing`, and so
  is an occurrence of one without a type node (provisional, Annex C item 154). Pin the package.
- **Breaking:** an `ifcxparam::catalog` with only one of `package` and `digest`, or with one that is no pin or no
  document digest, is `valueType`. Write both or neither.
- **Breaking:** a stored type node that names a row is compared with it. A member of `ifcxparam::catalog`, the
  `bsi::ifc::prop::TypeName` or the property of a `property` column that is missing, extra or different is
  `catalogField`, and an accessory that the row does not offer is `accessoryNotOffered` (provisional, Annex C
  items 173, 175 and 176). Write type nodes with `Document::type_nodes`.
- **Breaking:** an occurrence with a type node has no `ifcxparam::row` or `ifcxparam::catalog` of its own, and
  no other `TypeName`: that is `typeOverride`, or `inheritsConflict` through another `inherits` edge
  (provisional, Annex C item 176). Leave them to the type node.
- **Breaking:** an entry of a package's `accessories` is `{input, label?}`. Its article number, GTIN and text are
  columns, so they may differ in each row (provisional, Annex C items 172 and 173). Move each to a column of
  the role `article`, `gtin` or `text` with `"accessory": "<id>"`, fill it in every row that offers the
  accessory, publish the package as a new version and pin that.
- **Breaking:** a `property` column writes no key that `properties` refuses (Definitions, above) and none that the
  definition declares (provisional, Annex C item 170). Give the column another key.
- **Breaking:** more is checked where a table or a package loads, and is a load error:
  - a second catalog table, a second column of one metadata role or of one property;
  - a row id outside the id grammar, a cell of no column, an `article` cell that is no string;
  - an `input` cell that fails its input's range, step, `allowed` or `steps`;
  - an accessory without an `article` column, and a row that selects one and gives it no article number;
  - a string or member name of a lookup package that is not in NFC;
  - a package of a later release than its definition.
- **Breaking:** an empty cell in an `input` column, `null` or left out, is a load error where the input has a default
  (provisional, Annex C item 168). Write the value in the cell, also where it is the default, and pin
  the package anew, or the definition if the table is inline. The message names the row, the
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
