// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A row of a table as the type node a writer writes from it (`docs/spec-sketch.md`, Expanding a
//! type node, steps 1 to 5): the pin, the row, the value keys, the catalog fields, the
//! classification and the property cells. What each cell writes is worked out once, when the table
//! loads, so a row takes time for itself, whatever the size of its table. Steps 6 and 7, the evaluation of
//! a type node, are `Definition::type_outputs`.

use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;
use std::sync::Arc;

use super::eval::{json, material_uri, reference, FlexGiven, Trace};
use super::nest::{Declared, NotLoaded};
use super::row_index::{key, Key, RowIndex};
use super::slot::{stored_values, Form, SlotValue};
use super::{
    refs, table, token, utf16_order, Catalog, Catalogs, Context, Definition, Host, LoadError,
    LoadErrors, Member, Output, Resolve, Rows,
};
use crate::carrier::{CATALOG, IFC, REF, ROW, TYPE_NAME};
use crate::document::Diagnostic;
use crate::expr::{lower, Lit, NodeKind, Scope, Type, Val};
use crate::jcs::{canonical_string, parse_document, Value};

/// The members of `ifcxparam::catalog` a row gives, but for the accessories.
pub(super) const ROW_FIELDS: [&str; 8] = [
    "articleNumber",
    "gln",
    "gtin",
    "status",
    "successor",
    "text",
    "validFrom",
    "validTo",
];
/// The key of a type node's classification.
const CLASSIFICATION: &str = "ifcxparam::classification";

/// What a cell of a column writes on a type node.
#[derive(Debug, Clone)]
enum Writes {
    /// The value of the input its column is named after.
    Value,
    /// This member of `ifcxparam::catalog`.
    Field(&'static str),
    /// This member of an accessory in its `accessories`, when the type node selects the accessory.
    Accessory(String, &'static str),
    /// This property.
    Property(String),
}

/// The members a row gives accessories, by the accessory's id.
type Fields = BTreeMap<String, BTreeMap<String, Value>>;

/// What a row gives the check of a type node (`spec/value-resolution.md`, Catalog fields of a row),
/// read from its cells once for the occurrences of a file ([`Catalogs::given`]).
#[derive(Debug, Default)]
pub(super) struct Given {
    /// The members of `ifcxparam::catalog` that say something of the product.
    pub(super) product: BTreeMap<&'static str, Value>,
    /// Those of each accessory the row says anything of.
    pub(super) accessories: Fields,
    /// The properties whose cells are set, in stored form.
    pub(super) properties: BTreeMap<String, Value>,
}

impl Given {
    /// About how many bytes it takes.
    pub(super) fn size(&self) -> usize {
        let accessory = |(id, fields): (&String, &BTreeMap<String, Value>)| {
            id.len() + MAP + fields.values().map(size).sum::<usize>()
        };
        let accessories = self.accessories.iter().map(accessory).sum::<usize>();
        let property = |(key, v): (&String, &Value)| key.len() + size(v);
        let properties = self.properties.iter().map(property).sum::<usize>();
        3 * MAP + self.product.values().map(size).sum::<usize>() + accessories + properties
    }
}

/// About how many bytes the first node of a map takes.
const MAP: usize = 700;

/// About how many bytes a cell takes.
fn size(cell: &Value) -> usize {
    match cell {
        Value::String(text) => 64 + text.len(),
        Value::Object(members) => {
            let member = |(k, v): (&String, &Value)| 64 + k.len() + size(v);
            MAP + members.iter().map(member).sum::<usize>()
        }
        _ => 64,
    }
}

/// The accessories a type node selects.
#[derive(Debug, Default)]
pub(super) struct Selected<'c> {
    /// Those the row offers, by id, with what the type node stores of each.
    pub(super) accessories: BTreeMap<&'c str, &'c BTreeMap<String, Value>>,
    /// Those it gives no article number, by the input that selects them.
    pub(super) missing: BTreeMap<&'c str, Vec<&'c str>>,
}

/// The cells of a table's rows that write something on a type node, beside the [`RowIndex`] of the
/// table and in its order.
#[derive(Debug, Clone, Default)]
pub(super) struct RowCells {
    /// By column; a `lookup` column writes nothing.
    columns: BTreeMap<String, Writes>,
    /// The input that selects each accessory of a package, by accessory id.
    accessories: BTreeMap<String, String>,
    /// Each row's cells that are set, by column, as canonical JSON, which takes a fraction of the
    /// memory of the values: in stored form, but for a slot value, whose candidate is not read here.
    rows: Vec<Box<str>>,
}

impl RowCells {
    /// For a table with `columns`, those of a package with its `accessories`.
    pub(super) fn new(
        columns: &BTreeMap<String, Value>,
        accessories: Option<&BTreeMap<String, Value>>,
    ) -> Self {
        let writes = |column: &Value| {
            let field = |name| match table::accessory_of(column) {
                Some(accessory) => Writes::Accessory(accessory.to_string(), name),
                None => Writes::Field(name),
            };
            Some(match table::role_of(column)? {
                "input" => Writes::Value,
                "property" => match column.get_member("property")? {
                    Value::String(key) => Writes::Property(key.clone()),
                    _ => return None,
                },
                "article" => field("articleNumber"),
                "gln" => Writes::Field("gln"),
                "gtin" => field("gtin"),
                "status" => Writes::Field("status"),
                "successor" => Writes::Field("successor"),
                "text" => field("text"),
                "validFrom" => Writes::Field("validFrom"),
                "validTo" => Writes::Field("validTo"),
                _ => return None,
            })
        };
        Self {
            columns: (columns.iter())
                .filter_map(|(id, column)| Some((id.clone(), writes(column)?)))
                .collect(),
            accessories: (accessories.into_iter().flatten())
                .filter_map(|(id, accessory)| match accessory.get_member("input")? {
                    Value::String(input) => Some((id.clone(), input.clone())),
                    _ => None,
                })
                .collect(),
            rows: Vec::new(),
        }
    }

    /// Adds the row that holds `cells`, after those before it in id order. The caller has checked the
    /// cells: a table with a wrong one does not load.
    pub(super) fn push(&mut self, cells: &Value) {
        let mut set = BTreeMap::new();
        if let (Value::Object(cells), false) = (cells, self.columns.is_empty()) {
            for (column, cell) in cells {
                let value = match self.columns.get(column) {
                    None => continue,
                    Some(_) if *cell == Value::Null => continue,
                    Some(Writes::Field(_) | Writes::Accessory(..)) => cell.clone(),
                    Some(Writes::Value | Writes::Property(_)) => stored(cell),
                };
                set.insert(column.clone(), value);
            }
        }
        let text = canonical_string(&Value::Object(set)).unwrap_or_default();
        self.rows.push(text.into());
    }

    /// The cells of the row at `row`.
    fn row(&self, row: u32) -> BTreeMap<String, Value> {
        match parse_document(&self.rows[row as usize]) {
            Ok(Value::Object(cells)) => cells,
            _ => BTreeMap::new(),
        }
    }

    /// Whether a row may give a member of `ifcxparam::catalog` or a property.
    pub(super) fn gives(&self) -> bool {
        self.columns.values().any(|w| !matches!(w, Writes::Value))
    }

    /// The properties its columns write.
    pub(super) fn properties(&self) -> impl Iterator<Item = &str> {
        self.columns.values().filter_map(|w| match w {
            Writes::Property(key) => Some(key.as_str()),
            _ => None,
        })
    }

    /// What the row at `row` gives the check of a type node.
    pub(super) fn given(&self, row: u32) -> Given {
        let mut given = Given::default();
        for (column, cell) in self.row(row) {
            match &self.columns[&column] {
                Writes::Field(field) => {
                    given.product.insert(*field, cell);
                }
                Writes::Accessory(accessory, field) => {
                    let fields = given.accessories.entry(accessory.clone()).or_default();
                    fields.insert((*field).to_string(), cell);
                }
                Writes::Property(key) => {
                    given.properties.insert(key.clone(), cell);
                }
                Writes::Value => {}
            }
        }
        given
    }

    /// The inputs that select an accessory, one for each accessory.
    pub(super) fn selecting(&self) -> impl Iterator<Item = &str> {
        self.accessories.values().map(String::as_str)
    }

    /// The accessories the values of a type node select (`docs/spec-sketch.md`, Accessories), each
    /// with its `fields` in a row. `held` gives the stored value of an input of `def`, `None` for its
    /// default.
    pub(super) fn selected<'c, 'v>(
        &'c self,
        def: &Definition,
        held: impl Fn(&str) -> Option<&'v Value>,
        fields: &'c Fields,
    ) -> Selected<'c> {
        let mut found = Selected::default();
        for (accessory, input) in &self.accessories {
            let selects = match held(input) {
                Some(v) => *v == Value::Bool(true),
                None => matches!(def.inputs[input].default, Some(Lit::Bool(true))),
            };
            if !selects {
                continue;
            }
            match fields.get(accessory) {
                Some(own) if own.contains_key("articleNumber") => {
                    found.accessories.insert(accessory, own);
                }
                _ => found.missing.entry(input).or_default().push(accessory),
            }
        }
        found
    }

    /// About how many bytes it takes.
    pub(super) fn size(&self) -> usize {
        let rows: usize = self.rows.iter().map(|r| 16 + r.len()).sum();
        let columns: usize = self.columns.keys().map(|c| 80 + c.len()).sum();
        let accessories = self.accessories.iter().map(|(a, i)| 80 + a.len() + i.len());
        rows + columns + accessories.sum::<usize>()
    }
}

/// The stored form of a cell: a quantity in SI, an enum member as its id; any other value as it is, a
/// slot value included.
fn stored(cell: &Value) -> Value {
    let Value::Object(members) = cell else {
        return cell.clone();
    };
    if let (Some(_), Some(member @ Value::String(_))) = (members.get("enum"), members.get("member"))
    {
        return member.clone();
    }
    match lower(cell, &Scope::new()).map(|node| node.kind) {
        Ok(NodeKind::Lit(lit)) => json(&Val::from_lit(&lit)),
        _ => cell.clone(),
    }
}

/// What the evaluation of a type node gives it.
#[derive(Debug)]
pub(crate) struct TypeOutputs {
    /// The properties that belong on it, by key.
    pub(crate) properties: BTreeMap<String, Value>,
    /// Its `ifcxparam::ifc`, when the definition declares `ifc.type`.
    pub(crate) ifc: Option<Value>,
}

/// The type node a writer writes from a row ([`TypeNodes::evaluated`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TypeNode {
    /// Its attributes by key, in stored form: `ifcxparam::ref`, `ifcxparam::row`,
    /// `bsi::ifc::prop::TypeName`, `ifcxparam::catalog`, `ifcxparam::classification` when the
    /// definition has one, the property cells and the value and slot keys.
    ///
    /// [`TypeNodes::evaluated`] gives the evaluated properties and `ifcxparam::ifc` as well, which
    /// [`TypeNodes::row`] leaves out.
    ///
    /// The writer adds what needs more than the row: `bsi::ifc::class`, whose URI names an IFC
    /// release, the key of every material input that neither the row nor the values beside it give as
    /// the `{"ref"}` of its node, and the key of each slot input it resolves itself. A material without
    /// a key is `missingMaterial`, and a slot without one takes its default.
    pub attributes: BTreeMap<String, Value>,
    /// The values of the row and those given beside it, by input id, as
    /// [`Document::flex`](crate::document::Document::flex) takes them. A value given for an
    /// instance-scoped input is here only, since it is an occurrence's.
    pub values: BTreeMap<String, Value>,
}

/// The rows of a definition's tables, each as the type node a writer writes from it
/// ([`Document::type_nodes`](crate::document::Document::type_nodes)).
#[derive(Debug, Clone)]
pub struct TypeNodes<'d> {
    def: &'d Definition,
    /// The catalog package pinned, whose rows are expanded in place of the inline tables'.
    package: Option<Arc<Catalog>>,
    /// The attributes of every row.
    attributes: BTreeMap<String, Value>,
    /// The members of `ifcxparam::catalog` of every row.
    pub(super) fields: BTreeMap<String, Value>,
    /// The values given beside a row for type-scoped inputs, by input id.
    pub(super) set: BTreeMap<String, Value>,
    /// Those given for instance-scoped inputs, which an occurrence holds.
    own: BTreeMap<String, Value>,
    /// The tables that compare the same inputs, by their place among all: the inline tables, then
    /// the catalog table.
    groups: Vec<Vec<usize>>,
    /// The places in `groups` of those that compare an input, by its id.
    compared: BTreeMap<String, Vec<usize>>,
    /// The group and the place of each table no row of which has the values given alone: what the
    /// groups miss that compare nothing a row sets. First of an occurrence, then of the type node.
    missed: [Vec<(usize, usize)>; 2],
}

/// The values a group compares, by its place, and whether they are those of the type node.
type Compared = (usize, bool, Vec<Option<Key>>);

/// The bytes that [`Read::missed`] holds at most: it is emptied when full.
const MAX_MISSED: usize = 32 << 20;

/// What the rows expanded together read once.
#[derive(Default)]
pub(super) struct Read {
    /// What the candidates of slot cells declare.
    candidates: Declared,
    /// The tables of a group no row of which has these values.
    missed: BTreeMap<Compared, Vec<usize>>,
    /// About how many bytes `missed` holds.
    bytes: usize,
}

impl Read {
    /// Keeps what a group misses, unless it alone passes [`MAX_MISSED`].
    fn keep(&mut self, compared: Compared, missed: Vec<usize>) {
        let values = compared.2.capacity() * size_of::<Option<Key>>();
        let strings: usize = compared.2.iter().flatten().map(Key::len).sum();
        // With the entry itself and its share of the map.
        let bytes = 128 + values + strings + missed.capacity() * size_of::<usize>();
        if bytes > MAX_MISSED {
            return;
        }
        if self.bytes + bytes > MAX_MISSED {
            self.missed.clear();
            self.bytes = 0;
        }
        self.bytes += bytes;
        self.missed.insert(compared, missed);
    }
}

/// What the cells of one row give a type node, checked by every table.
struct Expanded {
    /// The catalog fields and properties, by column.
    cells: BTreeMap<String, Value>,
    /// The accessories selected, by id.
    accessories: BTreeMap<String, Value>,
    /// The values of the type node, by input id.
    values: BTreeMap<String, Value>,
}

/// A table whose rows are known.
#[derive(Clone, Copy)]
struct Table<'t> {
    name: &'t str,
    must_match: bool,
    index: &'t RowIndex,
    cells: &'t RowCells,
}

fn fault(code: &'static str, attribute: &str, message: String) -> Diagnostic {
    Diagnostic {
        attribute: Some(attribute.to_string()),
        ..Diagnostic::new(Some("validation"), Some(code), message)
    }
}

fn unknown(row: &str) -> Diagnostic {
    fault("rowUnknown", ROW, format!("no table holds the row {row}"))
}

/// The load errors of the package a type node pins (`spec/evaluation.md`, Data packages).
fn package_errors(errors: &LoadErrors) -> Vec<Diagnostic> {
    let diagnostic = |e: &LoadError| {
        let whole = ["unresolved", "pinMismatch"].contains(&e.registry_code());
        let mut d = Diagnostic::load(e.clone());
        d.attribute = Some(CATALOG.to_string());
        d.path = d.path.filter(|_| !whole);
        d
    };
    errors.iter().map(diagnostic).collect()
}

impl Definition {
    /// As [`Document::type_nodes`](crate::document::Document::type_nodes), `doc` being the
    /// canonical document of this definition.
    pub(crate) fn type_nodes(
        &self,
        doc: &Value,
        package: Option<(&str, &str)>,
        values: &BTreeMap<String, Value>,
        host: &Host<'_>,
        catalogs: &Catalogs,
    ) -> Result<TypeNodes<'_>, Vec<Diagnostic>> {
        let text = |s: &str| Value::String(s.to_string());
        let mut fields = BTreeMap::new();
        for member in ["manufacturer", "uri", "disclaimer"] {
            if let Some(v) = doc.get_member(member) {
                fields.insert(member.to_string(), v.clone());
            }
        }
        let package = match (package, &self.catalog) {
            (Some((pin, digest)), _) => {
                let read = catalogs.get(self, pin, digest, host);
                let read = read.map_err(|errors| package_errors(&errors))?;
                fields.insert("package".into(), text(pin));
                fields.insert("digest".into(), text(digest));
                Some(read)
            }
            (None, Some(table)) => {
                let message = format!("table {} takes its rows from a package", table.name);
                return Err(vec![fault("catalogMissing", CATALOG, message)]);
            }
            (None, None) => None,
        };
        let pin = BTreeMap::from([
            ("definition".to_string(), text(&self.pin)),
            ("digest".to_string(), text(&self.document_digest)),
        ]);
        let mut attributes = BTreeMap::from([(REF.to_string(), Value::Object(pin))]);
        if let Some(v) = doc.get_member("classification") {
            attributes.insert(CLASSIFICATION.to_string(), v.clone());
        }
        let (mut set, mut own) = (BTreeMap::new(), BTreeMap::new());
        let mut found = Vec::new();
        let scope = match values.is_empty() {
            true => Scope::new(),
            false => self.enum_scope(),
        };
        for (id, v) in utf16_order(values) {
            match self.given(&scope, id, v) {
                Ok(v) if self.inputs[id].instance => own.insert(id.clone(), v),
                Ok(v) => set.insert(id.clone(), v),
                Err(code) => {
                    found.push(fault(code, id, format!("{code}: the value given for {id}")));
                    None
                }
            };
        }
        match found.is_empty() {
            false => Err(found),
            true => Ok(TypeNodes {
                def: self,
                package,
                attributes,
                fields,
                set,
                own,
                groups: Vec::new(),
                compared: BTreeMap::new(),
                missed: [Vec::new(), Vec::new()],
            }
            .grouped()),
        }
    }

    /// Whether the value of property `out` belongs on the type node
    /// (`docs/spec-sketch.md`, Properties and IFC attributes): every input that it and its `when`
    /// read, directly or through derived values, is type-scoped, and they do not read `handedness`.
    pub(super) fn on_type_node(&self, out: &Output) -> bool {
        let mut names = BTreeSet::new();
        for node in [Some(&out.node), out.when.as_ref()].into_iter().flatten() {
            refs(node, &mut names);
        }
        let mut open: Vec<String> = names.into_iter().collect();
        let mut seen = BTreeSet::new();
        while let Some(name) = open.pop() {
            let context = name.split('.').next().unwrap_or_default();
            if name == "handedness"
                || self.contexts.contains_key(context)
                || self.inputs.get(&name).is_some_and(|i| i.instance)
            {
                return false;
            }
            if let Some(node) = self.derived.get(&name) {
                if seen.insert(name) {
                    let mut names = BTreeSet::new();
                    refs(node, &mut names);
                    open.extend(names);
                }
            }
        }
        true
    }

    /// What the evaluation of a type node with `values`, in stored form by input id, gives it
    /// (`docs/spec-sketch.md`, Expanding a type node, step 6): no check runs, and nothing is drawn. A
    /// type node is no instance, so an evaluation error is one of validation (step 7). The slot values
    /// are held to their candidates when `slots`; an expression reads only whether one is set.
    pub(crate) fn type_outputs(
        &self,
        values: &BTreeMap<String, Value>,
        slots: bool,
        resolver: &dyn Resolve,
    ) -> Result<TypeOutputs, Vec<Diagnostic>> {
        let mut values = values.clone();
        // Every type node has a material for each of these, of which an expression reads only that.
        for (id, input) in &self.inputs {
            if input.ty == Type::Material && !input.instance {
                values.insert(id.clone(), reference(""));
            }
        }
        // An input that the occurrences set has no value yet, a material included.
        let unset = FlexGiven::stored(slots);
        let host = Host::new(resolver);
        let (context, mut trace) = (Context::default(), Trace::default());
        let found = self.with_run(
            &values,
            Some(&unset),
            &[],
            &context,
            &host,
            &mut trace,
            |run, trace| {
                run.derive(trace)?;
                let (mut properties, mut ifc) = (BTreeMap::new(), BTreeMap::new());
                for out in &self.outputs {
                    match (out.ifc_attribute(), &out.property) {
                        (Some(("type", name)), _) => {
                            let v = run.output(out)?;
                            ifc.extend(v.map(|v| (name.to_string(), v)));
                        }
                        (None, Some(key)) if self.on_type_node(out) => {
                            let v = run.output(out)?;
                            properties.extend(v.map(|v| (key.clone(), v)));
                        }
                        _ => {}
                    }
                }
                let ifc = self.ifc.contains(&"type").then(|| {
                    let ifc = ("type".to_string(), Value::Object(ifc));
                    Value::Object(BTreeMap::from([ifc]))
                });
                Ok(TypeOutputs { properties, ifc })
            },
        );
        found.map_err(|failure| {
            let mut found = Diagnostic::evaluation(&failure);
            for error in &mut found {
                if error.kind == Some("evaluation") {
                    error.kind = Some("validation");
                }
            }
            found
        })
    }

    /// The stored form of `v`, given for input `id` as a flex value is, or as a type node stores it: a
    /// material as `{uri}` or `{ref}`. Or the code of the rule it breaks.
    pub(super) fn given(&self, scope: &Scope, id: &str, v: &Value) -> Result<Value, &'static str> {
        let input = self.inputs.get(id).ok_or("undeclaredKey")?;
        match &input.ty {
            _ if *v == Value::Null => Err("nullValue"),
            Type::Slot => match SlotValue::parse(v, Form::Stored) {
                Some(_) => Ok(v.clone()),
                None => Err("valueType"),
            },
            Type::Material => match material_uri(v) {
                Some(uri) => {
                    let uri = ("uri".to_string(), Value::String(uri.to_string()));
                    Ok(Value::Object(BTreeMap::from([uri])))
                }
                None => self.stored_value(input, v).map(|_| v.clone()),
            },
            _ => {
                let literal = self.stored_flex_value(scope, id, v);
                let read = self.stored_value(input, literal.as_ref().unwrap_or(v))?;
                Ok(json(&read))
            }
        }
    }
}

impl TypeNodes<'_> {
    /// The type node of the row `id`, found without a scan of its table: in the package pinned, or
    /// without one in the inline tables (`spec/value-resolution.md`, Rows). Fails with `rowUnknown`
    /// or `rowAmbiguous`; with a `rowMismatch` for each value given beside the row that
    /// `mustMatchRow` does not allow, or that makes the values those of another row; with a `rowNoMatch` for
    /// each table no row of which has the values; with the errors of a slot cell, whose candidate `resolver` finds; with an
    /// `accessoryNotOffered` for each input that selects an accessory whose article number is `null`
    /// in the row; and with a `catalogField` for each of `manufacturer` and `uri` the definition
    /// lacks, since no type node is valid without them.
    ///
    /// A type node this gives may still be invalid: it is not evaluated, as [`TypeNodes::evaluated`]
    /// does.
    pub fn row(&self, id: &str, resolver: &dyn Resolve) -> Result<TypeNode, Vec<Diagnostic>> {
        let (table, row) = self.find(id)?;
        self.expand(table, row, &Host::new(resolver), &mut Read::default())
    }

    /// As [`TypeNodes::row`], with the type node evaluated (`docs/spec-sketch.md`, Expanding a type
    /// node, steps 6 and 7): its attributes have the properties that belong on it, but for one whose
    /// `when` is false, and `ifcxparam::ifc` when the definition declares `ifc.type`. Fails as well with
    /// the error of an expression evaluated there and with that of a value given beside the row that is
    /// outside its range or off its step, each of the kind `validation`.
    ///
    /// What the writer still gives makes no error unless an expression reads it: an input with no value
    /// and no default is `unsetInput` there. A material counts as set, since every type node has one. A
    /// slot value given beside the row is not held to its candidate, which the evaluation of an
    /// occurrence does.
    pub fn evaluated(&self, id: &str, resolver: &dyn Resolve) -> Result<TypeNode, Vec<Diagnostic>> {
        let mut node = self.row(id, resolver)?;
        let on_type = |id: &str| !self.def.inputs[id].instance;
        let values = node.values.iter().filter(|(id, _)| on_type(id));
        let values = values.map(|(id, v)| (id.clone(), v.clone())).collect();
        let outputs = self.def.type_outputs(&values, false, resolver)?;
        for (key, v) in outputs.properties {
            node.attributes.entry(key).or_insert(v);
        }
        let ifc = outputs.ifc.map(|ifc| (IFC.to_string(), ifc));
        node.attributes.extend(ifc);
        Ok(node)
    }

    /// The values of the type node of the row `id`, [`TypeNode::values`], also of a definition without
    /// a `manufacturer` or a `uri`, to evaluate the row before the definition is complete.
    pub fn values(
        &self,
        id: &str,
        resolver: &dyn Resolve,
    ) -> Result<BTreeMap<String, Value>, Vec<Diagnostic>> {
        let (table, row) = self.find(id)?;
        let row = self.read(table, row, &Host::new(resolver), &mut Read::default())?;
        Ok(self.all_values(row.values))
    }

    /// The tables that did not check `values`, those of a row as [`TypeNodes::row`] or
    /// [`TypeNodes::values`] gives them: by name, each with the instance-scoped inputs it compares and the
    /// values leave open. An occurrence is checked in place of the type node, with a value of its own or
    /// the default (`spec/value-resolution.md`, Tables that check themselves). Empty when a value is given
    /// beside the rows for an instance-scoped input, since the values are then an occurrence's.
    pub fn unchecked(&self, values: &BTreeMap<String, Value>) -> BTreeMap<String, Vec<String>> {
        if !self.own.is_empty() {
            return BTreeMap::new();
        }
        let open = |table: Table<'_>| {
            let open: Vec<String> = (table.index.inputs())
                .filter(|id| self.def.inputs[*id].instance && !values.contains_key(*id))
                .map(str::to_string)
                .collect();
            (!open.is_empty()).then(|| (table.name.to_string(), open))
        };
        (self.inline().chain(self.products()))
            .filter_map(open)
            .collect()
    }

    /// The row `id`, in the one table that holds it.
    fn find(&self, id: &str) -> Result<(Table<'_>, u32), Vec<Diagnostic>> {
        let mut found = (self.sources())
            .into_iter()
            .filter_map(|table| Some((table, table.index.find(id)?)));
        match (found.next(), found.next()) {
            (Some(found), None) => Ok(found),
            (Some((one, _)), Some((other, _))) => Err(vec![ambiguous(id, one.name, other.name)]),
            (None, _) => Err(vec![unknown(id)]),
        }
    }

    /// The type node of every row in id order, with the row's id, each as [`TypeNodes::row`] gives
    /// it. `resolver` is asked before each row, and before a candidate is read for one, whether a
    /// watchdog stops the work: that row is pending, and the last.
    pub fn all<'s>(
        &'s self,
        resolver: &'s dyn Resolve,
    ) -> impl Iterator<Item = (&'s str, Result<TypeNode, Vec<Diagnostic>>)> + 's {
        let nodes: &'s TypeNodes<'s> = self;
        // Each row once, with the tables that hold it, so that none is looked up in every table.
        let mut rows: BTreeMap<&'s str, (Table<'s>, u32, Option<&'s str>)> = BTreeMap::new();
        for table in nodes.sources() {
            for row in 0..table.index.count() {
                let entry = rows.entry(table.index.id(row));
                (entry.and_modify(|(.., other)| *other = Some(table.name)))
                    .or_insert((table, row, None));
            }
        }
        let host = Host::new(resolver);
        let mut read = Read::default();
        let mut stopped = false;
        rows.into_iter()
            .map_while(move |(id, (table, row, other))| {
                if stopped {
                    return None;
                }
                if host.exhausted() {
                    stopped = true;
                    return Some((id, Err(vec![pending(id)])));
                }
                let node = match other {
                    Some(other) => Err(vec![ambiguous(id, table.name, other)]),
                    None => nodes.expand(table, row, &host, &mut read),
                };
                // A candidate not read in time stops the work too.
                stopped = matches!(&node, Err(errors) if errors.iter().any(|e| e.pending));
                Some((id, node))
            })
    }

    /// The table at `place` among all.
    fn table(&self, place: usize) -> Option<Table<'_>> {
        match self.def.rows.get(place) {
            Some(table) => Some(inline(table)),
            None => self.products(),
        }
    }

    /// With the tables in groups by the inputs they compare. What a row does not set is the same for
    /// every row, so each group that compares only that is checked once here.
    fn grouped(mut self) -> Self {
        let mut groups: BTreeMap<Vec<&str>, Vec<usize>> = BTreeMap::new();
        for (place, table) in self.inline().chain(self.products()).enumerate() {
            let compared: Vec<_> = table.index.inputs().collect();
            if !compared.is_empty() {
                groups.entry(compared).or_default().push(place);
            }
        }
        let mut compared: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (group, inputs) in groups.keys().enumerate() {
            for input in inputs {
                let of = compared.entry((*input).to_string()).or_default();
                of.push(group);
            }
        }
        let groups = groups.into_values().collect();
        (self.groups, self.compared) = (groups, compared);
        self.missed = [false, true].map(|on_type| {
            let mut values = self.set.clone();
            if !on_type {
                values.extend(self.own.clone());
            }
            let groups = 0..self.groups.len();
            groups
                .flat_map(|group| {
                    let missed = self.misses(group, &values, on_type);
                    missed.into_iter().map(move |table| (group, table))
                })
                .collect()
        });
        self
    }

    /// The rows of the package pinned, as those of the catalog table.
    fn products(&self) -> Option<Table<'_>> {
        let (table, package) = (self.def.catalog.as_ref()?, self.package.as_deref()?);
        Some(Table {
            name: &table.name,
            must_match: table.must_match,
            index: &package.index,
            cells: &package.cells,
        })
    }

    fn inline(&self) -> impl Iterator<Item = Table<'_>> {
        self.def.rows.iter().map(inline)
    }

    /// The tables a row is looked up in.
    fn sources(&self) -> Vec<Table<'_>> {
        match self.products() {
            Some(table) => vec![table],
            None => self.inline().collect(),
        }
    }

    /// The type node of the row at `row` of `table`.
    fn expand(
        &self,
        table: Table<'_>,
        row: u32,
        host: &Host<'_>,
        read: &mut Read,
    ) -> Result<TypeNode, Vec<Diagnostic>> {
        self.publishable()?;
        let Expanded {
            cells,
            accessories,
            values,
        } = self.read(table, row, host, read)?;
        let mut attributes = BTreeMap::new();
        let mut fields = self.fields.clone();
        for (column, cell) in cells {
            match &table.cells.columns[&column] {
                Writes::Value | Writes::Accessory(..) => {}
                Writes::Field(field) => {
                    fields.insert((*field).to_string(), cell);
                }
                Writes::Property(key) => {
                    attributes.insert(key.clone(), cell);
                }
            }
        }
        if !accessories.is_empty() {
            fields.insert("accessories".to_string(), Value::Object(accessories));
        }
        for key in [TYPE_NAME, ROW] {
            let id = Value::String(table.index.id(row).to_string());
            attributes.insert(key.to_string(), id);
        }
        self.complete(fields, attributes, values)
    }

    /// Whether the definition has what every type node needs of it.
    fn publishable(&self) -> Result<(), Vec<Diagnostic>> {
        let lacking: Vec<_> = (["manufacturer", "uri"].into_iter())
            .filter(|member| !self.fields.contains_key(*member))
            .map(|member| Diagnostic {
                pointer: Some(format!("/{member}")),
                ..fault(
                    "catalogField",
                    CATALOG,
                    format!("a type node needs the {member} of its definition, which has none"),
                )
            })
            .collect();
        match lacking.is_empty() {
            true => Ok(()),
            false => Err(lacking),
        }
    }

    /// The type node with the catalog fields `fields`, the attributes `attributes` of its row and the
    /// values `values`.
    pub(super) fn complete(
        &self,
        fields: BTreeMap<String, Value>,
        mut attributes: BTreeMap<String, Value>,
        values: BTreeMap<String, Value>,
    ) -> Result<TypeNode, Vec<Diagnostic>> {
        self.publishable()?;
        attributes.extend(self.attributes.clone());
        attributes.insert(CATALOG.to_string(), Value::Object(fields));
        for (input, v) in &values {
            let kind = match self.def.inputs[input].ty {
                // The writer names the material's node.
                Type::Material if v.get_member("uri").is_some() => continue,
                Type::Slot => "slot",
                _ => "value",
            };
            let key = format!("ifcxparam::{kind}::{}::{input}", self.def.key);
            attributes.insert(key, v.clone());
        }
        let values = self.all_values(values);
        Ok(TypeNode { attributes, values })
    }

    /// `values`, those of a type node, and the occurrence's over them.
    fn all_values(&self, mut values: BTreeMap<String, Value>) -> BTreeMap<String, Value> {
        values.extend(self.own.clone());
        values
    }

    /// The row at `row` of `table`, its values checked by every table: those of the type node, then the
    /// accessories they select, then the values with those of the occurrence.
    fn read(
        &self,
        table: Table<'_>,
        row: u32,
        host: &Host<'_>,
        read: &mut Read,
    ) -> Result<Expanded, Vec<Diagnostic>> {
        let id = table.index.id(row);
        let mut values = self.set.clone();
        let mut cells = BTreeMap::new();
        let mut accessories = Fields::new();
        let mut found = Vec::new();
        for (column, cell) in table.cells.row(row) {
            match &table.cells.columns[&column] {
                Writes::Value if self.set.contains_key(&column) => {}
                Writes::Value if self.def.inputs[&column].ty == Type::Slot => {
                    match slot_cell(id, &column, &cell, host, &mut read.candidates) {
                        Ok(cell) => {
                            values.insert(column, cell);
                        }
                        Err(errors) => found.extend(errors),
                    }
                }
                Writes::Value => {
                    values.insert(column, cell);
                }
                Writes::Accessory(accessory, field) => {
                    let fields = accessories.entry(accessory.clone()).or_default();
                    fields.insert((*field).to_string(), cell);
                }
                Writes::Field(_) | Writes::Property(_) => {
                    cells.insert(column, cell);
                }
            }
        }
        if let Some(stopped) = found.iter().position(|e: &Diagnostic| e.pending) {
            return Err(vec![found.swap_remove(stopped)]);
        }
        if !found.is_empty() {
            return Err(found);
        }
        if table.must_match {
            let mismatches = table.index.mismatches(row, |input| values.get(input));
            let found: Vec<_> = mismatches
                .map(|input| {
                    let message =
                        format!("mustMatchRow: the row {id} has another value of {input}");
                    fault("rowMismatch", input, message)
                })
                .collect();
            if !found.is_empty() {
                return Err(found);
            }
        }
        self.of_row(&table, row, &values, None)?;
        self.check_tables(&values, true, read)?;
        let accessories = self.selected(table.cells, &values, &accessories, id)?;
        if !self.own.is_empty() {
            let all = self.all_values(values.clone());
            self.of_row(&table, row, &all, Some(&values))?;
            self.check_tables(&all, false, read)?;
        }
        Ok(Expanded {
            cells,
            accessories,
            values,
        })
    }

    /// The accessories that `values` select, the defaults included, each with its `fields` in the
    /// row `row` (`docs/spec-sketch.md`, Accessories). Fails with an `accessoryNotOffered` for each
    /// input that selects one the row gives no article number.
    fn selected(
        &self,
        cells: &RowCells,
        values: &BTreeMap<String, Value>,
        fields: &Fields,
        row: &str,
    ) -> Result<BTreeMap<String, Value>, Vec<Diagnostic>> {
        let Selected {
            accessories,
            missing,
        } = cells.selected(self.def, |input| values.get(input), fields);
        if missing.is_empty() {
            let stored = |(id, own): (&str, &BTreeMap<String, Value>)| {
                (id.to_string(), Value::Object(own.clone()))
            };
            return Ok(accessories.into_iter().map(stored).collect());
        }
        let not_offered = |(input, accessories): (&str, Vec<&str>)| {
            // One input may select any number, and `limitTable` lets a package have many.
            let first = accessories[..accessories.len().min(3)].join(", ");
            let more = match accessories.len() {
                0..=3 => String::new(),
                n => format!(" and {} more", n - 3),
            };
            let message = format!("the row {row} does not offer {first}{more}");
            fault("accessoryNotOffered", input, message)
        };
        Err(missing.into_iter().map(not_offered).collect())
    }

    /// Checks `values`, the stored value of each input that has one, against each table
    /// (`spec/value-resolution.md`, Tables that check themselves): those of the type node when
    /// `on_type`, or else of an occurrence. Only the groups that compare a value of the row are read;
    /// what the others miss is known.
    pub(super) fn check_tables(
        &self,
        values: &BTreeMap<String, Value>,
        on_type: bool,
        read: &mut Read,
    ) -> Result<(), Vec<Diagnostic>> {
        let given = |id: &str| self.set.contains_key(id) || !on_type && self.own.contains_key(id);
        let groups: BTreeSet<usize> = (values.keys())
            .filter(|id| !given(id))
            .filter_map(|id| self.compared.get(id))
            .flatten()
            .copied()
            .collect();
        let missed = self.missed[usize::from(on_type)].iter();
        let mut missed: Vec<usize> = missed
            .filter(|(group, _)| !groups.contains(group))
            .map(|(_, table)| *table)
            .collect();
        for group in groups {
            // One table is no more work than what is kept of it.
            if self.groups[group].len() == 1 {
                missed.extend(self.misses(group, values, on_type));
                continue;
            }
            let compared = self.inputs(group).map(|id| key(values.get(id)));
            let compared: Compared = (group, on_type, compared.collect());
            if let Some(known) = read.missed.get(&compared) {
                missed.extend(known);
                continue;
            }
            let misses = self.misses(group, values, on_type);
            missed.extend(&misses);
            read.keep(compared, misses);
        }
        missed.sort_unstable();
        let found: Vec<_> = (missed.into_iter())
            .filter_map(|place| Some(self.no_match(self.table(place)?, on_type)))
            .collect();
        match found.is_empty() {
            true => Ok(()),
            false => Err(found),
        }
    }

    /// The inputs the tables of a group compare, in name order.
    fn inputs(&self, group: usize) -> impl Iterator<Item = &str> {
        let first = self.groups[group].first();
        let table = first.and_then(|place| self.table(*place));
        table.into_iter().flat_map(|table| table.index.inputs())
    }

    /// The places of the tables of a group that check `values` and have no row with them.
    fn misses(&self, group: usize, values: &BTreeMap<String, Value>, on_type: bool) -> Vec<usize> {
        let mut open = false;
        for id in self.inputs(group) {
            match values.get(id) {
                None => open |= self.def.inputs[id].instance,
                // Reported where the values are evaluated.
                Some(v) if self.def.value_test(id, v).is_some() => return Vec::new(),
                Some(_) => {}
            }
        }
        let checked = match on_type {
            true => !open,
            false => open || self.inputs(group).any(|id| self.own.contains_key(id)),
        };
        if !checked {
            return Vec::new();
        }
        let miss = |place: &usize| {
            self.table(*place).is_some_and(|table| {
                #[cfg(test)]
                tests::COMPARED.with(|n| n.set(n.get() + 1));
                table.index.matching_set(|id| values.get(id)).is_empty()
            })
        };
        self.groups[group].iter().copied().filter(miss).collect()
    }

    /// Fails with a `rowMismatch` for each value of `values` that is not the one of `row` in `table`, when they
    /// are those of another row (`spec/value-resolution.md`, Tables that check themselves). They are the
    /// type node's, which has no such error while it leaves an instance-scoped input open, or with `on_type`,
    /// the type node's, an occurrence's, whose values for those inputs are its own to set.
    fn of_row(
        &self,
        table: &Table<'_>,
        row: u32,
        values: &BTreeMap<String, Value>,
        on_type: Option<&BTreeMap<String, Value>>,
    ) -> Result<(), Vec<Diagnostic>> {
        let held = |id: &str| values.get(id);
        let open =
            |id: &str| self.def.inputs[id].instance && !on_type.unwrap_or(values).contains_key(id);
        if on_type.is_none() && table.index.inputs().any(open) {
            return Ok(());
        }
        let rows = table.index.matching_set(held);
        let Some(first) = rows.first().filter(|_| rows.binary_search(&row).is_err()) else {
            return Ok(());
        };
        let (id, fits) = (table.index.id(row), table.index.id(*first));
        let found: Vec<_> = (table.index.differing(row, held))
            .filter(|input| !open(input))
            .map(|input| {
                let message = format!(
                    "the values are those of the row {fits}, and the row {id} has another value of {input}"
                );
                fault("rowMismatch", input, message)
            })
            .collect();
        match found.is_empty() {
            true => Ok(()),
            false => Err(found),
        }
    }

    /// The error of `table`, no row of which has the values: at the first it compares that is given
    /// beside the row for the node checked.
    fn no_match(&self, table: Table<'_>, on_type: bool) -> Diagnostic {
        let given = if on_type { &self.set } else { &self.own };
        let first = table.index.inputs().find(|id| given.contains_key(*id));
        let message = format!("no row of table {} has these values", table.name);
        Diagnostic {
            path: Some(format!("#/tables/{}", token(table.name))),
            ..fault("rowNoMatch", first.unwrap_or(REF), message)
        }
    }
}

/// An inline table.
fn inline(rows: &Rows) -> Table<'_> {
    Table {
        name: &rows.name,
        must_match: rows.must_match,
        index: &rows.index,
        cells: &rows.cells,
    }
}

/// The stored form of the slot value `cell`, which the row `row` gives for the input `id`. Its `values`
/// are literals of the inputs of its candidate, so they are held to those before a unit or the name of
/// an enum is lost (`spec/types-numerics.md`, Units of an input's literals).
fn slot_cell(
    row: &str,
    id: &str,
    cell: &Value,
    host: &Host<'_>,
    candidates: &mut Declared,
) -> Result<Value, Vec<Diagnostic>> {
    let slot = SlotValue::parse(cell, Form::Literal).filter(|slot| !slot.values.is_empty());
    let (Some(slot), Value::Object(members)) = (slot, cell) else {
        return Ok(cell.clone());
    };
    let candidate = match candidates.of(&slot.pin, host) {
        Ok(candidate) => candidate,
        Err(NotLoaded::Pending) => return Err(vec![pending(row)]),
        Err(NotLoaded::Code(code)) => {
            let message = format!("{code}: the candidate {} of row {row}", slot.pin.0);
            return Err(vec![Diagnostic {
                attribute: Some(id.to_string()),
                ..Diagnostic::new(Some("load"), Some(code), message)
            }]);
        }
        Err(NotLoaded::Unsupported { path, what }) => {
            let e = Diagnostic::load(LoadError::Unsupported { path, what });
            return Err(vec![e]);
        }
    };
    match stored_values(&slot, &candidate) {
        Ok(values) => {
            let mut members = members.clone();
            members.insert("values".to_string(), Value::Object(values));
            Ok(Value::Object(members))
        }
        Err(refused) => {
            let error =
                |(member, (code, message)): (String, (&'static str, &'static str))| Diagnostic {
                    pointer: Some(format!("/values/{}", token(&member))),
                    ..fault(
                        code,
                        id,
                        format!("{member} in the cell of row {row}: {message}"),
                    )
                };
            Err(refused.into_iter().map(error).collect())
        }
    }
}

/// A watchdog stopped the work at the row `row`.
fn pending(row: &str) -> Diagnostic {
    let path = format!("/rows/{}", token(row));
    Diagnostic::load(LoadError::Pending { path })
}

fn ambiguous(row: &str, one: &str, other: &str) -> Diagnostic {
    let message = format!("the tables {one} and {other} both hold the row {row}");
    fault("rowAmbiguous", ROW, message)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::carrier::{Composition, Node, NodeFailure};
    use crate::document::Document;

    thread_local! {
        /// How often the rows of a table were compared with values.
        pub(super) static COMPARED: Cell<usize> = const { Cell::new(0) };
    }

    /// A definition of `n` tables, each of the columns and the row that `table` gives by its number,
    /// a row of which sets the inputs `w0` and on.
    fn tables(n: usize, table: impl Fn(usize) -> (String, String)) -> Document {
        let inputs: Vec<_> = (0..n)
            .map(|i| format!(r#""w{i}": {{"type": "integer", "default": 0}}"#))
            .collect();
        let tables: Vec<_> = (0..n)
            .map(|i| {
                let (columns, rows) = table(i);
                format!(r#""t{i}": {{"columns": {{{columns}}}, "rows": {{{rows}}}}}"#)
            })
            .collect();
        let text = format!(
            r#"{{"form": "source", "kind": "definition", "id": "example.org/many", "version": "1.0.0",
            "language": "ifcx-param/1.0", "class": "IfcFurniture", "manufacturer": "Example",
            "uri": "https://example.org/many", "inputs": {{{}}}, "tables": {{{}}},
            "representations": [{{"identifier": "Body", "ops": [{{"op": "block",
                "x": "= [0 m, 1 m]", "y": "= [0 m, 1 m]", "z": "= [0 m, 1 m]"}}]}}]}}"#,
            inputs.join(", "),
            tables.join(", ")
        );
        Document::load(&text).expect("loads")
    }

    /// How often tables are compared to expand every row of `doc`, all of which have a type node.
    fn compared(doc: &Document) -> usize {
        let (host, none) = (|_: &str, _: &str| None, BTreeMap::new());
        COMPARED.with(|n| n.set(0));
        let rows = doc.type_nodes(None, &none, &host, &Catalogs::default());
        let rows = rows.expect("no package to load");
        assert!(rows.all(&host).all(|(_, node)| node.is_ok()));
        COMPARED.with(Cell::get)
    }

    /// All rows of many tables take a number of comparisons that grows as the tables do, whether each
    /// table has inputs of its own or all have the same.
    #[test]
    fn every_row_of_many_tables_takes_linear_work() {
        let column = |i: usize| format!(r#""w{i}": {{"role": "input"}}"#);
        let row = |i: usize, w: usize, v: usize| format!(r#""r{i}_{v}": {{"w{w}": {v}}}"#);
        let own = |i: usize| (column(i), [row(i, i, 0), row(i, i, 1)].join(", "));
        let same = |i: usize| (column(0), [row(i, 0, 0), row(i, 0, 1)].join(", "));
        for n in [20, 200] {
            // Every table once for each node checked without a row, and once more for each row of its
            // own or for each value of the one input.
            assert!(
                compared(&tables(n, own)) <= 4 * n,
                "{n} tables of their own"
            );
            assert!(compared(&tables(n, same)) <= 4 * n, "{n} tables alike");
        }
    }

    /// The occurrences of a run read the row of their type node once, whatever the check of it finds.
    #[test]
    fn a_run_reads_a_row_once() {
        let column = r#""no": {"role": "article"}, "about": {"role": "text"}"#;
        let row = |id: &str| format!(r#""{id}": {{"no": "{id}", "about": {{"en": "wide"}}}}"#);
        let doc = tables(1, |_| (column.to_string(), [row("a"), row("b")].join(", ")));
        let (host, none) = (|_: &str, _: &str| None, BTreeMap::new());
        let rows = doc.type_nodes(None, &none, &host, &Catalogs::default());
        let rows = rows.expect("no package to load");
        let mut nodes = BTreeMap::new();
        for id in ["a", "b"] {
            let attributes = rows.row(id, &host).expect("a type node").attributes;
            let inherits = BTreeMap::new();
            nodes.insert(
                id.to_string(),
                Node {
                    attributes,
                    inherits,
                },
            );
        }
        let mut wrong = nodes["b"].clone();
        let fields = BTreeMap::from([("articleNumber".to_string(), Value::String("a".into()))]);
        let catalog = Value::Object(fields);
        wrong.attributes.insert(CATALOG.to_string(), catalog);
        nodes.insert("wrong".to_string(), wrong);
        let of = [("a", 3), ("b", 2), ("wrong", 2)];
        for (target, n) in of {
            for i in 0..n {
                let inherits = BTreeMap::from([("aType".to_string(), target.to_string())]);
                let attributes = BTreeMap::new();
                nodes.insert(
                    format!("{target}{i}"),
                    Node {
                        attributes,
                        inherits,
                    },
                );
            }
        }
        let catalogs = Catalogs::default();
        for (target, n) in of {
            for i in 0..n {
                let name = format!("{target}{i}");
                let occurrence = Composition::new(&nodes, &name).expect("composes");
                let found = (doc.definition()).evaluate_node_in(&occurrence, &[], &host, &catalogs);
                match (target, found) {
                    ("wrong", Err(NodeFailure::NotEvaluable(errors))) => {
                        assert!(errors.iter().all(|e| e.code == "catalogField"));
                        let members = errors.iter().filter_map(|e| e.pointer.as_deref());
                        assert_eq!(members.collect::<Vec<_>>(), ["/articleNumber", "/text"]);
                    }
                    ("wrong", _) => panic!("{name}: no validation error"),
                    (_, found) => assert!(found.is_ok(), "{name}: {:?}", found.err()),
                }
            }
        }
        assert_eq!(catalogs.rows_read(), 2);
    }

    /// What is kept between rows stays within its bytes, whatever the values compared weigh.
    #[test]
    fn what_is_kept_between_rows_is_bounded() {
        let mut read = Read::default();
        let entry = |i, len| (i, true, vec![Some(Key::String("a".repeat(len)))]);
        for i in 0..40 {
            read.keep(entry(i, MAX_MISSED / 8), vec![i]);
            let strings = read.missed.keys().flat_map(|(.., values)| values);
            let strings: usize = strings.flatten().map(Key::len).sum();
            assert!(strings <= read.bytes && read.bytes <= MAX_MISSED);
        }
        let kept = read.missed.len();
        assert!(kept > 0);
        read.keep(entry(40, MAX_MISSED), Vec::new());
        assert_eq!(read.missed.len(), kept);
    }
}
