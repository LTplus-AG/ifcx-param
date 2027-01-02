// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compares what a cut left with what the definition of the cut says: in a solid of the host and in no opening.

pub mod solid;

use std::collections::BTreeMap;
use std::f64::consts::PI;

use ifcx_param::kernel::{Kernel, KernelFailure, Mesh};
use ifcx_param::math::atan2;
use released::kernel as of_release;
use solid::{along, cross, dot, length, sub, Bodies, Point, Solid};

/// How far a point of the result may be from where the planes put it, in metres: the kernel moves a corner by 8 cells of
/// 2^-20 m and the face it goes to by as much, and a stored point is rounded to 10^-6 m, in an operand and in the result.
pub const MOVED: f64 = 2.0 * 8.0 / 1_048_576.0 + 2.0 * 0.87e-6;
/// How far off every plane a point is looked at: more than a face can have moved.
const CLEAR: f64 = 2.0 * MOVED;
/// How far off a face the points beside it are.
const BESIDE: f64 = 2.0 * CLEAR;
/// Two faces that cross do so at more than 1 in 10 (`spec/cuts.md`, Overshoot), so a corner moves ten times as far as they.
const CORNER: f64 = 10.0 * MOVED;
/// Up to what height a triangle has no normal to speak of: one corner can have moved by an eighth of it. Where it lies is checked all the same.
const THIN: f64 = 8.0 * MOVED;

/// The sine and the cosine of `angle`, the same on every machine.
pub fn turn(angle: f64) -> (f64, f64) {
    (ifcx_param::math::sin(angle), ifcx_param::math::cos(angle))
}

/// The kernel of ifc-lite. It implements the trait of a release, so the meshes are handed over.
#[derive(Default)]
pub struct IfcLite(ifc_lite_ifcx_kernel::IfcLiteKernel);

fn there(mesh: &Mesh) -> of_release::Mesh {
    of_release::Mesh {
        points: mesh.points.clone(),
        triangles: mesh.triangles.clone(),
    }
}

fn back(
    result: Result<of_release::Mesh, of_release::KernelFailure>,
) -> Result<Mesh, KernelFailure> {
    match result {
        Ok(mesh) => Ok(Mesh {
            points: mesh.points,
            triangles: mesh.triangles,
        }),
        Err(of_release::KernelFailure::Pending) => Err(KernelFailure::Pending),
        Err(of_release::KernelFailure::Rejected(why)) => Err(KernelFailure::Rejected(why)),
        Err(other) => Err(KernelFailure::Rejected(format!("{other:?}"))),
    }
}

impl Kernel for IfcLite {
    fn difference(&mut self, first: &Mesh, others: &[Mesh]) -> Result<Mesh, KernelFailure> {
        let others: Vec<_> = others.iter().map(there).collect();
        back(of_release::Kernel::difference(
            &mut self.0,
            &there(first),
            &others,
        ))
    }

    fn union(&mut self, operands: &[Mesh]) -> Result<Mesh, KernelFailure> {
        let operands: Vec<_> = operands.iter().map(there).collect();
        back(of_release::Kernel::union(&mut self.0, &operands))
    }
}

/// Numbers that only the seed decides (SplitMix64).
pub struct Random(u64);

impl Random {
    pub fn new(seed: u64, scene: u64) -> Self {
        let mut first = Self(seed);
        let mut own = Self(first.next().wrapping_add(scene));
        Self(own.next())
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From `low` up to `high`.
    pub fn within(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// One of 0 to `count - 1`.
    pub fn below(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }

    /// True once in `n` times.
    pub fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    pub fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

/// A coordinate as a file stores it.
fn stored(v: f64) -> f64 {
    (v * 1e6).round() / 1e6 + 0.0
}

/// Solids side by side as one stored mesh.
pub fn mesh(solids: &[Solid]) -> Mesh {
    let mut out = Mesh::default();
    for solid in solids {
        let mut own: Vec<Point> = Vec::new();
        let first = out.points.len();
        for face in &solid.faces {
            let mut at = Vec::new();
            for &p in face {
                let known = own.iter().position(|q| length(sub(*q, p)) < 1e-9);
                at.push(known.unwrap_or_else(|| {
                    own.push(p);
                    own.len() - 1
                }));
            }
            for k in 1..at.len() - 1 {
                out.triangles
                    .push([at[0], at[k], at[k + 1]].map(|i| (first + i) as u32));
            }
        }
        out.points.extend(own.iter().map(|p| p.map(stored)));
    }
    out
}

/// What a check looked at.
#[derive(Debug, Default, Clone, Copy)]
pub struct Seen {
    pub points: usize,
    /// The greatest difference in volume, as a part of what is allowed.
    pub volume: f64,
    /// The greatest distance from a point of the result to the right surface, in metres.
    pub off: f64,
}

/// Whether `p` is in one of `host` and in none of `voids`; `None` this close to a plane of one of them.
fn expected(host: &[Vec<solid::Plane>], voids: &[Vec<solid::Plane>], p: Point) -> Option<bool> {
    let all = || host.iter().chain(voids).flatten();
    if all().any(|plane| plane.height(p).abs() < CLEAR) {
        return None;
    }
    let inside = |solid: &Vec<solid::Plane>| solid.iter().all(|plane| plane.height(p) < 0.0);
    Some(host.iter().any(inside) && !voids.iter().any(inside))
}

/// The right surface: that of each solid of a host outside all voids. Solids of a host that touch keep the face between them.
struct Surface {
    /// The planes of the solids of the host and then of the voids.
    planes: Vec<Vec<solid::Plane>>,
    /// What is left of each solid of the host.
    left: Vec<Bodies>,
    voids: Bodies,
}

impl Surface {
    fn new(host: &[Solid], voids: &[Solid]) -> Self {
        let others: Vec<&Solid> = voids.iter().collect();
        // What is thinner than the rounding of f64 is none.
        let some = |solid: &Solid| 3.0 * solid.volume() > solid.area() * 1e-9;
        let left = host.iter().map(|solid| solid.without(&others).into_iter());
        Self {
            planes: host.iter().chain(voids).map(Solid::planes).collect(),
            left: left.map(|all| Bodies::new(all.filter(some))).collect(),
            voids: Bodies::new(voids.iter().cloned()),
        }
    }

    /// How far `p` is from the surface: from what is left and from what is not, one of which is 0.
    fn distance(&self, p: Point) -> f64 {
        let void = self.voids.distance(p);
        let of = |(left, planes): (&Bodies, &Vec<solid::Plane>)| {
            let depth = planes.iter().map(|plane| -plane.height(p));
            left.distance(p).max(depth.fold(void, f64::min))
        };
        let each = self.left.iter().zip(&self.planes);
        each.map(of).fold(f64::INFINITY, f64::min)
    }

    /// Checks that `t` lies on the surface all over, whatever its normal: at its corners, and in the middle of each part that
    /// the planes of a solid cut off it. Gives the greatest distance. The line of two faces that cross at a small angle can move farther
    /// than is allowed here. That then fails, and is looked at, and no result gets more room because of it.
    fn holds(&self, t: &[Point; 3]) -> Result<f64, String> {
        let middle = |ring: &Vec<Point>| {
            let count = ring.len() as f64;
            ring.iter()
                .fold([0.0; 3], |sum, p| along(sum, *p, 1.0 / count))
        };
        let parts = solid::apart(t, &self.planes, CLEAR);
        let mut most = 0.0;
        for p in t.iter().copied().chain(parts.iter().map(middle)) {
            let off = self.distance(p);
            if off > CLEAR {
                return Err(format!(
                    "a triangle at {p:?} is {off:.1e} m from the right surface"
                ));
            }
            most = f64::max(most, off);
        }
        Ok(most)
    }
}

/// How often the surface goes around `p`.
fn winding(triangles: &[[Point; 3]], p: Point) -> f64 {
    let angle = |t: &[Point; 3]| {
        let [a, b, c] = t.map(|q| sub(q, p));
        let [la, lb, lc] = [a, b, c].map(length);
        let over = dot(a, cross(b, c));
        let under = la * lb * lc + dot(a, b) * lc + dot(b, c) * la + dot(c, a) * lb;
        2.0 * atan2(over, under)
    };
    triangles.iter().map(angle).sum::<f64>() / (4.0 * PI)
}

/// Whether `u` faces the way of `normal` and holds `p` well inside its edges. The right surface passes no place twice that way.
fn lies_over(p: Point, normal: Point, u: &[Point; 3]) -> bool {
    let n = cross(sub(u[1], u[0]), sub(u[2], u[0]));
    let size = length(n);
    size > 0.0
        && dot(n, normal) > 0.99 * size * length(normal)
        && dot(n, sub(p, u[0])).abs() < MOVED * size
        && (0..3).all(|k| {
            let edge = sub(u[(k + 1) % 3], u[k]);
            dot(cross(n, edge), sub(p, u[k])) > BESIDE * size * length(edge)
        })
}

/// Compares `left`, what a cut made of the solids `host`, which share no more than faces, with what is in none of `voids`.
pub fn compare(
    left: &Mesh,
    host: &[Solid],
    voids: &[Solid],
    random: &mut Random,
) -> Result<Seen, String> {
    let corner = |i: &u32| {
        left.points
            .get(*i as usize)
            .copied()
            .ok_or("an index past the points")
    };
    let mut triangles: Vec<[Point; 3]> = Vec::new();
    for [a, b, c] in &left.triangles {
        triangles.push([corner(a)?, corner(b)?, corner(c)?]);
    }

    let mut edges: BTreeMap<[[u64; 3]; 2], i64> = BTreeMap::new();
    for t in &triangles {
        let at = t.map(|p| p.map(|v| (v + 0.0).to_bits()));
        for k in 0..3 {
            let (from, to) = (at[k], at[(k + 1) % 3]);
            if from < to {
                *edges.entry([from, to]).or_default() += 1;
            } else if to < from {
                *edges.entry([to, from]).or_default() -= 1;
            }
        }
    }
    let open = edges.values().filter(|n| **n != 0).count();
    if open > 0 {
        return Err(format!("not closed: {open} edges"));
    }

    let of_host: Vec<_> = host.iter().map(Solid::planes).collect();
    let of_voids: Vec<_> = voids.iter().map(Solid::planes).collect();
    let mut seen = Seen::default();
    let look = |p: Point, seen: &mut Seen| -> Result<(), String> {
        let Some(want) = expected(&of_host, &of_voids, p) else {
            return Ok(());
        };
        seen.points += 1;
        let got = winding(&triangles, p);
        match (got - f64::from(u8::from(want))).abs() < 1e-3 {
            true => Ok(()),
            false => Err(format!(
                "{p:?} should be {}, its winding number is {got}",
                if want { "in" } else { "out" }
            )),
        }
    };
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in host.iter().flat_map(Solid::corners) {
        low = [0, 1, 2].map(|i| low[i].min(p[i]));
        high = [0, 1, 2].map(|i| high[i].max(p[i]));
    }
    for _ in 0..60 {
        let p = [0, 1, 2].map(|i| random.within(low[i] - 0.05, high[i] + 0.05));
        look(p, &mut seen)?;
    }
    // Close to the faces, where a skin or a wedge would stay.
    for solid in host.iter().chain(voids) {
        for (face, plane) in solid.faces.iter().zip(solid.planes()) {
            for _ in 0..4 {
                let k = 1 + random.below(face.len() - 2);
                let (mut u, mut v) = (random.within(0.0, 1.0), random.within(0.0, 1.0));
                if u + v > 1.0 {
                    (u, v) = (1.0 - u, 1.0 - v);
                }
                let p = along(face[0], sub(face[k], face[0]), u);
                let p = along(p, sub(face[k + 1], face[0]), v);
                for off in [BESIDE, -BESIDE, 1e-3, -1e-3] {
                    look(along(p, plane.n, off), &mut seen)?;
                }
            }
        }
    }
    // Every triangle of the result is where the right surface is, with the inside behind it and the outside before it.
    let surface = Surface::new(host, voids);
    for t in &triangles {
        seen.off = seen.off.max(surface.holds(t)?);
        let normal = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let size = length(normal);
        let middle = [0, 1, 2].map(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.0);
        let edge = |i: usize| length(sub(t[(i + 1) % 3], t[i]));
        let longest = edge(0).max(edge(1)).max(edge(2));
        if size <= THIN * longest {
            // Its normal says nothing: each corner can have moved by a good part of its height.
            continue;
        }
        if triangles
            .iter()
            .any(|u| !std::ptr::eq(t, u) && lies_over(middle, normal, u))
        {
            return Err(format!("two triangles at {middle:?} face the same way"));
        }
        let mut planes = of_host.iter().flatten();
        let on_host = planes.any(|plane| plane.height(middle).abs() < CLEAR);
        for (off, want) in [(BESIDE, false), (-BESIDE, true)] {
            // Between two layers of a part there is inside on both sides.
            if on_host && !want {
                continue;
            }
            let p = along(middle, normal, off / size);
            if expected(&of_host, &of_voids, p).is_some_and(|got| got != want) {
                return Err(format!(
                    "a triangle at {middle:?}, {:.1e} m high, bounds nothing",
                    size / longest
                ));
            }
        }
    }

    let others: Vec<&Solid> = voids.iter().collect();
    let pieces: Vec<Solid> = host
        .iter()
        .flat_map(|solid| solid.without(&others))
        .collect();
    // The middle of each piece of the answer is in the result: a small one may be less than the volume is allowed to differ.
    for piece in &pieces {
        let corners: Vec<Point> = piece.corners().collect();
        let middle = corners.iter().fold([0.0; 3], |sum, p| {
            along(sum, *p, 1.0 / corners.len() as f64)
        });
        let deep = piece.planes();
        let deep = deep.iter().map(|plane| -plane.height(middle));
        if deep.fold(f64::INFINITY, f64::min) < CLEAR {
            continue;
        }
        seen.points += 1;
        let got = winding(&triangles, middle);
        if (got - 1.0).abs() > 1e-3 {
            return Err(format!(
                "{middle:?}, the middle of a piece, should be in, its winding number is {got}"
            ));
        }
    }
    let volume = |t: &[Point; 3]| {
        let [a, b, c] = t.map(|p| sub(p, low));
        dot(a, cross(b, c)) / 6.0
    };
    let got: f64 = triangles.iter().map(volume).sum();
    let want: f64 = pieces.iter().map(Solid::volume).sum();
    // Every face of an operand can have moved.
    let area: f64 = host.iter().chain(voids).map(Solid::area).sum();
    seen.volume = (got - want).abs() / (area * MOVED);
    if seen.volume > 1.0 {
        return Err(format!(
            "its volume is {got}, and should be {want} to {}",
            area * MOVED
        ));
    }

    // The box: no point past that of the pieces, and all of it but what is thinner than a face can move.
    for i in 0..3 {
        for sign in [1.0, -1.0] {
            let most = |points: &mut dyn Iterator<Item = Point>| {
                points
                    .map(|p| p[i] * sign)
                    .fold(f64::NEG_INFINITY, f64::max)
            };
            let got = most(&mut triangles.iter().flatten().copied());
            let all = most(&mut pieces.iter().flat_map(Solid::corners));
            let thick = pieces
                .iter()
                .filter(|s| 3.0 * s.volume() > s.area() * CORNER);
            let thick = most(&mut thick.flat_map(Solid::corners));
            if got > all + CORNER || got < thick - CORNER {
                let axis = ["x", "y", "z"][i];
                return Err(format!(
                    "its box ends at {} along {axis}, and should at {}",
                    got * sign,
                    all * sign
                ));
            }
        }
    }
    Ok(seen)
}

/// The seed of CI, and how to get another.
const SEED: u64 = 20_270_101;

fn given(name: &str) -> Option<u64> {
    let text = std::env::var(name).ok()?;
    Some(
        text.parse()
            .unwrap_or_else(|_| panic!("{name} is a whole number")),
    )
}

/// Why a scene did not give what it should.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Failed {
    /// The result is another one.
    Wrong(String),
    /// The kernel refused a cut with [`NOT_CLOSED`] where two voids meet, and everything else is right.
    Refused(String),
}

impl From<String> for Failed {
    fn from(why: String) -> Self {
        Self::Wrong(why)
    }
}

/// What the kernel says of a cut it cannot make where voids overlap (README.md, What the kernel refuses).
pub const NOT_CLOSED: &str = "ifc-lite boolean: the result is not closed";

/// Whether two of `voids` come within 1 mm of each other, by their boxes. Where none do, a refusal is never the known one.
pub fn meet(voids: &[Solid]) -> bool {
    let range = |solid: &Solid, i: usize| {
        let values = solid.corners().map(move |p| p[i]);
        values.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| {
            (low.min(v), high.max(v))
        })
    };
    let near = |a: &Solid, b: &Solid| {
        (0..3).all(|i| {
            let ((al, ah), (bl, bh)) = (range(a, i), range(b, i));
            al - 0.001 <= bh && bl - 0.001 <= ah
        })
    };
    let pairs = voids.iter().enumerate();
    pairs
        .flat_map(|(i, a)| voids[..i].iter().map(move |b| (a, b)))
        .any(|(a, b)| near(a, b))
}

/// Runs `check` for `scenes` scenes of the seed, on all cores, and gives what each returned. Of the fixed seed, exactly the scenes
/// `refused` may be refused by the kernel; of another they are counted. Panics with the seed and the numbers of the other scenes that failed,
/// and of those that are no longer refused.
pub fn scenes<T: Send>(
    scenes: u64,
    refused: &[u64],
    check: impl Fn(&mut Random) -> Result<T, Failed> + Sync,
) -> Vec<T> {
    let seed = given("CUT_CHECK_SEED").unwrap_or(SEED);
    let all = match given("CUT_CHECK_ONLY") {
        Some(one) => one..one + 1,
        None => 0..given("CUT_CHECK_SCENES").unwrap_or(scenes),
    };
    let results = on_all_cores(all, |scene| check(&mut Random::new(seed, scene)));
    let (mut out, mut failed, mut counted) = (Vec::new(), Vec::new(), 0);
    for (scene, result) in results {
        let known = seed == SEED && refused.contains(&scene);
        match result {
            Ok(_) if known => {
                failed.push((scene, "no longer refused, take it off the list".into()))
            }
            Ok(result) => out.push(result),
            Err(Failed::Refused(_)) if known || seed != SEED => counted += 1,
            Err(Failed::Refused(why) | Failed::Wrong(why)) => failed.push((scene, why)),
        }
    }
    let lines: Vec<String> = failed
        .iter()
        .take(20)
        .map(|(n, why)| format!("  scene {n}: {why}"))
        .collect();
    assert!(
        failed.is_empty(),
        "CUT_CHECK_SEED={seed}: {} of {} scenes failed; CUT_CHECK_ONLY=<scene> runs one\n{}",
        failed.len(),
        failed.len() + counted + out.len(),
        lines.join("\n")
    );
    println!(
        "CUT_CHECK_SEED={seed}: {} scenes right, {counted} refused by the kernel",
        out.len()
    );
    out
}

/// What `run` gives for each number of `all`, in their order.
pub fn on_all_cores<T: Send>(
    all: std::ops::Range<u64>,
    run: impl Fn(u64) -> T + Sync,
) -> Vec<(u64, T)> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let (all, run) = (&all, &run);
    let mut results: Vec<(u64, T)> = std::thread::scope(|scope| {
        let own = (0..cores).map(|core| {
            scope.spawn(move || {
                let own = all.clone().skip(core).step_by(cores);
                own.map(|n| (n, run(n))).collect::<Vec<_>>()
            })
        });
        let own: Vec<_> = own.collect();
        own.into_iter()
            .flat_map(|thread| thread.join().expect("a scene panicked"))
            .collect()
    });
    results.sort_by_key(|(n, _)| *n);
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall from the origin to `size` with one hole through it, given by its left, right, foot and head.
    fn with_hole(size: Point, [x0, x1, z0, z1]: [f64; 4]) -> Mesh {
        let ring = |x: [f64; 2], z: [f64; 2], y: f64| {
            [
                [x[0], y, z[0]],
                [x[1], y, z[0]],
                [x[1], y, z[1]],
                [x[0], y, z[1]],
            ]
        };
        let (x, z) = ([0.0, size[0]], [0.0, size[2]]);
        // Outer and inner corners in front, 0 to 3 and 4 to 7, and behind, 8 to 11 and 12 to 15.
        let mut out = Mesh::default();
        for y in [0.0, size[1]] {
            out.points.extend(ring(x, z, y));
            out.points.extend(ring([x0, x1], [z0, z1], y));
        }
        let mut quad = |[a, b, c, d]: [u32; 4]| out.triangles.extend([[a, b, c], [a, c, d]]);
        for i in 0..4 {
            let j = (i + 1) % 4;
            quad([i, j, j + 4, i + 4]);
            quad([j + 8, i + 8, i + 12, j + 12]);
            quad([j, i, i + 8, j + 8]);
            quad([i + 4, j + 4, j + 12, i + 12]);
        }
        out
    }

    /// Two copies of `t`, one against the other: no edge, winding number or volume shows them.
    fn with_sheet(mesh: &Mesh, t: [Point; 3]) -> Mesh {
        let (mut out, n) = (mesh.clone(), mesh.points.len() as u32);
        out.points.extend(t);
        out.triangles.extend([[n, n + 1, n + 2], [n, n + 2, n + 1]]);
        out
    }

    /// A post of 3 x 30 x 8 cm between four openings touches nothing, and its volume is less than `area * MOVED`.
    #[test]
    fn a_small_piece_that_is_missing_is_found() {
        let size = [5.0, 0.3, 3.0];
        let wall = [Solid::block([0.0; 3], size)];
        let void = |[x0, x1, z0, z1]: [f64; 4]| Solid::block([x0, -0.1, z0], [x1, 0.4, z1]);
        let voids = [
            [1.0, 2.0, 1.0, 1.58],
            [1.0, 2.03, 1.58, 2.5],
            [2.03, 3.0, 1.5, 2.5],
            [2.0, 3.0, 1.0, 1.5],
        ]
        .map(void);
        let without = with_hole(size, [1.0, 3.0, 1.0, 2.5]);
        let post = mesh(&[Solid::block([2.0, 0.0, 1.5], [2.03, 0.3, 1.58])]);
        let mut with = without.clone();
        let first = with.points.len() as u32;
        with.points.extend(post.points);
        let own = post.triangles.iter().map(|t| t.map(|i| first + i));
        with.triangles.extend(own);
        // Whatever the points at random are.
        for scene in 0..40 {
            let check = |mesh: &Mesh| compare(mesh, &wall, &voids, &mut Random::new(1, scene));
            check(&with).expect("the post is there");
            check(&without).expect_err("the post is missing");
        }
    }

    /// Two solids of a host that touch have a face each where they do, so there is inside on both sides of it.
    #[test]
    fn a_sheet_between_two_solids_is_found() {
        let host = [
            Solid::block([0.0; 3], [2.0, 0.3, 3.0]),
            Solid::block([2.0, 0.0, 0.0], [5.0, 0.3, 3.0]),
        ];
        let both = mesh(&host);
        let check = |mesh: &Mesh| compare(mesh, &host, &[], &mut Random::new(1, 0));
        check(&both).expect("each has its own face");
        let sheet = [[2.0, 0.0, 1.0], [2.0, 0.3, 1.0], [2.0, 0.3, 2.0]];
        let why = check(&with_sheet(&both, sheet)).expect_err("a sheet");
        assert!(why.contains("face the same way"), "{why}");
    }

    #[test]
    fn a_sheet_where_the_wall_is_not_is_found() {
        let size = [5.0, 0.3, 3.0];
        let wall = [Solid::block([0.0; 3], size)];
        let hole = with_hole(size, [1.0, 3.0, 1.0, 2.5]);
        let void = |x0, x1| Solid::block([x0, -0.1, 1.0], [x1, 0.4, 2.5]);
        let (one, two) = ([void(1.0, 3.0)], [void(1.0, 2.0), void(2.0, 3.0)]);
        let check =
            |mesh: &Mesh, voids: &[Solid]| compare(mesh, &wall, voids, &mut Random::new(1, 0));
        for voids in [&one[..], &two[..]] {
            let seen = check(&hole, voids).expect("the hole is right");
            assert!(seen.off < 1e-12);
        }
        let thin = 1e-4;
        for (what, t) in [
            (
                "across the hole, on the front",
                [[1.5, 0.0, 2.0], [2.5, 0.0, 2.0], [2.5, 0.0, 2.0 + thin]],
            ),
            (
                "from the wall into the hole",
                [[0.2, 0.0, 2.0], [1.6, 0.0, 2.0], [0.2, 0.0, 2.0 + thin]],
            ),
            (
                "across the hole, half way",
                [[1.5, 0.15, 2.0], [2.5, 0.15, 2.0], [2.5, 0.15, 2.0 + thin]],
            ),
            (
                "where two openings touch",
                [[2.0, 0.0, 2.0], [2.0, 0.3, 2.0], [2.0, 0.3, 2.0 + thin]],
            ),
            (
                "in the wall",
                [[3.5, 0.15, 2.0], [4.5, 0.15, 2.0], [4.5, 0.15, 2.0 + thin]],
            ),
            (
                "past the wall, on its front",
                [[6.0, 0.0, 2.0], [7.0, 0.0, 2.0], [7.0, 0.0, 2.0 + thin]],
            ),
            (
                "as high as the hole",
                [[1.0, 0.0, 1.0], [3.0, 0.0, 1.0], [3.0, 0.0, 2.5]],
            ),
        ] {
            let bad = with_sheet(&hole, t);
            for voids in [&one[..], &two[..]] {
                let why = check(&bad, voids).expect_err(what);
                assert!(why.contains("from the right surface"), "{what}: {why}");
            }
        }
    }
}
