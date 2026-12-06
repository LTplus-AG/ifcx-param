# ifcx-param

Reference evaluator for ifcx-param parametric object definitions. It exposes:

- `expr`: expression text and JSON values to the canonical AST and back, as
  `spec/grammar-and-lowering.md` defines. `lower` takes one expression value and a `Scope` (the
  names declared at that position) and returns a `Node`; `Node::to_json` and `Node::from_json`
  convert to and from the wire form; `to_text` prints a node as text that lowers to the same
  node. `typecheck` types a node against a `TypeEnv` (the types of the names in scope) and
  returns a `Typed` tree, every node with its type. `evaluate` gives a typed node's value (`Val`)
  against `Values`, the values of the names in scope, or an `EvalError` with a registry code of
  kind evaluation; `sin`, `cos`, `tan` and `atan2` come from `math`. `evaluate_metered` also
  charges each `lookup` to a `LookupMeter`, the per-instance `limitLookup`. Units, compound
  units included, follow `spec/types-numerics.md`. Errors carry a stable code, mapped to the
  spec's error-code registry by `ErrorCode::registry_code` except the printer's `NoTextForm`,
  and for text a byte offset.
- `jcs`, the RFC 8785 canonicaliser that every ifcx-param hash is taken over. `parse_document`
  applies the spec's JSON nesting limit of 600, and `JcsError::registry_code` gives
  `limitJsonDepth` for nesting and `load` otherwise.
- `math`, the reference math library of ADR 0004 (`sin`, `cos`, `tan`, `atan2`).
- `conformance`, with the `conformance` feature (off by default): the runner for the vector files
  of `spec/vectors` (below). It is unstable, outside the API snapshot, and may change in any
  release.
- `VERSION`.

`tests/expr.rs` checks error codes and offsets the vectors do not pin, and round-trips every
expression in `docs/examples` through the printer. `tests/eval.rs` checks which evaluation error
wins when several could, and what a mismatch between `Values` and the types gives;
`tests/conformance.rs` pins the registry code of every evaluation error case of the vectors.

## Conformance runner

`conformance::run(kind, source)` reads one vector file of a `Kind` and gives every case an
outcome: pass, fail, or not yet decidable with what it waits for. `tests/conformance.rs` registers
each file of `spec/vectors` with its kind and runs them all; it fails on any failed case, on a
file that does not have its kind's shape, and on a file it does not register. Per-file counts:

```
cargo test -p ifcx-param --test conformance -- --nocapture
```

Adding a file in a known format means one line in `VECTORS` in `tests/conformance.rs`: its name,
its kind, the fewest cases it holds (so a truncated file fails) and the fewest that must pass (so
a decided case cannot quietly fall back to not yet decidable). A new format needs a new `Kind`.

| Kind | Files | Format | Decided today |
|---|---|---|---|
| `Lowering` | `lowering.json` | `spec/grammar-and-lowering.md`, Test vectors | every case: the AST, then a print and relower round trip; or a load error |
| `Expressions` | `numerics.json`, `builtins.json` | `spec/types-numerics.md` and `spec/builtins.md`, Vectors | every case: the result type and value, a load error, or an evaluation error with a registry code |
| `Resolution` | `resolution.json` | `spec/evaluation.md`, Vectors | nothing: needs value resolution |
| `Identity` | `identity.json` | `spec/transforms-identity.md`, Generated identity | nothing: needs generated identity |
| `Transforms` | `transforms.json` | `spec/transforms-identity.md`, Frames | nothing: needs frames |
| `Meshes` | `meshes.json` | `spec/ops.md`, Meshes | nothing: needs geometry |
| `Hashes` | `hashes.json` | `spec/hashes-records.md`, Vectors | canonical bytes and the `canonical` flag; digests need stamps |
| `Records` | `records.json` | `spec/hashes-records.md`, Vectors | the `trig` values; record sets need procedural records |
| `Limits` | `limits.json` | `spec/limits.md`, Vectors | every expression case expected to pass, and those expected to raise an evaluation error except of `limitExponent`, `limitUnitNames` and `limitDigits`, evaluated in its `scope` with each `lookup` charged to one meter of the file's `limitLookup`; `limitAstDepth` and `limitPow` load cases; the raw `limitJsonDepth` case past the limit. Load cases of other limits wait once they lower and type |

The runner relies on these members:

- Every kind: the top-level members listed for it in `src/conformance.rs`, and nothing else; each
  case list an array of objects. A case is named by its `id`, else its `name` (a string, unique in
  the file), else its list and index. In `Hashes` a name is unique in its list only, and the case
  is named `<list>/<name>`.
- `Hashes` and `Records`: a case has only the members listed in its kind's `CASE` shape in
  `src/conformance.rs`, each of its type.
- `Hashes`: a case's `json` or `preimage` must canonicalise to its `bytes`, a `text` with neither
  must equal its `bytes` (a stored document's bytes are its text), and a `text` must be canonical
  exactly when its `canonical` says so; then a case with
  a `digest`, or a scenario (`compare`), is not yet decidable. A `dependencies` case is not
  checked; any other case with nothing to check fails.
- `Records`: a `trig` entry (`fn`, `x`, `y` for `atan2`, `result`, as number strings) must equal
  the reference library's value bit for bit, and only `atan2` takes `y`; a case with none of
  `fn`, `x`, `y` and `result` is a worked example.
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

Not yet decidable, by reason:

- **needs value resolution**: every `Resolution` case, and every `Hashes` `dependencies` case.
  The `Resolution` diagnostics are the only vectors that pin a field path today.
- **needs generated identity**: `Identity` cases, error cases and GlobalIds.
- **needs frames**: `Transforms` frames, placements and errors.
- **needs geometry**: `Meshes` rounding, segment counts, meshes and errors.
- **needs stamps**: a `Hashes` case with a digest, once its bytes check, and every scenario; the
  crate has no SHA-256 yet.
- **needs procedural records**: every `Records` worked example.
- **needs document loading**: `Limits` document cases, and the raw `limitJsonDepth` case at the
  limit, whose outcome is any other load error.
- **needs the limit or its code**: `Limits` cases past `limitExponent`, `limitUnitNames` and
  `limitDigits`, which this crate reports under other codes or does not bound (a `typing` case
  must still lower, and none may leave a type pending).

The test files read the vectors at compile time from the repository, so the tests run on
wasm32-wasip1 without file access, and run from a checkout rather than from the package. The crate
is its own dev-dependency with `conformance` on, so a plain `cargo test` runs the suite.

Dependencies: `unicode-normalization` (pinned, Unicode 17.0) for the NFC that lowering applies to
every string; `libm` as a test oracle only.

Licensed under MPL-2.0 (`LICENSE`), with MIT for the code `math` ports from MIT and Sun fdlibm
sources: `MPL-2.0 AND MIT`. The notices are in `src/math/NOTICE.md`.

Releases are listed in `CHANGELOG.md`. The public API is pinned in `public-api.txt`, which CI
compares with `cargo public-api -p ifcx-param -ss` (cargo-public-api 0.51.0).
