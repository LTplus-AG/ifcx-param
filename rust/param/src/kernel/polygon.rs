// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `polygon` profiles (`spec/ops.md`, Profiles and Outlines): the tests O7 orders, the
//! self-intersection test (O3) and cap triangulation by ear clipping. The work an author can
//! size is charged to the kernel-steps watchdog (`spec/limits.md`, Watchdogs).

use std::borrow::Cow;
use std::collections::BTreeSet;

use super::{Steps, Tripped};

/// A cap's triangles, as point indices: the list T of `spec/ops.md`, Cap triangulation.
pub(crate) type Cap = Vec<[u32; 3]>;

/// Why a polygon gives no outline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Invalid {
    /// The registry code `polygon`, with the condition it breaks, as the reference tool's
    /// vectors word it.
    Polygon(&'static str),
    /// A point that is not finite, or a signed area or extent that overflows: `nonFinite`, with
    /// which of them it is, worded as for `Polygon`.
    NonFinite(&'static str),
    /// The watchdog tripped.
    Tripped,
}

impl From<Tripped> for Invalid {
    fn from(_: Tripped) -> Self {
        Invalid::Tripped
    }
}

/// The outline of a `polygon` with these `points` (`spec/ops.md`, Outlines), without a last
/// point equal to the first, counter-clockwise, and its [`ears`]. Its conditions are tested in
/// O7's order: the count, two equal points, every point finite, the signed area finite, the
/// extent within bounds, the area not zero, then the self-intersection test and ear clipping on
/// the outline.
pub(crate) fn outline(
    mut points: Vec<[f64; 2]>,
    steps: &mut Steps,
) -> Result<(Vec<[f64; 2]>, Cap), Invalid> {
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    if points.len() < 3 {
        return Err(Invalid::Polygon("fewer than 3 points"));
    }
    if two_equal(&points) {
        return Err(Invalid::Polygon("two points equal"));
    }
    if !points.iter().flatten().all(|v| v.is_finite()) {
        return Err(Invalid::NonFinite("point not finite"));
    }
    let n = points.len();
    let area = (0..n).fold(0.0, |s, i| {
        let (a, b) = (points[i], points[(i + 1) % n]);
        s + (a[0] * b[1] - b[0] * a[1])
    });
    if !area.is_finite() {
        return Err(Invalid::NonFinite("signed area not finite"));
    }
    if !extent_fits(&points) {
        return Err(Invalid::NonFinite("outline extent overflows"));
    }
    if area == 0.0 {
        return Err(Invalid::Polygon("zero area"));
    }
    if area < 0.0 {
        // p0, pn−1, …, p1
        points[1..].reverse();
    }
    if self_intersects(&points, steps)? {
        return Err(Invalid::Polygon("outline intersects itself"));
    }
    let cap = ears(&points, steps)?;
    Ok((points, cap))
}

/// Whether two points are equal as binary64 compares them (`-0` equals `0`, NaN equals
/// nothing), found by sorting rather than by every pair.
fn two_equal(points: &[[f64; 2]]) -> bool {
    // `+ 0.0` turns `-0` into `0`, so the total order sorts equal points together.
    let mut sorted: Vec<[f64; 2]> = points
        .iter()
        .filter(|p| !p[0].is_nan() && !p[1].is_nan())
        .map(|p| [p[0] + 0.0, p[1] + 0.0])
        .collect();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    sorted.windows(2).any(|w| w[0] == w[1])
}

/// Whether the extent e, the larger of the outline's width and height, keeps 2 × (e × e) finite
/// (O7, ruled 2026-12-11). Then no orient and no fold product the tests below compute overflows,
/// whatever order they take the pairs and corners in (`spec/ops.md`, Decisions, O7).
fn extent_fits(points: &[[f64; 2]]) -> bool {
    let [w, h] = extent(points);
    let e = w.max(h);
    ((e * e) * 2.0).is_finite()
}

/// The width and height of an outline.
fn extent(points: &[[f64; 2]]) -> [f64; 2] {
    let (lo, hi) = points.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(lo, hi), &[u, v]| ([lo[0].min(u), lo[1].min(v)], [hi[0].max(u), hi[1].max(v)]),
    );
    [hi[0] - lo[0], hi[1] - lo[1]]
}

/// The cap of the rectangle `o`, a `rectangle` profile's or a `block`'s outline, tested:
/// `nonFinite` when its width or height is not finite, where an orient would be inf × 0 (O7),
/// then its ears. With both finite no orient is NaN, since the sides are parallel to the axes
/// and one product of each orient has a factor 0.
pub(crate) fn rectangle_cap(o: &[[f64; 2]], steps: &mut Steps) -> Result<(), Invalid> {
    if !extent(o).iter().all(|d| d.is_finite()) {
        return Err(Invalid::NonFinite("cap extent not finite"));
    }
    ears(o, steps).map(drop)
}

/// The cap of an outline its profile's own frame placed, tested: `placed` with the triangles `cap`,
/// the [`ears`] found before that frame, or none when there was no ear. `nonFinite` when the
/// extent overflows the bound of a `polygon`, since a turned rectangle's sides need not be
/// parallel to the axes; then there must be ears, the outline must not touch itself and its area,
/// summed over the triangles, must be positive, or the mesh would be collapsed or inverted.
///
/// `over` says that the frame turned the profile over, so that `placed` is reversed. The
/// self-intersection test reads the points in the order they had before: a frame that rounds
/// nothing keeps or negates every orient of that order exactly, so it cannot change the verdict.
/// The reversed order takes each orient from another corner, which rounds differently.
pub(crate) fn placed_cap(
    placed: &[[f64; 2]],
    cap: &[[u32; 3]],
    over: bool,
    steps: &mut Steps,
) -> Result<(), Invalid> {
    // First, since a given extent that is not finite, which can leave no ear, fails it too.
    if !extent_fits(placed) {
        return Err(Invalid::NonFinite("placed cap extent overflows"));
    }
    if cap.is_empty() {
        return Err(Invalid::Polygon("no ear"));
    }
    let mut given = Cow::Borrowed(placed);
    if over {
        given.to_mut()[1..].reverse();
    }
    if self_intersects(&given, steps)? {
        return Err(Invalid::Polygon("placed outline touches itself"));
    }
    let area = cap.iter().fold(0.0, |s, t| {
        let [a, b, c] = t.map(|i| placed[i as usize]);
        s + orient(a, b, c)
    });
    // The extent bound keeps every orient finite and the sum from NaN.
    if area > 0.0 {
        Ok(())
    } else {
        Err(Invalid::Polygon("placed outline has no area"))
    }
}

/// orient(a, b, c) of `spec/ops.md`, Cap triangulation.
fn orient(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// The self-intersection test of `spec/ops.md` (Outlines, O3) on a counter-clockwise outline:
/// whether two of its edges touch. Only pairs whose bounding boxes meet can touch, so the edges
/// are swept in order of their least u and each is compared with the edges whose u range
/// overlaps its own; the verdict is that of testing every pair. Each pair compared is a step.
pub(crate) fn self_intersects(o: &[[f64; 2]], steps: &mut Steps) -> Result<bool, Tripped> {
    let n = o.len();
    let bounds = |k: usize, axis: usize| {
        let (a, b) = (o[k][axis], o[(k + 1) % n][axis]);
        [a.min(b), a.max(b)]
    };
    let u: Vec<[f64; 2]> = (0..n).map(|k| bounds(k, 0)).collect();
    let v: Vec<[f64; 2]> = (0..n).map(|k| bounds(k, 1)).collect();
    let mut order: Vec<usize> = (0..n).collect();
    // Every point is finite here, so this is the numeric order.
    order.sort_by(|&a, &b| u[a][0].total_cmp(&u[b][0]));
    for (x, &i) in order.iter().enumerate() {
        for &j in &order[x + 1..] {
            if u[j][0] > u[i][1] {
                break;
            }
            steps.charge(1)?;
            if v[j][0] <= v[i][1] && v[i][0] <= v[j][1] && touch(o, i.min(j), i.max(j)) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether edges i < j of outline `o`, whose bounding boxes meet, touch (`spec/ops.md`,
/// Outlines). Edge k runs from point k to point k + 1.
fn touch(o: &[[f64; 2]], i: usize, j: usize) -> bool {
    let n = o.len();
    let end = |k: usize| o[(k + 1) % n];
    // Two edges that share an end v, (p, v) and (v, s), touch when they fold back on each
    // other.
    let fold = |p: [f64; 2], v: [f64; 2], s: [f64; 2]| {
        orient(p, v, s) == 0.0
            && (p[0] - v[0]) * (s[0] - v[0]) + (p[1] - v[1]) * (s[1] - v[1]) > 0.0
    };
    if j == i + 1 {
        return fold(o[i], o[j], end(j));
    }
    if i == 0 && j == n - 1 {
        return fold(o[j], o[0], o[1]);
    }
    let (p, q, r, s) = (o[i], end(i), o[j], end(j));
    let (d1, d2) = (orient(r, s, p), orient(r, s, q));
    let (d3, d4) = (orient(p, q, r), orient(p, q, s));
    let across = |a: f64, b: f64| (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0);
    let within = |a: [f64; 2], b: [f64; 2], x: [f64; 2]| {
        (0..2).all(|k| a[k].min(b[k]) <= x[k] && x[k] <= a[k].max(b[k]))
    };
    (across(d1, d2) && across(d3, d4))
        || (d1 == 0.0 && within(r, s, p))
        || (d2 == 0.0 && within(r, s, q))
        || (d3 == 0.0 && within(p, q, r))
        || (d4 == 0.0 && within(p, q, s))
}

/// Cap triangulation by ear clipping (`spec/ops.md`): the list T, each triangle (a, b, c) as
/// indices into `o`, or `Invalid::Polygon` when a pass finds no ear.
///
/// Each pass gives the triangle the text's pass gives, at less cost. R stays in ascending index
/// order, since removing an entry keeps the order of the rest, so a pass tests R[1], R[2], …,
/// then R[0]. Whether b is an ear reads only a, b, c and the remaining points, so a corner found
/// not to be an ear stays one while its neighbours stay and, if a remaining point blocked it,
/// that point remains. Such a corner is skipped; the others are tested in the pass's order, and
/// the first ear among them is the pass's first ear. Each corner or point a test reads is a
/// step.
///
/// No orient may be NaN in a list that is used: [`outline`] and [`rectangle_cap`] test the extent
/// first, and [`placed_cap`] rejects a `rectangle` clipped before its frame with no finite extent.
pub(crate) fn ears(o: &[[f64; 2]], steps: &mut Steps) -> Result<Cap, Invalid> {
    let n = o.len();
    let mut next: Vec<usize> = (0..n).map(|i| (i + 1) % n).collect();
    let mut prev: Vec<usize> = (0..n).map(|i| (i + n - 1) % n).collect();
    // R[0]: the least index left.
    let mut head = 0;
    // Corners still to test; every other corner is known not to be an ear.
    let mut dirty: BTreeSet<usize> = (0..n).collect();
    // The point that blocked each corner when it was last tested, and the reverse. A removed
    // corner was last tested as an ear, so it has no blocker.
    let mut blocker: Vec<Option<usize>> = vec![None; n];
    let mut blocks: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut out = Vec::with_capacity(n.saturating_sub(2));
    // Each ear removes one corner of n; the last leaves two.
    while out.len() + 2 < n {
        let mut ear = None;
        let mut from = head + 1;
        while let Some(b) = dirty
            .range(from..)
            .next()
            .copied()
            .or(dirty.contains(&head).then_some(head))
        {
            dirty.remove(&b);
            from = b + 1;
            let (a, c) = (prev[b], next[b]);
            steps.charge(1)?;
            blocker[b] = None;
            if orient(o[a], o[b], o[c]) > 0.0 {
                let (q, read) = blocking(o, &next, head, [a, b, c]);
                steps.charge(read)?;
                match q {
                    Some(q) => {
                        blocker[b] = Some(q);
                        blocks[q].push(b);
                    }
                    None => {
                        ear = Some((a, b, c));
                        break;
                    }
                }
            }
            if b == head {
                break;
            }
        }
        let Some((a, b, c)) = ear else {
            return Err(Invalid::Polygon("no ear"));
        };
        // Outline point counts are bounded far below u32::MAX (`limitPoints`).
        out.push([a, b, c].map(|i| i as u32));
        next[a] = c;
        prev[c] = a;
        if b == head {
            head = c;
        }
        dirty.extend([a, c]);
        for w in std::mem::take(&mut blocks[b]) {
            if blocker[w] == Some(b) {
                dirty.insert(w);
            }
        }
    }
    Ok(out)
}

/// The first remaining point, walking R from `head`, that blocks the ear (a, b, c), and the
/// points read.
fn blocking(
    o: &[[f64; 2]],
    next: &[usize],
    head: usize,
    [a, b, c]: [usize; 3],
) -> (Option<usize>, u64) {
    let mut read = 0;
    let mut q = head;
    loop {
        if q != a && q != b && q != c {
            read += 1;
            if orient(o[a], o[b], o[q]) >= 0.0
                && orient(o[b], o[c], o[q]) >= 0.0
                && orient(o[c], o[a], o[q]) >= 0.0
            {
                return (Some(q), read);
            }
        }
        q = next[q];
        if q == head {
            return (None, read);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::STEPS;

    /// The text's ear clipping, as written: every pass from s = 1.
    fn ears_as_written(o: &[[f64; 2]]) -> Option<Vec<[u32; 3]>> {
        let mut r: Vec<usize> = (0..o.len()).collect();
        let mut out = Vec::new();
        while r.len() >= 3 {
            let m = r.len();
            let (s, ear) = (1..=m).find_map(|s| {
                let (a, b, c) = (r[s - 1], r[s % m], r[(s + 1) % m]);
                let clear = orient(o[a], o[b], o[c]) > 0.0
                    && !r.iter().any(|&q| {
                        q != a
                            && q != b
                            && q != c
                            && orient(o[a], o[b], o[q]) >= 0.0
                            && orient(o[b], o[c], o[q]) >= 0.0
                            && orient(o[c], o[a], o[q]) >= 0.0
                    });
                clear.then_some((s, [a, b, c]))
            })?;
            out.push(ear.map(|i| i as u32));
            r.remove(s % m);
        }
        Some(out)
    }

    /// The test of every pair, as the text writes it.
    fn every_pair(o: &[[f64; 2]]) -> bool {
        let n = o.len();
        let meet = |i: usize, j: usize| {
            (0..2).all(|k| {
                let lo = |e: usize| o[e][k].min(o[(e + 1) % n][k]);
                let hi = |e: usize| o[e][k].max(o[(e + 1) % n][k]);
                lo(j) <= hi(i) && lo(i) <= hi(j)
            })
        };
        (0..n).any(|i| (i + 1..n).any(|j| meet(i, j) && touch(o, i, j)))
    }

    /// A small deterministic generator (xorshift64*), so every target tests the same inputs.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }

        /// A coordinate on a coarse grid, so collinear and coincident cases are common.
        fn grid(&mut self, size: u64) -> f64 {
            (self.next() % size) as f64
        }
    }

    /// Random outlines on small grids, many of them self-intersecting or degenerate, and star
    /// shapes: the cached clipping gives the text's triangles or fails where it fails, and the
    /// sweep gives the verdict of every pair.
    #[test]
    fn the_fast_paths_agree_with_the_text() {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let (mut clipped, mut crossed) = (0, 0);
        for round in 0..4_000 {
            let n = 3 + (rng.next() % if round % 10 == 0 { 60 } else { 14 }) as usize;
            let o: Vec<[f64; 2]> = if round % 2 == 0 {
                (0..n).map(|_| [rng.grid(7), rng.grid(7)]).collect()
            } else {
                // A star around the origin: radii vary, angles increase.
                (0..n)
                    .map(|k| {
                        let r = 1.0 + rng.grid(5);
                        let t = (k as f64 + 0.5 * rng.grid(2)) / n as f64 * std::f64::consts::TAU;
                        let (s, c) = (crate::math::sin(t), crate::math::cos(t));
                        [(r * c * 8.0).round(), (r * s * 8.0).round()]
                    })
                    .collect()
            };
            let fast = ears(&o, &mut Steps::unmetered()).ok();
            assert_eq!(fast, ears_as_written(&o), "{o:?}");
            clipped += usize::from(fast.is_some());
            let mut unlimited = Steps::unmetered();
            let swept = self_intersects(&o, &mut unlimited).expect("unlimited");
            assert_eq!(swept, every_pair(&o), "{o:?}");
            crossed += usize::from(swept);
        }
        // Both outcomes are well represented.
        assert!(clipped > 1_000 && clipped < 3_900, "{clipped}");
        assert!(crossed > 1_000 && crossed < 3_900, "{crossed}");
    }

    #[test]
    fn contacts_that_count() {
        let mut steps = Steps::unmetered();
        let mut check = |points: &[[f64; 2]]| outline(points.to_vec(), &mut steps);
        let square = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
        assert!(check(&square).is_ok());
        let crossing = Err(Invalid::Polygon("outline intersects itself"));
        // A bow tie.
        assert_eq!(
            check(&[[0.0, 0.0], [3.0, 2.0], [3.0, 0.0], [0.0, 3.0]]),
            crossing
        );
        // A point on another edge.
        assert_eq!(
            check(&[[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [2.0, 0.0], [0.0, 4.0]]),
            crossing
        );
        // An edge that folds back along the one before it.
        assert_eq!(
            check(&[[0.0, 0.0], [4.0, 0.0], [2.0, 0.0], [2.0, 2.0]]),
            crossing
        );
        // Collinear neighbours that run on are not a contact.
        assert!(check(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]).is_ok());
        // O7's order: the count, equal points, finite points and the area come first.
        assert_eq!(
            check(&[[0.0, 0.0], [1.0, 0.0]]),
            Err(Invalid::Polygon("fewer than 3 points"))
        );
        assert_eq!(
            check(&[[0.0, 0.0], [-0.0, 0.0], [1.0, 1.0]]),
            Err(Invalid::Polygon("two points equal"))
        );
        assert_eq!(
            check(&[[f64::NAN, 0.0], [1.0, 0.0], [f64::NAN, 0.0]]),
            Err(Invalid::NonFinite("point not finite"))
        );
        assert_eq!(
            check(&[[1e308, 1e308], [-1e308, 1e308], [0.0, -1e308]]),
            Err(Invalid::NonFinite("signed area not finite"))
        );
        assert_eq!(
            check(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]),
            Err(Invalid::Polygon("zero area"))
        );
    }

    /// O7, ruled 2026-12-11: the bound spec/ops.md states, tested before the zero-area test.
    /// meshes.json holds the cases on either side of it, which the conformance runner checks.
    #[test]
    fn the_extent_bound() {
        let e: f64 = 9.480_751_908_109_176e153;
        let over = f64::from_bits(e.to_bits() + 1);
        assert!(((e * e) * 2.0).is_finite() && !((over * over) * 2.0).is_finite());
        assert_eq!(
            outline(
                vec![[0.0, 0.0], [1e154, 0.0], [2e154, 0.0]],
                &mut Steps::unmetered()
            ),
            Err(Invalid::NonFinite("outline extent overflows"))
        );
    }

    /// A comb of a few thousand points, the shape the `points-10000` limit vector uses,
    /// clips well inside the watchdog; ten thousand points of it trip it.
    #[test]
    fn a_comb_of_thousands_of_points_fits_the_watchdog() {
        let comb = |n: usize| {
            let w = (n - 2) as f64;
            let mut o = vec![[0.0, 0.0], [w, 0.0]];
            o.extend((0..n - 2).map(|k| [w - k as f64, if k % 2 == 0 { 2.0 } else { 1.0 }]));
            o
        };
        let mut steps = Steps::new(STEPS);
        let (o, _) = outline(comb(3_000), &mut steps).expect("a comb");
        assert_eq!(o.len(), 3_000);
        assert!(steps.left() > STEPS / 2, "{} steps left", steps.left());
        let mut steps = Steps::new(STEPS);
        assert_eq!(outline(comb(10_000), &mut steps), Err(Invalid::Tripped));
        assert_eq!(steps.left(), 0);
        // A spent watchdog refuses every later charge, even of nothing.
        assert_eq!(steps.charge(0), Err(Tripped));
    }
}
