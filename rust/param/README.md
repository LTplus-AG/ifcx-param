# ifcx-param

Reference evaluator for ifcx-param parametric object definitions. It has no language features
yet. It exposes `VERSION`; `jcs`, the RFC 8785 canonicaliser that every ifcx-param hash is
taken over; and `math`, the reference math library of ADR 0004 (`sin`, `cos`, `tan`, `atan2`).

Licensed under MPL-2.0; see the repository's LICENSE. `math` is a port of MIT and
Sun fdlibm code; its notices are in `src/math/NOTICE.md`.

Not published to crates.io yet.
