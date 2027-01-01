# ifcx-param

An open draft of a format for parametric building products. One file holds a product's inputs, sizes, formulas and
geometry rules, and a program computes each variant from them. It travels inside IFCX, the JSON encoding of IFC5,
beside stored meshes that a program without an evaluator still shows.

Try it live at [param.ifclite.dev](https://param.ifclite.dev/) or start with the [overview](docs/README.md).

**Status:** v1.0, for catalog products, is a draft and not released. The rules can still change. It is not a
finished standard and not one of buildingSMART. It has had no outside review and no legal review.

## What is here

| Path | What |
|---|---|
| [docs/](docs/README.md) | The proposal, the spec sketch, the decisions and the state of each milestone |
| [spec/](spec/README.md) | The normative text, with schemas and test vectors |
| [docs/examples/](docs/examples/README.md), [reference/](reference/README.md) | Example products, all invented |
| [rust/param/](rust/param/README.md) | The reference evaluator, `ifcx-param` on crates.io |
| [ts/](ts/README.md) | A second evaluator in TypeScript, written from the specification text, unpublished |
| [npm/](npm/README.md) | The same for JavaScript but without meshes, `ifcx-param` on npm, with authoring tools, an MCP server and the conformance suite |
| [python/](python/README.md) | The same for Python, without meshes for cuts and unions, not on PyPI yet |
| [website/](website/README.md) | The website |

## Reference evaluator

It loads a definition and its data packages, checks them, evaluates a variant with its checks, ports and properties,
and meshes the geometry. Results are meant to be the same bits on every platform, which CI checks on x86_64,
aarch64 and wasm32. Booleans need a geometry kernel, which the program that uses it supplies.
[ifc-lite](https://github.com/LTplus-AG/ifc-lite) uses it in its IFCX loader, viewer and IFC4 and IFC4.3 export.

A second evaluator in TypeScript, [`ts/`](ts/README.md), was written from the specification text and passes the v1.0
vectors but for booleans and the largest files. The same maintainer's tools wrote both, so no outside evaluator passes
the suite yet.

## Comments

Open an [issue](https://github.com/LTplus-AG/ifcx-param/issues), naming the document and section.

## Licence

Specification text CC BY 4.0, code MPL-2.0 ([LICENSE](LICENSE)); details in the
[overview](docs/README.md#licence).

## History

This work started in ifc-lite (pull requests up to LTplus-AG/ifc-lite#12756) and moved here on
2026-12-05 with its history. Issue and PR numbers in older commit messages refer to ifc-lite.
