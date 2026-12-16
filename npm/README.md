# ifcx-param for JavaScript

The ifcx-param document API ([ADR 0020](../docs/adr/implementation/0020-authoring-surfaces.md),
D1 and D16) for browsers and Node: the `document` module of the Rust crate
([`rust/param`](../rust/param)) built to wasm through the bindings in
[`rust/param-wasm`](../rust/param-wasm). It loads, describes and flexes definitions; it holds no
geometry kernel, so flex returns procedural records, not meshes. `@ifc-lite/wasm` links the same
crate module, so both expose the same functions.

Released to npm as `ifcx-param` at the crate's version ([Releasing](#releasing)).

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
doc.flex({ width: { q: '550', u: 'mm' } }); // { derived, checks, diagnostics, unsupported, pending?, sourceHash?, records?, sharedChildren? }
```

- `load(doc, documents?)` takes JSON text or an object, in source form (`=` expression text) or canonical
  form. Supply pinned definitions and lookup packages as an optional array of canonical
  document JSON strings, for example `load(elbow, [dimensionsJson])`. The loader computes
  each digest locally and retains the documents for slot evaluation. Missing pins report
  `unresolved`. Malformed JSON in the optional array throws a `TypeError`. It returns `{ ok: true, document }`, or `{ ok: false, diagnostics, unsupported }` with
  every diagnostic.
- `document.describe()` gives the inputs with their types, defaults, ranges and steps, the
  derived values and checks without their expressions, and the representation identifiers.
- `document.flex(values, { representations })` evaluates with values over the defaults, as a
  flex case writes them: `{ q, u }` quantities, integers, booleans, strings, `{ enum, member }`,
  a material's URI. It returns each derived value (a quantity in SI), each check as `pass` or
  `fail`, and, when the instance evaluated, `sourceHash` and the record set.
- `document.canonical` is the canonical form in stored bytes.

A diagnostic is `{ diagnostic, message, pointer?, start?, end? }`. `diagnostic` holds the members
of the spec's [Diagnostics](../spec/evaluation.md#diagnostics). For an error inside expression
text, `pointer` is the JSON Pointer of that string in the document (an item of an array, such as
`/representations/0/ops/0/x/1`, or a property's `expr`) and `start` and `end` are offsets in it in
UTF-16 code units, so `text.slice(start, end)` is the span. `unsupported` lists the members this
evaluator does not implement yet: the document is valid as far as it checked. `pending`, when
present, names the member whose work tripped a kernel or lookup scan watchdog: the instance is pending,
which is no failure.

Value tests (`range`, `step`, `allowed`, `steps`) apply at load and in `flex`. A `default`
outside them is a load error at `#/inputs/<id>/default`; a flex value outside them fails with
`range`, `step` or `allowed` at `#/inputs/<id>`, and a value a `use` by `ref` binds at
`<site>#/inputs/<id>`, where `<site>` is the use's id joined with its repeat keys by `:`, and
the sites of nested uses are joined by `/`, outermost first.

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
git tag ifcx-param-npm-v0.3.0 && git push origin ifcx-param-npm-v0.3.0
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
   printf '{"name":"ifcx-param","version":"0.0.0","description":"Placeholder that reserves the name; use 0.3.0 or later","license":"MPL-2.0","repository":{"type":"git","url":"git+https://github.com/LTplus-AG/ifcx-param.git"}}\n' > package.json
   npm publish --access public
   npm deprecate ifcx-param@0.0.0 "Placeholder that reserved the name; use 0.3.0 or later"
   npm trust github ifcx-param --file release-npm.yml --repo LTplus-AG/ifcx-param --env npm-publish --allow-publish
   ```

3. Push the tag as above.
