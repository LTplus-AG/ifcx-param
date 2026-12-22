// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Supplied meshes (spec sketch, Supplied meshes): the pin list of mesh digests and the bytes the
//! file bundle holds for each. A caller gives them to a load through [`super::Resolve::meshes`];
//! the definition keeps them, so load checks each literal digest against the pin list
//! (`notPinned`) and step 6 resolves the mesh a `mesh` op places (`meshUnresolved`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::bake::triple;
use crate::hash::digest;
use crate::jcs::{canonical_string, parse_document, JcsError, Value};
use crate::kernel::Mesh;

/// `limitEmbedded`: the bytes of one embedded supplied mesh. A point of three numbers takes at
/// least 8 bytes (`[0,0,0],`), so a mesh that resolves has fewer points than `limitMesh` allows
/// (1,000,000), and every index within them fits a u32.
const MAX_BYTES: usize = 4 << 20;

/// The supplied meshes a load may place: the pin list of mesh digests, and the bytes found for
/// each digest. Cloning is cheap: clones share the meshes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Meshes(Arc<Found>);

#[derive(Debug, Clone, Default, PartialEq)]
struct Found {
    pins: BTreeSet<String>,
    /// The mesh under each digest whose bytes resolve.
    bytes: BTreeMap<String, Arc<Mesh>>,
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
    /// other bytes, like no bytes, leave the digest unresolved, which an instance that places it
    /// reports as `meshUnresolved`.
    ///
    /// Fails with the code of an intake limit the bytes exceed, `limitEmbedded` or
    /// `limitJsonDepth` (`spec/limits.md`), leaving the digest unresolved: a validation error of
    /// the file that carries them. The rest of the intake rules is the carrier reader's, which
    /// applies them at intake (`spec/limits.md`, Counting at intake). Two of them differ
    /// from what this function reports, and the digest is unresolved either way:
    ///
    /// * the depth here is the parser's, so bytes that are not JSON can be `Ok` although their
    ///   brackets nest too deep;
    /// * `limitMesh` is not checked. A mesh that resolves cannot pass it within `limitEmbedded`,
    ///   but a `points` list of elements that are no points can.
    ///
    /// The sums per file are not checked either.
    pub fn insert(&mut self, digest: impl Into<String>, bytes: &str) -> Result<(), &'static str> {
        let digest = digest.into();
        // The size is checked before the bytes are parsed.
        let mesh = if bytes.len() > MAX_BYTES {
            Err("limitEmbedded")
        } else {
            match parse_document(bytes) {
                Err(JcsError::TooDeep { .. }) => Err("limitJsonDepth"),
                Err(_) => Ok(None),
                Ok(v) => Ok(resolve(&v, bytes, &digest)),
            }
        };
        match mesh {
            Ok(Some(mesh)) => {
                Arc::make_mut(&mut self.0)
                    .bytes
                    .insert(digest, Arc::new(mesh));
                Ok(())
            }
            other => {
                // Earlier bytes are replaced, so the digest is left unresolved.
                if self.0.bytes.contains_key(&digest) {
                    Arc::make_mut(&mut self.0).bytes.remove(&digest);
                }
                other.map(|_| ())
            }
        }
    }

    /// Whether `digest` is on the pin list.
    pub(crate) fn pinned(&self, digest: &str) -> bool {
        self.0.pins.contains(digest)
    }

    /// The mesh under `digest` when it is on the pin list and its bytes resolve.
    pub(crate) fn placed(&self, digest: &str) -> Option<&Arc<Mesh>> {
        self.0.bytes.get(digest).filter(|_| self.pinned(digest))
    }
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
        .map(|p| triple(Some(p)))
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
        let twice =
            r#"{"faceVertexIndices":[0,1,2],"points":[],"points":[[0,0,0],[1,0,0],[0,1,0]]}"#;
        for bytes in [spaced, out, half, pair, infinite, extra, empty, twice] {
            assert_eq!(placed(bytes, &digest(bytes.as_bytes())), None, "{bytes}");
        }
        let other = digest(b"another mesh");
        assert_eq!(placed(TRIANGLE, &other), None, "a digest mismatch");
    }

    #[test]
    fn intake_limits() {
        let mut m = Meshes::new();
        let nested = |n| format!("{}{}", "[".repeat(n), "]".repeat(n));
        // At the limit it is read, and unresolved since it is no mesh.
        assert_eq!(m.insert("d", &nested(600)), Ok(()));
        let deep = nested(601);
        assert_eq!(m.insert("d", &deep), Err("limitJsonDepth"));
        assert_eq!(
            m.insert("d", &" ".repeat(MAX_BYTES + 1)),
            Err("limitEmbedded")
        );
        assert_eq!(m, Meshes::new());
        // Bytes that are not JSON are unresolved, however many brackets they open: the vector
        // file rule that counts them is the conformance runner's.
        let broken = format!("x{}", "[".repeat(601));
        assert_eq!(m.insert("d", &broken), Ok(()));
        assert_eq!(m, Meshes::new());
        // Bytes over a limit replace earlier bytes too, leaving the digest unresolved.
        let d = digest(TRIANGLE.as_bytes());
        m.pin(d.clone());
        m.insert(d.clone(), TRIANGLE).expect("within the limits");
        assert_eq!(m.insert(d.clone(), &deep), Err("limitJsonDepth"));
        assert!(m.placed(&d).is_none());
    }
}
