// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reference evaluator for ifcx-param parametric object definitions.
//!
//! So far it holds [`expr`], which lowers expression text and JSON values to the canonical AST,
//! types it (`spec/grammar-and-lowering.md`, `spec/types-numerics.md`, `spec/builtins.md`),
//! evaluates it and prints it back; [`jcs`], the RFC 8785 canonicaliser every hash is taken over;
//! [`hash`], the digests and paths of `spec/hashes-records.md`; [`identity`], the paths and IFC
//! GlobalIds of generated children; [`math`], the reference math library; [`definition`], the slice
//! evaluator, which loads and evaluates a definition of its subset and bakes it by the mesh rules
//! of `spec/ops.md`; [`kernel`], the trait a host implements for booleans; [`cut`], the contract
//! between a host and its openings; and [`document`], the
//! document API the JavaScript bindings expose: load a definition in source or canonical form,
//! describe it, flex it; and [`carrier`], an occurrence's composition, whose values
//! [`definition::Definition::evaluate_node`] resolves.
//! The ops of later releases are not evaluated.
//!
//! With the `conformance` feature, off by default, `conformance` runs the spec's vector files
//! against this crate. It is unstable: outside the API snapshot and free to change in any
//! release. The `layer` feature is the same for `layer`, which writes an IFCX layer.

pub mod carrier;
#[cfg(feature = "conformance")]
pub mod conformance;
pub mod cut;
pub mod definition;
pub mod document;
pub mod expr;
pub mod hash;
pub mod identity;
pub mod jcs;
pub mod kernel;
#[cfg(feature = "layer")]
pub mod layer;
pub mod math;
mod schema;

/// Version of this crate, equal to the workspace version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
