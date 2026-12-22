// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Data packages (`docs/spec-sketch.md`, Tables and data packages; `spec/evaluation.md`, Data
//! packages), checked in two steps, since `for` names a definition without a version. By itself
//! ([`Package::load`]): schema, names and limits, column roles and types, metadata cells and
//! unique keys. Against a definition version ([`Package::check`]): `for`, the family its catalog
//! table names, a `language` no later than its own, the inputs that `input` columns and
//! accessories name, and the cells those inputs and the definition's enums type. A package that
//! passes both is a [`Catalog`], its rows indexed by the values of their `input` cells, so that
//! finding a row does not scan the table.

use std::collections::BTreeMap;

use super::report::Found;
use super::{
    after, coded, eval, invalid, names, nest, obj, release_of, str_member, table, token,
    Definition, Input, LoadError, LoadErrors, Loader, Member, Resolve, LANGUAGES,
};
use crate::expr::{norm, Scope, Type, Val};
use crate::hash::digest;
use crate::jcs::{canonical_string, parse_document, Value};
use crate::schema::check_package;

/// A data package that loaded by itself.
#[derive(Debug, Clone)]
pub struct Package {
    doc: Value,
    pin: String,
    digest: String,
}

impl Package {
    /// Loads a data package from its canonical bytes. Every load error is at its path in the
    /// package. The names of its inputs and enums are the definition's, so nothing is said of
    /// them here.
    pub fn load(bytes: &str) -> Result<Self, LoadErrors> {
        let doc = parse_document(bytes).map_err(LoadError::from_json)?;
        Self::load_parsed(doc, bytes, None)
    }

    fn load_parsed(
        doc: Value,
        bytes: &str,
        host: Option<&dyn Resolve>,
    ) -> Result<Self, LoadErrors> {
        if canonical_string(&doc).ok().as_deref() != Some(bytes) {
            return Err(invalid("", "the bytes are not in canonical form").into());
        }
        let mut found = names::check(&doc, false)?;
        // Every other rule depends on the kind.
        if matches!(doc, Value::Object(_))
            && doc.get_member("kind") != Some(&Value::String("package".into()))
        {
            return Err(invalid("/kind", "not a data package").into());
        }
        for failed in check_package(&doc) {
            found.before(invalid(&failed.path, failed.message));
        }
        let mut loader = Loader {
            host,
            alone: true,
            errors: found,
            ..Loader::default()
        };
        loader.package(&doc);
        if !loader.errors.is_empty() {
            return Err(loader.finish());
        }
        Ok(Self {
            pin: nest::pin_of(&doc).expect("the schema checked id and version"),
            digest: digest(bytes.as_bytes()),
            doc,
        })
    }

    /// Its `<id>@<version>`.
    pub fn pin(&self) -> &str {
        &self.pin
    }

    /// The digest of its document.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// Checks it as a catalog package of `definition`, a version of the definition it is `for`.
    /// Every load error is at its path in the package. A package for another definition, a load
    /// error at `for`, is not checked further.
    pub fn check(&self, definition: &Definition) -> Result<Catalog, LoadErrors> {
        self.check_with(definition, None)
    }

    fn check_with(
        &self,
        definition: &Definition,
        host: Option<&dyn Resolve>,
    ) -> Result<Catalog, LoadErrors> {
        let id = |pin: &str| pin.rsplit_once('@').map_or("", |(id, _)| id).to_string();
        let wanted = id(&definition.pin);
        if self.doc.get_member("for") != Some(&Value::String(wanted.clone())) {
            let message = format!("not a package for {wanted}");
            return Err(invalid("/for", message).into());
        }
        let mut found = Found::default();
        match &definition.catalog {
            Some(family) if in_family(&id(&self.pin), family) => {}
            Some(family) => {
                let message = format!("outside the package family {family}");
                found.push(coded("catalogFamily", "/id", message));
            }
            None => {
                let message = "the definition has no catalog table";
                found.push(coded("catalogFamily", "/id", message));
            }
        }
        let language = match self.doc.get_member("language") {
            Some(Value::String(language)) => language.as_str(),
            _ => "",
        };
        if after(release_of(language), definition.release) {
            let message = format!("{language} is later than the definition's language");
            found.push(invalid("/language", message));
        }
        let columns = obj(self.doc.get_member("columns").unwrap_or(&Value::Null), "")?;
        let rows = obj(self.doc.get_member("rows").unwrap_or(&Value::Null), "")?;
        let mut kinds = BTreeMap::new();
        let mut compared = Vec::new();
        for (column, c) in columns {
            let at = format!("/columns/{}", token(column));
            if table::role_of(c) == Some("input") {
                let Some(input) = definition.inputs.get(column) else {
                    found.push(invalid(&at, "an input column that names no input"));
                    continue;
                };
                let place = (!matches!(input.ty, Type::Material | Type::Slot)).then(|| {
                    compared.push(Compared::new(column, input));
                    compared.len() - 1
                });
                kinds.insert(column.as_str(), Kind::Input(input, place));
            } else if let Some(Type::Enum(e)) = c.get_member("type").and_then(Type::declared) {
                if definition.enums.contains_key(&e) {
                    kinds.insert(column.as_str(), Kind::Enum(e));
                } else {
                    found.push(invalid(&format!("{at}/type"), format!("no enum {e:?}")));
                }
            }
        }
        if let Some(Value::Object(accessories)) = self.doc.get_member("accessories") {
            for (accessory, a) in accessories {
                let input = match a.get_member("input") {
                    Some(Value::String(input)) => definition.inputs.get(input),
                    _ => None,
                };
                if !input.is_some_and(|i| i.ty == Type::Boolean && !i.instance) {
                    let at = format!("/accessories/{}/input", token(accessory));
                    found.push(invalid(&at, "names no boolean, type-scoped input"));
                }
            }
        }
        let mut scope = Scope::new();
        for (name, members) in &definition.enums {
            // Declared by the definition's load, so it fits.
            let _ = scope.declare_enum(name, members.iter().map(String::as_str));
        }
        let unset: Vec<u32> = compared.iter().map(|c| c.null).collect();
        let mut index: BTreeMap<Vec<u32>, Vec<u32>> = BTreeMap::new();
        let mut row_ids = Vec::with_capacity(rows.len());
        for (row, cells) in rows {
            if host.is_some_and(Resolve::exhausted) {
                let path = format!("/rows/{}", token(row));
                return Err(LoadError::Pending { path }.into());
            }
            let mut tuple = unset.clone();
            for (column, cell) in obj(cells, "")? {
                let Some(kind) = kinds.get(column.as_str()) else {
                    continue;
                };
                let at = || format!("/rows/{}/{}", token(row), token(column));
                match kind {
                    _ if *cell == Value::Null => {}
                    Kind::Enum(e) => {
                        let member = table::enum_member(cell, e);
                        if !member.is_some_and(|m| definition.enums[e].contains(m)) {
                            found.push(invalid(&at(), format!("not a member of {e}")));
                        }
                    }
                    Kind::Input(input, place) => {
                        match (table::input_cell(cell, input, &scope, at), *place) {
                            (Ok(Some(value)), Some(place)) => {
                                tuple[place] = compared[place].number(&value);
                            }
                            (Ok(_), _) => {}
                            (Err(e), _) => found.push(e),
                        }
                    }
                }
            }
            let place = u32::try_from(row_ids.len()).expect("limitTable bounds the rows");
            index.entry(tuple).or_default().push(place);
            row_ids.push(row.clone());
        }
        if !found.is_empty() {
            return Err(found.finish());
        }
        Ok(Catalog {
            pin: self.pin.clone(),
            digest: self.digest.clone(),
            compared,
            row_ids,
            index,
        })
    }
}

/// Whether the package `id` is in `family`: that id, or one below it. Whole path segments count,
/// so `example.org/a/basin-old` is not in `example.org/a/basin`.
fn in_family(id: &str, family: &str) -> bool {
    id.strip_prefix(family)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What the definition says of a column's cells.
enum Kind<'d> {
    /// Its input and, when its values are compared, its place in a row's tuple.
    Input(&'d Input, Option<usize>),
    Enum(String),
}

/// A catalog package checked against a definition version ([`Definition::catalog`]). Its rows are
/// indexed once, so a run over a file keeps one for all the occurrences of the package.
#[derive(Debug, Clone)]
pub struct Catalog {
    pin: String,
    digest: String,
    /// The `input` columns in name order, those of materials and slots left out.
    compared: Vec<Compared>,
    /// The row ids, in order.
    row_ids: Vec<String>,
    /// The rows of each tuple of cell values, by their place in `row_ids`. A value is its number
    /// in its column, so a long string that many rows hold is kept once.
    index: BTreeMap<Vec<u32>, Vec<u32>>,
}

impl Catalog {
    /// The `<id>@<version>` of the package.
    pub fn pin(&self) -> &str {
        &self.pin
    }

    /// The digest of the package's document.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The rows, in id order, whose `input` cells equal `values`: the resolved value of each
    /// input by id, in its stored form, defaults included and an unset input left out. A `null`
    /// cell stands for the input's default, or for unset without one. Columns of material and
    /// slot inputs are not compared.
    pub fn rows(&self, values: &BTreeMap<String, Value>) -> impl Iterator<Item = &str> {
        let tuple: Option<Vec<u32>> = self
            .compared
            .iter()
            .map(|c| c.numbers.get(&key(values.get(&c.input))?).copied())
            .collect();
        tuple
            .and_then(|t| self.index.get(&t))
            .into_iter()
            .flatten()
            .map(|&place| self.row_ids[place as usize].as_str())
    }
}

/// The values the cells of one `input` column take, numbered as they are found.
#[derive(Debug, Clone)]
struct Compared {
    input: String,
    numbers: BTreeMap<Key, u32>,
    /// The number of a `null` cell's value.
    null: u32,
}

impl Compared {
    fn new(column: &str, input: &Input) -> Self {
        let default = input.default.as_ref().map(Val::from_lit);
        let null = key(default.as_ref().map(eval::json).as_ref()).unwrap_or(Key::Unset);
        Self {
            input: column.to_string(),
            numbers: BTreeMap::from([(null, 0)]),
            null: 0,
        }
    }

    fn number(&mut self, value: &Val) -> u32 {
        let key = key(Some(&eval::json(value))).expect("an input's value is a scalar");
        let next = u32::try_from(self.numbers.len()).expect("limitTable bounds the rows");
        *self.numbers.entry(key).or_insert(next)
    }
}

/// A stored value as rows compare it: a number by its bits, `-0` as `0`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Unset,
    Boolean(bool),
    Number(u64),
    String(String),
}

/// `value` as rows compare it, or `None` when no cell can equal it.
fn key(value: Option<&Value>) -> Option<Key> {
    Some(match value {
        None => Key::Unset,
        Some(Value::Bool(b)) => Key::Boolean(*b),
        Some(Value::Number(n)) => Key::Number(norm(*n).to_bits()),
        Some(Value::String(s)) => Key::String(s.clone()),
        Some(Value::Null | Value::Array(_) | Value::Object(_)) => return None,
    })
}

impl Loader<'_> {
    /// The loader rules of a package by itself: the release its `language` names, then its table.
    fn package(&mut self, doc: &Value) {
        let Some(top) = self.keep(obj(doc, "")) else {
            return;
        };
        let Some(language) = self.keep(str_member(top, "language", "")) else {
            return;
        };
        let Some(known) = LANGUAGES.iter().find(|l| **l == language) else {
            self.report(invalid(
                "/language",
                format!("{language:?} is not a release"),
            ));
            return;
        };
        self.release = release_of(known);
        // The schema reports either member when it is missing or no object.
        if let (Some(Value::Object(columns)), Some(Value::Object(rows))) =
            (top.get("columns"), top.get("rows"))
        {
            table::load(self, top.get("keys"), columns, rows, "");
        }
    }
}

impl Definition {
    /// Resolves the catalog package a type node pins as `package` (`<id>@<version>`) with
    /// `digest`, and checks it by itself and against this definition. The empty path stands for
    /// a package that does not resolve (`unresolved`) or is another than the one pinned
    /// (`pinMismatch`); every other error is at its path in the package. Whether the digest is on
    /// the pin list is the resolver's to check.
    ///
    /// Each call reads and checks the whole package again, so a host keeps the [`Catalog`] of each
    /// package and definition version it meets, and does not call this for each type node.
    pub fn catalog(
        &self,
        package: &str,
        digest: &str,
        resolver: &dyn Resolve,
    ) -> Result<Catalog, LoadErrors> {
        if resolver.exhausted() {
            let path = String::new();
            return Err(LoadError::Pending { path }.into());
        }
        let bytes = resolver
            .resolve(package, digest)
            .ok_or_else(|| coded("unresolved", "", package))?;
        let doc = parse_document(&bytes).map_err(LoadError::from_json)?;
        // Another document than the one pinned is not read further.
        if nest::pin_of(&doc).as_deref() != Some(package)
            || crate::hash::value_digest(&doc).as_deref() != Ok(digest)
        {
            return Err(coded("pinMismatch", "", package).into());
        }
        Package::load_parsed(doc, &bytes, Some(resolver))?.check_with(self, Some(resolver))
    }
}
