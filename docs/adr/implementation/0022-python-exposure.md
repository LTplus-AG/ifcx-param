---
status: accepted
date: 2026-12-23
decision-makers: Louis Trümpler
---

# Python gets ifcx-param from this repository's wheel, not from ifc-lite's

**Release:** v1.0 (M1d, when the wheel ships). M0.5 PR h.

## Context and Problem Statement

ifc-lite ships a Python wheel from `rust/python` (`ifclite-geom` on PyPI, Cargo package
`ifc-lite-python`, module `ifclite_geom`), a PyO3 build over its geometry, processing and export
crates. This repository ships its own wheel in
M1d with the evaluator and the suite ([publishing](../../implementation.md#publishing-the-crate)).
Should ifc-lite's wheel also expose `ifcx-param`, so a Python user who already has `ifclite_geom`
can evaluate and bake definitions?

## Considered Options

* Expose `ifcx-param` through ifc-lite's wheel
* This repository's wheel only
* This repository's wheel, plus an optional ifc-lite kernel for it later

## Decision Outcome

Chosen option: "this repository's wheel only", for v1.0.

* ifc-lite's wheel does not bind `ifcx-param`. Python users install this repository's wheel to
  load, evaluate and bake.
* `bake` takes a `Kernel` and returns the baked children in memory (`Evaluation::bake`, 0.2.1).
  For `block` and `extrude` the wheel's kernel returns the crate's mesh rules
  (`kernel::spec_mesh`); if [#34](https://github.com/LTplus-AG/ifcx-param/issues/34) has bake use
  those rules directly, these two ops need no kernel at all.
* What else the wheel bakes follows the crate at M1d. In 0.2.1 much of the language does not load
  yet (`LoadError::Unsupported`; the subset is listed in `rust/param/src/definition/mod.rs`),
  `revolve`, `mesh`, `polygon` profiles and the booleans among it. The `Kernel` trait has only
  `extrude`; `difference`, `union` and clip planes join it with the boolean records, with default
  bodies, so the wheel's kernel keeps compiling and rejects them. A boolean needs a kernel that
  meshes it, in Python as anywhere else.
* The wheel writes the baked IFCX layer itself. Today the only writer is ifc-lite's test-harness
  module (`write_slice` in `rust/ifcx-kernel/tests/slice/mod.rs`), also run by its `bake_writer`
  example; M1d moves one into this repository, new M1d scope.
* The two wheels do not meet. `ifclite_geom` reads STEP only and cannot read a baked IFCX file;
  that file is shown in ifc-lite's viewer, or exported to IFC4 (M1d).
* **Added 2026-12-22 (maintainer).** The writer is the module `layer` of `rust/param`, behind the
  feature `layer`: off by default, unstable and outside the API snapshot, as `conformance` is. It
  reads the outputs of type nodes and the values of generated children, which the public API does not
  give, so a crate of its own would widen that API. The wheel turns the feature on; the npm package
  can do so later.
* **Added 2026-12-22 (maintainer).** The wheel is `python/` over the bindings crate `rust/param-py`: PyO3
  with the stable ABI of Python 3.11, one wheel for each platform, built with maturin. It has the functions
  and result shapes of the npm package, and `bake` and `write_layer`. Its kernel answers a boolean with
  `Pending` and does not reject it: a rejection would mark a valid object as failed.
* **Decided 2026-12-22 (maintainer).** The first release of the wheel ships without a boolean kernel and says
  so in its README: it bakes no shape that needs a cut or a union.
* **Amended 2026-12-21 (maintainer).** `block`, `extrude` and `revolve` bake the crate's own mesh
  rules, and `Kernel` has `difference` and `union` only
  ([0005](../0005-geometry-ops-emit-procedural-tier.md)). `kernel::spec_mesh` is no longer public,
  the wheel needs no kernel for these ops, and the boolean methods have no default bodies: the
  wheel's kernel rejects them itself. This replaces the two points above where they differ. The
  condition of the next point is met, and the M1d exit record checks it as planned.
* Revisit when the `Kernel` trait gains boolean methods; no build breaks then, so the M1d exit
  record checks it. The third option then applies: the ifc-lite adapter's kernel is offered to
  this repository's wheel, which keeps the only Python API. How a kernel crosses between two
  separately compiled extension modules is open: a Python-level kernel protocol, or a capsule
  with a stable C ABI. The capsule needs `unsafe` FFI, which this workspace forbids
  (`unsafe_code = "forbid"`), so it would sit in a crate outside the workspace lint. Either way
  the protocol is versioned against both packages' `ifcx-param` pins. ifc-lite's wheel linking
  `ifcx-param` itself is the fallback this decision avoids, because it brings back two pinned
  copies.

### Consequences

* Good: one Python API for evaluation, versioned with the crate and the suite. For v1.0, no skew
  between two wheels that each pin their own `ifcx-param`.
* Good: ifc-lite's wheel stays free of the evaluator and its release cadence.
* Bad: until the kernel question is settled, Python bakes only what the crate meshes without a
  full kernel.
* Bad: a Python user who reads IFC and evaluates definitions installs two packages.

### More Information

M0.5 PR list, row h ([implementation](../../implementation.md#m05-pull-requests)). The browser
path through ifc-lite's wasm ([publishing](../../implementation.md#publishing-the-crate)) is not
affected.
