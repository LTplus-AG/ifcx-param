// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! JavaScript bindings of [`ifcx_param::document`], the document API of ADR 0020 (D1, D16).
//! Every value crosses as JSON text, which the npm package's wrapper parses: the crate's JSON
//! is RFC 8785, so numbers read back as the same doubles. No kernel: flex returns records.

use std::collections::BTreeMap;

use ifcx_param::definition::{Context, Handedness, Meshes, Resolve};
use ifcx_param::document::{report, Diagnostic, Document, Form};
use ifcx_param::jcs::{canonical_string, parse, Value};
use wasm_bindgen::prelude::*;

/// A loaded definition document.
#[wasm_bindgen]
pub struct ParamDocument(Document, Documents);

/// Documents and supplied meshes by digest. Every mesh given is on the pin list.
#[derive(Default)]
struct Documents(BTreeMap<String, String>, Meshes);

impl Resolve for Documents {
    fn resolve(&self, _: &str, digest: &str) -> Option<String> {
        self.0.get(digest).cloned()
    }

    fn meshes(&self) -> Option<&Meshes> {
        Some(&self.1)
    }
}

#[wasm_bindgen]
impl ParamDocument {
    /// Loads a definition document from JSON text, in source or canonical form. Throws, as a
    /// string, the JSON report `{"diagnostics", "unsupported"}` when it does not load.
    pub fn load(text: &str) -> Result<ParamDocument, String> {
        Self::load_with(text, Vec::new(), Vec::new())
    }

    /// Local canonical definitions and lookup packages, and supplied meshes, indexed by their
    /// computed digest. Keep the same resolver for slot candidates when the document is flexed.
    pub fn load_with(
        text: &str,
        documents: Vec<String>,
        meshes: Vec<String>,
    ) -> Result<ParamDocument, String> {
        let mut found = Documents::default();
        for bytes in documents {
            let value =
                ifcx_param::jcs::parse_document(&bytes).map_err(|e| format!("documents: {e}"))?;
            let canonical = json(&value)?;
            found
                .0
                .insert(ifcx_param::hash::digest(canonical.as_bytes()), canonical);
        }
        for bytes in meshes {
            let value =
                ifcx_param::jcs::parse_document(&bytes).map_err(|e| format!("meshes: {e}"))?;
            let canonical = json(&value)?;
            let digest = ifcx_param::hash::digest(canonical.as_bytes());
            found.1.pin(digest.clone());
            (found.1.insert(digest, &canonical)).map_err(|code| format!("meshes: {code}"))?;
        }
        Document::load_with(text, &found)
            .map(|doc| Self(doc, found))
            .map_err(failures)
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
    /// the bake profile `representations` and the context `handedness` (`normal` when absent),
    /// and returns the result as JSON text. Throws, as a string, when `values` is not a JSON
    /// object or `handedness` is neither `normal` nor `mirrored`.
    pub fn flex(
        &self,
        values: &str,
        representations: Vec<String>,
        handedness: Option<String>,
    ) -> Result<String, String> {
        let values: BTreeMap<String, Value> = match parse(values) {
            Ok(Value::Object(m)) => m,
            Ok(_) => return Err("values: not a JSON object".into()),
            Err(e) => return Err(format!("values: {e}")),
        };
        let context = Context {
            handedness: match handedness.as_deref() {
                None => Handedness::Normal,
                Some(s) => Handedness::parse(s).ok_or("handedness: not normal or mirrored")?,
            },
            ..Context::default()
        };
        json(
            &self
                .0
                .flex_in(&values, &representations, &context, &self.1)
                .to_json(),
        )
    }

    /// The source form as JSON text, or nothing when an expression has no text form.
    pub fn source(&self) -> Result<Option<String>, String> {
        self.0.to_source(&self.1).map(|v| json(&v)).transpose()
    }

    /// The number of flex cases the definition holds.
    pub fn case_count(&self) -> usize {
        self.0.case_count()
    }

    /// Flex case `index` run and compared, as JSON text, or nothing past the last.
    pub fn run_case(&self, index: usize) -> Result<Option<String>, String> {
        (self.0.run_case(index, &self.1).map(|v| json(&v))).transpose()
    }
}

/// The document digest of canonical JSON text in any bytes. Throws, as a string, the JSON
/// report when the text does not parse.
#[wasm_bindgen]
pub fn digest(text: &str) -> Result<String, String> {
    ifcx_param::document::digest(text).map_err(failures)
}

/// The version of `ifcx-param` these bindings carry.
#[wasm_bindgen]
pub fn version() -> String {
    ifcx_param::VERSION.into()
}

/// The JSON report of the diagnostics `d`.
fn failures(d: Vec<Diagnostic>) -> String {
    json(&report(&d)).unwrap_or_else(|e| e)
}

/// `v` as RFC 8785 text; an error message when it holds a number JSON cannot write.
fn json(v: &Value) -> Result<String, String> {
    canonical_string(v).map_err(|e| e.to_string())
}
