# Agent guidelines for ifcx-param

ifcx-param is a draft open standard for parametric building products on IFCX, with a reference
evaluator and a conformance suite. ifc-lite (https://github.com/LTplus-AG/ifc-lite) is one
implementation and the first consumer. This repository must not depend on ifc-lite internals.

## Layout

| Path | What |
|---|---|
| `docs/` | Proposal, spec sketch, ADRs, implementation plan, research notes |
| `docs/examples/` | Worked examples and the Node scripts that build and check them |
| `rust/param/` | `ifcx-param`, the reference evaluator crate |

Paths in `docs/implementation.md` and the implementation ADRs that are not under `docs/` or
`rust/param/` (for example `rust/geometry`, `packages/ifcx`) name files in ifc-lite. Its publishing
section and PR plan still describe the crate as `ifc-lite-param` inside ifc-lite; they are being
rewritten for this repository.

## Checks

Before every push, run the commands in `.github/workflows/ci.yml`: `cargo fmt`, `cargo clippy`,
`cargo test`, the wasm32 build, and from `docs/examples/` the `verify.mjs` and `selftest.mjs`
checks.

## Determinism

The evaluator must give bit-identical results on x86_64, aarch64 and wasm32
([ADR 0004](docs/adr/0004-numeric-determinism.md)). `clippy.toml` bans FMA, platform `libm`
functions and hashed collections; transcendental functions come from the maths library ADR 0004
pins.

## Pull requests

- One topic per PR. Conventional commit titles (`docs(spec): ...`, `feat(param): ...`).
- A PR merges by squash once CI, CodeRabbit and Claude review are green on its head and every
  review thread is answered. A review that was rate-limited or skipped is not green. Claude review
  does not run on fork PRs; a maintainer reviews those instead.
- Every review finding gets one stated outcome: fixed, rejected with evidence, or deferred with a
  reason. A review comment does not widen the PR's scope.
- Spec changes that settle an open item update [Annex C](docs/spec-sketch.md#annex-c-open-items)
  and the ADR that owns the decision in the same PR.

## Writing

Plain and brief. No em dashes, no filler, no significance inflation. Say the concrete thing.
