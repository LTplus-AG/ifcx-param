---
status: draft
date: 2026-12-11
decision-makers: Louis Trümpler
---

# Python gets ifcx-param from this repository's wheel, not from ifc-lite's

**Release:** v1.0 (M1d, when the wheel ships). M0.5 PR h.

## Context and Problem Statement

ifc-lite ships a Python wheel from `rust/python` (`ifc-lite-python`, module `ifclite_geom`), a
PyO3 build over its geometry, processing and export crates. This repository ships its own wheel in
M1d with the kernel-free evaluator and the suite ([publishing](../../implementation.md#publishing-the-crate)).
Should ifc-lite's wheel also expose `ifcx-param`, so a Python user who already has `ifclite_geom`
can evaluate and bake definitions?

## Considered Options

* Expose `ifcx-param` through ifc-lite's wheel
* This repository's wheel only
* This repository's wheel, plus an optional ifc-lite kernel for it later

## Decision Outcome

Chosen option: "this repository's wheel only", for v1.0.

* ifc-lite's wheel does not bind `ifcx-param`. Python users install this repository's wheel to
  load, evaluate and bake. It needs no ifc-lite code: bake for `block` and `extrude` uses the
  crate's own mesh rules (`kernel::spec_mesh`, 0.2.1).
* ifc-lite's wheel keeps reading stored geometry. A baked IFCX file needs no evaluator to show,
  so the two wheels meet only through files.
* Revisit when a definition needs geometry the crate's rules cannot produce, such as the voids of
  v1.1 hosted openings. Then the third option applies: a thin, optional ifc-lite feature that
  passes the ifc-lite adapter's `Kernel` into this repository's API. It does not copy that API.

### Consequences

* Good: one Python API for evaluation, versioned with the crate and the suite. No skew between two
  wheels that each pin their own `ifcx-param`.
* Good: ifc-lite's wheel stays free of the evaluator and its release cadence.
* Bad: a Python user who reads IFC and evaluates definitions installs two packages.
* Depends on the open M1a item on whether bake keeps calling `Kernel::extrude` or bakes the
  crate's mesh rules directly ([#34](https://github.com/LTplus-AG/ifcx-param/issues/34)). Either
  way the wheel ships a kernel built from those rules.

### More Information

M0.5 PR list, row h ([implementation](../../implementation.md#m05-pull-requests)). ifc-lite's
wasm already links `ifcx-param` and the adapter from crates.io; that is the browser path and is
not affected.
