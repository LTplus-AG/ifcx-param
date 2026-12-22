// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tables of definitions and data packages (`docs/spec-sketch.md`, Tables and data packages;
//! `spec/builtins.md`, `lookup`). The columns of an inline table and of a catalog package may mix
//! every role; a pinned lookup package has at least one `lookup` column and no `input` column.
//! Each `lookup` and `property` column has a declared value type; the metadata roles carry
//! literals checked per role, and key tuples of complete rows are unique. The cells of an
//! `input` column are checked with [`input_cell`], once the inputs are known.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::report::{Found, LoadErrors};
use super::slot::{Form, SlotValue};
use super::{
    after, coded, expr_error, invalid, later_type, obj, release_of, token, utf16_order, Input,
    LoadError, Loader, Member,
};
use crate::expr::{
    input_literal, is_id, lower, Column, Lit, NodeKind, Row, Scope, Table, TableRows, Type, Val,
};
use crate::jcs::Value;

/// `limitTable` (`spec/limits.md`): the rows of one table.
pub(super) const MAX_ROWS: usize = 10_000;
/// `limitTable`: the cells of one table, rows times columns.
pub(super) const MAX_CELLS: usize = 1_000_000;

/// The roles one column of a table may have: each copies one field of a row, so a second column
/// would leave the field open. The columns of the product count together, and so do those of each
/// accessory (Annex C item 172).
const SINGLE: &[&str] = &[
    "article",
    "gln",
    "gtin",
    "status",
    "successor",
    "text",
    "validFrom",
    "validTo",
];

/// A table as typing sees it, and the `lookup` and `property` cells of its rows.
#[derive(Debug, Clone)]
pub(super) struct LookupTable {
    pub(super) table: Arc<Table>,
    pub(super) rows: Arc<TableRows>,
}

/// What the check of a lookup package leaves to each definition that pins it, the paths in the
/// package: the columns of a type a later release adds, and those of the definition's enums.
#[derive(Default)]
pub(super) struct Waiting {
    later: Vec<String>,
    enums: BTreeMap<String, EnumCells>,
    /// By enum, the errors of the cells that are no literal of it, whatever its members.
    malformed: BTreeMap<String, Found>,
}

/// The columns of one enum in a lookup package, and their cells.
#[derive(Debug, Default)]
struct EnumCells {
    /// The path of each column's `type`.
    columns: Vec<String>,
    /// Where the cells of each member are, so a definition looks each member up once.
    members: BTreeMap<String, Vec<String>>,
    /// The report of [`Waiting::malformed`].
    malformed: Option<LoadErrors>,
}

/// Whether `columns` and `rows` fit `limitTable`.
pub(super) fn fits(columns: &BTreeMap<String, Value>, rows: &BTreeMap<String, Value>) -> bool {
    rows.len() <= MAX_ROWS && rows.len().saturating_mul(columns.len()) <= MAX_CELLS
}

/// Whether `columns` and `rows` fit `limitTable`; reports a load error at `path` if not.
pub(super) fn within_limit(
    loader: &mut Loader<'_>,
    columns: &BTreeMap<String, Value>,
    rows: &BTreeMap<String, Value>,
    path: &str,
) -> bool {
    if fits(columns, rows) {
        return true;
    }
    let cells = rows.len().saturating_mul(columns.len());
    loader.report(coded(
        "limitTable",
        path,
        format!("{} rows and {cells} cells", rows.len()),
    ));
    false
}

/// A column's `role` string, if present.
pub(super) fn role_of(column: &Value) -> Option<&str> {
    match column.get_member("role") {
        Some(Value::String(r)) => Some(r.as_str()),
        _ => None,
    }
}

/// The property a `property` column writes.
pub(super) fn target_of(column: &Value) -> Option<&str> {
    match (role_of(column), column.get_member("property")) {
        (Some("property"), Some(Value::String(key))) => Some(key.as_str()),
        _ => None,
    }
}

/// The accessory a column holds a field of; `None` for a column of the product.
pub(super) fn accessory_of(column: &Value) -> Option<&str> {
    match column.get_member("accessory") {
        Some(Value::String(accessory)) => Some(accessory),
        _ => None,
    }
}

/// The error of the `property` column at `at` that writes a property the definition declares. The keys
/// no column writes under any definition are in the schema (`propertyTarget`).
pub(super) fn declared_target(at: &str) -> LoadError {
    let message = "a property the definition itself writes";
    invalid(&format!("{at}/property"), message)
}

/// Whether `columns` forms a lookup table: at least one `lookup` column and no `input` column.
pub(super) fn is_lookup_table(columns: &BTreeMap<String, Value>) -> bool {
    let mut has_lookup = false;
    for column in columns.values() {
        match role_of(column) {
            Some("input") => return false,
            Some("lookup") => has_lookup = true,
            _ => {}
        }
    }
    has_lookup
}

enum ColKind {
    /// Typed by an input, which the caller checks.
    Input,
    Typed {
        lookup: bool,
        ty: Type,
    },
    Text,
    Localised,
    Status,
    Date,
    Successor,
}

/// Whether `s` is a valid ISO 8601 `YYYY-MM-DD` calendar date.
fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b[..4].iter().all(u8::is_ascii_digit)
        || !b[5..7].iter().all(u8::is_ascii_digit)
        || !b[8..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let year: u32 = s[..4].parse().unwrap_or(0);
    let month: u32 = s[5..7].parse().unwrap_or(0);
    let day: u32 = s[8..].parse().unwrap_or(0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

fn check_metadata_cell(
    kind: &ColKind,
    cell: &Value,
    rows: &BTreeMap<String, Value>,
    at: &str,
    loader: &mut Loader<'_>,
) {
    match kind {
        ColKind::Text => {
            if !matches!(cell, Value::String(_)) {
                loader.report(invalid(at, "expected a string"));
            }
        }
        ColKind::Localised => {
            let valid = matches!(
                cell,
                Value::Object(m)
                    if !m.is_empty()
                        && !m.contains_key("enum")
                        && !m.contains_key("member")
                        && m.iter().all(|(k, v)| {
                            crate::schema::pattern::language_tag(k)
                                && matches!(v, Value::String(_))
                        })
            );
            if !valid {
                loader.report(invalid(at, "expected localised text"));
            }
        }
        ColKind::Status => {
            if !matches!(cell, Value::String(s) if s == "active" || s == "discontinued") {
                loader.report(invalid(at, "status must be active or discontinued"));
            }
        }
        ColKind::Date => {
            if !matches!(cell, Value::String(s) if is_iso_date(s)) {
                loader.report(invalid(at, "expected ISO date YYYY-MM-DD"));
            }
        }
        ColKind::Successor => match cell {
            Value::String(s) => {
                let valid = match s.split_once('#') {
                    Some((pkg, row)) => !pkg.is_empty() && !row.is_empty() && !row.contains('#'),
                    None => rows.contains_key(s),
                };
                if !valid {
                    loader.report(invalid(at, "unknown successor row"));
                }
            }
            _ => loader.report(invalid(at, "expected a successor string")),
        },
        ColKind::Input | ColKind::Typed { .. } => unreachable!("handled by the caller"),
    }
}

/// Loads the table at `path` but for the cells of its `input` columns, reporting each load
/// error: the table as typing sees it and its rows, `None` if it has a load error. The document
/// of a package loaded by itself is the table, at the empty path, and its `accessories` are those
/// a column may name; an inline table has none.
pub(super) fn load(
    loader: &mut Loader<'_>,
    keys: Option<&Value>,
    columns: &BTreeMap<String, Value>,
    accessories: Option<&BTreeMap<String, Value>>,
    rows: &BTreeMap<String, Value>,
    path: &str,
) -> Option<LookupTable> {
    let (table, twice) = read(loader, keys, columns, accessories, rows, path)?;
    match twice {
        Some(e) => {
            loader.report(e);
            None
        }
        None => Some(table),
    }
}

/// As [`load`], with the error of the first repeated key tuple beside the table: a lookup package
/// has it only once the cells of its enums are known to be right.
fn read(
    loader: &mut Loader<'_>,
    keys: Option<&Value>,
    columns: &BTreeMap<String, Value>,
    accessories: Option<&BTreeMap<String, Value>>,
    rows: &BTreeMap<String, Value>,
    path: &str,
) -> Option<(LookupTable, Option<LoadError>)> {
    let before = loader.errors.pushed();
    let within = within_limit(loader, columns, rows, path);
    // An array of ids, as the schema checked, each naming a lookup column (`spec/wire-schemas.md`,
    // What the schemas do not check).
    // Without `keys` no row is unique, as in docs/examples/tools/lower.mjs.
    let keyed = matches!(keys, Some(Value::Array(_)));
    let keys: Vec<String> = match keys {
        Some(Value::Array(ks)) => (ks.iter())
            .filter_map(|k| match k {
                Value::String(k) => Some(k.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    for (i, k) in keys.iter().enumerate() {
        let at = format!("{path}/keys/{i}");
        match columns.get(k) {
            None => loader.report(invalid(&at, "names no column")),
            Some(c) if role_of(c) != Some("lookup") => {
                loader.report(invalid(&at, "not a lookup column"));
            }
            Some(_) => {}
        }
    }
    let mut kinds = BTreeMap::new();
    let mut broken_enum = false;
    let mut single = BTreeSet::new();
    let mut targets = BTreeSet::new();
    for (id, c) in utf16_order(columns) {
        let (role, accessory) = (role_of(c), accessory_of(c));
        if let Some(role) = role.filter(|r| SINGLE.contains(r) && !single.insert((*r, accessory))) {
            let at = format!("{path}/columns/{}/role", token(id));
            let whose = accessory.map_or(String::new(), |a| format!(" of accessory {a}"));
            loader.report(invalid(&at, format!("a second {role} column{whose}")));
        }
        if let Some(a) = accessory {
            if !accessories.is_some_and(|all| all.contains_key(a)) {
                let at = format!("{path}/columns/{}/accessory", token(id));
                loader.report(invalid(&at, format!("no accessory {a}")));
            }
        }
        if let Some(target) = target_of(c) {
            if !targets.insert(target) {
                let at = format!("{path}/columns/{}/property", token(id));
                loader.report(invalid(&at, "a second column of one property"));
            }
        }
        match role {
            Some("input") => {
                kinds.insert(id.clone(), ColKind::Input);
            }
            Some("lookup") | Some("property") => {
                let at = format!("{path}/columns/{}/type", token(id));
                let ty_json = c.get_member("type").unwrap_or(&Value::Null);
                match Type::declared(ty_json) {
                    // As for an input of a broken enum, its error is already reported.
                    Some(Type::Enum(e)) if loader.broken.contains(&e) => broken_enum = true,
                    Some(Type::Enum(e)) if !loader.alone && !loader.enums.contains_key(&e) => {
                        loader.report(invalid(&at, format!("no enum {e:?}")));
                    }
                    Some(
                        ty @ (Type::Quantity(_)
                        | Type::Integer
                        | Type::Boolean
                        | Type::String
                        | Type::Enum(_)),
                    ) => {
                        if let (Type::Enum(e), Some(waiting)) = (&ty, &mut loader.waiting) {
                            let cells = waiting.enums.entry(e.clone()).or_default();
                            cells.columns.push(at);
                        }
                        // The schema refuses one on a lookup column.
                        if role == Some("property") {
                            let at = format!("{path}/columns/{}", token(id));
                            loader.display_unit(c.get_member("displayUnit"), &ty, &at);
                        }
                        kinds.insert(
                            id.clone(),
                            ColKind::Typed {
                                lookup: role == Some("lookup"),
                                ty,
                            },
                        );
                    }
                    None if later_type(ty_json) => match &mut loader.waiting {
                        Some(waiting) => waiting.later.push(at),
                        None => {
                            let e = loader.beyond("1.2", &at, "a column type");
                            loader.report(e);
                        }
                    },
                    _ => loader.report(invalid(&at, "not a value type")),
                }
            }
            Some("article") | Some("gtin") | Some("gln") => {
                kinds.insert(id.clone(), ColKind::Text);
            }
            Some("text") => {
                kinds.insert(id.clone(), ColKind::Localised);
            }
            Some("status") => {
                kinds.insert(id.clone(), ColKind::Status);
            }
            Some("validFrom") | Some("validTo") => {
                kinds.insert(id.clone(), ColKind::Date);
            }
            Some("successor") => {
                kinds.insert(id.clone(), ColKind::Successor);
            }
            _ => {
                let role = if let Value::Object(_) = c {
                    "/role"
                } else {
                    ""
                };
                let at = format!("{path}/columns/{}{role}", token(id));
                loader.report(invalid(&at, "not a column role"));
            }
        }
    }
    for accessory in accessories.into_iter().flat_map(BTreeMap::keys) {
        if !single.contains(&("article", Some(accessory.as_str()))) {
            let at = format!("{path}/accessories/{}", token(accessory));
            loader.report(invalid(&at, "no article column names this accessory"));
        }
    }
    // Validate the authored cells even when the table is too large. Only build rows and
    // run the tuple check for a table within the limit.
    let mut cells = Vec::with_capacity(if within { rows.len() } else { 0 });
    for (row, r) in rows {
        let at = format!("{path}/rows/{}", token(row));
        if loader.stopped(&at) {
            return None;
        }
        // The schema's check reports the first of a table's.
        if !is_id(row) {
            loader.report(invalid(&at, "a row id outside the id grammar"));
        }
        let Some(r) = loader.keep(obj(r, &at)) else {
            continue;
        };
        let mut out = Row::new();
        for (column, cell) in r {
            let at = format!("{at}/{}", token(column));
            let Some(kind) = kinds.get(column) else {
                if !columns.contains_key(column) {
                    loader.report(invalid(&at, "a cell of no column"));
                }
                continue;
            };
            if *cell == Value::Null {
                continue;
            }
            match kind {
                ColKind::Input => {}
                // The enum is one of the definition the package is for: only its name is known.
                ColKind::Typed {
                    ty: ty @ Type::Enum(e),
                    ..
                } if loader.alone => {
                    let member = enum_member(cell, e);
                    if let (Some(member), true) = (member, within) {
                        out.insert(column.clone(), Val::Enum(member.into()));
                    }
                    match (member, &mut loader.waiting) {
                        (Some(member), Some(waiting)) => {
                            let cells = waiting.enums.entry(e.clone()).or_default();
                            cells.members.entry(member.into()).or_default().push(at);
                        }
                        // No enum is in scope, so this is the error of its form.
                        (None, Some(waiting)) => {
                            if let Err(wrong) = input_literal(cell, ty, &loader.scope) {
                                let found = waiting.malformed.entry(e.clone()).or_default();
                                found.push(expr_error(&at, wrong));
                            }
                        }
                        (Some(_), None) => {}
                        (None, None) => {
                            loader.report(invalid(&at, format!("not a literal of type enum {e}")));
                        }
                    }
                }
                ColKind::Typed { ty, .. } => {
                    let lit = cell_literal(cell, ty, &loader.scope).map_err(|e| expr_error(&at, e));
                    if let Some(lit) = loader.keep(lit) {
                        if within {
                            out.insert(column.clone(), Val::from_lit(&lit));
                        }
                    }
                }
                _ => check_metadata_cell(kind, cell, rows, &at, loader),
            }
        }
        if within {
            cells.push(out);
        }
    }
    if broken_enum || loader.errors.pushed() != before {
        return None;
    }
    // Key tuples are unique among the rows whose key cells are all set.
    let duplicate = if !keyed {
        None
    } else if keys.is_empty() {
        (cells.len() > 1).then_some(1)
    } else {
        duplicate_key(&keys, &cells)
    };
    let twice = duplicate.map(|i| {
        let row = rows.keys().nth(i).expect("a row per object member");
        let at = format!("{path}/rows/{}", token(row));
        invalid(&at, "a key tuple another row has")
    });
    let columns = kinds
        .into_iter()
        .map(|(id, kind)| {
            let col = match kind {
                ColKind::Typed { lookup, ty } => Column::new(lookup, Some(ty)),
                _ => Column::new(false, None),
            };
            (id, col)
        })
        .collect();
    let table = Table::new(keys, columns);
    let table = LookupTable {
        rows: Arc::new(TableRows::new(&table, cells)),
        table: Arc::new(table),
    };
    Some((table, twice))
}

/// The member a cell names when it is a literal of the enum `name`, `{"enum", "member"}`.
pub(super) fn enum_member<'a>(cell: &'a Value, name: &str) -> Option<&'a str> {
    match (cell, cell.get_member("enum"), cell.get_member("member")) {
        (Value::Object(m), Some(Value::String(e)), Some(Value::String(member)))
            if m.len() == 2 && e == name =>
        {
            Some(member)
        }
        _ => None,
    }
}

/// Reports the empty cells of `row`, whose cells are `cells`, in the `needed` columns, those of inputs
/// with a default, of the table at `path`. `written` of these columns hold a value.
pub(super) fn empty_cells(
    found: &mut Found,
    path: &str,
    row: &str,
    cells: &BTreeMap<String, Value>,
    needed: &[&str],
    written: usize,
) {
    let count = needed.len() - written;
    if count == 0 {
        return;
    }
    let path = format!("{path}/rows/{}", token(row));
    let empty = (needed.iter().copied())
        .filter(|column| matches!(cells.get(*column), None | Some(Value::Null)));
    let error = |column: &str| empty_cell(&format!("{path}/{}", token(column)), row, column);
    found.members(&path, count, empty.map(error));
}

/// The error of a cell at `at` that is `null` or left out, though its input has a default (Annex C
/// item 168).
pub(super) fn empty_cell(at: &str, row: &str, column: &str) -> LoadError {
    let message = format!(
        "row {row:?} leaves column {column:?} empty, and the input has a default: write the value"
    );
    invalid(at, message)
}

/// The value a cell of an `input` column sets on `input`: a literal as the input's `default` is,
/// in the units its type lists, that passes its range, step or `allowed` test. A `null` cell sets
/// none. The `{"uri"}` of a material and the slot value of a slot are checked and give none
/// either, since rows are not compared by them. The candidate of a slot value is not loaded here:
/// the carrier checks run on the type node that takes the value.
pub(super) fn input_cell(
    cell: &Value,
    input: &Input,
    scope: &Scope,
    at: impl Fn() -> String,
) -> Result<Option<Val>, LoadError> {
    match (cell, &input.ty) {
        (Value::Null, _) => Ok(None),
        (Value::Object(m), Type::Material) => match m.get("uri") {
            Some(Value::String(uri)) if m.len() == 1 && crate::schema::pattern::https_uri(uri) => {
                Ok(None)
            }
            _ => Err(invalid(&at(), "not a {uri} with an https URI")),
        },
        (_, Type::Slot) => match SlotValue::parse(cell, Form::Literal) {
            Some(_) => Ok(None),
            None => Err(invalid(&at(), "not a slot value")),
        },
        (_, ty) => {
            let lit = input_literal(cell, ty, scope).map_err(|e| expr_error(&at(), e))?;
            let value = Val::from_lit(&lit);
            match input.test.as_ref().and_then(|t| t.test_val(&value)) {
                None => Ok(Some(value)),
                Some(code) => {
                    let message = format!("a cell that fails its input's test ({code})");
                    Err(invalid(&at(), message))
                }
            }
        }
    }
}

/// A table cell of its column's type: as [`input_literal`], but a quantity cell may take a
/// compound unit, since only an input's literals are held to the units their type lists (T1).
pub(crate) fn cell_literal(
    cell: &Value,
    ty: &Type,
    scope: &Scope,
) -> Result<Lit, crate::expr::Error> {
    if let (Type::Quantity(dim), Some(_)) = (ty, cell.get_member("u")) {
        if let Ok(NodeKind::Lit(Lit::Quantity { value, dim: d })) =
            lower(cell, scope).map(|n| n.kind)
        {
            if d == *dim {
                return Ok(Lit::Quantity { value, dim: d });
            }
        }
    }
    input_literal(cell, ty, scope)
}

/// A lookup package, checked as far as every definition that pins it reads it
/// alike. [`Loader::package_table`] checks the rest for each.
#[derive(Debug)]
pub(super) struct Pinned {
    /// Its `<id>@<version>`.
    pub(super) pin: String,
    /// Its `for`, the id of its definition.
    definition: Option<Value>,
    language: Option<Value>,
    /// Whether it has `keys` and no `accessories`.
    lookup: bool,
    /// The error of its first string or member name not in NFC.
    not_nfc: Option<LoadError>,
    /// Its evaluation and document digests.
    digests: (String, String),
    /// `None` when its columns are not those of a lookup table.
    checked: Option<Checked>,
}

/// The table of a lookup package.
#[derive(Debug)]
struct Checked {
    /// The errors that no definition changes, at their paths in the package. Without one, `table`
    /// is there.
    errors: Option<LoadErrors>,
    /// The columns of a type a later release adds, as [`Waiting`] has them.
    later: Vec<String>,
    enums: BTreeMap<String, EnumCells>,
    /// The error of the first repeated key tuple.
    twice: Option<LoadError>,
    table: Option<LookupTable>,
}

/// How a lookup package fits the document whose tables pin it.
pub(super) struct Fit {
    /// Its load errors there, at their paths in the package.
    errors: Option<LoadErrors>,
    /// Whether it reads an enum whose own error is already reported.
    broken: bool,
}

impl Pinned {
    /// Parses and checks `text`, what a resolver gave for `digest`, and says whether it is the
    /// document of that digest. The error is of the package as a whole, at the empty path, or
    /// pending at the row where a watchdog stopped the check.
    pub(super) fn read(
        resolver: &super::Host<'_>,
        text: &str,
        digest: &str,
    ) -> (Result<Self, LoadError>, bool) {
        let doc = match crate::jcs::parse_document(text) {
            Ok(doc) => doc,
            Err(e) => {
                let message = format!("invalid package JSON: {e}");
                let own = crate::hash::digest(text.as_bytes()) == digest;
                return (Err(coded(e.registry_code(), "", message)), own);
            }
        };
        let own = crate::hash::value_digest(&doc).as_deref() == Ok(digest);
        (Self::of(resolver, &doc, digest, own), own)
    }

    fn of(
        resolver: &super::Host<'_>,
        doc: &Value,
        digest: &str,
        own: bool,
    ) -> Result<Self, LoadError> {
        let found = super::names::check(doc, false)
            .map_err(|e| coded(e[0].registry_code(), "", e[0].to_string()))?;
        if let Some(e) = crate::schema::check_package(doc).first() {
            return Err(invalid("", format!("{}: {}", e.path, e.message)));
        }
        if !own {
            return Err(coded("pinMismatch", "", digest));
        }
        let evaluation = crate::hash::package_evaluation_projection(doc);
        let evaluation = crate::hash::value_digest(&evaluation).expect("finite package");
        Ok(Self {
            pin: super::nest::pin_of(doc).unwrap_or_default(),
            definition: doc.get_member("for").cloned(),
            language: doc.get_member("language").cloned(),
            lookup: doc.get_member("keys").is_some() && doc.get_member("accessories").is_none(),
            not_nfc: (!found.is_empty()).then(|| {
                let e = &found.finish()[0];
                coded(e.registry_code(), "", e.to_string())
            }),
            digests: (evaluation, digest.to_string()),
            checked: Checked::of(resolver, doc)?,
        })
    }

    /// Whether it is a lookup package for the definition `root`, or the error, at the empty path.
    pub(super) fn is_for(&self, root: &Value) -> Result<(), LoadError> {
        if let Some(e) = &self.not_nfc {
            return Err(e.clone());
        }
        if self.definition.as_ref() != root.get_member("id") || !self.lookup {
            return Err(invalid("", "not a lookup package for this definition"));
        }
        if let (Some(Value::String(own)), Some(Value::String(definition))) =
            (&self.language, root.get_member("language"))
        {
            if after(release_of(own), release_of(definition)) {
                let message =
                    format!("the package's {own} is later than the definition's language");
                return Err(invalid("", message));
            }
        }
        Ok(())
    }
}

impl Checked {
    /// The table of the package `doc`, or pending when a watchdog stops its check.
    fn of(resolver: &super::Host<'_>, doc: &Value) -> Result<Option<Self>, LoadError> {
        let (Some(Value::Object(columns)), Some(Value::Object(rows))) =
            (doc.get_member("columns"), doc.get_member("rows"))
        else {
            return Ok(None);
        };
        if !is_lookup_table(columns) {
            return Ok(None);
        }
        let mut loader = Loader {
            host: Some(resolver),
            alone: true,
            waiting: Some(Waiting::default()),
            ..Loader::default()
        };
        // A package with accessories is no lookup package.
        let read = read(&mut loader, doc.get_member("keys"), columns, None, rows, "");
        let mut waiting = loader.waiting.take().unwrap_or_default();
        for (name, found) in waiting.malformed {
            waiting.enums.entry(name).or_default().malformed = Some(found.finish());
        }
        let errors = (!loader.errors.is_empty()).then(|| loader.finish());
        if let Some([e @ LoadError::Pending { .. }, ..]) = errors.as_deref() {
            return Err(e.clone());
        }
        let (table, twice) = read.unzip();
        Ok(Some(Self {
            errors,
            later: waiting.later,
            enums: waiting.enums,
            twice: twice.flatten(),
            table,
        }))
    }
}

impl Loader<'_> {
    /// The table `name`, whose package is resolved. Its errors stand at `path`, the table's, and
    /// below it. A package is checked against the document once.
    pub(super) fn package_table(&mut self, name: &str, path: &str) -> Option<LookupTable> {
        let found = self.nested.packages.remove(name)?;
        let package = self.keep(found)?;
        let digest = &package.digests.1;
        if !self.fits.contains_key(digest) {
            let fit = self.fit(&package);
            self.fits.insert(digest.clone(), fit);
        }
        let fit = &self.fits[digest];
        if let Some(errors) = &fit.errors {
            self.errors.below(path, errors);
            return None;
        }
        if fit.broken {
            return None;
        }
        let table = package.checked.as_ref()?.table.clone()?;
        self.packages.insert(name.into(), package.digests.clone());
        Some(table)
    }

    /// How `package` fits the document: its own errors, and those of the types and enums that wait
    /// for the document.
    fn fit(&self, package: &Pinned) -> Fit {
        #[cfg(test)]
        tests::FITS.with(|n| n.set(n.get() + 1));
        let mut found = Found::default();
        let mut broken = false;
        match &package.checked {
            None => found.push(invalid("", "expected lookup columns")),
            Some(checked) => {
                if let Some(errors) = &checked.errors {
                    found.below("", errors);
                }
                for at in &checked.later {
                    found.push(self.beyond("1.2", at, "a column type"));
                }
                for (name, cells) in &checked.enums {
                    match self.broken.contains(name) {
                        true => broken = true,
                        false => cells.check(name, self.enums.get(name), &mut found),
                    }
                }
                if let (Some(e), true) = (&checked.twice, found.is_empty() && !broken) {
                    found.push(e.clone());
                }
            }
        }
        Fit {
            errors: (!found.is_empty()).then(|| found.finish()),
            broken,
        }
    }
}

/// The errors that a definition with `enums` whose table pins the lookup package `doc` finds in its enum
/// columns, at their paths in the package. The package has loaded by itself.
pub(super) fn enum_errors(
    doc: &Value,
    enums: &BTreeMap<String, BTreeSet<String>>,
    host: &super::Host<'_>,
) -> Result<Found, LoadError> {
    let mut found = Found::default();
    let checked = Checked::of(host, doc)?;
    for (name, cells) in checked.iter().flat_map(|checked| &checked.enums) {
        cells.check(name, enums.get(name), &mut found);
    }
    Ok(found)
}

impl EnumCells {
    /// Reports each cell that is no literal of the enum `name` with these members, or each column
    /// when the definition has no such enum.
    fn check(&self, name: &str, members: Option<&BTreeSet<String>>, found: &mut Found) {
        let Some(members) = members else {
            for at in &self.columns {
                found.push(invalid(at, format!("no enum {name:?}")));
            }
            return;
        };
        if let Some(malformed) = &self.malformed {
            found.below("", malformed);
        }
        for (member, cells) in &self.members {
            if !members.contains(member) {
                for at in cells {
                    found.push(invalid(at, format!("{member:?} is not a member of {name}")));
                }
            }
        }
    }
}

/// Find the first repeated complete tuple. Numbers compare as normalized SI doubles.
/// An ordered set avoids a quadratic scan over up to 10,000 rows. A key named twice adds nothing
/// to a tuple, so the tuples hold the distinct ones: `limitTable` bounds those, and nothing the
/// length of `keys`.
pub(crate) fn duplicate_key(keys: &[String], rows: &[Row]) -> Option<usize> {
    #[derive(Eq, PartialEq, Ord, PartialOrd)]
    enum Key<'a> {
        Integer(i64),
        Number(u64),
        Boolean(bool),
        String(&'a str),
        Enum(&'a str),
        List(Vec<Key<'a>>),
    }
    fn key(v: &Val) -> Key<'_> {
        match v {
            Val::Integer(n) => Key::Integer(*n),
            Val::Number(n) => Key::Number(if *n == 0.0 { 0 } else { n.to_bits() }),
            Val::Boolean(b) => Key::Boolean(*b),
            Val::String(s) => Key::String(s),
            Val::Enum(s) => Key::Enum(s),
            Val::List(l) => Key::List(l.iter().map(key).collect()),
        }
    }
    if keys.is_empty() {
        return None;
    }
    let keys: BTreeSet<&String> = keys.iter().collect();
    let mut seen = BTreeSet::new();
    rows.iter().position(|row| {
        let tuple: Option<Vec<_>> = keys.iter().map(|k| row.get(*k).map(key)).collect();
        tuple.is_some_and(|t| !seen.insert(t))
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use crate::document::Document;
    use crate::hash::digest;
    use crate::jcs::{canonical_string, parse};

    thread_local! {
        /// The packages checked against a document.
        pub(super) static FITS: Cell<usize> = const { Cell::new(0) };
    }

    /// The enum cells of a package are checked against a document once, whether they fit or not.
    #[test]
    fn a_package_is_checked_against_a_document_once() {
        for (member, loads) in [("oak", true), ("elm", false)] {
            let package = format!(
                r#"{{"form": "canonical", "kind": "package", "id": "example.org/sizes",
                "version": "1.0.0", "for": "example.org/rack", "language": "ifcx-param/1.0",
                "licence": "CC0-1.0", "outputGrant": "ifcx-param-output-1.0", "keys": ["f"],
                "columns": {{"f": {{"role": "lookup", "type": {{"enum": "Finish"}}}}}},
                "rows": {{"a": {{"f": {{"enum": "Finish", "member": "{member}"}}}}}}}}"#
            );
            let package = canonical_string(&parse(&package).expect("JSON")).expect("finite");
            let pin = digest(package.as_bytes());
            let fits = |n: usize| {
                let tables: Vec<String> = (0..n)
                    .map(|i| {
                        format!(
                            r#""t{i}": {{"package": "example.org/sizes@1.0.0", "digest": "{pin}"}}"#
                        )
                    })
                    .collect();
                let text = format!(
                    r#"{{"form": "source", "kind": "definition", "id": "example.org/rack",
                    "version": "1.0.0", "language": "ifcx-param/1.0", "class": "IfcFurniture",
                    "enums": {{"Finish": ["oak", "ash"]}}, "inputs": {{}}, "tables": {{{}}},
                    "representations": [{{"identifier": "Body", "ops": []}}]}}"#,
                    tables.join(", ")
                );
                FITS.with(|f| f.set(0));
                let resolve = |_: &str, _: &str| Some(package.clone());
                let total = Document::load_with(&text, &resolve).map_err(|e| e.total());
                assert_eq!(total.err(), (!loads).then_some(n));
                FITS.with(Cell::get)
            };
            let one = fits(1);
            assert!(one > 0);
            assert_eq!(fits(100), one);
        }
    }
}
