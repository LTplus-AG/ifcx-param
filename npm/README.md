# ifcx-param for JavaScript

The ifcx-param document API ([ADR 0020](../docs/adr/implementation/0020-authoring-surfaces.md),
D1 and D16) for browsers and Node: the `document` module of the Rust crate
([`rust/param`](../rust/param)) built to wasm through the bindings in
[`rust/param-wasm`](../rust/param-wasm). It loads, describes and flexes definitions; it holds no
geometry kernel, so flex returns procedural records, not meshes. `@ifc-lite/wasm` links the same
crate module, so both expose the same functions.

Unpublished: the package is `private` until the 0.x release that ADR 0020 plans for M1a.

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
doc.flex({ width: { q: '550', u: 'mm' } }); // { derived, checks, diagnostics, unsupported, sourceHash?, records? }
```

- `load(doc)` takes JSON text or an object, in source form (`=` expression text) or canonical
  form. It returns `{ ok: true, document }`, or `{ ok: false, diagnostics, unsupported }` with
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
evaluator does not implement yet: the document is valid as far as it checked.

Value tests (`range`, `step`, `allowed`, `steps`) are not applied yet.

## Build and test

Needs the Rust toolchain of `rust-toolchain.toml` and the `wasm-bindgen` CLI at the version
`Cargo.lock` pins for the crate (`WASM_BINDGEN` names the binary if it is not on `PATH`).

```sh
npm run build   # rust/param-wasm to pkg/
npm test        # node --test
```
