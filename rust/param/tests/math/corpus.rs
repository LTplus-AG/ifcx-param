// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The input corpus of the M0 maths library experiment (docs/research/09).
//!
//! Same seed and draw order as the experiment, so the cases are the experiment's,
//! minus its `sqrt` control cases, which it drew last. Inputs come from integer
//! arithmetic, `from_bits` and IEEE basic operations only, so every target builds
//! the same corpus.

use core::f64::consts::FRAC_PI_2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Func {
    Sin,
    Cos,
    Tan,
    Atan2,
}

impl Func {
    pub const ALL: [Func; 4] = [Func::Sin, Func::Cos, Func::Tan, Func::Atan2];

    pub fn name(self) -> &'static str {
        match self {
            Func::Sin => "sin",
            Func::Cos => "cos",
            Func::Tan => "tan",
            Func::Atan2 => "atan2",
        }
    }

    pub fn parse(s: &str) -> Option<Func> {
        Func::ALL.into_iter().find(|f| f.name() == s)
    }
}

/// Where a case comes from; the vector file keeps every `Edge` case and a sample
/// of the others.
#[derive(Clone, Copy)]
pub enum Group {
    /// Edge values and their neighbours, special `atan2` pairs.
    Edge,
    /// k·π/2 ± 2 ulp, with k.
    PiMultiple(f64),
    /// Seeded random draws.
    Random,
}

#[derive(Clone, Copy)]
pub struct Case {
    pub func: Func,
    /// The argument, or `y` of `atan2(y, x)`.
    pub a: f64,
    /// `x` of `atan2(y, x)`; 0 for the unary functions.
    pub b: f64,
    pub group: Group,
}

impl Case {
    pub fn eval(
        &self,
        sin: fn(f64) -> f64,
        cos: fn(f64) -> f64,
        tan: fn(f64) -> f64,
        atan2: fn(f64, f64) -> f64,
    ) -> f64 {
        match self.func {
            Func::Sin => sin(self.a),
            Func::Cos => cos(self.a),
            Func::Tan => tan(self.a),
            Func::Atan2 => atan2(self.a, self.b),
        }
    }
}

pub struct SplitMix64(pub u64);

impl SplitMix64 {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1) with 53 random bits (exact).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 * f64::from_bits(0x3CA0_0000_0000_0000)
    }

    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    /// Any finite double, uniform over bit patterns.
    pub fn finite_bits(&mut self) -> f64 {
        loop {
            let v = f64::from_bits(self.next());
            if v.is_finite() {
                return v;
            }
        }
    }
}

/// Steps the bit pattern of `x` by `k`: ulps away from zero for positive `k`.
/// For positive `x` the pattern wraps to a NaN when `x.to_bits()` is less than `-k`, as in
/// `step(f64::from_bits(1), -2)`; the corpus keeps such inputs so its digest matches the
/// experiment's.
pub fn step(x: f64, k: i64) -> f64 {
    f64::from_bits((x.to_bits() as i64 + k) as u64)
}

fn unary_edges() -> Vec<f64> {
    use core::f64::consts::{FRAC_PI_4, PI, TAU};
    let mut v = vec![
        0.0,
        f64::from_bits(1),                     // smallest subnormal
        f64::from_bits(0x000F_FFFF_FFFF_FFFF), // largest subnormal
        f64::MIN_POSITIVE,
        1e-300,
        f64::from_bits(0x3E40_0000_0000_0000), // 2^-27
        f64::from_bits(0x3E50_0000_0000_0000), // 2^-26
        f64::from_bits(0x3E46_A09E_667F_3BCD), // about 2^-26.5, the cos small-x threshold
        f64::EPSILON,
        0.5,
        1.0,
        2.0,
        FRAC_PI_4,
        FRAC_PI_2,
        PI,
        3.0 * FRAC_PI_2,
        TAU,
        0.6744, // k_tan switch point
        0.67434,
        1e22,
        f64::from_bits(0x4139_21FB_5444_2D18), // 2^20·π/2, medium/large reduction switch
        f64::from_bits(0x4139_21FB_5444_2D19),
        // 8347490384243823·2^457. The experiment meant 6381956970095103·2^797, the
        // hardest case for reduction by π/2, but used these bits; `noted` adds that case.
        f64::from_bits(0x5FCD_A7FF_8F1E_6C6F),
        1e300,
        f64::from_bits(0x7FE0_0000_0000_0000), // 2^1023
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
        f64::from_bits(0x7FF0_0000_0000_0001), // signalling NaN
        f64::from_bits(0x7FF8_DEAD_BEEF_0001), // NaN with payload
    ];
    let base = v.clone();
    for &x in &base {
        if x.is_finite() && x != 0.0 {
            for k in [-2i64, -1, 1, 2] {
                v.push(step(x, k));
            }
        }
    }
    let n = v.len();
    for i in 0..n {
        v.push(-v[i]);
    }
    v
}

fn pi_multiples() -> Vec<(f64, f64)> {
    let mut ks: Vec<f64> = (1..=2000).map(|k| k as f64).collect();
    for e in [20, 25, 28, 30, 40, 50, 52, 60, 100, 200, 500, 1000] {
        let p = f64::from_bits(((1023 + e) as u64) << 52);
        ks.push(p);
        ks.push(p + 1.0);
        ks.push(p - 1.0);
    }
    ks.extend([1e6, 1e7, 1e8, 1e9, 1e10, 1e12, 1e15]);
    let mut v = Vec::new();
    for k in ks {
        let x = k * FRAC_PI_2;
        if !x.is_finite() {
            continue;
        }
        for d in -2i64..=2 {
            v.push((k, step(x, d)));
            v.push((k, -step(x, d)));
        }
    }
    v
}

/// The experiment's corpus without its `sqrt` cases: 123,239 cases.
pub fn corpus() -> Vec<Case> {
    let mut rng = SplitMix64(0x1FC5_0000_0000_2026);
    let mut cases = Vec::new();
    for func in [Func::Sin, Func::Cos, Func::Tan] {
        let un = |a: f64, group: Group| Case {
            func,
            a,
            b: 0.0,
            group,
        };
        for x in unary_edges() {
            cases.push(un(x, Group::Edge));
        }
        for (k, x) in pi_multiples() {
            cases.push(un(x, Group::PiMultiple(k)));
        }
        for _ in 0..6000 {
            cases.push(un(rng.range(-8.0, 8.0), Group::Random));
        }
        for _ in 0..2000 {
            cases.push(un(
                rng.range(0.0, core::f64::consts::FRAC_PI_4),
                Group::Random,
            ));
        }
        for _ in 0..2000 {
            cases.push(un(rng.range(-1e6, 1e6), Group::Random));
        }
        for _ in 0..3000 {
            cases.push(un(rng.finite_bits(), Group::Random));
        }
    }
    let bin = |a: f64, b: f64, group: Group| Case {
        func: Func::Atan2,
        a,
        b,
        group,
    };
    let specials = [
        0.0,
        -0.0,
        f64::from_bits(1),
        -f64::from_bits(1),
        1.0,
        -1.0,
        f64::MAX,
        -f64::MAX,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        1e-300,
        -1e300,
    ];
    for &y in &specials {
        for &x in &specials {
            cases.push(bin(y, x, Group::Edge));
        }
    }
    for _ in 0..1000 {
        // Quadrant diagonals, the axes with signed zeros, and diagonal neighbours.
        let a = rng.range(1e-3, 1e3);
        for (y, x) in [
            (a, a),
            (-a, a),
            (a, -a),
            (-a, -a),
            (a, 0.0),
            (a, -0.0),
            (-a, 0.0),
            (0.0, -a),
            (-0.0, -a),
        ] {
            cases.push(bin(y, x, Group::Random));
        }
        cases.push(bin(step(a, 1), a, Group::Random));
        cases.push(bin(a, step(a, 1), Group::Random));
    }
    for _ in 0..6000 {
        cases.push(bin(
            rng.range(-10.0, 10.0),
            rng.range(-10.0, 10.0),
            Group::Random,
        ));
    }
    for _ in 0..2000 {
        // Ratios from 2^-70 to 2^70.
        let x = rng.range(-10.0, 10.0);
        let r = f64::from_bits(((1023 - 70 + (rng.next() % 140) as i64) as u64) << 52);
        cases.push(bin(x * r, x, Group::Random));
    }
    for _ in 0..3000 {
        cases.push(bin(rng.finite_bits(), rng.finite_bits(), Group::Random));
    }
    cases
}

/// Inputs the corpus lacks:
///
/// - those named in research note 09: the worst `atan2` case, the three `tan`
///   inputs on which pxfm's FMA and non-FMA builds disagree, and the `cos` input
///   pxfm misrounds;
/// - 6381956970095103·2^797, the double closest to a multiple of π/2 (residual
///   about 2^-60.9), and its ±2 ulp neighbours, both signs, for `sin`, `cos`, `tan`;
/// - inputs whose result changes when `C1` (k_cos) or `AT[0]` (atan) moves by
///   one ulp either way, so the vector file alone catches such a change. Found by
///   mutating each constant and comparing over the corpus and the stress inputs.
pub fn noted() -> Vec<Case> {
    let c = |func: Func, a: f64, b: f64| Case {
        func,
        a,
        b,
        group: Group::Edge,
    };
    let mut v = vec![c(Func::Atan2, -1.9071163966358746, -0.67172850311559)];
    for x in [-1.5630602563807567, 7.852330426219318, -1.5609025603444557] {
        v.push(c(Func::Tan, x, 0.0));
    }
    for x in [1.0536712127723505e-08, -1.0536712127723505e-08] {
        v.push(c(Func::Cos, x, 0.0));
    }
    let hard = f64::from_bits(0x7506_AC5B_262C_A1FF);
    for func in [Func::Sin, Func::Cos, Func::Tan] {
        for d in -2i64..=2 {
            v.push(c(func, step(hard, d), 0.0));
            v.push(c(func, -step(hard, d), 0.0));
        }
    }
    // C1 + 1 ulp, then C1 - 1 ulp.
    for x in [
        0x3FEC_FBF4_AD59_E360u64,
        0x4000_6210_8316_CC78,
        0x3FE9_B3DD_A2EE_AB00,
        0xBFEF_D343_7AE8_4DB0,
        0x4015_C3D2_2CA6_7D5E,
        0x4015_39EB_B814_D6D8,
        0x401D_6BA0_4404_B0C4,
        0xC002_9E20_54A8_43F8,
    ] {
        v.push(c(Func::Sin, f64::from_bits(x), 0.0));
    }
    // AT[0] + 1 ulp, then AT[0] - 1 ulp.
    for (y, x) in [
        (0x3FE1_F48F_8E05_5270u64, 0x3FCA_3A23_BD13_FF40u64),
        (0x400E_3A05_B9DD_C880, 0x4022_0B40_7980_5A9C),
        (0x3FEF_9D3E_1ABD_BCB0, 0x401A_D186_F0B3_C18C),
        (0xC020_A881_A62A_4142, 0xC006_C4CD_8644_AAB8),
        (0x3FE6_A6C8_5430_0940, 0x4018_4CB0_A8F0_6EA8),
        (0x3FE3_C344_0F36_9F60, 0x3FFC_628F_031B_4D38),
        (0xC00E_1FBC_3081_7D44, 0x4023_F074_CEF7_628E),
        (0x3FFF_0333_E1ED_95B8, 0x401C_3328_9DC1_8E14),
    ] {
        v.push(c(Func::Atan2, f64::from_bits(y), f64::from_bits(x)));
    }
    v
}
