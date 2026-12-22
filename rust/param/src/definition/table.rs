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

use super::slot::{Form, SlotValue};
use super::{
    after, coded, expr_error, invalid, later_type, obj, release_of, token, utf16_order, Input,
    LoadError, Loader, Member,
};
use crate::expr::{
    input_literal, is_id, lower, Column, Lit, NodeKind, Row, Scope, Table, Type, Val,
};
use crate::jcs::Value;

/// `limitTable` (`spec/limits.md`): the rows of one table.
pub(super) const MAX_ROWS: usize = 10_000;
/// `limitTable`: the cells of one table, rows times columns.
pub(super) const MAX_CELLS: usize = 1_000_000;

/// The roles one column of a table may have: each copies one field of a row, so a second column
/// would leave the field open. They count the product's columns; the columns of an accessory
/// (Annex C item 69), once a column can name one, count for each accessory on their own.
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
pub(super) struct LookupTable {
    pub(super) table: Table,
    pub(super) rows: Vec<Row>,
}

/// Whether `columns` and `rows` fit `limitTable`; reports a load error at `path` if not.
pub(super) fn within_limit(
    loader: &mut Loader<'_>,
    columns: &BTreeMap<String, Value>,
    rows: &BTreeMap<String, Value>,
    path: &str,
) -> bool {
    let cells = rows.len().saturating_mul(columns.len());
    if rows.len() <= MAX_ROWS && cells <= MAX_CELLS {
        return true;
    }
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
/// of a package loaded by itself is the table, at the empty path.
pub(super) fn load(
    loader: &mut Loader<'_>,
    keys: Option<&Value>,
    columns: &BTreeMap<String, Value>,
    rows: &BTreeMap<String, Value>,
    path: &str,
) -> Option<LookupTable> {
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
        let role = role_of(c);
        if let Some(role) = role.filter(|r| SINGLE.contains(r) && !single.insert(*r)) {
            let at = format!("{path}/columns/{}/role", token(id));
            loader.report(invalid(&at, format!("a second {role} column")));
        }
        if let (Some("property"), Some(Value::String(target))) = (role, c.get_member("property")) {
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
                        kinds.insert(
                            id.clone(),
                            ColKind::Typed {
                                lookup: role == Some("lookup"),
                                ty,
                            },
                        );
                    }
                    None if later_type(ty_json) => {
                        let e = loader.beyond("1.2", &at, "a column type");
                        loader.report(e);
                    }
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
                    ty: Type::Enum(e), ..
                } if loader.alone => match enum_member(cell, e) {
                    Some(member) if within => {
                        out.insert(column.clone(), Val::Enum(member.into()));
                    }
                    Some(_) => {}
                    None => {
                        loader.report(invalid(&at, format!("not a literal of type enum {e}")));
                    }
                },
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
    if let Some(i) = duplicate {
        let row = rows.keys().nth(i).expect("a row per object member");
        let at = format!("{path}/rows/{}", token(row));
        loader.report(invalid(&at, "a key tuple another row has"));
        return None;
    }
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
    Some(LookupTable {
        table: Table::new(keys, columns),
        rows: cells,
    })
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

/// A pinned table is a canonical lookup package for the loading definition.
pub(super) fn package(
    resolver: &dyn super::Resolve,
    pin: &str,
    digest: &str,
    root: &Value,
    path: &str,
) -> Result<Value, super::LoadError> {
    let text = resolver
        .resolve(pin, digest)
        .ok_or_else(|| coded("unresolved", path, pin))?;
    let doc = crate::jcs::parse_document(&text).map_err(|e| {
        coded(
            e.registry_code(),
            path,
            format!("invalid package JSON: {e}"),
        )
    })?;
    if let Err(e) = super::names::check(&doc, false) {
        return Err(coded(e[0].registry_code(), path, e[0].to_string()));
    }
    if let Some(e) = crate::schema::check_package(&doc).first() {
        return Err(invalid(path, format!("{}: {}", e.path, e.message)));
    }
    if super::nest::pin_of(&doc).as_deref() != Some(pin)
        || crate::hash::value_digest(&doc).as_deref() != Ok(digest)
    {
        return Err(coded("pinMismatch", path, pin));
    }
    if doc.get_member("for") != root.get_member("id")
        || doc.get_member("keys").is_none()
        || doc.get_member("accessories").is_some()
    {
        return Err(invalid(path, "not a lookup package for this definition"));
    }
    if let (Some(Value::String(own)), Some(Value::String(definition))) =
        (doc.get_member("language"), root.get_member("language"))
    {
        if after(release_of(own), release_of(definition)) {
            let message = format!("the package's {own} is later than the definition's language");
            return Err(invalid(path, message));
        }
    }
    Ok(doc)
}

impl Loader<'_> {
    pub(super) fn package_table(&mut self, name: &str, path: &str) -> Option<LookupTable> {
        let found = self.nested.packages.remove(name)?;
        let doc = self.keep(found)?;
        let (Some(Value::Object(columns)), Some(Value::Object(rows))) =
            (doc.get_member("columns"), doc.get_member("rows"))
        else {
            return None;
        };
        if !is_lookup_table(columns) {
            self.report(invalid(path, "expected lookup columns"));
            return None;
        }
        let table = load(self, doc.get_member("keys"), columns, rows, path)?;
        let evaluation = crate::hash::package_evaluation_projection(&doc);
        self.packages.insert(
            name.into(),
            (
                crate::hash::value_digest(&evaluation).expect("finite package"),
                crate::hash::value_digest(&doc).expect("finite package"),
            ),
        );
        Some(table)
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
