// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Typing, the load step after lowering: operand types, promotion, unification and builtin
//! signatures (`spec/types-numerics.md`, `spec/builtins.md`).
//!
//! [`typecheck`] takes a lowered [`Node`] and a [`TypeEnv`], the types of the names in scope, and
//! returns a [`Typed`] tree: every evaluated node with its type. The evaluator reads the types it
//! needs from that tree, such as the unified type of an `if` whose branches are an integer and a
//! dimensionless quantity, where the taken branch's value is promoted.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::ops::Deref;
use std::sync::Arc;

use super::ast::{dimension_json, members, Lit, Node, NodeKind};
use super::builtins::switch_keys;
use super::units::{
    add_exponent, bounded, dimension, dimension_text, literal_units, named, si_unit, Dimension,
    ANGLE, AREA, CURRENT, DIMENSIONLESS, LENGTH, MASS, POWER, PRESSURE, TEMPERATURE, TIME, VOLTAGE,
    VOLUME, VOLUMETRIC_FLOW,
};
use super::{excerpt, nfc, Error, ErrorCode, Scope};
use crate::jcs::Value;

/// The declared quantity types and their dimensions (the spec sketch's value-type table).
const QUANTITY_TYPES: [(&str, &[(&str, i32)]); 13] = [
    ("length", LENGTH),
    ("angle", ANGLE),
    ("area", AREA),
    ("volume", VOLUME),
    ("mass", MASS),
    ("power", POWER),
    ("temperatureDifference", TEMPERATURE),
    ("dimensionless", DIMENSIONLESS),
    ("pressure", PRESSURE),
    ("time", TIME),
    ("volumetricFlow", VOLUMETRIC_FLOW),
    ("voltage", VOLTAGE),
    ("current", CURRENT),
];

/// The length past which [`Type::name`] stops listing a list's elements.
const MAX_NAME_LEN: usize = 120;

/// `limitListLength` (`spec/limits.md`), which the `flatten` calls of one expression share at load.
pub(crate) const MAX_LIST_LENGTH: usize = 10_000;

/// Two list allocations, the key of the memos in [`Type::unify`] and `==`.
type ListPair = (*const [Type], *const [Type]);

fn list_pair(a: &Arc<[Type]>, b: &Arc<[Type]>) -> ListPair {
    (Arc::as_ptr(a), Arc::as_ptr(b))
}

/// Whether a walk may meet this pair of lists again, so it is worth remembering.
fn shared(a: &Arc<[Type]>, b: &Arc<[Type]>) -> bool {
    Arc::strong_count(a) > 1 || Arc::strong_count(b) > 1
}

/// The type of an expression (`spec/types-numerics.md`, Types).
#[derive(Debug, Clone, Eq)]
#[non_exhaustive]
pub enum Type {
    /// An integer within ±(2^53 − 1).
    Integer,
    /// A quantity of that dimension; dimensionless when it is empty.
    Quantity(Dimension),
    /// `true` or `false`.
    Boolean,
    /// A string.
    String,
    /// A member of the enum of that name.
    Enum(String),
    /// A list: a fixed number of values, each with its own type (open item T2). Shared, so a
    /// list's type and its elements' types in a [`Typed`] tree are one allocation. A list type is
    /// therefore a DAG that may reach one list many times: a recursive walk over it must remember
    /// the lists it has met, as `==` and [`Type::unify`] do, or it is exponential in the depth.
    List(Arc<[Type]>),
    /// A material input read by name. No operator or builtin takes one but `isSet`.
    Material,
    /// A slot input read by name. No operator or builtin takes one but `isSet`.
    Slot,
}

/// Structural equality. Shared lists are compared once per pair, since a list type may share one
/// element list many times over and a plain walk is exponential in its depth.
impl PartialEq for Type {
    fn eq(&self, other: &Type) -> bool {
        self.equal(other, &mut BTreeSet::new())
    }
}

impl Type {
    /// Equality, skipping list pairs already compared: a pair that differed would have ended the
    /// comparison, so a pair met again is equal.
    fn equal(&self, other: &Type, seen: &mut BTreeSet<ListPair>) -> bool {
        match (self, other) {
            (Type::List(a), Type::List(b)) => {
                Arc::ptr_eq(a, b)
                    || shared(a, b) && !seen.insert(list_pair(a, b))
                    || a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.equal(y, seen))
            }
            (Type::Integer, Type::Integer)
            | (Type::Boolean, Type::Boolean)
            | (Type::String, Type::String)
            | (Type::Material, Type::Material)
            | (Type::Slot, Type::Slot) => true,
            (Type::Quantity(a), Type::Quantity(b)) => a == b,
            (Type::Enum(a), Type::Enum(b)) => a == b,
            // One arm per variant, so a new variant fails to compile until it is handled here.
            (Type::Integer, _)
            | (Type::Boolean, _)
            | (Type::String, _)
            | (Type::Material, _)
            | (Type::Slot, _)
            | (Type::Quantity(_), _)
            | (Type::Enum(_), _)
            | (Type::List(_), _) => false,
        }
    }

    /// The dimensionless quantity type `Q({})`.
    pub fn dimensionless() -> Type {
        Type::Quantity(Dimension::new())
    }

    /// A declared type: a row of the spec sketch's value-type table, written as in a definition
    /// (`"length"`, `{"enum": "DN"}`, `{"slot": {...}}`). `None` for anything else, the 1.2 types
    /// `path`, `layerSet` and `profileSet` included, whose expressions are not typed yet
    /// (Annex C item 37).
    pub fn declared(v: &Value) -> Option<Type> {
        match v {
            Value::String(s) => match s.as_str() {
                "integer" => Some(Type::Integer),
                "boolean" => Some(Type::Boolean),
                "string" => Some(Type::String),
                "material" => Some(Type::Material),
                s => QUANTITY_TYPES
                    .iter()
                    .find(|(n, _)| *n == s)
                    .map(|(_, dim)| Type::Quantity(dimension(dim))),
            },
            Value::Object(m) if m.len() == 1 => match m.iter().next() {
                Some((k, Value::String(e))) if k == "enum" => Some(Type::Enum(e.clone())),
                Some((k, Value::Object(_))) if k == "slot" => Some(Type::Slot),
                _ => None,
            },
            _ => None,
        }
    }

    /// The reverse of [`Type::declared`]. `None` for a list, a slot, and a quantity whose dimension is
    /// that of no declared type.
    pub(crate) fn declaration(&self) -> Option<Value> {
        match self {
            Type::Enum(name) => Some(Value::Object(BTreeMap::from([(
                "enum".to_string(),
                Value::String(name.clone()),
            )]))),
            Type::Slot => None,
            ty => ty.projected().map(|name| Value::String(name.into())),
        }
    }

    /// The row of the generated-schema projection (`spec/schemas/generated-1.json`) a declared type
    /// takes: its name, `enum` for any enum, or `slot`. `None` for a type no input declares.
    pub(crate) fn projected(&self) -> Option<&'static str> {
        match self {
            Type::Integer => Some("integer"),
            Type::Boolean => Some("boolean"),
            Type::String => Some("string"),
            Type::Enum(_) => Some("enum"),
            Type::Material => Some("material"),
            Type::Slot => Some("slot"),
            Type::Quantity(dim) => QUANTITY_TYPES
                .iter()
                .find(|(_, d)| dimension(d) == *dim)
                .map(|(name, _)| *name),
            Type::List(_) => None,
        }
    }

    /// The type as the vectors write it (`spec/types-numerics.md`, Vectors): `"integer"`,
    /// `"boolean"`, `"string"`, `{"enum": E}`, a dimension object, or an array for a list.
    /// `"material"` and `"slot"` for the input types the vectors do not write. JSON cannot share,
    /// so a list type that shares one element list many times is written out in full.
    pub fn to_json(&self) -> Value {
        match self {
            Type::Integer => Value::String("integer".into()),
            Type::Boolean => Value::String("boolean".into()),
            Type::String => Value::String("string".into()),
            Type::Material => Value::String("material".into()),
            Type::Slot => Value::String("slot".into()),
            Type::Enum(e) => Value::Object(BTreeMap::from([(
                "enum".to_string(),
                Value::String(e.clone()),
            )])),
            Type::Quantity(dim) => dimension_json(dim),
            Type::List(items) => Value::Array(items.iter().map(Type::to_json).collect()),
        }
    }

    /// Unification (`spec/types-numerics.md`, Promotion and unification): equal types unify to
    /// themselves, `integer` and `Q({})` to `Q({})`, lists of one length element by element.
    /// Material and slot types unify with nothing, since no builtin takes them.
    pub fn unify(&self, other: &Type) -> Option<Type> {
        self.unify_shared(other, &mut BTreeMap::new())
    }

    /// [`Type::unify`], remembering each pair of shared lists it has unified. A list type may
    /// share one element list many times over, so without the memo the walk is exponential in
    /// its depth.
    fn unify_shared(
        &self,
        other: &Type,
        seen: &mut BTreeMap<ListPair, Option<Type>>,
    ) -> Option<Type> {
        match (self, other) {
            (Type::Material | Type::Slot, _) | (_, Type::Material | Type::Slot) => None,
            (Type::List(a), Type::List(b)) if Arc::ptr_eq(a, b) => Some(self.clone()),
            (Type::List(a), Type::List(b)) if a.len() == b.len() => {
                let key = list_pair(a, b);
                if let Some(done) = seen.get(&key) {
                    return done.clone();
                }
                let memo = shared(a, b);
                let unified = a
                    .iter()
                    .zip(b.iter())
                    .map(|(x, y)| x.unify_shared(y, seen))
                    .collect::<Option<Vec<_>>>()
                    .map(|items| {
                        // Keep `self`'s allocation when no element changed, so sharing survives.
                        let same = |(x, y): (&Type, &Type)| match (x, y) {
                            (Type::List(p), Type::List(q)) => Arc::ptr_eq(p, q),
                            _ => x == y,
                        };
                        if items.iter().zip(a.iter()).all(same) {
                            self.clone()
                        } else {
                            Type::List(items.into())
                        }
                    });
                if memo {
                    seen.insert(key, unified.clone());
                }
                unified
            }
            (Type::List(_), _) | (_, Type::List(_)) => None,
            (a, b) if a == b => Some(a.clone()),
            (Type::Integer, Type::Quantity(d)) | (Type::Quantity(d), Type::Integer)
                if d.is_empty() =>
            {
                Some(Type::dimensionless())
            }
            _ => None,
        }
    }

    /// Whether an expression of this type may stand where `declared` is declared: it is
    /// `declared`, or unifies with `declared` to `declared` (open item T4). A dimensionless
    /// expression does not fit an `integer`. Equality comes first because material and slot
    /// types unify with nothing, yet a material input's type fits a material.
    pub fn fits(&self, declared: &Type) -> bool {
        self == declared || self.unify(declared).as_ref() == Some(declared)
    }

    fn is_number(&self) -> bool {
        matches!(self, Type::Integer | Type::Quantity(_))
    }

    /// The dimension of a number, an integer counted as dimensionless.
    fn dim(&self) -> Option<Dimension> {
        match self {
            Type::Integer => Some(Dimension::new()),
            Type::Quantity(d) => Some(d.clone()),
            _ => None,
        }
    }

    fn name(&self) -> String {
        let mut out = String::new();
        self.write_name(&mut out);
        out
    }

    /// Writes the name into `out`. Once `out` passes [`MAX_NAME_LEN`] the list being written ends
    /// in `... N more]`, nothing more is written and `false` comes back, so a large or deeply
    /// shared list type still gives a short message.
    fn write_name(&self, out: &mut String) -> bool {
        match self {
            Type::Integer => out.push_str("integer"),
            Type::Boolean => out.push_str("boolean"),
            Type::String => out.push_str("string"),
            Type::Material => out.push_str("a material"),
            Type::Slot => out.push_str("a slot"),
            Type::Enum(e) => {
                out.push_str("enum ");
                out.push_str(&excerpt(e));
            }
            Type::Quantity(d) if d.is_empty() => out.push_str("dimensionless"),
            // The declared type of that dimension, or `quantity`, and the unit of factor 1 the
            // printer writes: `length (m)`, `quantity (m3/s)`.
            Type::Quantity(d) => {
                let declared = QUANTITY_TYPES.iter().find(|(_, dim)| dimension(dim) == *d);
                out.push_str(declared.map_or("quantity", |(name, _)| name));
                out.push_str(" (");
                out.push_str(&si_unit(d).unwrap_or_else(|| dimension_text(d)));
                out.push(')');
            }
            Type::List(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    if out.len() > MAX_NAME_LEN {
                        write!(out, "... {} more]", items.len() - i)
                            .expect("a String takes writes");
                        return false;
                    }
                    if !item.write_name(out) {
                        return false;
                    }
                }
                out.push(']');
            }
        }
        true
    }
}

/// A table as typing sees it: its key columns in order, its columns, and whether it is a catalog
/// table. Build one with [`Table::new`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Table {
    /// The key column ids, in the order of the table's `keys`.
    pub keys: Vec<String>,
    /// Every column by id.
    pub columns: BTreeMap<String, Column>,
    /// Whether the table is declared with `catalog`, which `lookup` may not read.
    pub catalog: bool,
}

impl Table {
    /// A table that is not a catalog table.
    pub fn new(keys: Vec<String>, columns: BTreeMap<String, Column>) -> Self {
        Self {
            keys,
            columns,
            ..Self::default()
        }
    }

    /// This table as a catalog table.
    pub fn catalog(mut self) -> Self {
        self.catalog = true;
        self
    }
}

/// A table column as typing sees it. Build one with [`Column::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Column {
    /// Whether the column's `role` is `lookup`, the one role `lookup` may read.
    pub lookup: bool,
    /// The column's type: its declared `type`, or for an `input` column the input's type.
    /// `None` for a role that has no type.
    pub ty: Option<Type>,
}

impl Column {
    /// A column: whether its role is `lookup`, and its type.
    pub fn new(lookup: bool, ty: Option<Type>) -> Self {
        Self { lookup, ty }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Binding {
    /// An input; `None` for a 1.2 type typing does not know yet.
    Input(Option<Type>),
    /// A name that is not an input and whose value has a type.
    Value(Type),
    /// A table.
    Table(Arc<Table>),
    /// A context (1.1), whose fields typing does not know.
    Context,
    /// A context (1.1) whose fields are typed, each under its [`field_name`].
    Fields,
}

impl Binding {
    /// Whether an expression that reads the name is left untyped (lowering rule 10).
    fn pending(&self) -> bool {
        matches!(self, Binding::Input(None) | Binding::Context)
    }
}

/// The types of the names in scope at one expression position, as [`Scope`] holds their kinds.
/// `handedness`, a string, is always present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeEnv {
    names: BTreeMap<String, Binding>,
}

impl Default for TypeEnv {
    fn default() -> Self {
        Self::new()
    }
}

impl TypeEnv {
    /// An environment with `handedness` only.
    pub fn new() -> Self {
        let names = BTreeMap::from([("handedness".to_string(), Binding::Value(Type::String))]);
        Self { names }
    }

    /// An input of a declared type; `None` for a type typing does not know yet (`path`,
    /// `layerSet`, `profileSet`), which leaves an expression that reads it untyped.
    pub fn input(&mut self, name: &str, ty: Option<Type>) {
        self.names.insert(name.to_string(), Binding::Input(ty));
    }

    /// A name whose value has a type and that is not an input: a derived value at its declared
    /// type, a datum (a length), a repeat index (an integer).
    pub fn value(&mut self, name: &str, ty: Type) {
        self.names.insert(name.to_string(), Binding::Value(ty));
    }

    /// A table.
    pub fn table(&mut self, name: &str, table: Table) {
        self.shared_table(name, Arc::new(table));
    }

    /// As [`TypeEnv::table`], a table that other names may share.
    pub(crate) fn shared_table(&mut self, name: &str, table: Arc<Table>) {
        self.names.insert(name.to_string(), Binding::Table(table));
    }

    /// A context name (1.1) whose fields are not known, so an expression that reads one is not
    /// typechecked.
    pub fn context(&mut self, name: &str) {
        self.names.insert(name.to_string(), Binding::Context);
    }

    /// A context name (1.1) with the type of each field that an expression may read, `host.thickness`.
    pub fn context_fields(&mut self, name: &str, fields: &BTreeMap<String, Type>) {
        self.names.insert(name.to_string(), Binding::Fields);
        for (field, ty) in fields {
            self.names
                .insert(field_name(name, field), Binding::Value(ty.clone()));
        }
    }

    fn get(&self, name: &str) -> Result<&Binding, Error> {
        self.names.get(name).ok_or_else(|| {
            Error::new(
                ErrorCode::UndeclaredName,
                format!("{name} has no type in this environment"),
            )
        })
    }
}

/// A node with its type and its evaluated arguments, each typed.
///
/// `args` follows the node's arguments, except where an argument is not evaluated as a value:
/// for `isSet` and `isBound` it is empty, and for `lookup` it holds the elements of the keys list.
/// A `lit` or `ref` has none.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Typed<'n> {
    /// The node.
    pub node: &'n Node,
    /// Its type. Where the node is a branch or argument of a builtin whose arguments unify, the
    /// parent's type says what it is promoted to.
    pub ty: Type,
    /// Its typed arguments.
    pub args: Vec<Typed<'n>>,
}

/// Types a lowered node (`spec/types-numerics.md`, `spec/builtins.md`).
///
/// `Ok(None)` when the node reads something typing does not type yet: a call to a builtin whose
/// signature is pending, a field path or context, `get`, a lambda, or an input of a 1.2 type.
/// Lowering rule 10 says such an expression is not typechecked further. Every failure is a load
/// error with [`ErrorCode::Type`], [`ErrorCode::Lookup`], [`ErrorCode::ExponentLimit`] or
/// [`ErrorCode::ListLengthLimit`], in untaken branches too, except
/// [`ErrorCode::UndeclaredName`] for a name `env` lacks, which means `env` does not match the
/// scope the node was lowered in. A material or slot input is typed only as the whole node or as
/// the argument of `isSet`.
///
/// Takes nodes from [`super::lower`] or [`Node::from_json`]; a node built by hand that breaks
/// their shape rules (arity, `pow`'s literal exponent, a bare name where one is needed) may panic.
///
/// An exponent of a `*`, `/` or `pow` result outside ±(2^31 − 1) is a load error with
/// [`ErrorCode::ExponentLimit`] (`limitExponent`). Nested `pow` reaches it, since each multiplies
/// exponents by up to 16: `pow` nested 8 deep on a length gives 16^8 = 2^32.
/// [`Node::from_json`] applies the same bound to a literal's dimension.
pub fn typecheck<'n>(node: &'n Node, env: &TypeEnv) -> Result<Option<Typed<'n>>, Error> {
    if pending(node, env)? {
        return Ok(None);
    }
    let checker = Checker {
        env,
        flattened: Cell::new(0),
    };
    check(node, &checker).map(Some)
}

/// The environment one expression is checked in, and the elements its `flatten` calls have given.
/// Each call copies the types of its elements, so without a bound a short expression of nested
/// calls would hold many times its own size.
struct Checker<'e> {
    env: &'e TypeEnv,
    flattened: Cell<usize>,
}

impl Deref for Checker<'_> {
    type Target = TypeEnv;

    fn deref(&self) -> &TypeEnv {
        self.env
    }
}

impl Checker<'_> {
    /// Counts the `n` elements a `flatten` gives, before they are copied.
    fn flatten(&self, n: usize) -> Result<(), Error> {
        let total = self.flattened.get().saturating_add(n);
        self.flattened.set(total);
        if total > MAX_LIST_LENGTH {
            return Err(Error::new(
                ErrorCode::ListLengthLimit,
                format!(
                    "the flatten calls of one expression give more than {MAX_LIST_LENGTH} elements"
                ),
            ));
        }
        Ok(())
    }
}

/// Whether the node reads something typing does not type yet.
fn pending(node: &Node, env: &TypeEnv) -> Result<bool, Error> {
    Ok(match &node.kind {
        NodeKind::Lit(_) => false,
        NodeKind::Get(..) | NodeKind::Lambda(..) => true,
        NodeKind::Ref(path) => {
            let first = env.get(&path[0]).map_err(|e| e.within(node.span))?;
            first.pending() || (path.len() > 1 && !matches!(first, Binding::Fields))
        }
        NodeKind::Call { op, .. } if op.arity.is_none() => true,
        // The argument of these is a name, not a value read.
        NodeKind::Call { op, .. } if matches!(op.name, "isSet" | "isBound") => false,
        NodeKind::Call { op, args } if op.name == "lookup" => {
            any_pending(lookup_keys(args).unwrap_or(&[]), env)?
        }
        NodeKind::List(args) | NodeKind::Call { args, .. } => any_pending(args, env)?,
    })
}

fn any_pending(nodes: &[Node], env: &TypeEnv) -> Result<bool, Error> {
    for n in nodes {
        if pending(n, env)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn lookup_keys(args: &[Node]) -> Option<&[Node]> {
    match args.get(1).map(|a| &a.kind) {
        Some(NodeKind::List(keys)) => Some(keys),
        _ => None,
    }
}

fn type_error(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::Type, message)
}

fn lookup_error(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::Lookup, message)
}

/// The typed node, or the error of the innermost node that has a span, at that span.
fn check<'n>(node: &'n Node, env: &Checker<'_>) -> Result<Typed<'n>, Error> {
    check_kind(node, env).map_err(|e| e.within(node.span))
}

fn check_kind<'n>(node: &'n Node, env: &Checker<'_>) -> Result<Typed<'n>, Error> {
    let leaf = |ty| Typed {
        node,
        ty,
        args: Vec::new(),
    };
    match &node.kind {
        NodeKind::Lit(lit) => Ok(leaf(match lit {
            Lit::Integer(_) => Type::Integer,
            Lit::Bool(_) => Type::Boolean,
            Lit::String(_) => Type::String,
            Lit::Enum { name, .. } => Type::Enum(name.clone()),
            Lit::Quantity { dim, .. } => Type::Quantity(dim.clone()),
        })),
        NodeKind::Ref(path) => match env.get(&path[0])? {
            Binding::Fields => field_type(path, env).map(leaf),
            Binding::Value(ty) | Binding::Input(Some(ty)) => Ok(leaf(ty.clone())),
            Binding::Table(_) => Err(type_error(format!(
                "the table name {} is not a value",
                path[0]
            ))),
            Binding::Input(None) | Binding::Context => {
                unreachable!("typecheck skips pending names")
            }
        },
        NodeKind::List(items) => {
            let args = items
                .iter()
                .map(|n| value_at(n, env))
                .collect::<Result<Vec<_>, _>>()?;
            let ty = Type::List(args.iter().map(|a| a.ty.clone()).collect());
            Ok(Typed { node, ty, args })
        }
        NodeKind::Call { op, args } => call(node, op.name, args, env),
        NodeKind::Get(..) | NodeKind::Lambda(..) => {
            unreachable!("typecheck skips get and lambda")
        }
    }
}

/// The name of the field `field` of the context `context`, as [`TypeEnv`] and the values of an
/// evaluation hold it. No declared name has a dot.
pub(crate) fn field_name(context: &str, field: &str) -> String {
    format!("{context}.{field}")
}

/// The type of a read of a context: of exactly one field that it provides.
#[inline(never)]
fn field_type(path: &[String], env: &TypeEnv) -> Result<Type, Error> {
    let name = &path[0];
    match path.get(1).map(|f| env.names.get(&field_name(name, f))) {
        Some(Some(Binding::Value(ty))) if path.len() == 2 => Ok(ty.clone()),
        Some(Some(_)) => Err(type_error(format!("{name}.{} has no fields", path[1]))),
        Some(None) => Err(type_error(format!("{name} provides no field {}", path[1]))),
        None => Err(type_error(format!(
            "the context {name} is read by its fields"
        ))),
    }
}

/// `node` typed as a value read, an error at its span.
fn value_at<'n>(node: &'n Node, env: &Checker<'_>) -> Result<Typed<'n>, Error> {
    value(check(node, env)?).map_err(|e| e.within(node.span))
}

/// A typed node that may be read as a value: anything but a material or slot input.
fn value(t: Typed<'_>) -> Result<Typed<'_>, Error> {
    match t.ty {
        Type::Material | Type::Slot => Err(type_error(format!(
            "{} input is read only by isSet",
            t.ty.name()
        ))),
        _ => Ok(t),
    }
}

/// `what` takes `want`, and got these types.
fn wrong(what: &str, want: &str, got: &[&Type]) -> Error {
    // No name starts past twice a name's budget, since `min`, `max` and `concat` take any
    // number of arguments; the last one written may run a name's length over.
    let mut text = String::new();
    for (i, t) in got.iter().enumerate() {
        if i > 0 {
            text.push_str(", ");
        }
        if text.len() > 2 * MAX_NAME_LEN {
            write!(text, "... {} more", got.len() - i).expect("a String takes writes");
            break;
        }
        text.push_str(&t.name());
    }
    type_error(format!("{what} takes {want}, got {text}"))
}

/// The unified type of number arguments, left to right.
fn unify_numbers(what: &str, tys: &[&Type]) -> Result<Type, Error> {
    let want = "numbers that unify";
    let mut acc = tys[0].clone();
    for t in tys {
        if !t.is_number() {
            return Err(wrong(what, want, tys));
        }
        acc = acc.unify(t).ok_or_else(|| wrong(what, want, tys))?;
    }
    Ok(acc)
}

/// `a` plus `sign` times `b`, exponents that become zero dropped.
fn combine(mut a: Dimension, b: &Dimension, sign: i32) -> Result<Dimension, Error> {
    for (base, &e) in b {
        e.checked_mul(sign)
            .and_then(|e| add_exponent(&mut a, base, e))
            .ok_or_else(Error::exponent_limit)?;
    }
    Ok(a)
}

fn call<'n>(
    node: &'n Node,
    op: &str,
    args: &'n [Node],
    env: &Checker<'_>,
) -> Result<Typed<'n>, Error> {
    // The name arguments of `isSet` and `isBound`, and `lookup`'s table, column and mode, are
    // not values; each is checked by its rule below.
    match op {
        "isSet" | "isBound" => return name_test(node, op, &args[0], env),
        "lookup" => return lookup(node, args, env),
        _ => {}
    }
    let typed = args
        .iter()
        .map(|a| value_at(a, env))
        .collect::<Result<Vec<_>, _>>()?;
    let ty = result(op, args, &typed, env)?;
    Ok(Typed {
        node,
        ty,
        args: typed,
    })
}

/// The type of a call from its typed arguments. Out of line, so that each level of the recursion
/// through [`call`] costs little stack in a debug build.
#[inline(never)]
fn result(op: &str, args: &[Node], typed: &[Typed<'_>], env: &Checker<'_>) -> Result<Type, Error> {
    let tys: Vec<&Type> = typed.iter().map(|t| &t.ty).collect();
    let q = |d: Dimension| Ok(Type::Quantity(d));
    match (op, tys.as_slice()) {
        ("neg" | "abs", [t]) if t.is_number() => Ok((*t).clone()),
        ("!", [Type::Boolean]) | ("&&" | "||", [Type::Boolean, Type::Boolean]) => Ok(Type::Boolean),
        ("+" | "-" | "min" | "max" | "roundTo", _) => unify_numbers(op, &tys),
        ("*", [Type::Integer, Type::Integer]) => Ok(Type::Integer),
        ("*" | "/", [a, b]) if a.is_number() && b.is_number() => {
            let sign = if op == "*" { 1 } else { -1 };
            q(combine(
                a.dim().unwrap_or_default(),
                &b.dim().unwrap_or_default(),
                sign,
            )?)
        }
        ("<" | "<=" | ">" | ">=" | "approx", _) => unify_numbers(op, &tys).map(|_| Type::Boolean),
        ("==" | "!=", [a, b]) => match a.unify(b) {
            Some(Type::List(_)) | None => Err(wrong(
                op,
                "two numbers that unify, two booleans, two strings or two members of one enum",
                &tys,
            )),
            Some(_) => Ok(Type::Boolean),
        },
        ("if", [Type::Boolean, a, b]) => a.unify(b).ok_or_else(|| {
            type_error(format!(
                "the branches of if do not unify: {} and {}",
                a.name(),
                b.name()
            ))
        }),
        ("floor" | "ceil" | "round", [t]) if t.dim().is_some_and(|d| d.is_empty()) => {
            Ok(Type::Integer)
        }
        ("floor" | "ceil" | "round", [Type::Quantity(d)]) => q(d.clone()),
        ("sqrt" | "pow", [Type::Integer, ..]) => Ok(Type::dimensionless()),
        ("sqrt", [Type::Quantity(d)]) if d.values().all(|e| e % 2 == 0) => {
            q(d.iter().map(|(b, e)| (b.clone(), e / 2)).collect())
        }
        ("pow", [Type::Quantity(d), Type::Integer]) => {
            let NodeKind::Lit(Lit::Integer(n)) = args[1].kind else {
                unreachable!("lowering checks pow's exponent is an integer literal")
            };
            let n = i32::try_from(n).expect("lowering bounds pow's exponent");
            if n == 0 {
                Ok(Type::dimensionless())
            } else {
                d.iter()
                    .map(|(b, e)| e.checked_mul(n).and_then(bounded).map(|e| (b.clone(), e)))
                    .collect::<Option<Dimension>>()
                    .map(Type::Quantity)
                    .ok_or_else(Error::exponent_limit)
            }
        }
        ("div" | "mod", [Type::Integer, Type::Integer]) => Ok(Type::Integer),
        ("sin" | "cos" | "tan", [Type::Quantity(d)])
            if d.len() == 1 && d.get("rad") == Some(&1) =>
        {
            Ok(Type::dimensionless())
        }
        ("atan2", _) => unify_numbers(op, &tys).map(|_| Type::Quantity(dimension(ANGLE))),
        ("concat", _) if tys.iter().all(|t| **t == Type::String) => Ok(Type::String),
        ("format", [Type::Integer, _]) => Ok(Type::String),
        ("format", [Type::Quantity(d), _]) if d.is_empty() => Ok(Type::String),
        ("switch", [on, ..]) => switch(args, on, &tys),
        ("len", [Type::List(_)]) => Ok(Type::Integer),
        ("at", [Type::List(items), Type::Integer]) => element(op, items),
        ("sum", [Type::List(items)]) => match element(op, items)? {
            t if t.is_number() => Ok(t),
            _ => Err(wrong(op, signature(op), &tys)),
        },
        ("flatten", [Type::List(items)]) => {
            flatten(items, env)?.ok_or_else(|| wrong(op, signature(op), &tys))
        }
        _ => Err(wrong(op, signature(op), &tys)),
    }
}

/// `switch(on, key, value, ..., default)` over its arguments and their types
/// (`spec/builtins.md`, `switch`): each key is comparable with `on` and equal to no other, and the
/// values unify.
fn switch(args: &[Node], on: &Type, tys: &[&Type]) -> Result<Type, Error> {
    let mut seen: BTreeSet<SwitchKey> = BTreeSet::new();
    for (key, ty) in switch_keys(args).zip(tys[1..].iter().step_by(2)) {
        if matches!(on, Type::List(_)) || on.unify(ty).is_none() {
            return Err(type_error(format!(
                "a switch key of type {} is not comparable with {}",
                ty.name(),
                on.name()
            ))
            .within(key.span));
        }
        let NodeKind::Lit(lit) = &key.kind else {
            unreachable!("lowering checks the keys of switch are literals")
        };
        if !seen.insert(SwitchKey::of(lit)) {
            return Err(type_error("two equal keys in one switch").within(key.span));
        }
    }
    let n = tys.len();
    let default = (n % 2 == 0).then(|| tys[n - 1]);
    let mut values = tys[1..].chunks_exact(2).map(|c| c[1]).chain(default);
    let first = values.next().expect("switch takes a key and a value");
    values.try_fold(first.clone(), |acc, t| {
        acc.unify(t).ok_or_else(|| {
            type_error(format!(
                "the values of switch do not unify: {} and {}",
                acc.name(),
                t.name()
            ))
        })
    })
}

/// A `switch` key as `==` compares it with the other keys, all of types that unify with one type.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SwitchKey<'n> {
    Boolean(bool),
    /// A number by the bits of its double: no literal is `-0` or NaN, and an integer's is exact.
    Number(u64),
    /// A string, or the id of a member.
    Text(&'n str),
}

impl<'n> SwitchKey<'n> {
    fn of(lit: &'n Lit) -> Self {
        match lit {
            Lit::Integer(n) => Self::Number((*n as f64).to_bits()),
            Lit::Quantity { value, .. } => Self::Number(value.to_bits()),
            Lit::Bool(b) => Self::Boolean(*b),
            Lit::String(s) => Self::Text(s),
            Lit::Enum { member, .. } => Self::Text(member),
        }
    }
}

/// The one type the elements of a list unify to, left to right. A list literal alone has no
/// element type (open item T2), so an empty list is an error.
fn element(op: &str, items: &[Type]) -> Result<Type, Error> {
    let (first, rest) = items
        .split_first()
        .ok_or_else(|| type_error(format!("{op} of an empty list, which has no element type")))?;
    rest.iter().try_fold(first.clone(), |acc, t| {
        acc.unify(t).ok_or_else(|| {
            type_error(format!(
                "{op} takes a list whose elements unify, got {} and {}",
                acc.name(),
                t.name()
            ))
        })
    })
}

/// The type of `flatten` of a list of these types: the elements of each list in turn. `None` when
/// one is no list.
fn flatten(items: &[Type], env: &Checker<'_>) -> Result<Option<Type>, Error> {
    let lists = items.iter().map(|item| match item {
        Type::List(inner) => Some(inner),
        _ => None,
    });
    let Some(lists) = lists.collect::<Option<Vec<_>>>() else {
        return Ok(None);
    };
    env.flatten(lists.iter().map(|l| l.len()).sum())?;
    let all = lists.into_iter().flat_map(|l| l.iter().cloned()).collect();
    Ok(Some(Type::List(all)))
}

/// What an operator or builtin takes, for messages.
fn signature(op: &str) -> &'static str {
    match op {
        "neg" | "abs" => "a number",
        "!" | "&&" | "||" => "booleans",
        "*" | "/" => "two numbers",
        "if" => "a boolean and two branches that unify",
        "floor" | "ceil" | "round" => "a number",
        "sqrt" => "a number whose exponents are all even",
        "pow" => "a number and an integer literal",
        "div" | "mod" => "two integers",
        "sin" | "cos" | "tan" => "one angle",
        "concat" => "strings",
        "format" => "an integer or a dimensionless number, and a pattern",
        "len" => "a list",
        "at" => "a list and an integer",
        "sum" => "a list of numbers",
        "flatten" => "a list of lists",
        _ => "other types",
    }
}

/// `isSet(input)` or `isBound(context)`: the name of an input, or of a context.
fn name_test<'n>(
    node: &'n Node,
    op: &str,
    arg: &Node,
    env: &Checker<'_>,
) -> Result<Typed<'n>, Error> {
    let NodeKind::Ref(path) = &arg.kind else {
        unreachable!("lowering checks the argument is a name")
    };
    let ok = matches!(
        (op, env.get(&path[0])?),
        ("isSet", Binding::Input(_)) | ("isBound", Binding::Context | Binding::Fields)
    );
    if !ok {
        let want = if op == "isSet" {
            "an input"
        } else {
            "a context"
        };
        return Err(type_error(format!(
            "{op} takes the name of {want}, and {} is not one",
            path[0]
        )));
    }
    Ok(Typed {
        node,
        ty: Type::Boolean,
        args: Vec::new(),
    })
}

/// `lookup(table, keys, column, mode)` (`spec/builtins.md`, `lookup`, At load).
fn lookup<'n>(node: &'n Node, args: &'n [Node], env: &Checker<'_>) -> Result<Typed<'n>, Error> {
    let (
        NodeKind::Ref(path),
        Some(keys),
        NodeKind::Lit(Lit::String(column)),
        NodeKind::Lit(Lit::String(mode)),
    ) = (
        &args[0].kind,
        lookup_keys(args),
        &args[2].kind,
        &args[3].kind,
    )
    else {
        unreachable!("lowering checks lookup's argument forms")
    };
    let Binding::Table(table) = env.get(&path[0])? else {
        return Err(lookup_error(format!("{} is not a table", path[0])));
    };
    if table.catalog {
        return Err(lookup_error(format!(
            "{} is a catalog table, which lookup may not read",
            path[0]
        )));
    }
    if keys.len() != table.keys.len() {
        return Err(lookup_error(format!(
            "{} has {} key columns, and the lookup gives {} keys",
            path[0],
            table.keys.len(),
            keys.len()
        )));
    }
    let ty = match table.columns.get(column.as_str()) {
        Some(Column {
            lookup: true,
            ty: Some(ty),
        }) => ty.clone(),
        _ => {
            return Err(lookup_error(format!(
                "{column:?} is not a lookup column of {}",
                path[0]
            )))
        }
    };
    let key_types = table
        .keys
        .iter()
        .map(|k| match table.columns.get(k) {
            Some(Column { ty: Some(ty), .. }) => Ok(ty),
            _ => Err(lookup_error(format!(
                "the key column {k:?} of {} has no type",
                path[0]
            ))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    if mode != "exact" && !matches!(key_types.as_slice(), [Type::Integer | Type::Quantity(_)]) {
        return Err(lookup_error(format!(
            "a {mode} lookup needs exactly one key column, an integer or a quantity"
        )));
    }
    let typed = keys
        .iter()
        .zip(&key_types)
        .map(|(k, want)| {
            let t = value_at(k, env)?;
            if t.ty.unify(want).is_none() {
                return Err(type_error(format!(
                    "a lookup key of type {} does not unify with its key column's {}",
                    t.ty.name(),
                    want.name()
                ))
                .within(k.span));
            }
            Ok(t)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Typed {
        node,
        ty,
        args: typed,
    })
}

/// A literal of an input's declared type, as its `default`, a `range` bound, a `step`, or an
/// `allowed` or `steps` member holds one: a JSON integer for `integer`, a boolean, a string, an
/// enum member the scope declares, or for a quantity type a `{q, u}` whose `u` is a unit the type
/// takes: a named unit of its dimension, `1` for `dimensionless`, and `m3/s`, `m3/h` or `l/s` for
/// `volumetricFlow` (`spec/types-numerics.md`, T1 and T5). Range, step and default rules
/// beyond the literal's type are not checked here. A material or slot input has no literal
/// form (its default is a `{uri}` or a slot value) and gives [`ErrorCode::InvalidValue`]; the
/// loader checks those shapes.
pub fn input_literal(value: &Value, ty: &Type, scope: &Scope) -> Result<Lit, Error> {
    if matches!(ty, Type::Material | Type::Slot) {
        return Err(Error::new(
            ErrorCode::InvalidValue,
            format!("{} input has no literal form", ty.name()),
        ));
    }
    let not_literal = || {
        let mut message = format!("not a literal of type {}", ty.name());
        // The type authors write a bare number for: say what stands in its place.
        if *ty == Type::dimensionless() {
            message.push_str(r#", such as {"q": "0.35", "u": "1"}"#);
        }
        type_error(message)
    };
    // A literal-only member: a string beginning with `=` is a string, and an AST node or a list
    // is no literal (`spec/wire-schemas.md`, Member kinds).
    let lit = match value {
        Value::String(s) => Lit::String(nfc(s)),
        Value::Array(_) => return Err(not_literal()),
        _ if members(value, ["op", "args"]).is_some() => return Err(not_literal()),
        _ => match super::lower(value, scope)?.kind {
            NodeKind::Lit(lit) => lit,
            _ => return Err(not_literal()),
        },
    };
    let ok = match (&lit, ty) {
        (Lit::Integer(_), Type::Integer)
        | (Lit::Bool(_), Type::Boolean)
        | (Lit::String(_), Type::String) => true,
        (Lit::Enum { name, .. }, Type::Enum(e)) => name == e,
        (Lit::Quantity { .. }, Type::Quantity(dim)) => match members(value, ["q", "u"]) {
            Some([_, Value::String(u)]) => {
                let units = literal_units(dim);
                let ok = units.contains(&u.as_str());
                if !ok && named(u).is_none() {
                    return Err(Error::new(
                        ErrorCode::InvalidValue,
                        format!(
                            "{} is not a unit of an input's literal of type {}: {}",
                            excerpt(u),
                            ty.name(),
                            units.join(", ")
                        ),
                    ));
                }
                ok
            }
            _ => false,
        },
        _ => false,
    };
    if ok {
        Ok(lit)
    } else {
        Err(not_literal())
    }
}
