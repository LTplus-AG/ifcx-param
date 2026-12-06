// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The reference math library of ADR 0004: fdlibm `sin`, `cos`, `tan` and `atan2`.
//!
//! A port of the Rust `libm` 0.2.16 crate (MIT), itself a port of FreeBSD msun and
//! Sun's fdlibm. Each file keeps the Sun notice of the fdlibm file it comes from;
//! `NOTICE.md` in this directory has the full notices.
//!
//! Results are bit-identical on every target whose `f64` arithmetic is IEEE binary64,
//! which includes x86_64, aarch64 and wasm32 (not x87-only 32-bit x86, where Rust
//! does not round each operation). The code uses binary64 `+ - * /`,
//! comparisons, `as` conversions, and integer and bit operations, in source order:
//! no `mul_add`, no platform `libm` call, no CPU-dependent branch. On those targets
//! Rust rounds each `f64` operation to binary64 and never contracts `a * b + c` into a fused
//! multiply-add.
//!
//! Changes from `libm` 0.2.16: target dispatch, `no_panic` attributes and the code
//! that raises floating-point flags removed (flags are not observable here); the
//! large argument reduction keeps only the double-precision path and the 66-entry
//! 2/pi table `libm` uses on 32-bit targets; `floor` and `scalbn` written out
//! below, and `fabs` replaced by `f64::abs`, which only clears the sign bit.
//! The results equal `libm` 0.2.16 bit for bit, which the tests check.
//!
//! Special values follow C Annex F: `sin`, `tan` and `atan2` keep the sign of a zero
//! argument, infinite arguments of `sin`, `cos` and `tan` give NaN, and NaN gives NaN.
//! The NaN's sign and payload are not specified (they differ between targets); the
//! evaluator treats any non-finite result as an error.

// The code follows the fdlibm C sources line by line so it can be checked against
// them: the constants are fdlibm's digit for digit, the loops index as the C does,
// and `x - x` deliberately turns an infinity into NaN.
#![allow(
    clippy::approx_constant,
    clippy::eq_op,
    clippy::excessive_precision,
    clippy::needless_range_loop
)]

mod atan;
mod atan2;
mod cos;
mod k_cos;
mod k_sin;
mod k_tan;
mod rem_pio2;
mod rem_pio2_large;
mod sin;
mod tan;

use self::atan::atan;
pub use self::atan2::atan2;
pub use self::cos::cos;
use self::k_cos::k_cos;
use self::k_sin::k_sin;
use self::k_tan::k_tan;
use self::rem_pio2::rem_pio2;
use self::rem_pio2_large::rem_pio2_large;
pub use self::sin::sin;
pub use self::tan::tan;

/// musl `floor`, bit manipulation only (exact).
fn floor(x: f64) -> f64 {
    let mut ix = x.to_bits();
    let e = ((ix >> 52) & 0x7ff) as i32 - 1023;
    if e >= 52 {
        return x;
    }
    if e >= 0 {
        let m = (1u64 << (52 - e)) - 1;
        if ix & m == 0 {
            return x;
        }
        if x.is_sign_negative() {
            ix += m;
        }
        ix &= !m;
        f64::from_bits(ix)
    } else if x.is_sign_positive() {
        0.0
    } else if ix << 1 != 0 {
        -1.0
    } else {
        x
    }
}

/// musl `scalbn`: multiply by exact powers of two.
fn scalbn(x: f64, mut n: i32) -> f64 {
    let x1p1023 = f64::from_bits(0x7fe0000000000000);
    let x1p53 = f64::from_bits(0x4340000000000000);
    let x1p_1022 = f64::from_bits(0x0010000000000000);
    let mut y = x;
    if n > 1023 {
        y *= x1p1023;
        n -= 1023;
        if n > 1023 {
            y *= x1p1023;
            n -= 1023;
            if n > 1023 {
                n = 1023;
            }
        }
    } else if n < -1022 {
        y *= x1p_1022 * x1p53;
        n += 1022 - 53;
        if n < -1022 {
            y *= x1p_1022 * x1p53;
            n += 1022 - 53;
            if n < -1022 {
                n = -1022;
            }
        }
    }
    y * f64::from_bits(((0x3ff + n) as u64) << 52)
}
