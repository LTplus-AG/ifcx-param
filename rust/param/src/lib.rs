// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reference evaluator for ifcx-param parametric object definitions.
//!
//! So far it holds [`expr`], which lowers expression text and JSON values to the canonical AST,
//! types it (`spec/grammar-and-lowering.md`, `spec/types-numerics.md`, `spec/builtins.md`) and
//! prints it back; [`jcs`], the RFC 8785 canonicaliser every hash is taken over; and [`math`],
//! the reference math library. [`conformance`] runs the spec's vector files against them.
//! Evaluation lands in a later change.

pub mod conformance;
pub mod expr;
pub mod jcs;
pub mod math;

/// Version of this crate, equal to the workspace version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
