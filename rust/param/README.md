# ifcx-param

Reference evaluator for ifcx-param parametric object definitions. It exposes:

- `expr`: expression text and JSON values to the canonical AST and back, as
  `spec/grammar-and-lowering.md` defines. `lower` takes one expression value and a `Scope` (the
  names declared at that position) and returns a `Node`; `Node::to_json` and `Node::from_json`
  convert to and from the wire form; `to_text` prints a node as text that lowers to the same
  node. `typecheck` types a node against a `TypeEnv` (the types of the names in scope) and
  returns a `Typed` tree, every node with its type. `evaluate` gives a typed node's value (`Val`)
  against `Values`, the values of the names in scope, or an `EvalError` with a registry code of
  kind evaluation, or `unsupported` (no kind) for a construct the crate does not evaluate yet;
  `sin`, `cos`, `tan` and `atan2` come from `math`. `evaluate_metered` also charges each
  `lookup` to a `LookupMeter`, the per-instance `limitLookup`. Units, compound units included,
  follow `spec/types-numerics.md`. Errors carry a stable code, mapped to the
  spec's error-code registry by `ErrorCode::registry_code` except the printer's `NoTextForm`,
  and for text, or a node lowered from text, a span in UTF-16 code units (`Error::span`,
  `EvalError::span`).
- `jcs`, the RFC 8785 canonicaliser that every ifcx-param hash is taken over. `parse_document`
  applies the spec's JSON nesting limit of 600, and `JcsError::registry_code` gives
  `limitJsonDepth` for nesting and `load` otherwise.
- `hash`, the digests of `spec/hashes-records.md`: `digest` (SHA-256 of bytes, `sha256-` and
  64 hex digits), `value_digest` (of a value's RFC 8785 bytes, so a parsed canonical document's
  document digest), `evaluation_projection` and `package_evaluation_projection` (the
  definition and package with metadata removed and pins reduced to ids), `output_digest` (a
  baked node's own attributes and `inherits`, its marker left out; `output_preimage` gives the
  preimage), and the UUIDv5 paths
  `identity_uuid` and `baked_node_path`. SHA-256 and SHA-1 (for UUIDv5 only) are implemented
  here, in integer arithmetic.
- `identity`, the generated identity of `spec/transforms-identity.md`: `GeneratedChild::new`
  gives the use site, child name, UUIDv5 path and IFC GlobalId of the child at an address of
  `Step`s under a parent path, and `global_id` the GlobalId of a path.
  `Evaluation::generated_children` gives those of an instance's shared children by use site; a
  child's own children take its path.
- `carrier`, an occurrence's composition (`spec/value-resolution.md`): `Composition::new` composes an
  occurrence with its type node and `Composition::pin` reads the definition it names. An edge to a node
  that is not there, two `*Type` edges and edges more than eight deep are `CompositionError::Invalid`.
  `missing_materials` gives the stored materials whose node is in no layer, of which a reader warns.
- `definition`, the slice evaluator: `Definition::load` checks a canonical definition document
  against the definition schema and the settable-attribute allowlist, then types it in the
  slice subset (scalar, material and slot inputs, enums, derived values, checks, Body and Clearance
  entries of `block`, `extrude`, `revolve` and `mesh` ops, `polygon` profiles among them, each profile with a
  frame of its own in its plane if it has an `at`, composed through `group`, `switch` and
  `repeat`, `difference` and `union` of these solids, envelopes, ports, anchors). `Definition::load_with` takes a `Resolve` for pinned definitions and lookup
  packages. Inline tables, whose columns may mix every role, and pinned lookup packages share a
  per-instance lookup budget. `Package::load` loads a data package by itself, `Package::check`
  checks it as a catalog package of a definition version, and `Definition::catalog` does both for
  the package a type node pins. The `Catalog` they give finds the rows that match a set of input
  values without a scan. The evaluation of an occurrence reads the package its type node pins for the
  type node's row, and one that does not load is `NodeFailure::Catalog`. `Definition::evaluate_node_in`
  takes a `Catalogs`, which keeps each package read for a definition version, as a `FileRun` does;
  `Definition::evaluate_node_with` reads the package on each call. Input values that are no row of a
  table with `input` columns are `rowNoMatch`, those of another row than the type node names `rowMismatch`, and
  `Evaluation::other_row` warns when only inputs the type node leaves open make the difference. `Document::type_nodes` gives the rows of the inline tables or of a
  catalog package, each as the type node a writer writes from it (`TypeNode`): one row in time that does
  not depend on the size of its table, or all of them in order. What a stored type node holds of its row,
  its name, properties, catalog fields and accessories, is compared with the row (`catalogField`). Only reads
  taken during evaluation appear in the dependency record. A non-shared `use` merges entries
  of the enclosing key. `Evaluation::shared_children()` returns each shared use site's
  placement frames and separate evaluation, including its outputs and nested children, and
  `Evaluation::shared_transform(site)` the `usd::xformop` value that places it.
  `Evaluation::check_children` checks that the generated children in a file store the values their use
  sites give (`childValue`), and `check_record` the stored form of a derived record (`recordShape`).
  `Evaluation::bake` meshes the parent first, then shared children in use-site order.
  `Bake::shared_children()` returns their separate bakes. All uses share the top-level
  resource limits. A derived value charges lookup and list work once, on first read.
  `FileRun` adds the per-file limits of `spec/limits.md`: `FileRun::evaluate` takes the top-level
  instances of a file, evaluates and bakes them in node path order and gives each result as it is
  reached, and `FileRun::flex` charges a flex case to the same budget. Once a limit of `FileLimits`
  is exceeded, the instance being evaluated and the rest give `InstanceFailure::Stopped`, and
  `FileRun::stopped` names the limit and the instance. The per-file wall time is the host's: it
  drops the iterator between instances, and stops an evaluation through `Resolve::exhausted`.
  `limitOutput` bounds a bake, which has no such stop, and the kernel's own budget each of its
  calls.
  `check_schemas` compares the `ifcxparam::` schema descriptors of a file with every published version
  (`spec/wire-schemas.md`, Schema versions) and gives each key with a `SchemaIssue`: `Differs`, the
  validation error `schemaDiffers`, or `AddedKind`, a warning without a code.
  A private watchdog counts actual lookup scans across the evaluation, including scans
  for unread derived values and diagnostics. It allows 1,000,000,000 lookup units and
  returns `Pending` before a scan would exceed that total. Each top-level evaluation starts
  fresh. The 10,000,000-unit `limitLookup` still applies on first read.
  Use `Definition::evaluate_with` for stored slots or `Definition::evaluate_node_with`
  for a composed occurrence with slots. The resolver supplies each slot candidate.
  `NodeError::pointer` locates a failing member within a slot value. The same `Resolve`
  gives the supplied meshes, `Meshes`: the pin list of mesh digests and the bytes of each, which
  a `mesh` op places (`notPinned` at load, `meshDigest` and `meshUnresolved` at step 6). A construct of a
  later release than the document's `language` is a load error, and anything else is
  `LoadError::Unsupported`, which makes no claim about the member it names;
  `LoadError::registry_code` maps both to the registry. A failed load
  gives `LoadErrors`: the first 1,000 load errors sorted by field path, and `total()`. A name of
  more than 256 characters is `limitName`. In 1.1, [`limitDrawn`](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/limits.md#counting-placed-ops)
  allows 1,000,000 visits to ops and boolean operand names per definition. The loader counts each
  distinct target of `place` or `mirror` once across all entries, even in a repeat with zero iterations.
  `Resolve::exhausted` is the host's watchdog, for
  memory or time: once true, a load is `LoadError::Pending` and an evaluation `Failure::Pending`.
  `Definition::evaluate` resolves stored values, runs the checks and gives an `Evaluation`: the
  procedural records, the material partition and the `sourceHash` preimage and digest, or a
  `Failure` (`Failure::Unsupported` for a construct it does not evaluate yet, not a document
  failure; `Failure::Pending` when the kernel-steps watchdog trips).
  `hash::inputs_hash` gives the `inputsHash` of a composed node. Derived values, their cycle check
  and the record walk are iterative. `Evaluation::bake` meshes the records by the rules of
  `spec/ops.md` (Solids) into the baked children (`usd::usdgeom::mesh`, the marker, the material
  edge, each child's outputDigest and node path), places the points through the record frames and
  rounds them. A `BakedChild` keeps its mesh packed: `write_attributes` streams its attributes as
  RFC 8785 text, and `to_attributes` builds them as `jcs::Value`s, which take several times the
  memory. A supplied mesh is placed and rounded the same way. A `difference` or `union` loads and
  evaluates to its record, which holds the records of its operands; baking it
  calls the host's `kernel::Kernel` once for each boolean, with the operands placed and unrounded, and
  checks and rounds what it returns. A boolean with one operand left, such as a `difference` whose only
  cutter is switched off, is that operand and needs no kernel. A rejection is `BakeError::Rejected` (`kernelBoolean`) and a spent
  work budget `BakeError::Pending`. A supplied mesh in a `union` never reaches the kernel, and one that a
  slot value brings into a `difference` is `meshDifference`. An operand that is a
  `group`, `switch`, `repeat` or non-shared `use` enters as the `union` of its records, or as the
  one record it has. Booleans nest at most 256 deep (`limitBooleanDepth`). A shared `use` in an
  operand is a load error, and `sharedOperand` in evaluation when only a slot value brings it; so is one
  that `emit: false` hides, or `sharedHidden`. These rules are
  Annex C items 124 to 134. `Evaluation::derived` writes the derived record, with the evaluated ports.
- `document`, the document API of ADR 0020 (D1, D16), which this repository's JavaScript
  bindings and `@ifc-lite/wasm` both expose. `Document::load` takes a definition document as JSON
  text in source form (`=` expression text, lowered by position) or canonical form, and fails
  with every `Diagnostic`, each holding the spec's diagnostic members and, for an error inside
  expression text, a `SourceSpan`: the JSON Pointer of the string and offsets in UTF-16 code
  units. `Document::describe` lists the inputs with their types, defaults, ranges and steps, the
  derived values and the checks. `Document::flex` evaluates with typed-literal values over the
  defaults and gives the records and `sourceHash`, each derived value, every check's outcome
  and the diagnostics. Everything a caller reads is JSON (`jcs::Value`), so a binding passes it
  through as text. No kernel: flex gives records, not meshes.
- `kernel`, the seam to a boolean kernel (proposed): the `Kernel` trait with `difference` and
  `union` on meshes in the object's frame, `Mesh` and `KernelFailure`. `spec/ops.md` fixes the
  `block`, `extrude` and `revolve` meshes, points and triangles in order, so the crate makes them
  itself.
- `math`, the reference math library of ADR 0004 (`sin`, `cos`, `tan`, `atan2`).
- `conformance`, with the `conformance` feature (off by default): the runner for the vector files
  of `spec/vectors` (below). It is unstable, outside the API snapshot, and may change in any
  release.
- `layer`, with the `layer` feature (off by default): writes an IFCX layer from definitions, type
  nodes and occurrences, with the baked children, records and digests. The
  [Python wheel](https://github.com/LTplus-AG/ifcx-param/tree/main/python) uses it. It is
  as unstable as `conformance`. It builds in a checkout of the repository only: it needs the stock schemas
  that buildingSMART publishes on ifcx.dev, and the published crate leaves them out because they
  [state no licence](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/README.md#licence).
- `VERSION`.

`tests/expr.rs` checks error codes and offsets the vectors do not pin, and round-trips every
expression in `docs/examples` through the printer. `tests/eval.rs` checks which evaluation error
wins when several could, and what a mismatch between `Values` and the types gives;
`tests/definition.rs` checks the slice's load bounds and evaluation errors and pins record,
partition and `sourceHash` digests the reference emitter computed, on every CI target;
`tests/bake.rs` bakes the example carriers' handles, basins and elbow: the handles, evaluated through
their use site, have the stored mesh, outputDigest and derived record; every product of
`catalog-products.ifcx` gives its stored nodes, paths, digests and `sourceHash`; the derived record of
a basin matches; it also checks limitOutput, rounding, ports and the bake order;
`tests/memory.rs` bakes and writes two instances near the byte limit, and takes a document's digest,
under a cap on the memory they allocate;
`tests/memory_keys.rs` loads tables of many rows and many repeated `keys` under one;
`tests/revolve.rs` checks a revolve's record, its errors in O7's order, that every profile kind
revolves closed and outward, in a frame of its own too, and pins the elbow's outputDigest under
the pinned trig on every CI target;
`tests/boolean.rs` checks the records of a `difference` or `union` whose operands expand other ops
or stand under a use site, booleans nested to the limit, what `limitRecords` counts, and their
bake with a test kernel that is exact for boxes: the calls and their operands, empty operands and
results, a kernel that fails or returns a bad mesh, supplied meshes and what counts against the limits;
`tests/live_records.rs` reads the process's peak memory, on Linux only, to check that booleans hold
no copy of an operand that `limitRecords` does not count;
`tests/record_text.rs` checks that `limitRecordText` counts what the record form holds as text;
`tests/memory_frames.rs` checks that records and shared children in 60 frames take hardly more memory than
in none;
`tests/conformance.rs` pins the registry code of every evaluation error case of the vectors.

## Conformance runner

`conformance::run(kind, source)` reads one vector file of a `Kind` and gives every case an
outcome: pass, fail, or not yet decidable with what it waits for. `tests/conformance.rs` registers
each file of `spec/vectors` with its kind and runs them all; it fails on any failed case, on a
file that does not have its kind's shape, and on a file it does not register. Per-file counts:

```
cargo test -p ifcx-param --test conformance -- --nocapture
```

The [Python wheel](https://github.com/LTplus-AG/ifcx-param/tree/main/python#conformance-suite) and the
[npm package](https://github.com/LTplus-AG/ifcx-param/tree/main/npm#conformance-suite) hold the
files and a runner that also takes another implementation. They leave out the example files that embed the definitions
of some hash and record cases, so those cases do not run there.

Adding a file in a known format means its name in `Kind::of_file` and one line in `VECTORS` in
`tests/conformance.rs`: its name, its kind, the fewest cases it holds (so a truncated file fails)
and the fewest that must pass (so a decided case cannot quietly fall back to not yet decidable). A
new format needs a new `Kind`.

| Kind | Files | Format | Decided today |
|---|---|---|---|
| `Lowering` | `lowering.json` | `spec/grammar-and-lowering.md`, Test vectors | every case: the AST, then a print and relower round trip; or a load error |
| `Expressions` | `numerics.json`, `builtins.json` | `spec/types-numerics.md` and `spec/builtins.md`, Vectors | every case: the result type and value, a load error, or an evaluation error with a registry code |
| `Resolution` | `resolution.json` | `spec/evaluation.md`, Vectors | every flex case whose definition is in the slice subset, every node case whose composition and value resolution the crate also supports, and every row case: status, values, `uses`, checks, the attributes of a type node, the diagnostic, and a node or row case's diagnostics as a set |
| `Identity` | `identity.json` | `spec/transforms-identity.md`, Generated identity | every case: use site, child name, path preimage, path and GlobalId from the parent path and steps; the key an error names; the GlobalId of a path |
| `Transforms` | `transforms.json` | `spec/transforms-identity.md`, Frames | every case: axes, placed points and stored placements bit for bit, a frame's error code and path |
| `Meshes` | `meshes.json` | `spec/ops.md`, Meshes | every case: rounding, segment counts, each op baked as a definition and its points and triangles compared bit for bit, an error's code and path |
| `Hashes` | `hashes.json` | `spec/hashes-records.md`, Vectors | canonical bytes, the `canonical` flag and every digest; the evaluation and package projections, embedded node names and paths, and outputDigest preimages, names, paths and markers; `inputsHash`, and `sourceHash` and `bodyKey` for a definition in the slice subset, each `use` resolved by its digest, from the documents given to `run_with` and the file's canonical documents. |
| `Cuts` | `cuts.json` | `spec/cuts.md` | every case: the differences between a stamp and the openings, a recut or its refusal, the `sourceHash` of a plain host, and after each step of a host written by several parties whether it is cut pending and current |
| `Records` | `records.json` | `spec/hashes-records.md`, Vectors | the `trig` values; a worked example's records and partition, for a definition in the slice subset |
| `Load` | `load.json` | `spec/evaluation.md`, Load vectors | every case whose document holds nothing outside the slice subset: the exact list of load errors, codes and paths, in order; a data package by itself, then against the case's `definition` |
| `Limits` | `limits.json` | `spec/limits.md`, Vectors | every expression case expected to pass, and the `limitString` and `limitLookup` cases expected to raise an evaluation error, evaluated in its `scope` with each `lookup` charged to one meter of the file's `limitLookup`; `limitAstDepth` and `limitPow` load cases; the raw `limitJsonDepth` case past the limit; document cases, a data package loaded by itself, a source document's nesting counted in canonical form too, each `bundle` resolving the pins of its uses. Other error cases wait once they lower and type |
| `FileLimits` | `file-limits.json` | `spec/limits.md`, File vectors | every case: each instance's status, code and vertices in evaluation order, and the limit and instance that stopped the file |
| `Intake`, `IntakeMedium` | `intake.json` | `spec/limits.md`, Intake vectors | the small files: the recipe gives the stated length and SHA-256, and whether a member name occurs twice. `IntakeMedium` also builds the medium files, about 300 MB, in one ignored test that CI runs once, natively. The crate reads no IFCX file and applies no intake limit, so a pass here says nothing about a limit |

The runner relies on these members:

- Every kind: the top-level members listed for it in `src/conformance.rs`, and nothing else; each
  case list an array of objects. A case is named by its `id`, else its `name` (a string, unique in
  the file), else its list and index. In `Hashes` and `Cuts` a name is unique in its list only, and
  the case is named `<list>/<name>`.
- `Hashes` and `Records`: a case has only the members listed in its kind's `CASE` shape in
  `src/conformance.rs`, each of its type.
- `Hashes`: a case's `json` or `preimage` must canonicalise to its `bytes`, a `text` with neither
  must equal its `bytes` (a stored document's bytes are its text), and a `text` must be canonical
  exactly when its `canonical` says so, and a `digest` must be the SHA-256 of its `bytes`, else
  of its `text`. An `evaluation` or `packages` case's `document` must project to its `preimage`.
  A `meshes` case's `childName`, `pathName` and `path` follow from its digest (`mesh:` for a
  supplied mesh, its `preimage`; `definition:` for an embedded definition, its `text`). An
  `outputDigest` case's `layers` compose, each attribute the topmost opinion, to its
  `preimage` with its `inherits` (`null` for none); each layer's marker is the digest of the node
  composed up to it, `marker` is the composed node's, and `pathName`, `path` and `filePath`
  follow from the digest; a case with `filePath`, a node from a carrier, states a `marker` equal
  to its digest. An `inputsHash` case's `type` and occurrence attributes compose, and their
  `inputsHash` for the pinned definition must be its digest. A `sourceHash` case is evaluated from its `given` values
  under the preimage's `bakeProfile`, each `use` resolved to the vectors' document of its
  digest, and must give its preimage and digest. An optional `documentDigest` disambiguates
  documents sharing a pin. Mesh cases supply their own digests and canonical bytes. A case with `useSite`, a child
  a `use` produced, must have a preimage `context` object stating handedness; any stated
  handedness must be `normal` or `mirrored`. Its `given` values are those the use site gives, where a
  material left out is its default URI. With a `root`, the instance that holds the use, the child that its
  evaluation generates at `useSite` must have the same preimage and digest. A `bodyKey` case is evaluated from its `given` values, context and cuts for its
  `representation`, and must give its preimage and digest. A scenario, in
  `scenarios` only (`compare`, rows of list, two case names and `same` or `differ`), passes when
  both cases of every row pass and their digests compare as stated. A failing case fails it; a
  row with a waiting case compares no digests, the other rows still do, and the scenario then
  waits. A `dependencies` case, in `dependencies` only and with only `name`, `source` and an
  object `dependencies`, names a `sourceHash` case in `source`: once that case passes, the
  case's `dependencies` must be its evaluation's whole record, `definition`, `uses` and
  `packages`, plus sorted distinct `meshes` when supplied meshes were placed. Otherwise
  the case waits for what that case waits for. Any other case with nothing to check fails.
- `Records`: a `trig` entry (`fn`, `x`, `y` for `atan2`, `result`, as number strings) must equal
  the reference library's value bit for bit, and only `atan2` takes `y`. A worked example, in
  `examples`, has none of those members: the definition its `digest` names, evaluated from its
  `values` under its `bakeProfile`, must give its `records` and `partition`. With `flex: true`
  the `values` are a flex case's, so an unset material reads its default URI. `documents` holds
  definitions that no example carrier embeds, as in `hashes.json`, and `meshes` the `digest` and `bytes`
  of the supplied meshes an example places, each pinned.
- `Identity`: each case has exactly the members of its list's shape in `src/conformance.rs`. The
  file's `namespace` (`url`, `name`, `uuid`) is checked by every `cases` case; `errors` and
  `globalIds` cases do not depend on it.
- `Lowering`: a file `scope` (`inputs` as name to type name; `derived`, `tables`, `datums` and
  `contexts` as lists of names; `enums` as name to member ids) and `hosts` (name to ops holding
  `"$value"`). A case has exactly one of `text`, `value` and `valueJson`, an optional `scope` whose
  members replace the file's, an optional `host`, and either `ast` or `"error": "load"`. A load
  error may be in the expression, in the host's repeat index, or in the declaration, in the case's
  own `scope`, of a name the expression reads.
- `Expressions`: a file `scope` (`inputs` as name to `{type, default?}`, `tables` as name to
  `{keys, columns, rows?}`, `enums`, `values`). A case has exactly one of `text` and `value`, an
  optional `scope`, and either `result` (`{type, value}`) or `error` (`"load"` or `"evaluation"`);
  `typing: true` marks a load error that typing, not lowering, must find. A load error other than
  a typing one may also be the declaration, in the case's own `scope`, of a name its expression
  reads. An input's value is its stored value in `values` (a JSON number in SI, a boolean, a
  string or a member id), else its `default`, else unset; `rows` maps a row id to its cells,
  each a literal of its column's type, and a `null` or absent cell is not set. An evaluation
  error must carry a registry code, and the case's `code` when it pins one.
- Both: when a declaration in the case's own `scope` fails, the expression must still lower (and,
  for `Expressions`, type, possibly pending) in the names that did declare, and the lowered node
  must read a name whose declaration failed: a ref to it outside a lambda that shadows it, or a
  literal of that enum. For this, an enum with a bad member id is declared with its other members,
  and a name a failed declaration leaves undeclared is declared as a context when it takes fields,
  else as a derived name. Lowering declares `enums`, `inputs`, `derived`, `tables`, `datums`,
  `contexts`; Expressions declares `enums`, `inputs`, `tables` (`values` declares no name). Of a
  name declared twice, the first declaration holds it and the expression is checked against that.
  Every failed declaration counts, not only the first. A declaration that fails in the file's own
  `scope` fails every case. An optional `code`, the registry code (`spec/error-codes.md`) a load
  error must carry, compared with `ErrorCode::registry_code`. No current case pins one. `id`,
  `rule`, `section`, `why` and `note` are labels. Each kind's member names and JSON types are listed
  as `Shape`s in `src/conformance.rs`. A case with any other member, a member of the wrong JSON
  type, or a host that is missing fails, whatever it expects.

Not yet decidable, by reason (a scenario waits for the reason of its first waiting case):

- **needs a definition the vectors do not hold**: an `inputsHash`, `sourceHash` or `bodyKey` case whose pin
  names no document given to `run_with` nor a canonical `documents` or `evaluation` document of
  the file, or one two different documents claim, or whose definition has a `use` pinning a
  digest no such document has; a worked example whose digest names no document given to
  `run_with`.
- **needs evaluation beyond the slice subset**: a `sourceHash` or `bodyKey` case or worked example whose
  definition loads as `Unsupported`, a `Load` case whose document reports a member as
  `Unsupported`, a `Limits` document case whose document reports a member as `Unsupported`
  and no error with the code its outcome names (else its own). A `Resolution` flex case whose
  definition loads or evaluates as `Unsupported`; a node case whose nodes store a list input's value.
- **needs the limit or its code**: a `Limits` document case expecting an evaluation error (a
  document case is checked at load only), or a `Limits` expression case expecting an error this
  crate does not raise; no case of the current vectors is one (a `typing` case must still
  lower, and none may leave a type pending).

The test files read the vectors at compile time from the repository, so the tests run on
wasm32-wasip1 without file access, and run from a checkout rather than from the package. The crate
is its own dev-dependency with `conformance` on, so a plain `cargo test` runs the suite.

Dependencies: `unicode-normalization` (pinned, Unicode 17.0) for the NFC that lowering applies to
every string; `libm` as a test oracle only.

Licensed under MPL-2.0 (`LICENSE`), with MIT for the code `math` ports from MIT and Sun fdlibm
sources: `MPL-2.0 AND MIT`. The notices are in `src/math/NOTICE.md`.

Releases are listed in `CHANGELOG.md`. The public API is pinned in `public-api.txt`, which CI
compares with `cargo public-api -p ifcx-param -ss` (cargo-public-api 0.51.0).
