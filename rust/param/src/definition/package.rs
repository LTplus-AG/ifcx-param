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

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::report::Found;
use super::row_index::RowIndex;
use super::type_node::{Given, RowCells};
use super::{
    after, coded, invalid, names, nest, obj, release_of, str_member, table, token, Definition,
    Host, Input, LoadError, LoadErrors, Loader, Member, Resolve, LANGUAGES,
};
use crate::expr::{Scope, Type};
use crate::hash::{digest, value_digest};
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

    fn load_parsed(doc: Value, bytes: &str, host: Option<&Host<'_>>) -> Result<Self, LoadErrors> {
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
        host: Option<&Host<'_>>,
    ) -> Result<Catalog, LoadErrors> {
        let id = |pin: &str| pin.rsplit_once('@').map_or("", |(id, _)| id).to_string();
        let wanted = id(&definition.pin);
        if self.doc.get_member("for") != Some(&Value::String(wanted.clone())) {
            let message = format!("not a package for {wanted}");
            return Err(invalid("/for", message).into());
        }
        let mut found = Found::default();
        match &definition.catalog {
            Some(table) if in_family(&id(&self.pin), &table.family) => {}
            Some(table) => {
                let message = format!("outside the package family {}", table.family);
                found.push(coded("catalogFamily", "/id", message));
            }
            None => {
                let message = "the definition has no catalog table";
                found.push(coded("catalogFamily", "/id", message));
            }
        }
        if let Some(e) = self.later(definition) {
            found.push(e);
        }
        let columns = obj(self.doc.get_member("columns").unwrap_or(&Value::Null), "")?;
        let rows = obj(self.doc.get_member("rows").unwrap_or(&Value::Null), "")?;
        let properties: BTreeSet<&str> = (definition.outputs.iter())
            .filter_map(|o| o.property.as_deref())
            .collect();
        let mut kinds = BTreeMap::new();
        let mut index = RowIndex::default();
        let accessories = match self.doc.get_member("accessories") {
            Some(Value::Object(accessories)) => Some(accessories),
            _ => None,
        };
        let mut held = RowCells::new(columns, accessories);
        for (column, c) in columns {
            let at = format!("/columns/{}", token(column));
            if table::role_of(c) == Some("input") {
                let Some(input) = definition.inputs.get(column) else {
                    found.push(invalid(&at, "an input column that names no input"));
                    continue;
                };
                kinds.insert(
                    column.as_str(),
                    Kind::Input(input, index.column(column, input)),
                );
                continue;
            }
            if table::target_of(c).is_some_and(|key| properties.contains(key)) {
                found.push(table::declared_target(&at));
            }
            if let Some(Type::Enum(e)) = c.get_member("type").and_then(Type::declared) {
                if definition.enums.contains_key(&e) {
                    kinds.insert(column.as_str(), Kind::Enum(e));
                } else {
                    found.push(invalid(&format!("{at}/type"), format!("no enum {e:?}")));
                }
            }
        }
        // The column of each accessory's article number: the package loads by itself, so it has one.
        let numbers: BTreeMap<&str, &String> = (columns.iter())
            .filter(|(_, c)| table::role_of(c) == Some("article"))
            .filter_map(|(id, c)| Some((table::accessory_of(c)?, id)))
            .collect();
        // It with the `input` column that selects the accessory, if there is one.
        let mut offers = Vec::new();
        for (accessory, a) in accessories.into_iter().flatten() {
            let input = match a.get_member("input") {
                Some(Value::String(input)) => definition.inputs.get(input),
                _ => None,
            };
            if !input.is_some_and(|i| i.ty == Type::Boolean && !i.instance) {
                let at = format!("/accessories/{}/input", token(accessory));
                found.push(invalid(&at, "names no boolean, type-scoped input"));
                continue;
            }
            if let (Some(Value::String(input)), Some(number)) =
                (a.get_member("input"), numbers.get(accessory.as_str()))
            {
                if columns.contains_key(input) {
                    offers.push((input, *number));
                }
            }
        }
        let mut scope = Scope::new();
        for (name, members) in &definition.enums {
            // Declared by the definition's load, so it fits.
            let _ = scope.declare_enum(name, members.iter().map(String::as_str));
        }
        let needed: Vec<&str> = (kinds.iter())
            .filter(|(_, kind)| matches!(kind, Kind::Input(input, _) if input.has_default))
            .map(|(column, _)| *column)
            .collect();
        for (row, cells) in rows {
            if host.is_some_and(Host::exhausted) {
                let path = format!("/rows/{}", token(row));
                return Err(LoadError::Pending { path }.into());
            }
            held.push(cells);
            let mut set = Vec::new();
            let cells = obj(cells, "")?;
            let mut written = 0;
            for (column, cell) in cells {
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
                        written += usize::from(input.has_default);
                        match (table::input_cell(cell, input, &scope, at), *place) {
                            (Ok(Some(value)), Some(place)) => {
                                set.push((place, index.number(place, &value)));
                            }
                            (Ok(_), _) => {}
                            (Err(e), _) => found.push(e),
                        }
                    }
                }
            }
            table::empty_cells(&mut found, "", row, cells, &needed, written);
            for (input, number) in &offers {
                let offered = !matches!(cells.get(*number), None | Some(Value::Null));
                if cells.get(*input) == Some(&Value::Bool(true)) && !offered {
                    let at = format!("/rows/{}/{}", token(row), token(number));
                    let message =
                        format!("row {row} sets {input} and gives this accessory no number");
                    found.push(invalid(&at, message));
                }
            }
            index.row(row, set);
        }
        if !found.is_empty() {
            return Err(found.finish());
        }
        index.finish();
        Ok(Catalog {
            pin: self.pin.clone(),
            digest: self.digest.clone(),
            index,
            cells: held,
        })
    }
}

impl Package {
    /// The error of a `language` later than that of `definition`.
    fn later(&self, definition: &Definition) -> Option<LoadError> {
        let language = match self.doc.get_member("language") {
            Some(Value::String(language)) => language.as_str(),
            _ => "",
        };
        after(release_of(language), definition.release).then(|| {
            let message = format!("{language} is later than the definition's language");
            invalid("/language", message)
        })
    }

    /// Whether it has the form of a lookup package and is none of the catalog table of `definition`.
    fn is_lookup(&self, definition: &Definition) -> bool {
        let id = self.pin.rsplit_once('@').map_or("", |(id, _)| id);
        let catalog = definition.catalog.as_ref();
        let has = |member| self.doc.get_member(member).is_some();
        let lookup = match self.doc.get_member("columns") {
            Some(Value::Object(columns)) => table::is_lookup_table(columns),
            _ => false,
        };
        lookup
            && has("keys")
            && !has("accessories")
            && !catalog.is_some_and(|t| in_family(id, &t.family))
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
    /// Its input and, when its values are compared, its place in the row index.
    Input(&'d Input, Option<u32>),
    Enum(String),
}

/// A catalog package checked against a definition version ([`Definition::catalog`]). Its rows are
/// indexed once, so a run over a file keeps one for all the occurrences of the package.
#[derive(Debug, Clone)]
pub struct Catalog {
    pin: String,
    digest: String,
    pub(super) index: RowIndex,
    /// What its rows write on a type node.
    pub(super) cells: RowCells,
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
    /// input by id, in its stored form, defaults included and an unset input left out. An empty
    /// cell, `null` or left out, stands for unset. Columns of material and slot inputs are not
    /// compared.
    pub fn rows(&self, values: &BTreeMap<String, Value>) -> impl Iterator<Item = &str> {
        let found = self.index.matching(|input| values.get(input));
        found.iter().map(move |row| self.index.id(*row))
    }
}

/// The name of the document of a digest, `None` when it has none, or why it does not parse.
type Name = Result<Option<String>, LoadErrors>;

/// The bytes of catalogs a [`Catalogs`] holds. A file that pins more reads some again.
const MAX_HELD: usize = 268_435_456;

/// The catalog packages the type nodes of a file pin and the rows they name, each read once, for
/// [`Definition::evaluate_node_in`]. It holds what each pin resolved to, so a host makes a new one
/// when what its [`Resolve`] finds changes. About 256 MB are held at most.
#[derive(Debug, Default)]
pub struct Catalogs(RefCell<Held>);

#[derive(Debug, Default)]
struct Held {
    /// The pins, `<id>@<version>` and digest, that found their document, or why another did not.
    pins: BTreeMap<(String, String), Result<(), Arc<LoadErrors>>>,
    /// By digest once a resolver gave the document of that digest, so a pin of another name is no
    /// reason to parse it again.
    names: BTreeMap<String, Name>,
    /// By the document digest of the definition and the digest of the package.
    catalogs: BTreeMap<(String, String), Result<Arc<Catalog>, Arc<LoadErrors>>>,
    /// What the rows named so far give, by the document digest of the definition, the digest of the
    /// package, empty for an inline table, and the name of the table.
    given: BTreeMap<(String, String, String, u32), Arc<Given>>,
    /// About how many bytes `catalogs` and `given` take.
    size: usize,
    /// How many rows were read.
    #[cfg(test)]
    rows: usize,
}

impl Held {
    /// Counts `size` bytes more, and drops what is held when there is no room for them.
    fn add(&mut self, size: usize) {
        if self.size.saturating_add(size) > MAX_HELD {
            self.catalogs.clear();
            self.given.clear();
            self.size = 0;
        }
        self.size += size;
    }
}

impl Catalogs {
    /// As [`Definition::catalog`], each package read once for a definition version.
    pub(super) fn get(
        &self,
        definition: &Definition,
        package: &str,
        digest: &str,
        host: &Host<'_>,
    ) -> Result<Arc<Catalog>, Arc<LoadErrors>> {
        let pin = (package.to_string(), digest.to_string());
        let key = (definition.document_digest.clone(), digest.to_string());
        let known = {
            let held = self.0.borrow();
            match held.pins.get(&pin) {
                Some(Err(errors)) => return Err(Arc::clone(errors)),
                Some(Ok(())) => {
                    if let Some(known) = held.catalogs.get(&key) {
                        return known.clone();
                    }
                }
                None => {}
            }
            held.names.get(digest).cloned()
        };
        // Nothing is borrowed while the host and the check run.
        let mut name = known;
        let pending = |e: &LoadErrors| matches!(e[..], [LoadError::Pending { .. }, ..]);
        let found = match find(package, digest, host, &mut name) {
            Err(errors) if pending(&errors) => return Err(Arc::new(errors)),
            found => found.map_err(Arc::new),
        };
        {
            let mut held = self.0.borrow_mut();
            if let Some(name) = name {
                held.names.insert(digest.to_string(), name);
            }
            let outcome = found.as_ref().map(|_| ()).map_err(Arc::clone);
            held.pins.insert(pin, outcome);
        }
        let (doc, bytes) = found?;
        let read = check(definition, doc, &bytes, host);
        let read = read.map(Arc::new).map_err(Arc::new);
        let size = match &read {
            Ok(catalog) => catalog.index.size() + catalog.cells.size(),
            Err(errors) if pending(errors) => return read,
            Err(errors) => errors.size(),
        };
        let held = &mut *self.0.borrow_mut();
        held.add(size);
        held.catalogs.insert(key, read.clone());
        read
    }

    /// What the row at `row` of `table`, whose rows are in `cells`, gives a type node, read once for
    /// all its occurrences. `package` is the digest of the package that holds the rows, empty for
    /// an inline table of `definition`.
    pub(super) fn given(
        &self,
        definition: &Definition,
        package: &str,
        table: &str,
        cells: &RowCells,
        row: u32,
    ) -> Arc<Given> {
        if !cells.gives() {
            return Arc::default();
        }
        let digest = definition.document_digest.clone();
        let key = (digest, package.to_string(), table.to_string(), row);
        if let Some(known) = self.0.borrow().given.get(&key) {
            return Arc::clone(known);
        }
        let given = Arc::new(cells.given(row));
        let held = &mut *self.0.borrow_mut();
        held.add(given.size());
        held.given.insert(key, Arc::clone(&given));
        #[cfg(test)]
        {
            held.rows += 1;
        }
        given
    }

    /// How many rows were read.
    #[cfg(test)]
    pub(super) fn rows_read(&self) -> usize {
        self.0.borrow().rows
    }
}

/// The document `package` and `digest` pin, parsed, and its bytes. `name` is what is known of the
/// document of `digest`, and is set once a resolver gives it.
fn find(
    package: &str,
    digest: &str,
    host: &Host<'_>,
    name: &mut Option<Name>,
) -> Result<(Value, String), LoadErrors> {
    if host.exhausted() {
        let path = String::new();
        return Err(LoadError::Pending { path }.into());
    }
    let bytes = host
        .resolve(package, digest)
        .ok_or_else(|| coded("unresolved", "", package))?;
    let mismatch = || LoadErrors::from(coded("pinMismatch", "", package));
    match name {
        Some(Err(errors)) => return Err(errors.clone()),
        Some(Ok(known)) if known.as_deref() != Some(package) => return Err(mismatch()),
        _ => {}
    }
    let doc = parse_document(&bytes).map_err(|e| LoadErrors::from(LoadError::from_json(e)));
    let own = match &doc {
        Ok(doc) => value_digest(doc).as_deref() == Ok(digest),
        Err(_) => crate::hash::digest(bytes.as_bytes()) == digest,
    };
    let found = doc.as_ref().map(nest::pin_of).map_err(Clone::clone);
    let named = matches!(&found, Ok(Some(found)) if found == package);
    if own {
        *name = Some(found);
    }
    // Another document than the one pinned is not read further.
    match (doc?, own && named) {
        (doc, true) => Ok((doc, bytes)),
        _ => Err(mismatch()),
    }
}

/// The catalog package in `doc`, checked by itself and against `definition`.
fn check(
    definition: &Definition,
    doc: Value,
    bytes: &str,
    host: &Host<'_>,
) -> Result<Catalog, LoadErrors> {
    Package::load_parsed(doc, bytes, Some(host))?.check_with(definition, Some(host))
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
            let accessories = match top.get("accessories") {
                Some(Value::Object(accessories)) => Some(accessories),
                _ => None,
            };
            table::load(self, top.get("keys"), columns, accessories, rows, "");
        }
    }
}

impl Definition {
    /// As [`Document::check_package`](crate::document::Document::check_package).
    pub(crate) fn check_package(
        &self,
        text: &str,
        host: &Host<'_>,
    ) -> Result<Option<Catalog>, LoadErrors> {
        let doc = parse_document(text).map_err(LoadError::from_json)?;
        let bytes = canonical_string(&doc).map_err(|e| invalid("", e.to_string()))?;
        let package = Package::load_parsed(doc, &bytes, Some(host))?;
        let own = self.pin.rsplit_once('@').map(|(id, _)| id);
        let of = match package.doc.get_member("for") {
            Some(Value::String(of)) => Some(of.as_str()),
            _ => None,
        };
        if own == of && package.is_lookup(self) {
            let mut found = table::enum_errors(&package.doc, &self.enums, host)?;
            if let Some(e) = package.later(self) {
                found.push(e);
            }
            return match found.is_empty() {
                true => Ok(None),
                false => Err(found.finish()),
            };
        }
        package.check_with(self, Some(host)).map(Some)
    }

    /// Resolves the catalog package a type node pins as `package` (`<id>@<version>`) with
    /// `digest`, and checks it by itself and against this definition. The empty path stands for
    /// a package that does not resolve (`unresolved`) or is another than the one pinned
    /// (`pinMismatch`); every other error is at its path in the package. Whether the digest is on
    /// the pin list is the resolver's to check.
    ///
    /// Each call reads and checks the whole package again, so a host keeps the [`Catalog`] of each
    /// package and definition version it meets, and does not call this for each type node.
    /// [`Catalogs`] does so for the evaluation of nodes.
    pub fn catalog(
        &self,
        package: &str,
        digest: &str,
        resolver: &dyn Resolve,
    ) -> Result<Catalog, LoadErrors> {
        let host = &Host::new(resolver);
        let (doc, bytes) = find(package, digest, host, &mut None)?;
        check(self, doc, &bytes, host)
    }
}
