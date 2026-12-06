// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reference evaluator for ifcx-param parametric object definitions.
//!
//! So far only the reference [`math`] library is here; the language (lexer,
//! parser, type rules, evaluation) lands in later changes.

pub mod math;

/// Version of this crate, equal to the workspace version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
