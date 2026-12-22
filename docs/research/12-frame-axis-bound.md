# 12: Bound on a frame's axes

Research date: 2026-12-21. This note derives the bound for
[Annex C item 35](../spec-sketch.md#annex-c-open-items): how far from a right angle a frame's
evaluated `axis` a and `refDirection` r may be ([Frames](../../spec/transforms-identity.md#frames)).
The number is provisional until the maintainer rules on it.

## Recommendation

Accept a frame when |a · r| ≤ 2^-44 × (|a| × |r|).

- **As an angle**: the two axes may be 5.7 × 10^-14 rad, or 3.3 × 10^-12 deg, from a right angle.
- **As a distance**: a part 1 km long leans by 0.06 nm. Baked points are rounded to 1 µm, and the
  lean reaches half of that at about 8,800 km.
- **In ulps**: 256, each 2^-52, the ulp of 1, counted against the product of the two lengths.
- A skew a person would call one is far outside: 0.001 deg is 300 million times the bound.
- Every frame the exact test accepts still passes.

## What it is counted against

Dividing by |a| × |r| makes the test the sine of the angle by which the axes miss a right angle. It
does not change when either axis is scaled, and `axis` and `refDirection` need not be unit vectors.
Two other counts fail on frames that must pass or on frames that must not:

| Counted against | Fails on |
|---|---|
| nothing, a fixed 2^-44 for \|a · r\| | [1000, 0, 0] with [1e-11, 1000, 0], a good frame, is refused; [1e-10, 0, 0] with [1e-12, 1e-10, 0], 0.6 deg off, is accepted |
| the terms, \|a0 × r0\| + \|a1 × r1\| + \|a2 × r2\| | [0, 0, 1] with [cos 180 deg, 0, sin 180 deg] is refused at any bound below 1: sin 180 deg is 1.2e-16 in binary64 and its product is the only term |

## Where the error comes from

ε is 2^-52 and u is ε / 2, the largest relative error of one operation. First-order terms only. The
derivation takes the error of the pinned `sin` and `cos` as at most 1 ulp of the result, so 2u
relative. The most measured is 0.75 ulp in [note 09](09-maths-library-experiment.md) and 0.784 ulp in the
independent search [below](#what-the-search-found). That is no proof.

1. **The test itself.** a · r is three products and two sums: at most 3u × |a| × |r|, or 1.5 ε. The
   two lengths add a relative error of a few u to the bound, which is nothing.
2. **One angle.** [sin t, 0, cos t] with [cos t, 0, −sin t] gives s × c − c × s, two equal products:
   exactly 0.
3. **Up to three turns multiplied out.** `axis` is [ca sb cc + sa sc, sa sb cc − ca sc, cb cc]. Each
   term has at most three factors of 2u, two products and a sum, 9u, and the vector of the terms'
   magnitudes is at most √2 long: 12.8u. `refDirection` is [ca cb, sa cb, −sb], 5u. With 3u for the
   test: 20.8u, or **10.4 ε**.
4. **Two angles 90 deg apart.** An author may write the second axis with its own angle, 90 deg
   on. Rounding then turns one axis against the other, by an amount that grows with the angle. For
   angles up to A rad, two literals in degrees are each off by uA as a decimal and by uA after the
   factor π/180: 4uA together, or 2A ε. With 0.8 ε for 90 deg itself, 2 ε for the trig and 1.5 ε for
   the test: **2A + 4.3 ε**, so 17 ε within one turn and 256 ε at A = 125.8, 20 turns. A sum
   `t + 90 deg` rounds once, whatever t is, at most A / 2 ε, for 7.5 ε within a turn and 67 ε within 20.
   This covers no other computed angle. One multiplication per angle, such as `26 * 271.27 deg`, makes
   it 3A + 4.3 ε, which is 382 ε at 20 turns, and more operations add more:
   `3 * (3 * 638.2 deg)` and `5 * (9 * 129.64 deg)` are 90 deg apart in decimals, about 16 turns out,
   and their axes are 280 ε off, past the bound.
5. **Composed frames.** Taking both axes through a frame rounds each by at most 3√3 u, 10.4u
   together. The frame's own axes are not exactly orthonormal: its lengths differ by at most 13.4u
   about their middle, x̂ · ẑ by 19.8u and its two other products by 5.7u. Each frame therefore adds at
   most 49.3u, or 24.7 ε, to the 9.9 ε of the first. n frames of case 3 reach at most
   9.9 + 24.7 (n − 1) + 1.5 ε: **234 ε for 10 frames**.

Case 5 matters to a definition that is given a composed frame's axes, for example copied from a
stored `usd::xformop`. The evaluator tests the axes a frame states and never those of a composed frame,
so nesting depth cannot make a definition fail.

No fixed bound accepts every angle: at A = 1000 turns case 4 alone gives thousands of ε.

**Projected axes.** A `refDirection` can also be made from an "up" vector p, as p − (p · a) a. When p is
nearly parallel to a, the terms almost cancel and what is left is mostly rounding, so the frame can be
refused. With p at 0.1 deg from a, 32 to 49 % of such frames failed in two searches, and at 0.01 deg
over 90 %. A single cross product p × a fails later: none at 0.1 deg, 21 to 32 % at 0.01 deg. The
construction is ill-conditioned there, so this is no reason to widen the bound. An author should pick an
up vector well away from the axis, or cross twice: no (a × p) × a was refused in 20,000 frames at 0.01 deg.

## What the search found

`spec/tools/frame-axes.mjs` evaluates the test with the reference tools' port of the pinned `sin` and
`cos` over 3.6 million angles on a grid of 0.0001 deg, 3 million fixed pseudo-random pairs and
triples, and 50,000 chains of 64 frames. It gives the same figures on every run. The review of this
note wrote a search of its own, which climbs from random starts. It found worse turns to repeat; they
are now fixed cases of the tool.

| Frames | Worst found, ε | Derived ceiling, ε |
|---|---|---|
| one angle | 0 | 0 |
| two turns multiplied out | 1.00 | 10.5 |
| three turns multiplied out | 1.25 | 10.5 |
| t and `t + 90 deg`, within a turn | 3.00 | 7.5 |
| two literals 90 deg apart, within a turn | 5.00 | 17 |
| 10 frames composed, all different | 6.06 | 234 |
| 10 frames composed, one turn repeated | 11.75 | 234 |
| 64 frames composed, all different | 11.75 | none |
| 64 frames composed, one turn repeated | 59.0 | none |

Repeating one turn adds errors of one sign, so the skew grows with the number of frames, by under 1.2 ε
each. The 59.0 ε chain is a vector in [transforms.json](../../spec/vectors/transforms.json). The search
covers one turn, the range of the reference tools' trig. The review went further: within 20 turns it
found 25 ε for t and `t + 90 deg`, 168 ε for two literals, and 232 ε for angles of one multiplication
each. It also found 1.79 ε for three turns about other axes, 5.0 ε for a rotation about any axis and 5.9
ε for a quaternion. `rust/param/tests/frames.rs` evaluates cases 3 and 4 through the expression language
at 2,000 angles within 20 turns either way.

Of 20,000 frames of case 3 rounded to a fixed number of decimals, all pass at 14 or more, 83 % at 13
and 11 % at 12. At 14 decimals the rounding moves the axes by at most 78 ε together, so all pass.

## Same verdict on every target

The test uses only `+`, `×`, `sqrt`, an absolute value and a comparison, each IEEE 754 operation in
the order the spec writes. Both sums of squares are normal, so each length lies between 2^-511 and 2^512
and their product between 2^-1022 and the largest number. Four vectors change their verdict if a
fused multiply-add or another order of the sum is used, and two if the sums of squares are multiplied
before the root. For the shortest axes the bound itself is subnormal, down to 2^-1066, and is rounded by
at most 1 part in 512. The spec requires subnormals, so the verdict is still the same everywhere; one
vector fails if a target flushes them to 0.

## Alternatives rejected

| Bound | Angle, deg | Why not |
|---|---|---|
| exact 0 (before) | 0 | refuses two of three frames built from three turns |
| 2^-50, 4 ε | 5.1 × 10^-14 | below the 5 ε found for two literals |
| 2^-48, 16 ε | 2.0 × 10^-13 | passes the uncomposed frames of the search, but not the 59 ε of the repeated chain, and is below the derived ceiling for two literals within a turn |
| 2^-46, 64 ε | 8.1 × 10^-13 | covers what was found, but by a factor of only 1.08 for 64 frames; the derived ceiling allows 3 frames |
| 2^-40, 4,096 ε | 5.2 × 10^-11 | also harmless, but no case needs it. It would accept most axes written to 12 decimals |
| 10^-9 or a visible angle such as 0.001 deg | 5.7 × 10^-8 and up | would hide authoring errors, and is no longer a bound on rounding |

The cost of a bound that is too tight is a valid definition that fails at some angles only. The cost
of one a little too wide is a lean below any baked digit. That is why the choice is the smallest power
of two that covers ten composed frames by derivation, rather than the smallest that passes the search.
