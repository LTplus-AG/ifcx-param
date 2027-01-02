// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The ifcx-param digests of `spec/hashes-records.md`: SHA-256 over the RFC 8785 bytes of a stated
//! preimage, written `sha256-` and 64 lowercase hex digits, and the UUIDv5 paths derived from
//! them.

pub(crate) mod sha;

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use crate::expr::Type;
use crate::jcs::{write_value, JcsError, Value};

/// `sha256-` and the 64 lowercase hex digits of the SHA-256 of `bytes`.
pub fn digest(bytes: &[u8]) -> String {
    hex("sha256-", &sha::sha256(bytes))
}

/// The digest of a value's RFC 8785 bytes: the document digest of a parsed canonical document,
/// or the digest of any preimage. An error for a number that is not finite. The bytes are hashed
/// as they are written and never held whole: those of a baked mesh can be 64 MiB.
pub fn value_digest(value: &Value) -> Result<String, JcsError> {
    let mut sha = sha::Sha256::new();
    write_value(&mut sha, value)?;
    Ok(hex("sha256-", &sha.finish()))
}

/// The evaluation projection of a canonical definition (Evaluation digest): the definition with
/// metadata removed at the stated locations only, every `label` and `description` member
/// included wherever it stands (Annex C item 45), and every pin reduced to its id.
pub fn evaluation_projection(definition: &Value) -> Value {
    let mut d = definition.clone();
    remove(
        &mut d,
        &[
            "version",
            "licence",
            "outputGrant",
            "disclaimer",
            "migrations",
            "flex",
            "manufacturer",
            "uri",
            "classification",
            "frameConvention",
        ],
    );
    drop_text(&mut d, Keys::Members);
    let Value::Object(top) = &mut d else {
        return d;
    };
    for members in values_mut(top.get_mut("enums")) {
        if let Value::Array(members) = members {
            for m in members {
                remove(m, &["code"]);
            }
        }
    }
    if let Some(Value::Object(props)) = top.get_mut("properties") {
        bare_properties(props);
    }
    for input in values_mut(top.get_mut("inputs")) {
        remove(input, &["ui", "displayUnit", "ifcProperty"]);
        let Value::Object(input) = input else {
            continue;
        };
        let slot = matches!(input.get("type"), Some(Value::Object(t)) if t.contains_key("slot"));
        if let (true, Some(Value::Object(default))) = (slot, input.get_mut("default")) {
            default.remove("digest");
            unpin(default.get_mut("definition"));
        }
    }
    for check in values_mut(top.get_mut("checks")) {
        remove(check, &["message"]);
    }
    for table in values_mut(top.get_mut("tables")) {
        strip_columns(table);
        let Value::Object(t) = table else {
            continue;
        };
        if t.contains_key("package") {
            t.remove("digest");
            unpin(t.get_mut("package"));
        }
    }
    if let Some(reps) = top.get_mut("representations") {
        project_ops(reps);
    }
    d
}

/// The package evaluation projection of a canonical data package.
pub fn package_evaluation_projection(package: &Value) -> Value {
    let mut d = package.clone();
    remove(
        &mut d,
        &[
            "version",
            "licence",
            "outputGrant",
            "migrations",
            "label",
            "description",
            "accessories",
        ],
    );
    strip_columns(&mut d);
    d
}

/// The outputDigest of a baked node: the digest of `{"attributes": own, "inherits": inherits}`,
/// `own` being its layer-composed own attributes, here without its `ifcxparam::baked` marker,
/// and `inherits` its own `inherits` map, empty when it has none.
pub fn output_digest(
    attributes: &BTreeMap<String, Value>,
    inherits: &BTreeMap<String, String>,
) -> Result<String, JcsError> {
    value_digest(&output_preimage(attributes, inherits))
}

/// [`output_digest`] of attributes that `own` writes as RFC 8785 text, without the
/// `ifcxparam::baked` marker, so that a baked mesh is hashed from its packed form. Fails only when
/// `own` does.
pub(crate) fn output_digest_of(
    own: impl FnOnce(&mut dyn fmt::Write) -> fmt::Result,
    inherits: &BTreeMap<String, String>,
) -> Result<String, fmt::Error> {
    let mut sha = sha::Sha256::new();
    sha.write_str(r#"{"attributes":"#)?;
    own(&mut sha)?;
    sha.write_str(r#","inherits":"#)?;
    write_value(&mut sha, &strings(inherits)).map_err(|_| fmt::Error)?;
    sha.write_char('}')?;
    Ok(hex("sha256-", &sha.finish()))
}

/// The preimage [`output_digest`] hashes.
pub fn output_preimage(
    attributes: &BTreeMap<String, Value>,
    inherits: &BTreeMap<String, String>,
) -> Value {
    let mut own = attributes.clone();
    own.remove("ifcxparam::baked");
    preimage_of(own, inherits)
}

/// `{"attributes": own, "inherits": inherits}`.
fn preimage_of(own: BTreeMap<String, Value>, inherits: &BTreeMap<String, String>) -> Value {
    Value::Object(BTreeMap::from([
        ("attributes".to_string(), Value::Object(own)),
        ("inherits".to_string(), strings(inherits)),
    ]))
}

fn strings(map: &BTreeMap<String, String>) -> Value {
    let member = |(k, v): (&String, &String)| (k.clone(), Value::String(v.clone()));
    Value::Object(map.iter().map(member).collect())
}

/// The `definitionKey` of a definition id: its reversed DNS labels joined by `.`, `::`, then its
/// path segments joined by `.`. `example.org/sanitary/wall-basin` gives
/// `org.example::sanitary.wall-basin`.
pub(crate) fn definition_key(id: &str) -> String {
    let (host, path) = id.split_once('/').unwrap_or((id, ""));
    let host: Vec<&str> = host.rsplit('.').collect();
    let path: Vec<&str> = path.split('/').collect();
    format!("{}::{}", host.join("."), path.join("."))
}

/// Why [`inputs_hash`] gave no digest.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InputsHashError {
    /// A value, slot or bind key of the definition's family that names no declared input or
    /// context of its kind: a validation error, carrying the key.
    UndeclaredKey(String),
    /// The definition has no string `id`.
    NoId,
    /// A composed value is not finite, so it has no canonical bytes.
    NotFinite,
}

impl std::fmt::Display for InputsHashError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UndeclaredKey(k) => write!(f, "{k} names no declared input or context"),
            Self::NoId => f.write_str("the definition has no id"),
            Self::NotFinite => f.write_str("a composed value is not finite"),
        }
    }
}

impl std::error::Error for InputsHashError {}

/// `inputsHash` of a composed node (`spec/hashes-records.md`, inputsHash) for the canonical
/// definition its `ifcxparam::ref` pins. The preimage's attributes are `ifcxparam::ref`,
/// `ifcxparam::row`, and each value or slot key of the definition's `definitionKey` that names a
/// declared input of its family (a slot key a slot input, a value key any other), or each bind
/// key naming a declared context. Any other key with the value, slot or bind prefix is
/// [`InputsHashError::UndeclaredKey`].
pub fn inputs_hash(
    definition: &Value,
    composed: &BTreeMap<String, Value>,
) -> Result<String, InputsHashError> {
    fn member<'a>(v: Option<&'a Value>, k: &str) -> Option<&'a Value> {
        match v {
            Some(Value::Object(m)) => m.get(k),
            _ => None,
        }
    }
    let Some(Value::String(id)) = member(Some(definition), "id") else {
        return Err(InputsHashError::NoId);
    };
    let key = definition_key(id);
    let inputs = member(Some(definition), "inputs");
    let mut attributes = BTreeMap::new();
    for (k, v) in composed {
        if k != "ifcxparam::ref" && k != "ifcxparam::row" {
            let Some((kind, rest)) = k
                .strip_prefix("ifcxparam::")
                .and_then(|r| r.split_once("::"))
                .filter(|(kind, _)| ["value", "slot", "bind"].contains(kind))
            else {
                continue;
            };
            let named = match rest.rsplit_once("::") {
                Some((def, name)) if def == key => match kind {
                    // No context of 1.1 is bound by a key (`spec/context.md`, Later releases).
                    "bind" => false,
                    _ => member(inputs, name).is_some_and(|i| {
                        let slot = member(Some(i), "type")
                            .is_some_and(|t| Type::declared(t) == Some(Type::Slot));
                        slot == (kind == "slot")
                    }),
                },
                _ => false,
            };
            if !named {
                return Err(InputsHashError::UndeclaredKey(k.clone()));
            }
        }
        attributes.insert(k.clone(), v.clone());
    }
    let preimage = Value::Object(BTreeMap::from([
        ("v".to_string(), Value::String("ifcx-param-inputs/1".into())),
        ("attributes".to_string(), Value::Object(attributes)),
    ]));
    value_digest(&preimage).map_err(|_| InputsHashError::NotFinite)
}

/// The bakeProfileDigest of a derived record: the digest of
/// `{"v": "ifcx-param-profile/1", "bakeProfile": profile}`, `profile` being the effective profile as the
/// `sourceHash` preimage has it (`spec/hashes-records.md`, Bake profile digest). A reader gets it from
/// [`Definition::bake_profile_digest`](crate::definition::Definition::bake_profile_digest).
pub fn bake_profile_digest(profile: &Value) -> Result<String, JcsError> {
    value_digest(&bake_profile_preimage(profile))
}

/// The preimage of [`bake_profile_digest`].
pub fn bake_profile_preimage(profile: &Value) -> Value {
    Value::Object(BTreeMap::from([
        (
            "v".to_string(),
            Value::String("ifcx-param-profile/1".into()),
        ),
        ("bakeProfile".to_string(), profile.clone()),
    ]))
}

/// The portsDigest of a derived record: the digest of `{"v": "ifcx-param-ports/1", "ports": ports}`,
/// `ports` being the record's ports as stored, `{}` when every port is absent. No other digest covers
/// it (Annex C item 146).
pub fn ports_digest(ports: &Value) -> Result<String, JcsError> {
    value_digest(&ports_preimage(ports))
}

/// The preimage of [`ports_digest`].
pub fn ports_preimage(ports: &Value) -> Value {
    Value::Object(BTreeMap::from([
        ("v".to_string(), Value::String("ifcx-param-ports/1".into())),
        ("ports".to_string(), ports.clone()),
    ]))
}

/// The baked node path of an outputDigest: UUIDv5(identity namespace, `baked/` + the digest).
pub fn baked_node_path(output_digest: &str) -> String {
    identity_uuid(&format!("baked/{output_digest}"))
}

/// UUIDv5 (RFC 9562) of `name`'s UTF-8 bytes in the identity namespace of
/// `spec/transforms-identity.md`, itself UUIDv5(URL namespace, `urn:ifcx-param:identity:1`),
/// lowercase and hyphenated.
pub fn identity_uuid(name: &str) -> String {
    uuid_v5(&IDENTITY_NAMESPACE, name)
}

/// 6694cf7f-4e93-5e1a-b699-8a6a365d411b.
const IDENTITY_NAMESPACE: [u8; 16] = [
    0x66, 0x94, 0xcf, 0x7f, 0x4e, 0x93, 0x5e, 0x1a, 0xb6, 0x99, 0x8a, 0x6a, 0x36, 0x5d, 0x41, 0x1b,
];

fn uuid_v5(namespace: &[u8; 16], name: &str) -> String {
    let mut message = namespace.to_vec();
    message.extend_from_slice(name.as_bytes());
    let mut u = [0u8; 16];
    u.copy_from_slice(&sha::sha1(&message)[..16]);
    u[6] = (u[6] & 0x0f) | 0x50;
    u[8] = (u[8] & 0x3f) | 0x80;
    let h = hex("", &u);
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

pub(crate) fn hex(prefix: &str, bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(prefix.to_string(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn values_mut(v: Option<&mut Value>) -> impl Iterator<Item = &mut Value> {
    let map = match v {
        Some(Value::Object(m)) => Some(m.values_mut()),
        _ => None,
    };
    map.into_iter().flatten()
}

fn remove(v: &mut Value, keys: &[&str]) {
    if let Value::Object(m) = v {
        for k in keys {
            m.remove(*k);
        }
    }
}

/// Members whose value maps ids, or property, attribute and column names, to entries. A key of
/// such a map is an entry, never a member, so an entry named `label` stays (Annex C item 45).
/// `rows` is keyed too, and each of its rows again by column id ([`Keys::Rows`]).
const KEYED: [&str; 17] = [
    "inputs",
    "enums",
    "tables",
    "context",
    "derived",
    "checks",
    "datums",
    "cases",
    "values",
    "anchors",
    "ports",
    "envelopes",
    "outputs",
    "voids",
    "properties",
    "provides",
    "columns",
];

/// How [`drop_text`] reads an object: as one with members, as a keyed map, or as `rows`, a map
/// whose entries are themselves keyed by column id.
#[derive(Clone, Copy)]
enum Keys {
    Members,
    Map,
    Rows,
}

/// Removes every `label` and `description` member at any depth and leaves the entries of keyed
/// maps. The depth is that of a parsed document, which `jcs::parse_document` caps.
fn drop_text(v: &mut Value, keys: Keys) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| drop_text(x, Keys::Members)),
        Value::Object(m) => {
            if let Keys::Members = keys {
                m.remove("label");
                m.remove("description");
            }
            for (k, x) in m.iter_mut() {
                let child = match keys {
                    Keys::Rows => Keys::Map,
                    Keys::Map => Keys::Members,
                    Keys::Members if k == "rows" => Keys::Rows,
                    Keys::Members if KEYED.contains(&k.as_str()) => Keys::Map,
                    Keys::Members => Keys::Members,
                };
                drop_text(x, child);
            }
        }
        _ => {}
    }
}

/// A pin `<id>@<version>` reduced to its id.
fn unpin(pin: Option<&mut Value>) {
    if let Some(Value::String(p)) = pin {
        if let Some(at) = p.find('@') {
            p.truncate(at);
        }
    }
}

/// A property written as an object loses its `displayUnit` and `ifcProperty`, and becomes its bare
/// expression when it has no `when`.
fn bare_properties(props: &mut BTreeMap<String, Value>) {
    for p in props.values_mut() {
        if let Value::Object(m) = p {
            if m.contains_key("expr") {
                m.remove("displayUnit");
                m.remove("ifcProperty");
            }
            if m.contains_key("when") {
                continue;
            }
            if let Some(expr) = m.remove("expr") {
                *p = expr;
            }
        }
    }
}

/// Removes every column whose role is not `input` or `lookup`, with its cells; a row keeps its id.
/// The pin of a slot value in a cell that is left reduces to its id. Its `values` hold scalar
/// literals only (the wire schema's `slotLiteral`), so no other pin is in a cell.
fn strip_columns(table: &mut Value) {
    let Value::Object(t) = table else {
        return;
    };
    let mut gone = Vec::new();
    if let Some(Value::Object(columns)) = t.get_mut("columns") {
        columns.retain(|id, c| {
            let role = match c {
                Value::Object(c) => c.get("role"),
                _ => None,
            };
            let keep = matches!(role, Some(Value::String(r)) if r == "input" || r == "lookup");
            if !keep {
                gone.push(id.clone());
            }
            keep
        });
    }
    for row in values_mut(t.get_mut("rows")) {
        remove(row, &gone.iter().map(String::as_str).collect::<Vec<_>>());
        for cell in values_mut(Some(row)) {
            // No other cell of these roles has a `definition`.
            if let Value::Object(cell) = cell {
                if cell.contains_key("definition") {
                    cell.remove("digest");
                    unpin(cell.get_mut("definition"));
                }
            }
        }
    }
}

/// Reduces a `use` op's `ref` to `{definition: <id>}` and bares an op's `properties`, at any
/// depth under the representations. Only an op has a string `op` with `ref` or `properties`; an
/// AST node has `op` and `args` alone. The depth is that of a parsed document, which
/// `jcs::parse_document` caps.
fn project_ops(v: &mut Value) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(project_ops),
        Value::Object(m) => {
            if matches!(m.get("op"), Some(Value::String(op)) if op == "use") {
                if let Some(Value::Object(r)) = m.get_mut("ref") {
                    r.remove("digest");
                    unpin(r.get_mut("definition"));
                }
            }
            if matches!(m.get("op"), Some(Value::String(_))) {
                if let Some(Value::Object(props)) = m.get_mut("properties") {
                    bare_properties(props);
                }
            }
            m.values_mut().for_each(project_ops);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jcs::canonical_bytes;

    #[test]
    fn definition_keys() {
        assert_eq!(
            definition_key("example.org/sanitary/wall-basin"),
            "org.example::sanitary.wall-basin"
        );
        assert_eq!(definition_key("a.b.c/x"), "c.b.a::x");
        // Empty segments stay, as the reference `definitionKey` keeps them.
        assert_eq!(definition_key("x.org/a//b"), "org.x::a..b");
    }

    #[test]
    fn identity_namespace_is_derived_from_its_name() {
        let url = [
            0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4,
            0x30, 0xc8,
        ];
        assert_eq!(
            uuid_v5(&url, "urn:ifcx-param:identity:1"),
            "6694cf7f-4e93-5e1a-b699-8a6a365d411b"
        );
        assert_eq!(
            hex("", &IDENTITY_NAMESPACE),
            "6694cf7f4e935e1ab6998a6a365d411b"
        );
    }

    /// A digest hashes the canonical text in the pieces the writer gives, none longer than a
    /// number. One that built the whole text first would hash it as one piece.
    #[test]
    fn a_digest_never_holds_the_canonical_text() {
        let point = || Value::Array([0.1, -1234.567891, 1e300].map(Value::Number).to_vec());
        let points = Value::Array((0..10_000).map(|_| point()).collect());
        let own = BTreeMap::from([("usd::usdgeom::mesh".to_string(), points)]);
        let inherits = BTreeMap::new();
        let text = canonical_bytes(&output_preimage(&own, &inherits)).expect("finite");
        let want = digest(&text);
        sha::LARGEST_PIECE.set(0);
        assert_eq!(output_digest(&own, &inherits), Ok(want));
        let largest = sha::LARGEST_PIECE.get();
        assert!((1..=64).contains(&largest), "{largest} of {}", text.len());
    }
}
