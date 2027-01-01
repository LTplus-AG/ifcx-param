# ifcx-param: parametric building products for IFCX

Author: Louis Trümpler, maintainer of ifc-lite (an open-source IFC toolkit). The decisions here
are my current position and open to comment. Status: open draft, January 2027. It is not a finished
standard. "ifcx-param" is a working title, not a buildingSMART name. [Licence](#licence).

## What is proposed

A JSON format for parametric catalog products, such as a wall-hung basin or a pipe elbow. A
definition holds typed inputs with units, catalog tables, a formula language that is not executable
code, and geometry operations. It travels inside IFCX, the JSON encoding of IFC5, next to
precomputed meshes that a tool without an evaluator still shows. Two conforming evaluators should
give bit-identical numbers; a pinned fdlibm port ([ADR 0004](adr/0004-numeric-determinism.md))
defines the [elementary functions](../spec/types-numerics.md#elementary-functions), and a prose
transcription is not yet written.

ISO 16757 (in practice VDI 3805) already standardises most of this domain model for
building-services catalogues; ifcx-param is designed to evaluate without executable code and
carries its data in IFCX. The [comparison](proposal.md#iso-16757-and-vdi-3805) uses public
previews, tables of contents and papers only.

## What exists today

- [Normative text](../spec/README.md) for v1.0, as a draft: the wire schemas, the text grammar and
  lowering, types and numbers, builtins, value resolution, evaluation order and diagnostics with the
  error code registry, the op catalogue, transforms and generated identity, hashes and records, limits,
  and the settable attribute allowlist. Most parts have test vectors.
- A [reference evaluator](../rust/param/README.md) in Rust, released as `ifcx-param` 0.6.0 on
  [crates.io](https://crates.io/crates/ifcx-param) and, for JavaScript, on
  [npm](https://www.npmjs.com/package/ifcx-param) with [authoring tools](../npm/README.md#tools) for people and AI
  agents. It loads definitions and data packages and evaluates them. The Rust crate also meshes the result; booleans
  need a geometry kernel, which the program that uses it supplies. The [Python package](../python/README.md) is in the
  repository and not on PyPI.
- [Examples](examples/README.md): definitions, data packages and two IFCX files, with scripts
  that build them and recompute every hash and path from the file alone. Build and check share
  code, so a pass of these alone shows self-consistency only. The reference evaluator gives the same hashes
  and meshes for the [catalog example](examples/catalog-products.ifcx).
- [Reference definitions](../reference/README.md) with invented products: a vehicle charger, an
  expansion vessel and a non-return valve for a round duct. None was tested on real manufacturer data.
- IFC4 and IFC4.3 export of v1.0 products, by two programs: the [reference exporter](examples/tools/export-ifc.mjs),
  which writes from the stored geometry, and ifc-lite, which can also write swept solids with an evaluator.
  Their files for the catalog example pass the [checks of this repository](export-acceptance.md) and, run locally, the rules of
  buildingSMART's validation service. On 30 December 2026 the service itself passed 16 files of
  ifc-lite, four of them of the catalog example, for syntax, schema and normative rules, with warnings on industry practice
  ([ifc-lite's record](https://github.com/LTplus-AG/ifc-lite/blob/main/docs/guide/parametric-products.md#download-reference-files)).
  The other twelve are of the reference products, from a build before the release 0.60.0. The exports of the
  files that this repository publishes for those products, and the files of the reference exporter, have not been uploaded.
- [ifc-lite](https://github.com/LTplus-AG/ifc-lite), the first program that uses the format, reads, shows,
  evaluates and exports such files. The [website](https://param.ifclite.dev/) evaluates products in the browser.
- A second program, written from the sketch alone and not published, reproduced the embedded
  documents, pins (a definition's id, version and digest), hashes, stored-mesh paths and the v1.0
  flex cases (stored inputs with expected results). Its mesh agreement is weak evidence and its
  trigonometry was not pinned ([what was run](review-log.md)).
- Both IFCX files load in the IFC5 reference validator with 0 errors; it checks attribute values
  against schemas only.
- One evaluator runs the [conformance suite](../npm/README.md#conformance-suite), the reference evaluator
  [`rust/param`](../rust/param/README.md). There is no second one, no adopter beyond ifc-lite, no outside
  review and no legal review. The scripts' example evaluator covers a subset and does not conform.

v1.0 is not released. The exit records of its milestones, [M1a](milestones/m1a-exit.md),
[M1b](milestones/m1b-exit.md) and [M1d](milestones/m1d-exit.md), list what was open on the date each of them
states.

## What I ask

One question for the IFCX group: is procedural geometry (extrusion, revolution, boolean
difference) planned for the IFC5 core schema? If yes, I would map ifcx-param's records onto it.
If no, ifcx-param keeps its own optional record schema.

Two earlier questions are no longer asked. The answers below are my position as an IFCX contributor,
not a decision of the IFCX group, and the group has published no statement of either. When two files
in a federation inline different schemas for one key, the last layer wins; and a property that the
stock schemas (those buildingSMART publishes, such as `prop@v5a`, with `bsi::` keys) lack takes a
publisher key, such as `org.example::prop::NominalDiameter`. Separately, as ifcx-param's own choice,
every key uses the neutral prefix `ifcxparam::`; LTplus-AG controls that namespace until its
submission to buildingSMART in M6 ([ADR 0001](adr/0001-ifcx-extension-namespace.md)).

Nothing else is asked yet. Open, with no one asked: which buildingSMART group, if any, would
host this work.

## How to comment

Open an issue at [LTplus-AG/ifcx-param](https://github.com/LTplus-AG/ifcx-param/issues), naming the
document and section. Issues about the ifc-lite viewer or its tools belong to
[LTplus-AG/ifc-lite](https://github.com/LTplus-AG/ifc-lite/issues).

## Documents

Read first: the [proposal](proposal.md), the [spec sketch](spec-sketch.md) (not yet a
specification, but it governs where documents differ; terms in its
[glossary](spec-sketch.md#glossary)), the [examples](examples/README.md) and the
[export mapping](export-ifc4.md) with what an [export must pass](export-acceptance.md). The [host exchange contract](host-exchange.md) is a separate draft,
not part of v1.0. Background: the [decision records](adr/README.md),
[what was run](review-log.md), the [implementation plan for ifc-lite](implementation.md), the
[delivery plan](delivery-plan.md), the [authoring surfaces plan](authoring-plan.md) (draft) and
research on [Revit](research/01-revit-families.md), [GDL](research/02-gdl-pythonparts.md),
[BricsCAD](research/03-bricscad-autocad.md), [CATIA](research/04-catia-mcad-codecad.md),
[IFC5](research/05-ifcx-ifc-parametrics.md), [ifc-lite](research/06-ifclite-seams.md),
[content ecosystems](research/07-ecosystem-runtime.md), [ISO 16757](research/08-iso-16757-vdi-3805.md),
the [maths library experiment](research/09-maths-library-experiment.md), the
[ISO 16757 comparison](research/10-iso-16757-comparison.md) (partial),
[ETIM MC classes and xChange](research/11-etim-mc-classes-and-xchange.md), the
[bound on a frame's axes](research/12-frame-axis-bound.md) and the
[op cost weights](research/13-op-cost-weights.md).

## Releases

One specification, released in stages; the [spec sketch](spec-sketch.md#releases) gives each
construct's release.

| Release | Status | Covers |
|---|---|---|
| v1.0 catalog products | open draft with the most detail, implemented in the reference evaluator, not released | Sizes, catalog tables, ports, clearance envelopes, nested definitions, supplied meshes, stored geometry; IFC4 and IFC4.3 export |
| v1.1 hosted openings | direction; example files exist | Doors and windows that cut the wall they sit in, plan symbols, datums (named reference planes), child elements and mirrored copies |
| v1.2 layered and linear systems | direction | Walls and runs along a path, layer and profile sets, joins |
| v1.3 generative assemblies | direction | Railings, stairs and other products that repeat child elements |

## Licence

The specification text is licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The example tools and reference code are
MPL-2.0 ([LICENSE](../LICENSE)), subject to dependency review. The reference math library ports
MIT and Sun fdlibm code; its notices are in
[rust/param/src/math/NOTICE.md](../rust/param/src/math/NOTICE.md).

LTplus AG and Louis Trümpler, whichever of them holds the rights, dedicate the example files listed here, as far as we
made them, to the public under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/)
([text](../LICENSE-CC0-1.0.txt)). Anyone may copy, change and publish them, also in a product of their own and without
naming us. They are:

- in [examples/](examples/README.md): the definitions, data packages and IFCX files, and those in `expected/`, `host-exchange/`,
  `planned/` and `sheets/`, without the README files;
- in [reference/](../reference/README.md): the definitions, the catalogues and the files in `expected/`, without the README
  and the importer profiles with their schema;
- in the [website](../website/README.md): the definitions and IFCX files in `public/gallery/` and `public/examples/`, without
  `gallery.json`, the posters, the `.bin` files and the pictures;
- the copies of these files in the test vectors and in the npm and Python packages.

Most of these definitions still say `Apache-2.0` in their member `licence`, as do their copies inside IFCX files. CC0 applies to
them all the same. The member is part of each file's digest, so it changes when the files are next built. Many of the files
also name the output grant `ifcx-param-output-1.0`, which is to give no permission to extract catalogue fields
([ADR 0018](adr/0018-licence-and-output-grant.md)). For these files that is no limit: CC0 covers their catalogue fields too.

The example tools are code and stay MPL-2.0. So does every other test and data file that we made, such as the importer
profiles, the [evals](../evals/README.md) and the table [settable-attributes.json](../spec/settable-attributes.json),
and it may be passed on too. A document inside such a file that names a licence has that licence, as some invented
documents in the test vectors do. The table is generated from the EXPRESS files of buildingSMART; those files are not
covered and are not in this repository.

Parts from outside keep their licence, also inside an example file. The
[standard property sets](examples/tools/README.md) keep their [MIT licence](examples/tools/standard-sets.LICENSE.txt), and the
[ETIM notice](../reference/README.md) applies to the ETIM codes, wherever an example holds them. The links to
material classes name the Midas Heritage Dictionary of the Forum on Information Standards in Heritage, which is CC BY 3.0.
Links to other dictionaries, and sizes that an example takes from a published standard, come from there and are not covered.

The stock schemas are such a part. [catalog-products.ifcx](examples/catalog-products.ifcx) and
[casement-in-wall.ifcx](examples/casement-in-wall.ifcx) hold copies of a few short entries, and so do the IFCX
files in [reference/expected/](../reference/expected) and the [Python
package](../python/THIRD-PARTY.md#stock-schemas). CC0 does not cover them. They come from
[ifcx.dev](https://ifcx.dev): the `bsi::` ones from files by buildingSMART International, the `usd::` ones
from a file that names OpenUSD as its author. These files state no licence. The maintainer accepts that while
IFCX is alpha; it is not a permission from either ([ADR 0018](adr/0018-licence-and-output-grant.md)).
