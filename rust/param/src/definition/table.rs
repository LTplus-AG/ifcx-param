// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Inline lookup tables (`docs/spec-sketch.md`, Tables and data packages; `spec/builtins.md`,
//! `lookup`): a table whose columns all have the role `lookup` loads with its rows, which
//! `lookup` reads. Each column has a value type, each cell is `null` or a literal of its
//! column's type, and the key tuples of the rows whose key cells are all set are unique.

use std::collections::BTreeMap;

use super::{coded, expr_error, invalid, later_type, obj, token, Loader, Member};
use crate::expr::{input_literal, lower, Column, Lit, NodeKind, Row, Scope, Table, Type, Val};
use crate::jcs::Value;

/// `limitTable` (`spec/limits.md`): the rows of one table.
pub(super) const MAX_ROWS: usize = 10_000;
/// `limitTable`: the cells of one table, rows times columns.
pub(super) const MAX_CELLS: usize = 1_000_000;

/// A lookup table as typing sees it, and its rows.
pub(super) struct LookupTable {
    pub(super) table: Table,
    pub(super) rows: Vec<Row>,
}

/// Whether `columns` and `rows` fit `limitTable`; reports a load error at `path` if not.
pub(super) fn within_limit(
    loader: &mut Loader,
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

/// Whether every column of `columns` has the role `lookup`.
pub(super) fn is_lookup(columns: &BTreeMap<String, Value>) -> bool {
    !columns.is_empty()
        && (columns.values())
            .all(|c| matches!(c.get_member("role"), Some(Value::String(r)) if r == "lookup"))
}

/// Loads the lookup table at `path`, reporting each load error: the table as typing sees it and
/// its rows, `None` if it has a load error.
pub(super) fn lookup_table(
    loader: &mut Loader,
    keys: Option<&Value>,
    columns: &BTreeMap<String, Value>,
    rows: &BTreeMap<String, Value>,
    path: &str,
) -> Option<LookupTable> {
    let before = loader.errors.len();
    let within = within_limit(loader, columns, rows, path);
    // An array of ids, as the schema checked, each naming a column (`spec/wire-schemas.md`,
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
        if !columns.contains_key(k) {
            loader.report(invalid(&format!("{path}/keys/{i}"), "names no column"));
        }
    }
    let mut types = BTreeMap::new();
    let mut broken_enum = false;
    for (id, c) in columns {
        let at = format!("{path}/columns/{}/type", token(id));
        let ty_json = c.get_member("type").unwrap_or(&Value::Null);
        match Type::declared(ty_json) {
            // As for an input of a broken enum, its error is already reported.
            Some(Type::Enum(e)) if loader.broken.contains(&e) => broken_enum = true,
            Some(Type::Enum(e)) if !loader.enums.contains_key(&e) => {
                loader.report(invalid(&at, format!("no enum {e:?}")));
            }
            Some(
                ty @ (Type::Quantity(_)
                | Type::Integer
                | Type::Boolean
                | Type::String
                | Type::Enum(_)),
            ) => {
                types.insert(id.clone(), ty);
            }
            None if later_type(ty_json) => {
                let e = loader.beyond("1.2", &at, "a column type");
                loader.report(e);
            }
            _ => loader.report(invalid(&at, "not a value type")),
        }
    }
    // Validate the authored cells even when the table is too large. Only build rows and
    // run the tuple check for a table within the limit.
    let mut cells = Vec::with_capacity(if within { rows.len() } else { 0 });
    for (row, r) in rows {
        let at = format!("{path}/rows/{}", token(row));
        let Some(r) = loader.keep(obj(r, &at)) else {
            continue;
        };
        let mut out = Row::new();
        for (column, cell) in r {
            let at = format!("{at}/{}", token(column));
            let Some(ty) = types.get(column) else {
                if !columns.contains_key(column) {
                    loader.report(invalid(&at, "a cell of no column"));
                }
                continue;
            };
            if *cell == Value::Null {
                continue;
            }
            let lit = cell_literal(cell, ty, &loader.scope).map_err(|e| expr_error(&at, e));
            if let Some(lit) = loader.keep(lit) {
                if within {
                    out.insert(column.clone(), Val::from_lit(&lit));
                }
            }
        }
        if within {
            cells.push(out);
        }
    }
    if broken_enum || loader.errors.len() != before {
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
    let columns = types
        .into_iter()
        .map(|(id, ty)| (id, Column::new(true, Some(ty))))
        .collect();
    Some(LookupTable {
        table: Table::new(keys, columns),
        rows: cells,
    })
}

/// A table cell of its column's type: as [`input_literal`], but a quantity cell may take a
/// compound unit, since only an input's literals are held to named units (open item T1).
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
    let doc =
        crate::jcs::parse_document(&text).map_err(|_| invalid(path, "invalid package JSON"))?;
    crate::schema::check_package(&doc)
        .map_err(|e| invalid(path, format!("{}: {}", e.path, e.message)))?;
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
    Ok(doc)
}

impl Loader {
    pub(super) fn package_table(&mut self, name: &str, path: &str) -> Option<LookupTable> {
        let found = self.nested.packages.remove(name)?;
        let doc = self.keep(found)?;
        let (Some(Value::Object(columns)), Some(Value::Object(rows))) =
            (doc.get_member("columns"), doc.get_member("rows"))
        else {
            return None;
        };
        if !is_lookup(columns) {
            self.report(invalid(path, "expected lookup columns"));
            return None;
        }
        let table = lookup_table(self, doc.get_member("keys"), columns, rows, path)?;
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
/// An ordered set avoids a quadratic scan over up to 10,000 rows.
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
    let mut seen = std::collections::BTreeSet::new();
    rows.iter().position(|row| {
        let tuple: Option<Vec<_>> = keys.iter().map(|k| row.get(k).map(key)).collect();
        tuple.is_some_and(|t| !seen.insert(t))
    })
}
