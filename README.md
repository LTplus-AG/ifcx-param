# ifcx-param

[![CI](https://github.com/LTplus-AG/ifcx-param/actions/workflows/ci.yml/badge.svg)](https://github.com/LTplus-AG/ifcx-param/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/ifcx-param.svg)](https://crates.io/crates/ifcx-param)
[![npm](https://img.shields.io/npm/v/ifcx-param.svg)](https://www.npmjs.com/package/ifcx-param)
[![Licence: MPL-2.0](https://img.shields.io/badge/licence-MPL--2.0-blue.svg)](LICENSE)

An open draft of a format for parametric building products. One file holds a product's inputs, sizes, formulas and
geometry rules, and a program computes each variant from them. It travels inside IFCX, the JSON encoding of IFC5,
beside stored meshes that a program without an evaluator still shows.

Try it live at [param.ifclite.dev](https://param.ifclite.dev/) or start with the [overview](docs/README.md).

**Status:** v1.0 (catalogue products) and v1.1 (hosted openings, wall cuts and 2D plan views) are open drafts;
the rules can still change. This is not a finished standard and not a buildingSMART standard. It has had no outside
review and no legal review.

## Host add-ins

Open-source draft add-ins bring `ifcx-param` into four desktop authoring tools, all calling one shared Rust C ABI core
over the same evaluator and exact boolean kernel (`ifc-lite-ifcx-kernel`).

<table>
  <tr>
    <td width="50%"><a href="https://github.com/LTplus-AG/ifcx-param-revit"><img src="https://raw.githubusercontent.com/LTplus-AG/ifcx-param-revit/main/docs/images/revit-all-seven.png" alt="Seven parametric products imported as native Revit 2026 families" /></a></td>
    <td width="50%"><a href="https://github.com/LTplus-AG/ifcx-param-archicad"><img src="https://raw.githubusercontent.com/LTplus-AG/ifcx-param-archicad/main/docs/images/archicad-seven-products.png" alt="Seven parametric products imported as native Archicad 30 GDL parts" /></a></td>
  </tr>
  <tr>
    <td align="center"><sub><a href="https://github.com/LTplus-AG/ifcx-param-revit">Revit 2026</a>: native families, formulas and catalogue types</sub></td>
    <td align="center"><sub><a href="https://github.com/LTplus-AG/ifcx-param-archicad">Archicad 30</a>: native GDL library parts and 2D plan scripts</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="https://github.com/LTplus-AG/ifcx-param-blender"><img src="https://raw.githubusercontent.com/LTplus-AG/ifcx-param-blender/main/docs/images/blender-splitter-silencer.png" alt="Live Param Product panel in Blender 5.2 with Bonsai IFC sidebar" /></a></td>
    <td width="50%"><a href="https://github.com/LTplus-AG/ifcx-param-freecad"><img src="https://raw.githubusercontent.com/LTplus-AG/ifcx-param-freecad/main/docs/images/freecad-splitter-silencer.png" alt="Native FreeCAD App::Part with Sizes VarSet and Formulas spreadsheet" /></a></td>
  </tr>
  <tr>
    <td align="center"><sub><a href="https://github.com/LTplus-AG/ifcx-param-blender">Blender &amp; Bonsai</a>: live parameter controls and IFC4/IFC5 links</sub></td>
    <td align="center"><sub><a href="https://github.com/LTplus-AG/ifcx-param-freecad">FreeCAD 1.0+</a>: native <code>App::Part</code>, <code>VarSet</code> and parametric features</sub></td>
  </tr>
</table>

| Repository | Host | Integration levels | Licence |
| --- | --- | --- | --- |
| [LTplus-AG/ifcx-param-host-core](https://github.com/LTplus-AG/ifcx-param-host-core) | Shared Rust C ABI core (`ifcxp_host`) & Python binding | Shared engine | MPL-2.0 |
| [LTplus-AG/ifcx-param-revit](https://github.com/LTplus-AG/ifcx-param-revit) | Autodesk Revit 2026 | Level B, A, C | MPL-2.0 |
| [LTplus-AG/ifcx-param-archicad](https://github.com/LTplus-AG/ifcx-param-archicad) | Graphisoft Archicad 30 | Level B, A, C | MPL-2.0 |
| [LTplus-AG/ifcx-param-blender](https://github.com/LTplus-AG/ifcx-param-blender) | Blender 4.2+ & Bonsai | Level A | GPL-3.0-or-later |
| [LTplus-AG/ifcx-param-freecad](https://github.com/LTplus-AG/ifcx-param-freecad) | FreeCAD 1.0+ | Level B, A | LGPL-2.1-or-later |

## What is here

| Path | What |
|---|---|
| [docs/](docs/README.md) | The proposal, the spec sketch, the decisions and the state of each milestone |
| [spec/](spec/README.md) | The normative text, with schemas and test vectors |
| [docs/examples/](docs/examples/README.md), [reference/](reference/README.md) | Example products, all invented |
| [rust/param/](rust/param/README.md) | The reference evaluator, `ifcx-param` on crates.io |
| [npm/](npm/README.md) | The same for JavaScript without meshes, `ifcx-param` on npm, with authoring tools, an MCP server and the conformance suite |
| [python/](python/README.md) | The same for Python, without meshes for cuts and unions, not on PyPI yet |
| [website/](website/README.md) | The website at [param.ifclite.dev](https://param.ifclite.dev/) |

## Reference evaluator

It loads a definition and its data packages, checks them, evaluates a variant with its checks, ports and properties,
and meshes the geometry. Results are meant to be the same bits on every platform, which CI checks on x86_64,
aarch64 and wasm32. Booleans need a geometry kernel, which the program that uses it supplies.
[ifc-lite](https://github.com/LTplus-AG/ifc-lite) uses it in its IFCX loader, viewer and IFC4 and IFC4.3 export. No second
evaluator passes the suite yet.

## Comments

Open an [issue](https://github.com/LTplus-AG/ifcx-param/issues), naming the document and section.

## Licence

Specification text CC BY 4.0, code MPL-2.0 ([LICENSE](LICENSE)), example files CC0 1.0
([LICENSE-CC0-1.0.txt](LICENSE-CC0-1.0.txt)). Details, the parts from outside among them, are in the
[overview](docs/README.md#licence).

## History

This work started in ifc-lite (pull requests up to LTplus-AG/ifc-lite#12756) and moved here on
2026-12-05 with its history. Issue and PR numbers in older commit messages refer to ifc-lite.
