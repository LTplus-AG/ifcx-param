// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! JavaScript bindings of [`ifcx_param::document`], the document API of ADR 0020 (D1, D16).
//! Every value crosses as JSON text, which the npm package's wrapper parses: the crate's JSON
//! is RFC 8785, so numbers read back as the same doubles. No kernel: flex returns records.

use std::collections::BTreeMap;

use ifcx_param::definition::Resolve;
use ifcx_param::document::{report, Document, Form};
use ifcx_param::jcs::{canonical_string, parse, Value};
use wasm_bindgen::prelude::*;

/// A loaded definition document.
#[wasm_bindgen]
pub struct ParamDocument(Document, Documents);

#[derive(Default)]
struct Documents(BTreeMap<String, String>);

impl Resolve for Documents {
    fn resolve(&self, _: &str, digest: &str) -> Option<String> {
        self.0.get(digest).cloned()
    }
}

#[wasm_bindgen]
impl ParamDocument {
    /// Loads a definition document from JSON text, in source or canonical form. Throws, as a
    /// string, the JSON report `{"diagnostics", "unsupported"}` when it does not load.
    pub fn load(text: &str) -> Result<ParamDocument, String> {
        Self::load_with(text, Vec::new())
    }

    /// Local canonical definitions and lookup packages, indexed by their computed digest.
    /// Keep the same resolver for slot candidates when the document is flexed.
    pub fn load_with(text: &str, documents: Vec<String>) -> Result<ParamDocument, String> {
        let mut found = Documents::default();
        for bytes in documents {
            let value =
                ifcx_param::jcs::parse_document(&bytes).map_err(|e| format!("documents: {e}"))?;
            let canonical = json(&value)?;
            found
                .0
                .insert(ifcx_param::hash::digest(canonical.as_bytes()), canonical);
        }
        Document::load_with(text, &found)
            .map(|doc| Self(doc, found))
            .map_err(|d| json(&report(&d)).unwrap_or_else(|e| e))
    }

    /// `source` or `canonical`: the form the document was written in.
    pub fn form(&self) -> String {
        match self.0.form() {
            Form::Source => "source",
            _ => "canonical",
        }
        .into()
    }

    /// The canonical form, in the bytes a writer stores.
    pub fn canonical(&self) -> String {
        self.0.canonical().into()
    }

    /// The inputs, derived values, checks and representations, as JSON text.
    pub fn describe(&self) -> Result<String, String> {
        json(&self.0.describe())
    }

    /// Evaluates with `values`, a JSON object of input ids to values over the defaults, under
    /// the bake profile `representations`, and returns the result as JSON text. Throws, as a
    /// string, when `values` is not a JSON object.
    pub fn flex(&self, values: &str, representations: Vec<String>) -> Result<String, String> {
        let values: BTreeMap<String, Value> = match parse(values) {
            Ok(Value::Object(m)) => m,
            Ok(_) => return Err("values: not a JSON object".into()),
            Err(e) => return Err(format!("values: {e}")),
        };
        json(
            &self
                .0
                .flex_with(&values, &representations, &self.1)
                .to_json(),
        )
    }
}

/// The version of `ifcx-param` these bindings carry.
#[wasm_bindgen]
pub fn version() -> String {
    ifcx_param::VERSION.into()
}

/// `v` as RFC 8785 text; an error message when it holds a number JSON cannot write.
fn json(v: &Value) -> Result<String, String> {
    canonical_string(v).map_err(|e| e.to_string())
}
