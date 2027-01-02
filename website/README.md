# ifcx-param website

The website of `ifcx-param` (`https://param.ifclite.dev/`), an open draft format for parametric products, built on IFCX,
the JSON encoding of IFC5. Everything on it is evaluated in the visitor's browser: values, checks and properties by the
`ifcx-param` package, solids and `outputDigest` values by the geometry kernel in `@ifc-lite/wasm/ifcx-param`.

```bash
cd website
npm ci
npm run dev        # http://localhost:5190
npm run typecheck
npm test
npm run build
```

| Folder | What is in it |
| --- | --- |
| `src/engine` | The evaluation in workers: a live engine for a drag, one that seals the resting values and writes files, one for the many products of the gallery and the construction |
| `src/definition` | Reading a definition: messages with their place in the text, inputs, exact units |
| `src/state` | The product on the stage, the gallery, the files; no React |
| `src/stage` | The WebGPU stage, and the drawing on the processor for browsers without WebGPU |
| `src/sections`, `src/ui` | The page |
| `public/gallery` | Baked gallery definitions and `.ifcx` files (baked with the version that `gallery.json` names, by a program that is not public yet). `openings` is generated here by `src/state/opening.test.ts` |

The definitions and `.ifcx` files in `public/gallery` and `public/examples` are
[CC0 1.0](../LICENSE-CC0-1.0.txt), the code is MPL-2.0 ([licence](../docs/README.md#licence)). CC0 does not cover
`gallery.json`, the posters and the `.bin` files of the gallery, or `og.jpg` and the other pictures.

Three rules hold for every change:

- What the page shows is evaluated on it. No screenshots, no published timings. Two things stand in on the first visit, so
  that nobody waits for the evaluator: the poster, which `pictures.html` on the dev server draws with the same stage, and
  after it the first evaluation from `public/gallery/openings`, drawn live. The page then evaluates the product itself. No
  time and no digest shows before that. `opening.test.ts` compares the stored evaluations with the engine; after a change
  of a definition or the kernel, `UPDATE_OPENINGS=1 npm test -- src/state/opening.test.ts` writes them again.
- The digests on the page equal those of the native kernel for the defaults and every preset (`core.test.ts`).
- The copy claims only what is verified (`copy.test.ts`).

`?draw=plain` shows the page as a browser without WebGPU gets it, and `?product=<slug>` opens a product.
