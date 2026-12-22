# Authoring surfaces: plan

Status: draft, December 2026. This plan says how people and LLM agents create and edit
definitions. The maintainer decided its questions D1 to D17 on 2026-12-07;
[ADR 0020][decided] records them and the [implementation plan](implementation.md#milestones) gives
the milestones. It changes no spec text. Paths not placed in this repository (for
example `packages/mcp`) are in [ifc-lite](https://github.com/LTplus-AG/ifc-lite).

**Decided** ([Sequencing](#5-sequencing)): a wasm build of `ifcx-param` with a small document API
moves forward, and read-only MCP tools and editor diagnostics are built on it by M1a. Graph, table
editor and publish stay in M5.

**2026-12-10.** M1a ships the wasm document API (D1, D16), compound units and
`unsupported` (D15), and expression offsets through typing and evaluation (D5) in 0.3.0.

## Starting point

- The stored form is a JSON document. A source document (`form: source`) holds expressions as
  `=`-prefixed strings in the [text grammar](../spec/grammar-and-lowering.md); a canonical one
  holds the AST ([ADR 0020](adr/implementation/0020-authoring-surfaces.md)). The JSON source
  form, with its expression strings, is the text form for whole definitions ([D17][decided]).
- Member lists are closed ([wire schemas](../spec/wire-schemas.md#unknown-members)), so editor
  state (graph layout, comments) has no place in a definition. The few members that take free
  JSON, `ui` members other than `enabled` and `visible` among them, are provisional.
- `rust/param` lowers, types, evaluates and prints expressions (M0). A load error carries a
  crate code (`leadingZero`, finer than the registry's, which here is `load`). Errors in text, and
  typing and evaluation errors on nodes lowered from text, carry a span in UTF-16 code units of
  the expression string (`Error::span`, `EvalError::span` in `rust/param/src/expr`). A failure
  read from a derived value keeps that value's path instead. The printer writes SI:
  `= depth - 2mm` prints as `= depth - 0.002 m`. The crate also loads and evaluates the slice
  subset of a definition (b0, #27), in source or canonical form through its `document` module,
  which also describes and flexes it.
- ifc-lite links the crate into `@ifc-lite/wasm` at M0.5; this repository's kernel-free npm
  package follows at M1a ([publishing](implementation.md#publishing-the-crate)). The tools here
  need the npm package, since this repository must not depend on ifc-lite. The document API is
  one Rust module in `ifcx-param` that the npm package exposes at M1a ([D16][decided]); the bindings
  crate only wraps it. The definition editor in ifc-lite uses the npm package too.
- [Error codes](../spec/error-codes.md) is the stable code registry;
  [Evaluation order and diagnostics](../spec/evaluation.md#diagnostics) gives the diagnostic shape
  and field paths such as `#/representations/0/ops/1/depth`. A field path names a member, never a
  position inside an expression; a diagnostic there adds start and end offsets in the
  expression text, in UTF-16 code units ([D5][decided]).
- Definitions carry their own tests: flex cases (`flex`, [spec sketch](spec-sketch.md#flex-cases))
  with input values and the derived values, checks or error code they must produce.
- PARAM-O compiles a graph one way to GDL, and the two drift once someone edits the GDL
  ([research 02](research/02-gdl-pythonparts.md)). Every surface below reads and writes the
  stored form.
- Authoring time is not measured ([proposal](proposal.md#what-v10-does-not-do-and-what-it-costs)).
  Criterion 6 of [Before a formal submission](proposal.md#before-a-formal-submission) needs it.

## 1. Users and jobs

| User | Jobs | Surfaces they need |
|---|---|---|
| Manufacturer content author | Turn a data sheet or MC data into a definition; add rows; write flex cases; publish a version | Text form with diagnostics, table editor, preview, flex cases; an LLM draft to start from |
| BIM user | Place a product, pick a row, flex inputs, see checks fail, drag a dimension | Flex panel, grips (v1.1); never the text form |
| Developer | Integrate the evaluator, script batch generation, debug a failing case | Crate and npm API, CLI, readable diagnostics |
| LLM agent (MCP host or chat) | Draft a definition from a spec sheet, fix it from diagnostics, flex it, answer "why does this fail" | MCP tools with structured input and output, examples, a skill file |
| Reviewer | Check a draft before it is published: what changed, do the cases pass, what does it look like | Diff by field path, flex case report, preview; the publish confirmation (M5) |

## 2. Human editing

### Text form

What an author sees: the JSON document, with

- **Schema completion and checks** from `spec/schemas/definition-source-1.schema.json`. Any JSON
  Schema aware editor (VS Code, CodeMirror with a JSON Schema plugin) gives this today, with no
  crate.
- **Live diagnostics** from the crate: one call that loads the document and returns every
  diagnostic with its code (none for a check that is false) and, where the spec gives one, its field
  path (`check` for a failed check), plus, for an error inside an expression, its start and end
  offsets in UTF-16 code units ([D5][decided]). The crate returns a span with each diagnostic
  ([D12][decided]).
- **Hover**: the type and dimension of an expression or name (`length`, `{"m": 1}`), the
  input's `displayUnit`, and for a derived value its value at the defaults. Needs the typechecker
  and, for values, the evaluator.
- **Formatting**: whitespace and key order only, and never the spaces around a `/` after a unit:
  text takes compound units, so `1 l/s` is one litre per second and `1 l / s` divides by `s`
  ([D15][decided]). Reprinting an expression through the AST would replace the author's units with
  SI, as above. A printer option writes a quantity in a preferred unit (the input's `displayUnit`,
  or mm for lengths) and keeps it only if it lowers to the same node ([D4][decided]).

The editor checks after a pause in typing (about 300 ms), in a worker, so typing never waits on
the crate.

Vehicle: a wasm build of the crate behind a small JavaScript API, used in the browser and in
Node. An LSP server is a thin wrapper on the same API and follows only if authors ask for desktop
editors ([D3][decided]).

Exists in ifc-lite: CodeMirror 6 in `apps/viewer/src/components/viewer/CodeEditor.tsx`
(JavaScript mode, schema-driven completions, LLM edits applied through
`planScriptEditorChanges`), and the script repair loop in `apps/viewer/src/lib/llm/repair-loop.ts`.
A definition editor reuses the editor shell with JSON mode and a lint source fed by the wasm
check.

### Flex panel (v1.0, M1d)

Inputs grouped and ordered by `ui`, enum and `allowed` choices as pickers, a table's rows as a
picker, checks shown as pass or fail with their message, `ui.visible` and
`ui.enabled` evaluated live. Needs the evaluator. Exists in ifc-lite: `PropertiesPanel.tsx`,
`PropertyEditor.tsx` and the `properties/` cards under `apps/viewer/src/components/viewer/`;
diagnostics reach the property panel per [ADR 0021](adr/implementation/0021-runtime-ownership-and-performance.md).

### Grips (v1.1, M2)

A labelled dimension (a datum `offset` whose `by` is one input) gets a grip
([ADR 0002](adr/0002-declarative-core-and-datums.md)). Drag previews outside composition and
commits one layer on release ([ADR 0021](adr/implementation/0021-runtime-ownership-and-performance.md)).
Exists in ifc-lite: `tools/GizmoOverlay.tsx`, `tools/WallEndpointOverlay.tsx` (drag, one edit on
release) and `apps/viewer/src/components/viewport-ui/scene/primitives/Handle.tsx`. A grip snaps to the input's `step` and
stops at its `range`.

### Table editor (M5)

A grid over a table's rows and a data package's rows, typed by column role, with CSV paste in and
out. Rows are plain JSON, so a grid needs the schema and the row checks only, not the evaluator.
It moves earlier only if M1b shows that hand-edited rows are the bottleneck ([D7][decided]).

### Node graph (M5)

`@ifc-lite/flow` stores a `FlowDocument` (`packages/flow/src/document.ts`) with node positions,
serialised as `*.flow.json`; nothing converts it to or from code. An ifcx-param graph maps AST
nodes and ops to flow nodes, writes the definition, and reads it back. Layout cannot live in the
definition (closed members), so it goes in a sidecar keyed by field path, and for a node inside
an expression by that path plus the node's path in the lowered AST ([D5][decided]).
Expressions the graph cannot show well stay as text nodes (ADR 0020). Round-trip test: every
example, read into the graph and written out, gives the same canonical digest.

## 3. LLM editing

### The loop

1. Read the task (a data sheet, a sentence, a failing case) and one or two similar examples.
2. Draft a source document.
3. Check it; read diagnostics (code, field path, hint).
4. Fix by field path; repeat 3 until clean.
5. Write flex cases from the data sheet's stated sizes; run them.
6. Flex at a few input sets; read the geometry summary.
7. Hand the document and the case report to a person. The agent never publishes.

### MCP tools

The tool functions and a standalone server are in this repository's npm package, and ifc-lite
`packages/mcp` registers the same functions from that package ([D2][decided]). Pattern from the IDS authoring tools
in `packages/mcp/src/tools/ids-authoring.ts`: the document travels in the call ([D14][decided]), a
batch of edits applies all or nothing, a refusal returns each problem with a path, and no tool is
`mutate`. Tools that return a pass or fail verdict (`param_check`,
`param_cases`) take scope `validate`, as `ids_lint` does; the rest take `read`. These tools touch no model and no network.

| Tool | Input | Output |
|---|---|---|
| `param_examples` | `query?`, `id?` | list of `{id, kind, class?, language, draft, summary}` from `docs/examples`; `draft` marks releases the tools do not evaluate. With `id`, that document as stored |
| `param_check` | `doc` (JSON or string) | `{ok, diagnostics, warnings?, summary: {inputs, derived, ops, cases}}`; each entry `{diagnostic, span?, start?, end?, message?, hint?}`, with `diagnostic` exactly as [Diagnostics](../spec/evaluation.md#diagnostics) defines it |
| `param_edit` | `doc`, `ops` (RFC 6902 JSON Patch; a root field path with its leading `#` dropped is a patch pointer), `check?` (default true) | `{doc, applied}` and, unless `check` is false, the check result; a patch that fails to apply changes nothing |
| `param_flex` | `doc`, `values?`, `context?`, `row?` | `{derived, checks, properties, outputs, diagnostics, warnings?}` |
| `param_cases` | `doc` | `summary` with the counts of all cases; per case `{index, pass, expected, actual}` |
| `param_preview` | `doc`, `values?`, `context?`, `row?` | per representation: ops by field path (and `id` where set), record count, axis-aligned bounds in mm, material partition; no mesh; `warnings?` as `param_flex` |
| `param_explain` | `code`, `location?` | registry row, repair hint, spec link, a minimal failing and fixed fragment |
| `param_print` | `doc`, `form` (`source` or `canonical`) | the document in that form, with digest for canonical |
| `param_pin` | `doc`, `path` to a pin or digest member | the digest of the referenced definition, data package or mesh, read from the document or a local bundle |

A tool given a definition with a member past what it covers returns `ok: false` and the members
under `unsupported`, in place of its result. The registry code
[`unsupported`](../spec/error-codes.md#not-implemented) names this ([D15][decided]). It is not
reported as a document failure and has no error kind, so these members are not `diagnostics`.

`span` comes with the document loader's spans ([D12][decided]). An error inside an expression
carries `pointer`, `start` and `end` now; other diagnostics carry a field path only.

A catalog row that two packages hold, two versions of one package included, returns `rowAmbiguous`
with the candidates. No tool takes a version argument yet, so the caller gives a bundle that holds
only the package meant.

A result holds at most 1 MiB of JSON besides the document it returns. A longer one is cut: `ok` and
the total counts are those of the whole, and `truncated` names each list that was cut with its total.

Not listed on purpose: `param_publish`. ADR 0020 puts publish in M5 behind human confirmation in
the host, with id, version and digest shown, and later a signature. Until then the tools write
nothing. Placing an instance into a loaded model comes at M1d and goes through ifc-lite's existing
draft layer tools (`create_draft_layer`, `draft_apply_ops`), which already require `mutate` and are
hidden by `--read-only` (`packages/mcp/src/tool-catalog.ts`); it never publishes ([D9][decided]).

`param_preview` works from evaluation records, so it needs no kernel: bounds follow from the
records, as an upper bound where a `difference` removes material; a `mesh` op's bounds come
from the embedded mesh it names. A rendered image needs the
ifc-lite kernel adapter and comes later.

### What helps an LLM and what hurts

| Helps | Hurts | Mitigation |
|---|---|---|
| Units in the text (`900 mm`, `2mm`), checked dimensions | `1` is an integer and `1.0` dimensionless; no exponents; no leading `0` (`012`) | hint by code and member ([D11][decided]), with the message naming the error; examples in the skill |
| Small grammar, no statements; iteration only through the `repeat` op | Defaults and ranges are typed literals (`{"q": "900", "u": "mm"}`), not expression text, so two notations for one quantity | Skill states the rule; the check names the member ([D13][decided]) |
| Stable codes and field paths | Op pointers use array indices (`/representations/0/ops/3`), which shift when an op is inserted; a diagnostic inside a used definition (`handle:sash1#/inputs/projection`) names a member of another document | `param_edit` applies a batch in order; the agent re-reads paths after a check and edits the used definition or the binding a nested diagnostic names ([D6][decided]) |
| Flex cases as built-in tests | Digests and pins cannot be written by hand | `param_pin` computes them |
| Closed member lists: a typo is an error, not ignored | The id grammar rejects `frame-width` | The hint for that member names the grammar |
| Error messages are free text, so tools may add hints | Free text differs between tools | Evals score on code and path, not message |

### Corpus, skill and evals

- **Corpus**: the definitions and data packages in `docs/examples` and the lowering, numerics and
  resolution vectors in `spec/vectors`. The project writes a one-paragraph spec sheet for each
  example, with no manufacturer data ([D8][decided]).
- **Skill**: [`npm/skills/ifcx-param/SKILL.md`](../npm/skills/ifcx-param/SKILL.md), with the loop,
  the notation rules above, the tool list and two worked examples, all run through the tools by a
  test. It ships in the npm package. ifc-lite's `.claude/skills/use-ifclite` links to it rather than
  copying it.
- **Evals** ([`evals/`](../evals/README.md)), run on demand and when the skill, the tool schemas or the
  registry change, not per PR:
  - author the lever handle (M1a scope) from its spec sheet; the basin, the elbow and the
    silencer once M1b evaluates tables, `lookup` and ports; the casement and the door (v1.1)
    once M2 evaluates them;
  - add one feature to an example (a mullion shown above 1200 mm, a new row);
  - repair a seeded error set (one per registry code that a definition can raise in the evaluated
    release);
  - explain a failing case.

  A task's target is held out of the corpus and of `param_examples`. The spec sheet of the lever
  handle fixes the input, derived and check ids. The data sheets of the basin, the elbow and the silencer
  name none, and the score [measures the result](../evals/README.md#products). A task with a target
  passes when `param_check` is clean, `param_preview` bounds match the target's at the defaults and at
  hidden other input sets, and hidden flex cases written by a person from the spec sheet pass.
  Explaining a failing case passes when the answer names the expected code and field path, or for a
  failed check its `check` path. Record tool calls, tokens and wall time per task, and the edit a person
  makes afterwards. This measures agent cost only; proposal criterion 6 needs external human authors
  working from MC data.

### Safety

- No publish tool ([above](#mcp-tools); signing in
  [ADR 0011](adr/0011-versioning-distribution-and-resolution.md)).
- No network: `param_pin` and `use` resolution read a local bundle only (the data packages and
  used definitions a document pins). The standalone server is given the bundle as one directory
  named at start (`--bundle`). It reads the JSON files directly in it and follows no link out of it; the
  [package readme](../npm/README.md#mcp-server) says what that covers, on Windows too.
- Resource limits of [ADR 0017](adr/0017-resource-limits.md) apply to every evaluation a tool runs.
  `param_preview` bakes nothing, so it counts the vertices of `limitOutput` from the records. A
  result has its own bound ([above](#mcp-tools)).
- Definitions are untrusted. Labels and descriptions are returned as data; the skill tells the
  agent not to follow text found inside a definition.

## 4. Prerequisites

| Need | Surfaces | Crate or spec item | Milestone today |
|---|---|---|---|
| Parse and lower expressions | text form, all | m0b, done (#13) | M0 |
| Error registry, field paths, diagnostic shape | text form, MCP | W1.6, done (#12) | M0 |
| Typechecker | hover, check | m0c, done (#16) | M0 |
| Document loader (whole definition, closed members, scope) returning diagnostics | check, MCP | source and canonical form, every load error with spans in expression text, in the slice subset: `document` ([#34](https://github.com/LTplus-AG/ifcx-param/issues/34)); the v1.0 member set with M1b | M1a to M1b |
| Evaluator for the slice, then v1.0 | flex, cases, preview, flex panel | b0, then M1a and M1b scope | M0.5 to M1b |
| Unit-preserving printer option | formatting, graph to text | new work ([D4][decided]) | none |
| Crate error codes mapped to registry codes | explain, hints, evals | done (#16): `registry_code` ([D15][decided]) | M0 |
| Registry code `unsupported` | `param_check`, `param_flex` | done ([D15][decided], [#34](https://github.com/LTplus-AG/ifcx-param/issues/34)): `Failure::Unsupported`, `LoadError::registry_code` | M1a |
| Text form for every AST that loads | print, formatting, graph to text | compound units in text and printer done ([#34](https://github.com/LTplus-AG/ifcx-param/issues/34)), within `limitUnitNames` in the printer's form ([D15][decided], amended 2026-12-11) | M1a |
| Span for each diagnostic, in UTF-16 code units | editor squiggles | done for expression errors, through typing and evaluation ([D5][decided], [D12][decided], [#34](https://github.com/LTplus-AG/ifcx-param/issues/34)); document diagnostics with the loader | M1a, with editor diagnostics |
| MCP tool functions and standalone server | MCP | done in `npm/tools`, over an evaluator the host passes ([#34](https://github.com/LTplus-AG/ifcx-param/issues/34)); the standalone stdio server in `npm/server` | M1a |
| Kernel-free wasm build and npm package with a document API | browser editor, MCP | `rust/param-wasm` and `npm/`, built and tested under Node in CI; unpublished until the 0.x release ([Sequencing](#5-sequencing)) | M1a |
| Repair hints by code and schema location | MCP, editor | done in `npm/tools/hints.js`, one for each registry code ([D11][decided]); moving them to the crate is open | M1a |
| Kernel adapter | rendered preview, flex panel geometry | b0-i in ifc-lite | M0.5 |
| Signing, index | publish | distribution work | M5 |

## 5. Sequencing

Decided ([D1][decided]), sized on the implementation plan's scale: bindings (M), document loader
(M), MCP tools (M), skill and evals (S), CodeMirror lint with source spans (S to M).

1. M1a: JavaScript bindings (wasm-bindgen) in a separate, unpublished bindings crate here,
   built on the existing wasm32-unknown-unknown CI step. They expose per-expression lowering and typing, crate codes mapped to
   registry codes, and `explain`.
   Enough for `param_explain`, `param_examples` and a syntax lint of expression strings; checking
   names needs the loader's scope.
2. M1a, on those bindings: the document loader and `flex` over the slice evaluator;
   `param_check`, `param_edit`, `param_print`, `param_flex`, `param_cases`, `param_preview`,
   `param_pin`, and whole-document lint, each covering what the loader and evaluator cover (the
   slice at first, v1.0 at M1b). A member past that scope is refused as
   [unsupported](#mcp-tools), never passed silently.
3. M1a: the npm package published as 0.x; the tools in a standalone MCP server and registered in
   ifc-lite `packages/mcp`; CodeMirror diagnostics in ifc-lite; the skill; the first eval run
   (lever handle). Full v1.0 evals at M1b.
4. M1d: flex panel, as planned; instance placement tools ([D9][decided]).
5. M5: node graph, table editor, publish with confirmation, as planned.

Reason: the tools and the editor need the same wasm document API, and the kernel-free npm package
was already planned; moving it earlier costs the API, not new scope. Read-only tools add no write
path, so ADR 0020's safety condition holds. Agent drafts are the cheapest way to test the notation
and the diagnostics before v1.0 is announced and codes are frozen.

[decided]: adr/implementation/0020-authoring-surfaces.md#decisions-d1-to-d17
