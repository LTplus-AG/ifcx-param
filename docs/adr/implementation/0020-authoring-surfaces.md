---
status: accepted
date: 2026-12-23
decision-makers: Louis Trümpler
---

# Authoring surfaces round-trip through the stored form

**Release:** v1.0 for the text form and the flex panel (M1d). Read-only MCP tools and editor
diagnostics by M1a. Grips from datums with v1.1. The node graph round trip, MCP publish and the
table editor ship in M5, after v1.0.


## Context and Problem Statement

PARAM-O compiles one way to GDL, so the graph and the script drift
([research 02](../../research/02-gdl-pythonparts.md)). ifc-lite has a node graph
(`@ifc-lite/flow`) and viewer grips ([research 06](../../research/06-ifclite-seams.md)), and
MCP tools (`packages/mcp`). An automated MCP client that can
publish definitions is a write path into everyone's supply chain.

## Considered Options

* Several surfaces that all read and write the stored definition document
* One primary surface that compiles to the stored form

## Decision Outcome

Chosen option: "several surfaces over the stored form", none a source of truth. A source
document (`form: source`) holds expressions as `=`-prefixed text in the normative grammar.
A canonical document (`form: canonical`) holds the AST, and digests are over it
([0003](../0003-expression-language-units-and-geometric-types.md),
[lowering](../../../spec/grammar-and-lowering.md#lowering)). Tools canonicalise on publish.

* **Text form**: expressions in the normative grammar, which lower to one AST and print back from
  it. A whole definition's text form is the JSON source document (D17).
* **Node graph** in `@ifc-lite/flow` with geometry nodes. It round-trips; it is not
  compile-only.
* **Viewer**: a flex panel (inputs, rows, checks) laid out by the `ui` block
  ([0007](../0007-types-instances-variant-tables-and-parameter-identity.md)). A table
  editor (M5) edits the rows of a definition's tables and of data packages. From v1.1, datums
  and labelled dimensions ([0002](../0002-declarative-core-and-datums.md)) give grips: a
  datum `offset` whose `by` is a single input reference gets a grip that edits that
  input. There is no separate handle declaration.
* **MCP tools**: create, flex and validate definitions. The tools of M1a are read-only:
  they write nothing (D1, D2). The proposed MCP publish call requires human
  confirmation in the host application, with the definition id, version and document digest shown,
  and an automated MCP client could not confirm its own request. The runtime that would enforce this
  is unbuilt. Once signing ships with the distribution work (M5), the same publish also needs the
  publisher's signature, like every other publish path. v1.0 has no signing
  ([0011](../0011-versioning-distribution-and-resolution.md)).

### Decisions D1 to D17

Decided by the maintainer on 2026-12-07. The [authoring surfaces plan](../../authoring-plan.md)
gives their context.

**2026-12-10.** M1a ships the wasm document API (D1, D16), compound units and
`unsupported` (D15), and expression offsets through typing and evaluation (D5) in 0.3.0.
The [M1a tracker](https://github.com/LTplus-AG/ifcx-param/issues/34) holds the work.

**2026-12-11.** D15's registry code `unsupported` has no error kind: a tool reports it apart from
its diagnostics, and it claims validity only as far as the implementation checked
([error codes](../../../spec/error-codes.md#not-implemented)). D15 reads: every AST that loads
has a text form within `limitUnitNames`, that is, when each quantity literal's dimension fits in
`limitUnitNames` (64 today) unit names in the printer's form. A literal past that keeps loading
([L1](../../../spec/limits.md#decisions) unchanged; loading bounds its exponents only by
`limitExponent`), and the printer reports `NoTextForm` for it.

**2026-12-11.** D5's offsets, and D12's span for an error inside an expression, count UTF-16 code
units of the expression string, as JavaScript and CodeMirror do, not bytes or characters. The
crate sets a span on each node lowered from text, and typing and evaluation errors carry the span
of the innermost node that has one, except a failure read from a derived value, which keeps that
value's path. D12's span for other document diagnostics is still open.

**2026-12-19.** D2 and D16: in ifc-lite, the MCP tools and the definition editor use the npm package
`ifcx-param` directly, not the `ifcx-param` export of `@ifc-lite/wasm`. That export only evaluates
and bakes, and giving it the document API too would add a second set of bindings to maintain. The
viewer loads the npm package's wasm only when the editor opens. Both builds come from the same
crate, and a check in ifc-lite keeps the npm version equal to the crate version it pins.

| # | Decision |
|---|---|
| D1 | The wasm build and its document API (check, explain, print, flex) move up from M1d: JavaScript bindings, the document loader and `flex` at M0.5 (M1a since 2026-12-10), the npm package at M1a as 0.x |
| D2 | The MCP tool functions and a standalone server are in this repository's npm package; ifc-lite `packages/mcp` registers the same functions from that package ([M1a integration](../../implementation.md#publishing-the-crate); amended 2026-12-19). This repository keeps no ifc-lite dependency |
| D3 | Editor support is a wasm library with a JavaScript API; an LSP wrapper only on request |
| D4 | The printer gets an option that writes a quantity in the input's `displayUnit`, or mm for lengths, and keeps it only if it lowers to the identical node |
| D5 | Node graph layout is in a sidecar keyed by field path, outside the definition; a node inside an expression is keyed by its field path plus its path in the lowered AST. A diagnostic inside an expression is located by its field path and start and end offsets in UTF-16 code units of the expression text (amended 2026-12-11) |
| D6 | Edit tools take RFC 6902 JSON Patch on root field paths; revisited if evals show index errors |
| D7 | The table editor stays in M5 unless M1b shows that hand-edited rows are the bottleneck |
| D8 | The project writes the spec sheets for the evals, with no manufacturer data |
| D9 | Tools that place a definition's instance in a loaded model come at M1d, through ifc-lite's draft layer tools, and never publish |
| D10 | This record is amended once the choices are made, not before |
| D11 | Repair hints are keyed by registry code and the failing member's schema location (`load` at `/inputs/*/range`, for example), kept with the [error code registry](../../../spec/error-codes.md) and returned by the crate; a tool keeps its own until they exist. The hints add no registry codes |
| D12 | The crate returns a span with each diagnostic, in UTF-16 code units for an error inside an expression (amended 2026-12-11); the JavaScript side maps field paths instead if that proves costly |
| D13 | The source form takes no expression text for defaults, ranges and steps until evals show that the two notations cost errors; the skill and the checks name the rule |
| D14 | Tools take the document inline; an in-memory handle only if evals show that the token cost matters |
| D15 | The crate keeps its finer error codes, each mapped to exactly one registry code; tools show the registry code. The printer's `NoTextForm` stays internal, and every AST that loads must have a text form, within `limitUnitNames` (amended 2026-12-11). The expression grammar is to accept a compound unit on a quantity literal (`2 m3/s`), so that text and JSON cover the same ASTs. Written with no space around `/` it is one unit, so `1 l/s` is one litre per second; `1 l / s` divides by the name `s`. A new registry code `unsupported` is to be added, meaning that the document is valid but this evaluator does not implement the construct yet. It is not reported as a document failure; its registry kind is none ([error codes](../../../spec/error-codes.md#not-implemented)), and it claims validity only as far as the implementation checked (amended 2026-12-11). Both are M1a work. The first one's PR also adds a dated amendment to [0003](../0003-expression-language-units-and-geometric-types.md) and [lowering rule 6](../../../spec/grammar-and-lowering.md#lowering), which keep compound units out of expression text today, and updates the vectors that pin that. The change is not only an addition: unspaced `<numeral> <unit>/<name>`, where the name is a declared name that is also a unit (`1 l/s` with an input `s`), is a division today. Crates on either side of it give different ASTs and digests for that text, and the 0003 amendment must say so |
| D16 | The document API is one Rust module in the crate, which the npm package wraps. `@ifc-lite/wasm` links the crate from crates.io to evaluate and bake. ifc-lite pins one version for the crate and the npm package (amended 2026-12-19) |
| D17 | The text form for whole definitions is the JSON source form with `=` expression strings; no separate syntax unless evals show that JSON is the barrier |

### Consequences

* Users pick a surface without locking content to it.
* Human authors and agents try the notation and the diagnostics before v1.0 is announced. The npm
  package is public as 0.x from M1a, so its API may break between minor versions.
* Once the confirmation step is built and tested, an MCP publish would need a person's
  approval.
* Every language feature needs a representation on every surface. The graph may show some
  expressions as text nodes.
