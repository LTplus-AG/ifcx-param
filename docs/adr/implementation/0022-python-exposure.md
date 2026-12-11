---
status: draft
date: 2026-12-11
decision-makers: Louis Trümpler
---

# Python gets ifcx-param from this repository's wheel, not from ifc-lite's

**Release:** v1.0 (M1d, when the wheel ships). M0.5 PR h.

## Context and Problem Statement

ifc-lite ships a Python wheel from `rust/python` (`ifclite-geom` on PyPI, Cargo package
`ifc-lite-python`, module `ifclite_geom`), a
PyO3 build over its geometry, processing and export crates. This repository ships its own wheel in
M1d with the evaluator, a rules-only kernel and the suite ([publishing](../../implementation.md#publishing-the-crate)).
Should ifc-lite's wheel also expose `ifcx-param`, so a Python user who already has `ifclite_geom`
can evaluate and bake definitions?

## Considered Options

* Expose `ifcx-param` through ifc-lite's wheel
* This repository's wheel only
* This repository's wheel, plus an optional ifc-lite kernel for it later

## Decision Outcome

Chosen option: "this repository's wheel only", for v1.0.

* ifc-lite's wheel does not bind `ifcx-param`. Python users install this repository's wheel to
  load, evaluate and bake. `bake` takes a `Kernel` and returns the baked records in memory
  (`Evaluation::bake`, 0.2.1). The wheel supplies a rules-only kernel that returns the crate's
  mesh rules (`kernel::spec_mesh`) for `block` and `extrude`, and writes the baked IFCX layer
  itself. Today the only writer of that layer is ifc-lite's test harness
  (`rust/ifcx-kernel/examples/bake_writer.rs`); M1d moves one into this repository.
* A rules-only kernel rejects `difference` and `union`, which are v1.0 ops whose mesh comes from
  the kernel ([ops](../../../spec/ops.md#common-members)). The wheel reports those as the
  kernel's rejection, an evaluation error. Python callers who need them evaluate in Python and
  bake where a full kernel runs, in ifc-lite.
* The two wheels do not meet. `ifclite_geom` reads STEP only and cannot read a baked IFCX file;
  that file is shown in ifc-lite's viewer, or exported to IFC4 (M1d).
* Revisit before the M1d exit if a v1.0 reference definition (basin, elbow, the three ETIM MC
  classes) needs a boolean baked from Python, and in any case for the voids of v1.1 hosted
  openings. Then the third option applies: the ifc-lite adapter's kernel is offered to this
  repository's wheel, which keeps the only Python API. How a kernel crosses between two
  separately compiled extension modules is open: a Python-level kernel protocol, or a capsule
  with a stable C ABI. The capsule needs `unsafe` FFI, which this workspace forbids
  (`unsafe_code = "forbid"`), so it would sit in a crate outside the workspace lint. ifc-lite's
  wheel linking `ifcx-param` itself is the fallback this decision avoids, because it brings back
  two pinned copies.

### Consequences

* Good: one Python API for evaluation, versioned with the crate and the suite. No skew between two
  wheels that each pin their own `ifcx-param`.
* Good: ifc-lite's wheel stays free of the evaluator and its release cadence.
* Bad: until the kernel question is settled, Python cannot bake a definition that uses
  `difference` or `union`.
* Bad: a Python user who reads IFC and evaluates definitions installs two packages.
* Depends on the open M1a item on whether bake keeps calling `Kernel::extrude` or bakes the
  crate's mesh rules directly ([#34](https://github.com/LTplus-AG/ifcx-param/issues/34)). Either
  way the wheel ships the evaluator plus a rules-only kernel.

### More Information

M0.5 PR list, row h ([implementation](../../implementation.md#m05-pull-requests)). In the
browser, ifc-lite's wasm builds an `ifcx-param` payload behind its `ifcx-param-slice` feature,
with `ifcx-param` from crates.io and the adapter in ifc-lite's own workspace. That path is not
affected.
