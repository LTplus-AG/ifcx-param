# Authoring surfaces: plan

Status: draft for review, December 2026. This plan proposes how people and LLM agents create and
edit definitions. It changes no milestone, ADR or spec text; the owner decides, and a decision
lands in [ADR 0020](adr/implementation/0020-authoring-surfaces.md) and the
[implementation plan](implementation.md#milestones). Paths not placed in this repository (for
example `packages/mcp`) are in [ifc-lite](https://github.com/LTplus-AG/ifc-lite).

**Recommendation**, argued in [Sequencing](#5-sequencing): move a wasm build of `ifcx-param`
with a small document API forward, and build read-only MCP tools and editor diagnostics on it by
M1a. Graph, table editor and publish stay in M5.

## Starting point

- The stored form is a JSON document. A source document (`form: source`) holds expressions as
  `=`-prefixed strings in the [text grammar](../spec/grammar-and-lowering.md); a canonical one
  holds the AST ([ADR 0020](adr/implementation/0020-authoring-surfaces.md)). ADR 0020 names a
  text form for whole definitions too; no such syntax is specified, so this plan treats the JSON
  source form, with its expression strings, as that text form ([D17](#6-open-decisions)).
- Member lists are closed ([wire schemas](../spec/wire-schemas.md#unknown-members)), so editor
  state (graph layout, comments) has no place in a definition. The few members that take free
  JSON, `ui` members other than `enabled` and `visible` among them, are provisional.
- `rust/param` lowers expression text to the AST and prints it back (m0b, #13). Its errors carry
  a crate code (`leading-zero`, finer than the registry's) and a byte offset into the expression
  string (`Error` in `rust/param/src/expr/mod.rs`). The printer writes SI: `= depth - 2mm` prints
  as `= depth - 0.002 m`. Typing (m0c) and evaluation (b0, M0.5) do not exist yet.
- ifc-lite links the crate into `@ifc-lite/wasm` at M0.5; this repository's kernel-free npm
  package follows at M1d ([publishing](implementation.md#publishing-the-crate)). The tools here
  need the npm package, since this repository must not depend on ifc-lite ([D16](#6-open-decisions)).
- Open PR #12 adds `spec/error-codes.md` (a stable code registry) and `spec/evaluation.md`
  (the diagnostic shape and field paths such as `#/representations/0/ops/1/depth`). A field path
  names a member, never a position inside an expression.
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
  diagnostic with its code and field path (none for a failed check), plus, for an expression
  error, the byte offset inside the string. A field path becomes a source range by [D12](#6-open-decisions).
- **Hover**: the type and dimension of an expression or name (`length`, `{"m": 1}`), the
  input's `displayUnit`, and for a derived value its value at the defaults. Needs the typechecker
  and, for values, the evaluator.
- **Formatting**: whitespace and key order only. Reprinting an expression through the AST would
  replace the author's units with SI, as above. A printer option that writes a quantity in a
  preferred unit (the input's `displayUnit`, or mm for lengths) and keeps it only if it lowers to
  the same node would fix that ([decision D4](#6-open-decisions)).

The editor checks after a pause in typing (about 300 ms), in a worker, so typing never waits on
the crate.

Vehicle: a wasm build of the crate behind a small JavaScript API, used in the browser and in
Node. An LSP server is a thin wrapper on the same API and can follow if authors ask for desktop
editors ([D3](#6-open-decisions)).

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
out. Rows are plain JSON, so a grid needs the schema and the row checks only, not the evaluator
([D7](#6-open-decisions)).

### Node graph (M5)

`@ifc-lite/flow` stores a `FlowDocument` (`packages/flow/src/document.ts`) with node positions,
serialised as `*.flow.json`; nothing converts it to or from code. An ifcx-param graph maps AST
nodes and ops to flow nodes, writes the definition, and reads it back. Layout cannot live in the
definition (closed members), so it goes in a sidecar keyed by field path ([D5](#6-open-decisions)).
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

Pattern from the IDS authoring tools in `packages/mcp/src/tools/ids-authoring.ts`: the document
travels in the call, a batch of edits applies all or nothing, a refusal returns each problem with
a path, and no tool is `mutate`. Tools that return a pass or fail verdict (`param_check`,
`param_cases`) take scope `validate`, as `ids_lint` does; the rest take `read`. These tools touch no model and no network.

| Tool | Input | Output |
|---|---|---|
| `param_examples` | `query?`, `id?` | list of `{id, kind, class?, language, draft, summary}` from `docs/examples`; `draft` marks releases the tools do not evaluate. With `id`, that document as stored |
| `param_check` | `doc` (JSON or string) | `{ok, diagnostics, summary: {inputs, derived, ops, cases}}`; each entry `{diagnostic, offset?, message?, hint?}`, with `diagnostic` exactly as PR #12 defines it |
| `param_edit` | `doc`, `ops` (RFC 6902 JSON Patch; a root field path with its leading `#` dropped is a patch pointer), `check?` (default true) | `{doc, applied}` and, unless `check` is false, the check result; a patch that fails to apply changes nothing |
| `param_flex` | `doc`, `values?`, `context?`, `row?` | `{derived, checks, properties, outputs, diagnostics}` |
| `param_cases` | `doc` | per case `{index, pass, expected, actual}` |
| `param_preview` | `doc`, `values?` | per representation: ops by field path (and `id` where set), record count, axis-aligned bounds in mm, material partition; no mesh |
| `param_explain` | `code` | registry row, spec link, a minimal failing and fixed fragment |
| `param_print` | `doc`, `form` (`source` or `canonical`) | the document in that form, with digest for canonical |
| `param_pin` | `doc`, `path` to a slot default | the digest of the referenced definition, read from a local bundle |

Not listed on purpose: `param_publish`. ADR 0020 puts publish in M5 behind human confirmation in
the host, with id, version and digest shown, and later a signature. Until then the tools write
nothing. Placing an instance into a loaded model goes through ifc-lite's existing draft layer
tools (`create_draft_layer`, `draft_apply_ops`), which already require `mutate` and are hidden
by `--read-only` (`packages/mcp/src/tool-catalog.ts`).

`param_preview` works from evaluation records, so it needs no kernel: bounds follow from the
records, as an upper bound where a `difference` removes material; a `mesh` op's bounds come
from the embedded mesh it names. A rendered image needs the
ifc-lite kernel adapter and comes later.

### What helps an LLM and what hurts

| Helps | Hurts | Mitigation |
|---|---|---|
| Units in the text (`900 mm`, `2mm`), checked dimensions | `1` is an integer and `1.0` dimensionless; no exponents; no leading `0` (`012`) | hint per code ([D11](#6-open-decisions)); examples in the skill |
| Small grammar, no statements; iteration only through the `repeat` op | Defaults and ranges are typed literals (`{"q": "900", "u": "mm"}`), not expression text, so two notations for one quantity | Skill states the rule; the check names the member; [D13](#6-open-decisions) |
| Stable codes and field paths | Op pointers use array indices (`/representations/0/ops/3`), which shift when an op is inserted; a diagnostic inside a used definition (`handle:sash1#/inputs/projection`) names a member of another document | `param_edit` applies a batch in order; the agent re-reads paths after a check; [D6](#6-open-decisions) |
| Flex cases as built-in tests | Digests and pins cannot be written by hand | `param_pin` computes them |
| Closed member lists: a typo is an error, not ignored | Id grammar `[a-z][A-Za-z0-9]*` rejects `frame_width` | Code and hint name the grammar |
| Error messages are free text, so tools may add hints | Free text differs between tools | Evals score on code and path, not message |

### Corpus, skill and evals

- **Corpus**: the definitions and data packages in `docs/examples`, the lowering and numerics vectors, and
  the resolution cases in PR #12. Each example gets a one-paragraph spec sheet written for it.
- **Skill**: a `SKILL.md` in this repository (path not chosen) with the loop, the notation rules
  above, the tool list and two worked examples. ifc-lite's `.claude/skills/use-ifclite` links to
  it rather than copying it.
- **Evals**, run on demand and when the skill, the tool schemas or the registry change, not per PR:
  - author the lever handle (M1a scope) from its spec sheet; the basin, the elbow and the
    silencer once M1b evaluates tables, `lookup` and ports; the casement and the door (v1.1)
    once M2 evaluates them;
  - add one feature to an example (a mullion shown above 1200 mm, a new row);
  - repair a seeded error set (one per registry code);
  - explain a failing case.

  A task passes when `param_check` is clean and hidden flex cases, written by a person from the
  spec sheet, pass. Record tool calls, tokens and wall time per task, and the edit a person makes
  afterwards. This measures agent cost only; proposal criterion 6 needs external human authors
  working from MC data.

### Safety

- No publish tool ([above](#mcp-tools); signing in
  [ADR 0011](adr/0011-versioning-distribution-and-resolution.md)).
- No network: `param_pin` and `use` resolution read the local bundle only.
- Resource limits of [ADR 0017](adr/0017-resource-limits.md) apply to every evaluation a tool runs.
- Definitions are untrusted. Labels and descriptions are returned as data; the skill tells the
  agent not to follow text found inside a definition.

## 4. Prerequisites

| Need | Surfaces | Crate or spec item | Milestone today |
|---|---|---|---|
| Parse and lower expressions, byte offsets | text form, all | m0b, done (#13) | M0 |
| Error registry, field paths, diagnostic shape | text form, MCP | W1.6, PR #12 | M0 |
| Typechecker | hover, check | m0c | M0 |
| Document loader (whole definition, closed members, scope) returning diagnostics | check, MCP | b0 loads the slice subset only; the full loader is new work (M) | M0.5 to M1b |
| Evaluator for the slice, then v1.0 | flex, cases, preview, flex panel | b0, then M1a and M1b scope | M0.5 to M1b |
| Unit-preserving printer option | formatting, graph to text | not planned | none |
| Crate error codes mapped to registry codes | explain, hints, evals | not planned; m0c or with PR #12 | none |
| Field path to source range mapping | editor squiggles | not planned; crate or JavaScript side ([D12](#6-open-decisions)) | none |
| Kernel-free wasm build and npm package with a document API | browser editor, MCP | npm package and wheel | M1d |
| Hint text per code | MCP, editor | not planned; registry or tool side ([D11](#6-open-decisions)) | none |
| Kernel adapter | rendered preview, flex panel geometry | b0-i in ifc-lite | M0.5 |
| Signing, index | publish | distribution work | M5 |

## 5. Sequencing

Sizes as in the implementation plan (S, M, L, XL).

| Option | What moves | Cost | Risk | Gain |
|---|---|---|---|---|
| (a) Keep M5 | nothing | none now | No authoring tool before v1.0 is announced; notation and diagnostics untested by authors, human or agent | none |
| (b) Read-only MCP at M1a | JavaScript wasm bindings and a document API from M1d to M0 end and M0.5 (M); full document loader (M); MCP tools (M); evals and skill (S) | M + M + M + S | Low: no write path; the API may change while the crate is 0.x | Agent cost numbers; a corpus; notation and diagnostics tested before v1.0 |
| (c) Editor diagnostics at M0.5/M1a | same bindings (M); CodeMirror lint and source ranges (S to M) | M + S to M | Low; hover waits for m0c | Human authors get the loop the agent gets; a human-author study becomes possible |
| (b) + (c) | the bindings and loader are paid once | M + M + M + S + S to M | as (b) | as both |

Recommended: **(b) + (c)**, ordered as

1. M0 end: JavaScript bindings (wasm-bindgen) in a separate, unpublished bindings crate here,
   built on the existing wasm32-unknown-unknown CI step. They expose per-expression lowering and typing, crate codes mapped to
   registry codes, and `explain`.
   Enough for `param_explain`, `param_examples` and an editor lint of expression strings.
2. M0.5: the document loader and `flex` over the slice evaluator; `param_check`, `param_edit`,
   `param_print`, `param_flex`, `param_cases`, `param_preview`, and whole-document lint, each
   covering what the loader and evaluator cover (the slice at M0.5, v1.0 at M1b). A member past
   that scope gets an explicit "unsupported" diagnostic, never a silent pass.
3. M1a: the npm package published as 0.x; the tools in a standalone MCP server and registered in
   ifc-lite `packages/mcp`; the skill; the first eval run (lever handle). Full v1.0 evals at M1b.
4. M1d: flex panel, as planned.
5. M5: node graph, table editor, publish with confirmation, as planned.

Reason: both options need the same wasm document API, and the kernel-free npm package is
already planned for M1d; moving it earlier costs the API, not new scope. Read-only tools add no write path, so ADR 0020's
safety condition holds. Agent drafts are the cheapest way to test the notation and the
diagnostics before v1.0 is announced and codes are frozen.

## 6. Open decisions

Each has a provisional choice this plan assumes.

| # | Decision | Provisional choice |
|---|---|---|
| D1 | Move the wasm build and a document API (check, explain, print, flex) from M1d to the M0 end and M0.5 | Yes; publish the npm package at M1a as 0.x |
| D2 | Where the MCP tools live | Tool functions and a standalone server in this repository's npm package; ifc-lite `packages/mcp` registers the same functions, so this repository keeps no ifc-lite dependency |
| D3 | Editor vehicle: wasm library or LSP | wasm library first; an LSP wrapper only on request |
| D4 | Printer keeps author units ([Text form](#text-form)) | Yes, as a printer option |
| D5 | Where graph layout lives | A sidecar keyed by field path ([Node graph](#node-graph-m5)) |
| D6 | Edit addressing for tools | RFC 6902 JSON Patch on root field paths; a nested-site diagnostic names its site, so the agent edits the used definition or the binding. Alternative: address ops by `id`, which needs required or generated ids; revisit if evals show index errors |
| D7 | Table editor timing | Stay in M5 unless M1b catalog work shows hand-edited rows are the bottleneck |
| D8 | Spec sheets for the evals | Written for the examples by the project, no manufacturer data, so licensing (ADR 0018) does not apply |
| D9 | Model-aware tools (place a definition's instance in a loaded model) | M1d, through ifc-lite's draft layer tools, never publishing |
| D10 | Amend ADR 0020 | Only after the owner picks an option above; this PR changes no ADR |
| D11 | Where fix hints live | An optional hint column in the `spec/error-codes.md` registry, returned by the crate, so every tool shows the same text; until then, tool side |
| D12 | Who maps a field path to a source range | The crate, returning a byte span with each diagnostic; `jcs::parse` keeps no positions today, so this is new span tracking there. JavaScript side if that proves costly |
| D13 | Accept expression text (`"= 900 mm"`) for defaults, ranges and steps in the source form, lowered to the typed literal | Raise with the spec owner; no change before evals show the two notations cost errors |
| D14 | Tools take the document inline or by handle | Inline, as the IDS tools do; add an in-memory handle only if evals show the token cost matters |
| D15 | Who owns error codes | The crate keeps its finer codes, each mapped to exactly one registry code in the crate; tools show the registry code |
| D16 | One wasm surface or two | The document API is one Rust module; `@ifc-lite/wasm` links it from crates.io as planned and the npm package wraps it, so both expose the same functions; ifc-lite pins one crate version for both ([engineering risks](implementation.md#engineering-risks)). Alternative: ifc-lite consumes the npm package and adds only the kernel adapter |
| D17 | ADR 0020's text form for whole definitions | The JSON source form is that text form; no separate syntax unless evals show JSON is the barrier. Recorded in the D10 amendment |
