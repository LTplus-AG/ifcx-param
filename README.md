# ifcx-param

A draft open standard for parametric building products carried in IFCX, the JSON encoding of
IFC5, with a reference evaluator and a conformance suite. Start with the
[overview](docs/README.md) or try it live at [param.ifclite.dev](https://param.ifclite.dev/) (`website/`).

## Reference evaluator

`rust/param` holds `ifcx-param`, the reference evaluator. Today it lowers, types and evaluates
expressions; the plan lists what lands in each milestone. [ifc-lite](https://github.com/LTplus-AG/ifc-lite) integrates it in
its IFCX loader, viewer and IFC export.

## Licence

Specification text CC BY 4.0, code MPL-2.0 ([LICENSE](LICENSE)); details in the
[overview](docs/README.md#licence).

## History

This work started in ifc-lite (pull requests up to LTplus-AG/ifc-lite#12756) and moved here on
2026-12-05 with its history. Issue and PR numbers in older commit messages refer to ifc-lite.
