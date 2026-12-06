// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reference evaluator for ifcx-param parametric object definitions.
//!
//! So far it holds [`expr`], which lowers expression text and JSON values to the canonical AST
//! and prints it back (`spec/grammar-and-lowering.md`); [`jcs`], the RFC 8785 canonicaliser
//! every hash is taken over; and [`math`], the reference math library. Type rules and
//! evaluation land in later changes.

pub mod expr;
pub mod jcs;
pub mod math;

/// Version of this crate, equal to the workspace version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
