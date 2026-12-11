// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Supplied meshes (spec sketch, Supplied meshes): the pin list of mesh digests and the bytes the
//! file bundle holds for each. A caller gives them to a load through [`super::Resolve::meshes`];
//! the definition keeps them, so load checks each literal digest against the pin list
//! (`notPinned`) and step 6 resolves the mesh a `mesh` op places (`meshUnresolved`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::hash::digest;
use crate::jcs::{canonical_string, parse_document, JcsError, Value};
use crate::kernel::Mesh;

/// `limitEmbedded`: the bytes of one embedded supplied mesh. A point takes at least 8 bytes
/// (`[0,0,0],`), so these bytes hold fewer points than `limitMesh` allows (1,000,000), and every
/// index within them fits a u32.
const MAX_BYTES: usize = 4 << 20;

/// The supplied meshes a load may place: the pin list of mesh digests, and the bytes found for
/// each digest. Cloning is cheap: clones share the meshes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meshes(Arc<Found>);

#[derive(Debug, Clone, Default, PartialEq)]
struct Found {
    pins: BTreeSet<String>,
    /// Each digest's bytes, resolved: the mesh, or None for bytes that are unresolved.
    bytes: BTreeMap<String, Option<Arc<Mesh>>>,
}

impl Meshes {
    /// No pins and no bytes: every mesh digest is off the pin list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Puts `digest` on the pin list.
    pub fn pin(&mut self, digest: impl Into<String>) {
        Arc::make_mut(&mut self.0).pins.insert(digest.into());
    }

    /// Records `bytes` as the bundle's mesh under `digest`, replacing any earlier bytes. A mesh
    /// resolves when the bytes are its RFC 8785 form, their SHA-256 digest is `digest`, the
    /// object has only `points` and `faceVertexIndices`, every point is three finite numbers and
    /// every index an integer within the points, three per triangle, at least one triangle; any
    /// other bytes are kept as unresolved, which an instance that places them
    /// reports as `meshUnresolved`.
    ///
    /// Fails with the code of an intake limit the bytes exceed, `limitEmbedded` or
    /// `limitJsonDepth` (`spec/limits.md`), and records nothing: a validation error of the file
    /// that carries them. `limitMesh` cannot trip within `limitEmbedded`, and the per-file sums
    /// are the carrier reader's.
    pub fn insert(&mut self, digest: impl Into<String>, bytes: &str) -> Result<(), &'static str> {
        let digest = digest.into();
        if bytes.len() > MAX_BYTES {
            return Err("limitEmbedded");
        }
        let mesh = match parse_document(bytes) {
            Err(JcsError::TooDeep { .. }) => return Err("limitJsonDepth"),
            Err(_) => None,
            Ok(v) => resolve(&v, bytes, &digest).map(Arc::new),
        };
        Arc::make_mut(&mut self.0).bytes.insert(digest, mesh);
        Ok(())
    }

    /// Whether `digest` is on the pin list.
    pub(crate) fn pinned(&self, digest: &str) -> bool {
        self.0.pins.contains(digest)
    }

    /// The mesh under `digest` when it is on the pin list and its bytes resolve.
    pub(crate) fn placed(&self, digest: &str) -> Option<&Arc<Mesh>> {
        match self.pinned(digest) {
            true => self.0.bytes.get(digest)?.as_ref(),
            false => None,
        }
    }
}

/// Whether `s` is a mesh digest: `sha256-` and 64 lowercase hex digits.
pub(crate) fn is_digest(s: &str) -> bool {
    s.strip_prefix("sha256-").is_some_and(|hex| {
        hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// The supplied mesh `v`, parsed from `bytes`, when it resolves under `want`: the object
/// `{"faceVertexIndices": [...], "points": [[x, y, z], ...]}` and nothing else, in canonical
/// bytes of that digest, each index an integer within the points, three per triangle, and at
/// least one triangle, since a `mesh` op has no empty result (ruled 2026-12-11). The parser
/// rejects a number that is not finite.
fn resolve(v: &Value, bytes: &str, want: &str) -> Option<Mesh> {
    if digest(bytes.as_bytes()) != want || canonical_string(v).ok()? != bytes {
        return None;
    }
    let Value::Object(m) = v else { return None };
    let (Some(Value::Array(points)), Some(Value::Array(indices)), 2) =
        (m.get("points"), m.get("faceVertexIndices"), m.len())
    else {
        return None;
    };
    if indices.is_empty() {
        return None;
    }
    let points = points
        .iter()
        .map(|p| match p {
            Value::Array(p) => match p.as_slice() {
                [Value::Number(x), Value::Number(y), Value::Number(z)] => Some([*x, *y, *z]),
                _ => None,
            },
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let n = points.len() as f64;
    let index = |i: &Value| match i {
        Value::Number(i) if i.fract() == 0.0 && (0.0..n).contains(i) => Some(*i as u32),
        _ => None,
    };
    let triangles = indices
        .chunks(3)
        .map(|t| match t {
            [a, b, c] => Some([index(a)?, index(b)?, index(c)?]),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Mesh { points, triangles })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRIANGLE: &str = r#"{"faceVertexIndices":[0,1,2],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;

    fn placed(bytes: &str, digest: &str) -> Option<Mesh> {
        let mut m = Meshes::new();
        m.pin(digest);
        m.insert(digest, bytes).expect("within the intake limits");
        m.placed(digest).map(|m| (**m).clone())
    }

    #[test]
    fn a_canonical_mesh_of_its_digest_resolves() {
        let d = digest(TRIANGLE.as_bytes());
        let mesh = placed(TRIANGLE, &d).expect("resolves");
        assert_eq!(mesh.triangles, vec![[0, 1, 2]]);
        assert_eq!(mesh.points[1], [1.0, 0.0, 0.0]);
        // Off the pin list it is not placed.
        let mut m = Meshes::new();
        m.insert(d.clone(), TRIANGLE).expect("within the limits");
        assert!(m.placed(&d).is_none());
    }

    #[test]
    fn bytes_that_do_not_resolve() {
        let spaced = r#"{"faceVertexIndices": [0,1,2],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;
        let out = r#"{"faceVertexIndices":[0,1,3],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;
        let half = r#"{"faceVertexIndices":[0,1,1.5],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;
        let pair = r#"{"faceVertexIndices":[0,1],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;
        let infinite = r#"{"faceVertexIndices":[0,1,2],"points":[[1e999,0,0],[1,0,0],[0,1,0]]}"#;
        let extra =
            r#"{"faceVertexIndices":[0,1,2],"normals":[],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;
        let empty = r#"{"faceVertexIndices":[],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;
        for bytes in [spaced, out, half, pair, infinite, extra, empty] {
            assert_eq!(placed(bytes, &digest(bytes.as_bytes())), None, "{bytes}");
        }
        let other = digest(b"another mesh");
        assert_eq!(placed(TRIANGLE, &other), None, "a digest mismatch");
    }

    #[test]
    fn intake_limits() {
        let mut m = Meshes::new();
        let deep = format!("{}{}", "[".repeat(601), "]".repeat(601));
        assert_eq!(m.insert("d", &deep), Err("limitJsonDepth"));
        assert_eq!(
            m.insert("d", &" ".repeat(MAX_BYTES + 1)),
            Err("limitEmbedded")
        );
        assert_eq!(m, Meshes::new());
    }

    #[test]
    fn mesh_digests() {
        assert!(is_digest(&digest(b"")));
        assert!(!is_digest(&digest(b"").to_uppercase()));
        assert!(!is_digest("sha256-00"));
    }
}
