// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Convex solids by their faces, and what is left of one outside others.

use ifcx_param::math::atan2;

pub type Point = [f64; 3];

pub fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn length(a: Point) -> f64 {
    dot(a, a).sqrt()
}

/// `a + b * t`.
pub fn along(a: Point, b: Point, t: f64) -> Point {
    [0, 1, 2].map(|i| a[i] + b[i] * t)
}

/// Two points nearer than this are one, and a point this near to a plane is on it, in metres. Far above the rounding
/// of f64 here and far below a micrometre.
const SAME: f64 = 1e-10;

/// A plane by its unit normal and its place along that: a point is behind it when `dot(n, p) < d`.
#[derive(Debug, Clone, Copy)]
pub struct Plane {
    pub n: Point,
    pub d: f64,
}

impl Plane {
    pub fn height(&self, p: Point) -> f64 {
        dot(self.n, p) - self.d
    }

    fn turned(&self) -> Self {
        Self {
            n: self.n.map(|v| -v),
            d: -self.d,
        }
    }
}

/// A convex solid. Each face is a ring that runs counter-clockwise seen from outside.
#[derive(Debug, Clone, Default)]
pub struct Solid {
    pub faces: Vec<Vec<Point>>,
}

/// Twice the area of a plane ring as a vector along its normal.
fn twice_area(ring: &[Point]) -> Point {
    let mut sum = [0.0; 3];
    for k in 1..ring.len().saturating_sub(1) {
        sum = along(
            sum,
            cross(sub(ring[k], ring[0]), sub(ring[k + 1], ring[0])),
            1.0,
        );
    }
    sum
}

impl Solid {
    /// The solid between the rings `low` and `high`, whose corners belong to each other, in either direction.
    pub fn between(low: &[Point], high: &[Point]) -> Self {
        let n = low.len();
        let mut faces: Vec<Vec<Point>> = (0..n)
            .map(|i| vec![low[i], low[(i + 1) % n], high[(i + 1) % n], high[i]])
            .collect();
        faces.push(low.iter().rev().copied().collect());
        faces.push(high.to_vec());
        Self { faces }.outward()
    }

    /// The box from `low` to `high`.
    pub fn block(low: Point, high: Point) -> Self {
        let ring = |z: f64| {
            vec![
                [low[0], low[1], z],
                [high[0], low[1], z],
                [high[0], high[1], z],
                [low[0], high[1], z],
            ]
        };
        Self::between(&ring(low[2]), &ring(high[2]))
    }

    fn outward(mut self) -> Self {
        if self.volume() < 0.0 {
            self.faces.iter_mut().for_each(|face| face.reverse());
        }
        self
    }

    /// The solid with `at` applied to every corner; `at` may reflect.
    pub fn map(&self, at: impl Fn(Point) -> Point) -> Self {
        let ring = |face: &Vec<Point>| face.iter().map(|p| at(*p)).collect();
        Self {
            faces: self.faces.iter().map(ring).collect(),
        }
        .outward()
    }

    pub fn corners(&self) -> impl Iterator<Item = Point> + '_ {
        self.faces.iter().flatten().copied()
    }

    pub fn volume(&self) -> f64 {
        let Some(&from) = self.faces.first().and_then(|face| face.first()) else {
            return 0.0;
        };
        let cone = |face: &Vec<Point>| dot(twice_area(face), sub(face[0], from)) / 6.0;
        self.faces.iter().map(cone).sum()
    }

    pub fn area(&self) -> f64 {
        let of = |face: &Vec<Point>| length(twice_area(face)) / 2.0;
        self.faces.iter().map(of).sum()
    }

    pub fn planes(&self) -> Vec<Plane> {
        let plane = |face: &Vec<Point>| {
            let normal = twice_area(face);
            let size = length(normal);
            let n = normal.map(|v| v / size);
            let d = face.iter().map(|p| dot(n, *p)).sum::<f64>() / face.len() as f64;
            Plane { n, d }
        };
        self.faces.iter().map(plane).collect()
    }

    /// What of the solid is behind `plane`, `None` when that is nothing.
    fn behind(&self, plane: &Plane) -> Option<Self> {
        let height = |p: Point| {
            let h = plane.height(p);
            if h.abs() <= SAME {
                0.0
            } else {
                h
            }
        };
        if self.corners().all(|p| height(p) <= 0.0) {
            return Some(self.clone());
        }
        if self.corners().all(|p| height(p) >= 0.0) {
            return None;
        }
        let mut faces = Vec::new();
        let mut rim: Vec<Point> = Vec::new();
        for face in &self.faces {
            let mut ring = Vec::new();
            for (i, &p) in face.iter().enumerate() {
                let q = face[(i + 1) % face.len()];
                let (a, b) = (height(p), height(q));
                if a <= 0.0 {
                    ring.push(p);
                }
                if a == 0.0 {
                    rim.push(p);
                }
                if a * b < 0.0 {
                    let cut = along(p, sub(q, p), a / (a - b));
                    ring.push(cut);
                    rim.push(cut);
                }
            }
            if ring.len() > 2 && length(twice_area(&ring)) > SAME * SAME {
                faces.push(ring);
            }
        }
        let mut lid: Vec<Point> = Vec::new();
        for p in rim {
            if lid.iter().all(|q| length(sub(p, *q)) > SAME) {
                lid.push(p);
            }
        }
        if lid.len() > 2 {
            // The rim of a convex solid, in order around its middle.
            let count = lid.len() as f64;
            let middle = lid
                .iter()
                .fold([0.0; 3], |sum, p| along(sum, *p, 1.0 / count));
            let far = |p: &Point| length(sub(*p, middle));
            let first = lid.iter().max_by(|a, b| far(a).total_cmp(&far(b)))?;
            let u = sub(*first, middle);
            let v = cross(plane.n, u);
            let angle = |p: &Point| {
                let p = sub(*p, middle);
                atan2(dot(p, v), dot(p, u))
            };
            lid.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
            faces.push(lid);
        }
        Some(Self { faces })
    }

    /// Convex solids that share no more than faces and are together what of this one is outside all of `others`.
    pub fn without(&self, others: &[&Self]) -> Vec<Self> {
        let mut left = vec![self.clone()];
        for other in others {
            let planes = other.planes();
            let mut next = Vec::new();
            for solid in left {
                let mut inside = Some(solid);
                for plane in &planes {
                    let Some(rest) = inside else { break };
                    next.extend(rest.behind(&plane.turned()));
                    inside = rest.behind(plane);
                }
            }
            left = next;
        }
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The check is checked: boxes whose answers are known.
    #[test]
    fn boxes_have_the_volumes_worked_by_hand() {
        let wall = Solid::block([0.0; 3], [5.0, 0.3, 3.0]);
        assert!((wall.volume() - 4.5).abs() < 1e-12 && (wall.area() - 34.8).abs() < 1e-12);
        let rest = |others: &[&Solid]| wall.without(others).iter().map(Solid::volume).sum::<f64>();
        let a = Solid::block([1.0, -0.1, 1.0], [2.0, 0.4, 2.0]);
        let overlapping = Solid::block([1.5, -0.1, 1.5], [2.5, 0.4, 2.5]);
        let touching = Solid::block([2.0, -0.1, 1.0], [3.0, 0.4, 2.0]);
        let inner = Solid::block([1.2, -0.2, 1.2], [1.4, 0.1, 1.4]);
        assert!((rest(&[]) - 4.5).abs() < 1e-12);
        assert!((rest(&[&a]) - 4.2).abs() < 1e-12);
        assert!((rest(&[&a, &overlapping]) - (3.9 + 0.075)).abs() < 1e-12);
        assert!((rest(&[&a, &touching]) - 3.9).abs() < 1e-12);
        assert!((rest(&[&a, &inner]) - 4.2).abs() < 1e-12);
        let all = Solid::block([-1.0; 3], [6.0; 3]);
        assert!(wall.without(&[&all]).is_empty());
    }

    /// A tetrahedron off one corner, and a mirrored solid.
    #[test]
    fn a_sloping_cut_has_the_volume_of_a_cone() {
        let cube = Solid::block([0.0; 3], [1.0; 3]);
        let n = [1.0 / 3f64.sqrt(); 3];
        let corner = cube
            .behind(&Plane {
                n,
                d: 0.5 / 3f64.sqrt(),
            })
            .expect("a corner");
        assert!((corner.volume() - 0.125 / 6.0).abs() < 1e-12);
        let mirrored = corner.map(|[x, y, z]| [-x, y, z]);
        assert!((mirrored.volume() - 0.125 / 6.0).abs() < 1e-12);
        assert!(mirrored
            .planes()
            .iter()
            .all(|p| p.height([-0.1, 0.1, 0.1]) < 0.0));
    }
}
