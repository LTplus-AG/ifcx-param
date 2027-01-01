# Agent guidelines for ifcx-param

ifcx-param is a draft open standard for parametric building products on IFCX, with a reference
evaluator and a conformance suite. ifc-lite (https://github.com/LTplus-AG/ifc-lite) is one
implementation and the first consumer. This repository must not depend on ifc-lite internals.

## Layout

| Path | What |
|---|---|
| `docs/` | Proposal, spec sketch, ADRs, implementation plan, research notes |
| `docs/examples/` | Worked examples and the Node scripts that build and check them |
| `reference/` | Reference definitions with invented products, each with a catalogue package and a draft importer profile |
| `spec/` | Normative text written for M0, one file per deliverable, with its schemas and checks |
| `rust/param/` | `ifcx-param`, the reference evaluator crate |
| `ts/` | `param-ts`, a second evaluator in TypeScript, unpublished. Write it from `spec/` and `docs/` only, never from `rust/` |
| `rust/param-wasm/` | Its JavaScript bindings (wasm-bindgen), unpublished |
| `rust/param-py/` | Its Python bindings (PyO3), unpublished |
| `python/` | The Python wheel `ifcx-param` over those bindings, with a writer of IFCX layers |
| `npm/` | The npm package `ifcx-param` over those bindings, with the authoring tools, MCP server and agent skill, tested under Node, released by tag |
| `evals/` | Authoring evals for LLM agents, run on demand; CI tests the scorer |
| `website/` | The interactive website (`https://param.ifclite.dev/`), consuming published `ifcx-param` and `@ifc-lite/*` packages |

In `docs/implementation.md` and the implementation ADRs, a path the text does not place in this
repository (for example `rust/geometry`, `packages/ifcx`) names a file in ifc-lite.

## Checks

Before every push, run every step of `.github/workflows/ci.yml` locally (the wasm32-wasip1 test
needs wasmtime).

## Determinism

The evaluator must give bit-identical results on x86_64, aarch64 and wasm32
([ADR 0004](docs/adr/0004-numeric-determinism.md)). `clippy.toml` bans FMA, platform `libm`
functions and hashed collections; transcendental functions come from the maths library ADR 0004
pins.

## Pull requests

- One topic per PR. Conventional commit titles (`docs(spec): ...`, `feat(param): ...`).
- Squash a PR once CI passes on its current head, a local correctness review of that exact
  commit is recorded on the PR, and every review thread is answered and resolved. Include
  the commit SHA, findings and supporting evidence in the review. A local T3 review qualifies.
  A maintainer reviews fork PRs.
  Hosted reviews are optional. A skipped or rate-limited review supplies no evidence.
- Every review finding gets one stated outcome: fixed, rejected with evidence, or deferred with a
  reason. A review comment does not widen the PR's scope.
- Spec changes that settle an open item update [Annex C](docs/spec-sketch.md#annex-c-open-items)
  and the ADR that owns the decision in the same PR.

## Writing

Plain and brief. No em dashes, no filler, no significance inflation. Say the concrete thing.
