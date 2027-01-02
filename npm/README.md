# ifcx-param for JavaScript

The ifcx-param document API ([ADR 0020](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/adr/implementation/0020-authoring-surfaces.md),
D1 and D16) for browsers and Node: the `document` module of the Rust crate
([`rust/param`](https://github.com/LTplus-AG/ifcx-param/tree/main/rust/param)) built to wasm through the bindings in
[`rust/param-wasm`](https://github.com/LTplus-AG/ifcx-param/tree/main/rust/param-wasm). It loads, describes and flexes definitions; it holds no
geometry kernel, so flex returns procedural records, not meshes. `@ifc-lite/wasm` links the same
crate to evaluate and bake geometry.

Released to npm as `ifcx-param` at the crate's version ([Releasing](#releasing)). The crate's
[changelog](https://github.com/LTplus-AG/ifcx-param/blob/main/rust/param/CHANGELOG.md) covers this package too.

Shared instances appear in `flex().sharedChildren` by use site. Each child carries its own
records, source hash, placement frames (innermost first) and any nested shared children.

## Use

```js
import { readFileSync } from 'node:fs';
import { initSync, load } from 'ifcx-param';

// In a browser or a bundler, `await init()` fetches the wasm next to the module instead.
initSync(readFileSync(new URL(import.meta.resolve('ifcx-param/wasm'))));

const r = load(readFileSync('wall-basin.json', 'utf8'));
if (!r.ok) throw new Error(JSON.stringify(r.diagnostics));
const doc = r.document;
doc.describe().inputs.width; // { type: 'length', default: { q: '600', u: 'mm' }, range: [...], ... }
doc.flex({ width: { q: '550', u: 'mm' } }); // { derived, checks, diagnostics, unsupported, pending?, sourceHash?, records?, partition?, properties?, ports?, sharedChildren? }
```

- `load(doc, documents?, { meshes }?)` takes JSON text or an object, in source form (`=` expression text) or canonical
  form. Supply pinned definitions and lookup packages as an optional array of canonical
  document JSON strings, for example `load(elbow, [dimensionsJson])`. The loader computes
  each digest locally and retains the documents for slot evaluation. Missing pins report
  `unresolved`. `meshes` holds the supplied meshes a `mesh` op may place, as JSON strings. Malformed JSON in the optional array throws a `TypeError`. It returns `{ ok: true, document }`, or `{ ok: false, diagnostics, unsupported }` with
  every diagnostic.
- `document.describe()` gives the inputs with their types, defaults, ranges and steps, the
  derived values and checks without their expressions, each property with the type of its value, and the
  representation identifiers.
- `document.flex(values, { representations, handedness, context })` evaluates with values over the defaults, as a
  flex case writes them: `{ q, u }` quantities, integers, booleans, strings, `{ enum, member }`,
  a material's URI, bare or as `{ uri }`. It returns each derived value (a quantity in SI), each check as `pass` or
  `fail`, and, when the instance evaluated, `sourceHash`, the record set with its
  material partition, the properties, the ports and, as `ifc`, the attributes of `ifc.occurrence`.
- `ui` in the result of `flex` says which inputs a panel shows and which it lets a user change:
  `{ hinge: { enabled: false, visible: true } }`. It lists the inputs that declare `ui.enabled` or `ui.visible`.
  Take a missing member as `true`. `ui` is there when a check failed too, and absent when the values were
  rejected or a watchdog stopped this work or that of the derived values: keep what you showed last.
- `flex` with `part: 'values'` or `part: 'geometry'` returns that part only, and `maxBytes` there, in
  `runCase` and in `load` cuts each list and map at about that many bytes, with `truncated` as the
  [tools](#tools) give it.
- `document.typeNode(row, values, { catalog })` gives the type node a writer writes from a table's row, as
  `{ ok: true, attributes, values }`: its attributes in stored form, and the values of the row and those given
  beside it, which `flex` takes. A definition with a `catalog` table needs `catalog`, the
  `{ package, digest }` that pins the package, and the package among the `documents` of `load`. The attributes
  include the properties that belong on the type node, without one whose `when` is false, and
  `ifcxparam::ifc` as `{ type }` when the definition declares `ifc.type`. An error in one of these, or a value
  outside its range or off its step, gives `ok: false`; `part: 'values'` evaluates none of them. The writer adds the
  class, the key of every material input not given as `{ ref }`, and the key of each slot input it resolves
  itself. No check runs, and a slot value given beside the row is not held to its candidate: `flex` does both. A
  definition without `manufacturer` or `uri` gives `catalogField`; `part: 'values'` gives its values all the same.
  `unchecked` in the result names the tables that wait for a value only an occurrence gives.
- `document.checkChildren(path, nodes, values, { representations, handedness, context })` checks that the generated children
  of the instance at `path` store the values their use sites give. `nodes` holds the nodes of the file by path, as
  `{ attributes, inherits }`, and `values` what the instance resolves to, as for `flex`. Each key that is missing,
  extra or different is a `childValue` at its `node` and `attribute`. A child that is not in `nodes` is not checked.
- `missingMaterials(nodes)` lists the stored materials whose `ref` names none of `nodes`, as
  `{ node, attribute, pointer, material }`, with `pointer` for one inside a slot value. Give it the nodes of all layers
  you open, composed. It is a warning for the user: nothing evaluates differently.
- `document.checkPackage(pkg)` checks a data package by itself and for this definition, before anything pins it. It
  returns `{ ok: true, catalog }`, with `catalog` false for a lookup package, or each error at its path in the
  package.
- `document.caseCount` and `document.runCase(i)` run the definition's own flex cases and compare
  each bit for bit with what it expects.
- `document.canonical` is the canonical form in stored bytes, and `document.source()` the source
  form with its quantities in SI. `digest(doc)` gives `{ ok: true, digest }`, the document digest of a
  canonical definition, a data package or a supplied mesh.

A diagnostic is `{ diagnostic, message, pointer?, start?, end? }`. `diagnostic` holds the members
of the spec's [Diagnostics](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/evaluation.md#diagnostics). For an error inside expression
text, `pointer` is the JSON Pointer of that string in the document (an item of an array, such as
`/representations/0/ops/0/x/1`, or a property's `expr`) and `start` and `end` are offsets in it in
UTF-16 code units, so `text.slice(start, end)` is the span. `unsupported` lists the members this
evaluator does not implement yet: the document is valid as far as it checked. `pending`, when
present, names the member whose work tripped a kernel, lookup scan or memory watchdog: the instance is
pending, which is no failure. `load` gives it too, with `ok: false` and no diagnostics, for a document
that would take too much memory ([Watchdogs](https://github.com/LTplus-AG/ifcx-param/blob/main/spec/limits.md#watchdogs-and-per-file-limits)). Call
`free` on a document you are done with. Parsing is not covered: a caller of `load` must bound the text
itself, as the tools do at 4 MiB.

A load that fails lists the first 1,000 errors in path order. When it found more, `truncated` gives
the total: `{"/diagnostics": 2500}`. A `path` past 4,096 characters is cut and ends in `…` and its
length in parentheses. A name, such as an id or a property key, holds at most 256 characters
(`limitName`).

Value tests (`range`, `step`, `allowed`, `steps`) apply at load and in `flex`. A `default`
outside them is a load error at `#/inputs/<id>/default`; a flex value outside them fails with
`range`, `step` or `allowed` at `#/inputs/<id>`, and a value a `use` by `ref` binds at
`<site>#/inputs/<id>`, where `<site>` is the use's id joined with its repeat keys by `:`, and
the sites of nested uses are joined by `/`, outermost first.

## Tools

`ifcx-param/tools` has the read-only authoring tools of the
[authoring plan](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/authoring-plan.md#mcp-tools) for an MCP host. They take the evaluator as a
parameter, so a host with its own build of the same functions passes that one, built from the same release as the tools.

```js
import * as evaluator from 'ifcx-param'; // after init or initSync
import { createTools } from 'ifcx-param/tools';

const tools = createTools(evaluator, { bundle: [{ name: 'dims.json', text: dimsJson }] });
for (const { name, scope, description, inputSchema, call } of tools) { /* register */ }
tools.find((t) => t.name === 'param_check').call({ doc }); // { ok, diagnostics, summary }
```

| Tool | Result, besides `ok` |
|---|---|
| `param_examples` | `examples`; with `id`, that row and its `doc` as stored |
| `param_check` | `diagnostics`, `summary`; `warnings` when there are any; for a data package `definition`, the one it was checked against |
| `param_edit` | `doc` in the type it was given, `applied`, `check`. `ok` says the patch applied, `check.ok` that the edited document is clean |
| `param_flex` | `derived`, `checks`, `properties`, `ports`, `outputs`, `diagnostics`, `sourceHash`; `warnings` when there are any |
| `param_cases` | `summary`: the number of `cases`, `passed`, `failed` and `pending`; `cases`: `index`, `pass`, `expected`, `actual`, `mismatches`, and `warnings` for a quantity expected as a bare number |
| `param_preview` | `representations`: `ops`, `records`, `bounds`, `partition`; `envelopes`, `sharedChildren`; `warnings` when there are any |
| `param_explain` | `kind`, `condition`, `spec`, `hint`, `failing`, `fixed` |
| `param_print` | `doc` as text; `digest` for the canonical form |
| `param_pin` | `digest`, `current`, `matches`; `candidates` when several documents fit |

- The tools write nothing and open no file or connection. A pin is found in `bundle` only: JSON
  texts of definitions (source or canonical), data packages and supplied meshes.
- `param_check` also runs the flex cases that give values and reports those an input refuses, at a
  path such as `#/flex/0/values/width`: every unknown name and wrong unit or type of a case, or
  else the first value outside `range`, `step` or `allowed`, where evaluation stops. Not reported is
  an evaluation error the case expects. The document still loads: `ok` is `false` because the case
  fails. `param_cases` compares the rest. After 120 s, or the `casesMs` given to `createTools`, it
  stops: `warnings` names the first case not checked, and `ok` and `diagnostics` are those of the
  cases before it.
- `param_check` checks a data package by itself and against the definition its `for` names, which must be
  in the bundle once: with two versions of it there, `problems` says so and `candidates` lists them. Each
  path is in the package, and a definition that does not load or is out of scope is reported at `#/for`. A
  package outside the family of the definition's catalog table is checked as a lookup package when it has
  `keys` and `lookup` columns and no `input` column.
- `param_check` warns of a property whose name in an IFC export, the last segment of its key, is that of
  another property or of an input: two of one name in one property set are an export error. The
  `property` columns of tables and catalog packages count, beside what a type node holds. A property that
  only repeats an input, `= width`, gives no warning beside that input, and under another name it frees the
  name of the input. At most 16
  are listed, and `truncated` then gives the total at `/warnings`.
- `param_check` lints a definition with a `frameConvention` at its defaults, with at most one warning,
  at `#/frameConvention`. When the centrelines of all its ports, two or more, meet in one point, the
  origin should be that point, and when they share one line, on it. Otherwise it should be on a
  boundary plane of the bounds of the `Body`. An offset of up to 0.5 mm from the plane or from every
  centreline passes, as catalogue lengths are rounded to whole millimetres, and directions within
  0.1 deg are parallel. There is no warning
  when the defaults do not evaluate. The lint cannot see which side is the front, which way the axes
  point, whether the plane is the mounting surface, nor any size but the default one. The planes are
  unbounded, so an origin beside a face but in its plane passes. After a `difference` there is a
  warning only when the origin lies outside the bounds on every axis, because the cut solid may have
  a boundary plane inside them.
- `param_check` warns of what a 1.1 definition takes away from its host. A `cutOut` envelope in a definition without `interface.voids`
  cuts nothing, at the envelope. A void that may not reach through its host is at the void: it is measured in the first 8 flex cases that
  give the lengths of the host, and at the defaults in a host of 300 mm, along each axis on which it grows with such a length. It should be
  2 mm deeper than that, and end neither at 0 nor at that length, where a host at the origin has its faces. Where the
  host really stands is not known here, so the cut itself decides.
- `param_check` and `param_preview` warn of a supplied mesh that is not closed: an edge that does not lie
  between two triangles which face the same way. That is allowed, and the mesh is placed as it is.
  `param_check` looks at each mesh of the bundle whose digest the document or data package itself holds,
  `param_preview` at those the instance places. Points at one place count as one. Each mesh is named
  once, and at most 16 are listed.
- `warnings` is a list of `{ path, message }` that leaves `ok` as it is. `param_flex` and
  `param_preview` warn of a bare number, other than 0, for a length or another quantity in `values`:
  it is read in SI, so `700` is 700 m. Write the unit, `{"q": "700", "u": "m"}` or
  `{"q": "700", "u": "mm"}`. Inside a slot value a quantity is always the number in SI.
  A string inside a slot value that is not in NFC is the error `notNfc`, since it is compared as it is stored.
- A member this evaluator does not cover gives `ok: false` and `unsupported` in place of the result.
  A wrong argument or a patch that does not apply gives `problems`, each with a path.
- Give `doc` as text to have a member name written twice refused: an object has lost the first one
  before a tool sees it.
- A document is at most 4,194,304 bytes of JSON and a bundle 67,108,864 (`limitEmbedded`); a
  document nests at most 600 deep, and a batch holds at most 1,000 operations.
- A result holds at most 1,048,576 bytes of JSON (`MAX_RESULT`) besides its `doc`, which has the
  limit of a document. `check` in a `param_edit` result has the same bound of its own. A longer
  result is cut and says so in `truncated`, which maps the JSON Pointer of each place cut to its size
  in all: `{"/diagnostics": 60000}`. A list keeps its first entries and an object its smallest
  members. When the places are too many to list, the outermost stay, with their number under `""`.
  `ok` is always that of the whole. A flex case takes at most 65,536 bytes, with its own
  `truncated` and the values that differ kept first, cases that pass leave half the room to those that do not, and `summary` counts them all.
- `param_flex` and `param_preview` take the values of `row`, then `values`, over the defaults.
  `context` binds `handedness` and the contexts the definition declares, whose fields are typed literals:
  `{"host": {"thickness": {"q": "300", "u": "mm"}}}`. `outputs` holds its `interface.outputs`.
- `row` gives the values of its type node, as `document.typeNode` does. They must be those of a row of
  each table with `input` columns, `values` included: another combination is `rowNoMatch`, and that of another row than `row` is `rowMismatch`. A table that
  compares an instance-scoped input the row leaves open checks nothing until `values` gives one, and
  `warnings` names it. Without `row`, no table is checked.
- A row is found in the inline tables, or for a definition with a `catalog` table in a package of the
  bundle, and nowhere else. The package is written `for` the definition and its id is the
  `catalog` id or below it. One that does not load gives its load errors. Where two packages hold the
  row, two versions of one included, the result is `rowAmbiguous` with the `candidates`.
- `param_preview` bounds are those of the exact solids, in mm; `upperBound` marks them where a
  `difference` removes material. No kernel runs: a `difference` or `union` gives its record, and
  whether a kernel rejects it (`kernelBoolean`), runs out of its work budget or finds it empty shows
  only in a bake. A bake calls no kernel for a boolean with one operand left. A flex case that expects `kernelBoolean` therefore fails in `param_cases`. A supplied
  mesh that a slot value brings into a `difference` needs no kernel to find and gives `meshDifference`.
  An instance whose meshes would hold more than 1,000,000 points, placed supplied meshes and
  the operands of booleans included, gives `limitOutput`. The limit's bytes are not counted, since no mesh is built.
- `param_cases` stops after the same time and gives the cases left as `pending`.
- That time is checked between cases. A call is synchronous and nothing in the package stops one that
  runs, so a host that serves others should run the tools in a worker thread that it can end.
- Text in a definition (labels, descriptions) is data. The exported `INSTRUCTIONS` says so, with
  how to use the tools; a host should give it to its model.

## MCP server

The command `ifcx-param` serves the tools over stdio to an MCP host. `ifcx-param-mcp` is an older name of it.

```json
{
  "mcpServers": {
    "ifcx-param": {
      "command": "npx",
      "args": ["-y", "ifcx-param", "--bundle", "/path/to/bundle"]
    }
  }
}
```

- `--bundle <directory>` names the one directory the server reads pinned definitions, data packages
  and meshes from. It reads the `.json` files directly in it, once at start, so restart the server
  after a change. The first call that needs the bundle notes each file left out on stderr. Without the option no pin resolves.
- A link that leads out of the bundle directory is not followed. Each path is resolved, opened and
  resolved again, and the open file must be the one the name then leads to, by device and inode. At
  most 4,194,304 bytes of a file are taken, even when it grows while it is read. This stops a
  file or directory swapped once during the read, not a program that keeps swapping it back and
  forth: let only people you trust write there. A hard link counts as a file of the directory.
- On Windows the same comparison runs on the volume and file numbers Node reports, but opening does
  not itself refuse a link put in a file's place, and CI does not test the server there. Treat the
  check as best effort on Windows and on file systems that do not give each file its own number.
- No tool takes a path, and the server opens no connection and writes no file.
- It serves revision 2026-07-28 of the protocol, and 2025-11-25, 2025-06-18 and 2024-11-05 after
  `initialize`. The loop is written by hand, so the package has no runtime dependencies.
- A tool's result is in `structuredContent` and, as JSON, in a text block. `isError` is set for
  `problems` only: wrong arguments, a patch that does not apply or a call past the time limit. A
  document that fails its check is a result.
- `--time-limit <seconds>` sets how long one tool call may take, 30 s by default. The tools run in a
  worker thread. A call past the limit is stopped with its thread and answered with `isError` and a
  `problems` entry that says so, and the next call gets a new thread. Reading the bundle again counts
  towards that call, starting the thread does not. When the bundle takes longer to read than the
  limit, every call that needs it is stopped: raise the limit or give it fewer files. Flex cases stop
  after two thirds of the limit, at most 120 s, with the results so far.
- A message holds at most 32 MiB. Requests are answered one at a time, so a call holds up those
  after it for as long as the limit.
- A request that fails inside the server gets an internal error and the session goes on. After an
  exception in the evaluator, such as a wasm trap, the next call gets a new thread too.
- A request id is a string or an integer of at most 2^53 - 1; a larger one is an invalid request.

## Skill

[`skills/ifcx-param/SKILL.md`](skills/ifcx-param/SKILL.md) teaches an agent the loop, the notation
and the tools, with two worked examples. Link or copy its folder to where your agent reads skills,
such as `.claude/skills/`. `npm test` runs every fragment in it, and the [evals](https://github.com/LTplus-AG/ifcx-param/blob/main/evals/README.md)
measure what agents do with it.

## Conformance suite

The package holds the vector files of the specification and a runner for them.

```sh
npx -y ifcx-param conformance                                # this evaluator, counts for each file
npx -y ifcx-param conformance --data                         # where the vector files are
npx -y ifcx-param conformance lowering.json -- ./my-runner   # another implementation, one file
```

A command after `--` runs once for each file, with the path of the file as its last argument. It compares its
implementation with the expected results in the file, whose
[format](https://github.com/LTplus-AG/ifcx-param/tree/main/rust/param#conformance-runner) depends on its kind, and writes
one JSON object to its standard output:

```json
{"cases": [{"id": "grammar-1", "outcome": "fail", "why": "another AST"}]}
```

`outcome` is `pass`, `fail` or `notYet`, for a case it does not support yet. The outcomes are the implementation's own
claim: the runner does not check its results, only that every case has an outcome. A case left out fails.

Some hash and record cases name definitions that are only in two example files of the repository. The package leaves these
files out, because the [licence](https://github.com/LTplus-AG/ifcx-param/blob/main/docs/README.md#licence) of the stock
schemas in them is unclear. The runner lists these cases and counts them as `not yet`, that is, not run.

The exit code is 0 when every case that ran passed, 1 when a case failed, 2 for wrong arguments, and 3 when there are no
vector files or no case ran.

The runner has a wasm of its own (`pkg/conformance`), so the document API does not grow by it. The Python wheel has the
same runner.

## Build and test

Needs the Rust toolchain of `rust-toolchain.toml` and the `wasm-bindgen` CLI at the version
`Cargo.lock` pins for the crate (`WASM_BINDGEN` names the binary if it is not on `PATH`).

```sh
npm run build   # rust/param-wasm to pkg/
npm test        # node --test
```

## Releasing

`.github/workflows/release-npm.yml` publishes through npm trusted publishing: no token, with
provenance. A tag `ifcx-param-npm-v<version>` on a commit of `main` runs it: it builds and tests as
CI does, checks the tag against `package.json` and runs `npm publish`. It can also be started by
hand on such a tag.

`package.json` carries the crate's version; a test fails when they differ, so the PR that bumps
the crate bumps it too. To release, tag the merged commit on `main` and push the tag:

```sh
git tag ifcx-param-npm-v0.6.1 && git push origin ifcx-param-npm-v0.6.1
```

To retry a failed release, re-run the tag's run. If the fix is in the repository, move the tag to
the fixed commit on `main` (`git tag -f`, `git push -f origin <tag>`) while the version is
unpublished.

### First release

npm can only trust a workflow for a package that exists, so a maintainer does this once before
pushing the first tag. A placeholder `0.0.0` claims the name; every real version then comes from
the workflow.

1. Create the GitHub environment `npm-publish` in the repository settings, with a required
   reviewer and a deployment rule that allows only tags `ifcx-param-npm-v*`. npm trusts any run of
   the workflow in that environment, so these rules are what stop a writer from publishing alone.
2. Logged in to npm with npm 11.15 or later:

   ```sh
   mkdir ifcx-param-placeholder && cd ifcx-param-placeholder
   printf '{"name":"ifcx-param","version":"0.0.0","description":"Placeholder that reserves the name; use 0.4.0 or later","license":"MPL-2.0","repository":{"type":"git","url":"git+https://github.com/LTplus-AG/ifcx-param.git"}}\n' > package.json
   npm publish --access public
   npm deprecate ifcx-param@0.0.0 "Placeholder that reserved the name; use 0.4.0 or later"
   npm trust github ifcx-param --file release-npm.yml --repo LTplus-AG/ifcx-param --env npm-publish --allow-publish
   ```

3. Push the tag as above.
