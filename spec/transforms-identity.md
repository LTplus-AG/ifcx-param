# Transforms and generated identity

M0 deliverable 9 ([implementation plan](../docs/implementation.md#m0-specification-deliverables)).
This file is normative for v1.0 in the sense the [spec sketch](../docs/spec-sketch.md) gives Part 1.
It fixes how frames place geometry, what a reflection does to each record kind, and the bytes
behind a generated child's name, path and GlobalId. The ops are in the
[Op catalogue](ops.md). Points still open are in
[Annex C](../docs/spec-sketch.md#annex-c-open-items). Arithmetic is binary64 as
[Types and numerics](types-numerics.md#binary64-arithmetic) says, each operation in the order written.

## Frames

A frame is `{origin, axis, refDirection}`: in an op's `at`, `origin` is a `list` of three lengths,
and `axis` and `refDirection` are each a `list` of three dimensionless numbers (integers or
dimensionless quantities); any other dimension is a load error. The 2D `at` of a 2D op (1.1) is
in the sketch's [View cut and authored 2D](../docs/spec-sketch.md#view-cut-and-authored-2d).

A frame may be written as one expression from 1.2, the first release with a value that is a frame
(`frameAt`). In an earlier document that is a load error at the `at` or `frame`, whatever the
expression (Annex C item 149).

**Defaults.** An op without `at` is placed in its parent frame. An `at` with only `origin` keeps the
parent frame's axes. Every member of a frame is optional (Annex C item 72), but `axis` and `refDirection` come
together: a frame (an `at`, a port `frame` or a datum `frame` (1.3)) that gives only one of them is a load error.

**Validity.** With a the evaluated `axis` and r the evaluated `refDirection`, each of these is an
evaluation error of the instance: a sum of squares (v0 × v0 + v1 × v1) + v2 × v2, for v = a or
v = r, that is not a normal finite binary64 (zero, subnormal or infinite); and axes that are not
orthogonal within the bound, which are those that fail

|a · r| ≤ 2^-44 × (|a| × |r|),

with a · r = (a0 × r0 + a1 × r1) + a2 × r2 and each length |v| = sqrt((v0 × v0 + v1 × v1) + v2 × v2),
all computed on the evaluated vectors, before normalisation. The bound is 256 ulps of 1 (2^-52),
counted against the product of the two lengths, so it is an angle: the axes may be 2^-44 rad, about
3.3 × 10^-12 deg, from a right angle, whatever their lengths. |a| × |r| neither overflows nor
underflows, as both sums of squares are normal. Where it is below 2^-978 the bound is subnormal and is
itself rounded, by at most 1 part in 512.

The bound is there because `sin` and `cos` round. It accepts:

* the axes of up to three turns multiplied out, and those of up to ten such frames composed;
* one axis at an angle t and the other at `t + 90 deg`, or each at its own `deg` literal, 90 deg
  apart, within 20 turns either way;
* unit axes written to 14 decimals or more.

Two angles that are each computed, such as `3 * (3 * 638.2 deg)` and `5 * (9 * 129.64 deg)`, can round
further apart than the bound allows, though they are 90 deg apart on paper. The
[research note](../docs/research/12-frame-axis-bound.md) derives these figures and measures them.
A frame's own axes are tested, never a composed frame's. The maintainer decided the bound on 2026-12-22 (Annex C
item 35).

**Axes.** With |v| as above, v̂ is (v0 / |v|, v1 / |v|, v2 / |v|).
Local z is ẑ = â, local x is x̂ = r̂, and local y is

ŷ = ẑ × x̂ = (ẑ1 × x̂2 − ẑ2 × x̂1, ẑ2 × x̂0 − ẑ0 × x̂2, ẑ0 × x̂1 − ẑ1 × x̂0).

Every frame is therefore right-handed, and every v1.0 placement is a rotation and a translation;
no v1.0 op reflects. The [plane of a `mirror`](#mirror-planes) (1.1) is the one entry of `frames` that does.

**Matrix convention.** Points are column vectors. A frame is the matrix whose columns are x̂, ŷ, ẑ
and o, the origin, acting on (p0, p1, p2, 1). No matrix product is formed: a local point p is taken
to its parent frame coordinate by coordinate, for i = 0, 1, 2, as

p′i = ((oi + p0 × x̂i) + p1 × ŷi) + p2 × ẑi.

When the axes are object axes, possibly negated, one term is a signed coordinate and the others are
zeros, so p′i is that coordinate plus oi in one rounding.

**Composition.** Frames apply to each point in turn, innermost first: the op's own `at`, then the
`at` of each enclosing `group`, `switch` and `repeat`, then, for the ops of a nested definition that
is not shared, the `use` op's `at` and the frames around it, out to the object frame. A profile
point (u, v) is the point (u, v, 0) of the frame of the `extrude` or `revolve` that holds it. A
profile op's own `at` applies first, in the profile plane, before the frame of the `extrude` or
`revolve` and those around it (Annex C item 54; [Profile frames](#profile-frames)).

**Composed frames.** Where a whole frame is carried outwards, as for a generated child's placement,
the frame (o, x̂, ŷ, ẑ) is taken through each enclosing frame F in turn, innermost first, with no
renormalisation and ŷ carried, not recomputed. It becomes (F(o), R(x̂), R(ŷ), R(ẑ)): the origin as a
point by the rule above, each axis as a direction,

R(v)i = (v0 × F.x̂i + v1 × F.ŷi) + v2 × F.ẑi.

**Stored placement.** A shared `use`'s generated child is placed by its composed frame, from the
`use` op's `at` out to the frame of its parent node ([Generated identity](#generated-identity)); its
geometry is in its own object frame. A writer stores that frame as `usd::xformop`
`{"transform": T}` on the child node, relative to the parent node. T is row-vector, the transpose of
the column matrix above: four rows of four numbers, [x̂0, x̂1, x̂2, 0], [ŷ0, ŷ1, ŷ2, 0],
[ẑ0, ẑ1, ẑ2, 0] and [o0, o1, o2, 1], unrounded, `-0` written as `0`. This is the layout the
[export mapping](../docs/export-ifc4.md#placement-and-geometry) reads.

Example: `handle:sash1` in [casement-in-wall.ifcx](../docs/examples/casement-in-wall.ifcx) has the
group origin (0.06, 0.11499999999999999, 0.06) around the `use` frame with origin
(0.6199999999999999, 0.060000000000000005, 0.54), axis (0, 1, 0) and refDirection (1, 0, 0), and so
`[[1,0,0,0],[0,0,-1,0],[0,1,0,0],[0.6799999999999999,0.175,0.6000000000000001,1]]`; the first case of
`placements` in [vectors/transforms.json](vectors/transforms.json) holds it. In the example the
handle is drawn by a `place` (1.1) in that group; a `place` without `at` adds no frame.

**Rounding.** Only baked mesh points are rounded, once, in object coordinates
([Meshes](ops.md#numbers)). Records, port frames included, hold the unrounded values.

### Profile frames

A profile op's `at` is a frame like any other v1.0 `at`, its `origin` a list of three lengths, with
the defaults and validity above. It places the outline within the profile plane (Annex C item 54),
so it must keep that plane: the z of `origin`, the x and y of `axis` and the z of `refDirection`
are each exactly 0, either zero. The test runs on the evaluated members, after the frame's own
validity tests; failing it is the evaluation error `profileFrame` at the first of `axis`, `origin`
and `refDirection` that fails. The `refDirection` is tested although a · r = 0 nearly implies it: a
product can underflow to 0, and the bound accepts a small z, such as 1e-17.

The test is exact, so write a flip with an exact −1, as `axis` [0, 0, −1]. A half turn computed from
an angle, `axis` [0, sin t, cos t] with t = 180 deg, is `profileFrame`: sin t is not 0 in binary64.

What stays is a translation in the plane, a rotation about its normal (`axis` along +z) and
turning the profile over (`axis` along −z). A frame turned over is still right-handed, but within
the plane it reflects the outline, so the order of the outline's points is reversed
([Placed outlines](ops.md#placed-outlines)) and the faces still point outward.

The frame is in the profile record, as its member `frame`, and not in the solid's `frames`
([Procedural records](hashes-records.md#procedural-records)).

## Reflection and winding

Winding is the order of a triangle's indices. Only meshes have one; a profile's point order never
matters ([Outlines](ops.md#outlines)), turned over by its own frame or not ([Profile frames](#profile-frames)). A reflection of a solid arises only from `mirror` (1.1), through its
[plane](#mirror-planes). What is under an odd number of planes is reflected, and each record kind changes as below.
Under an even number the planes give a turn or a move, and nothing in the last column applies.

| Record kind | Winding and handedness in v1.0 | Under a reflection (1.1) |
|---|---|---|
| Baked mesh of procedural records | counter-clockwise seen from outside ([Assembly](ops.md#assembly)) | each point reflected before rounding; each triangle (a, b, c) written (a, c, b) |
| Generated child of a mirrored `use` | placed by its composed frame, a rigid one | `handedness` switches sides. The child is placed at the reflected frame with local x negated, so its placement stays rigid. Its mesh from procedural records is baked mirrored: in its own object frame each point's x is negated before rounding, and each triangle (a, b, c) is written (a, c, b). So is a supplied mesh in it. |
| Supplied mesh | as published, kept | as a baked mesh: each placed point reflected before rounding, each triangle (a, b, c) written (a, c, b) (provisional, Annex C item 51) |
| Procedural record (profile, solid, boolean) | right-handed frames; outline order normalised | unchanged, with the plane as an entry of `frames`. A kernel gets the operands reflected and facing outward |
| Port frame in the derived record | as evaluated, in the object frame | of a mirrored child: `origin`, `axis` and `refDirection` each with x negated, in its own object frame |

## Mirror planes

A `mirror` (1.1) has a `plane`, an object with exactly one of `x`, `y` and `z`, a length c: the plane on which that coordinate
is c. It lies in the frame of the `mirror` op, so after its own `at`. Another count of members is a load error, and so is a
plane written as an expression, as no expression of v1.1 gives one. These rules are provisional
(Annex C item 4).

**As a frame.** What a `mirror` draws has the plane as one entry of its `frames`, `{"mirror": {"x": c}}`, between the frames of the
op drawn and the `at` of the `mirror`. It takes the coordinate p of that axis to (2 × c) − p and leaves the
other two as they are; a direction gets that component negated. 2 × c is exact unless it overflows, so a point is rounded once.

**Composed frames.** A frame carried through a plane has its origin taken as a point and its three axes as directions. Under an
odd number of planes the result is left-handed, and no placement holds such a frame.

**A mirrored `use`.** A `use` under a plane is evaluated with the other `handedness`: `mirrored` where the definition around it reads `normal`, and
the reverse, for each plane. So a `use` in a mirrored child that is itself mirrored reads `normal`.

* One that is not shared merges its geometry in, with the plane in the `frames` as for any op.
* One that is shared and under an odd number of planes gives a mirrored child. It is placed at its composed frame with local x negated, which makes the frame right-handed again.
  To make up for it, all it draws is reflected through x = 0 of its own object frame: each record
  ends its `frames` with `{"mirror": {"x": 0}}`, each port frame is reflected, and the children it generates are placed
  through that plane as through any other. That last plane is the plane of no op, but a frame of each record of the child, so `limitFrames` counts it there.
* An `element` is placed as a shared `use` is, its records, and the children in it, included. Its expressions are those of the definition around it, so they read the `handedness`
  that one reads, and only a `use` in it reads the other.
* A `handedness` that a flex case or an instance binds is a value that expressions read. It reflects
  nothing. The generated record stores `context.$mirrorX: true` exactly when its own geometry is reflected.
  A reader applies that plane only for this flag, including when a 1.1 parent places a 1.0 child.
  It binds the stored `handedness` independently. A 1.0 placement never adds the flag.

**Example.** A `mirror` with the plane `{"x": "= 1 m"}` of a shared `use` with the origin [0.25, 0, 0]: the composed frame has the origin
[1.75, 0, 0] and the x axis [−1, 0, 0], and the child is placed at [1.75, 0, 0] with the x axis [1, 0, 0]. A point at x = 0.5 of its
definition is baked at −0.5 and so lies at 1.25 in the parent, which is 2 × 1 − (0.25 + 0.5).

## Generated identity

Every `use` op, and `element` (1.1), has a required `id`.

**Address.** A generated child's parent node is the nearest node that encloses its op: the
top-level instance, or a shared generated child, or the child of an `element` (1.1). Its address is a list of steps from that node: one
step for each enclosing `use` that is not shared, outermost first, then one for the op itself. A
step is an op id and the keys of the `repeat`s that enclose that op within the definition holding
it, outermost first.

**Keys.** A key is the evaluated `key` of a `repeat`, a string (Annex C item 58). A
key outside `[A-Za-z0-9_.-]{1,64}` is an evaluation error. Op ids follow `[A-Za-z][A-Za-z0-9_]*` (Annex C item 46). Both
are ASCII and neither contains `/`, `:` or `~`.

**Use site.** The steps joined by `/`, each step written as its op id then `:` and a key for each of
its keys, outermost first: `handle:sash1`, `post:r1:c2`, `leaf:left/handle:h1`. The use site is
relative to the parent node; which use sites `sourceHash` and `dependencies` list is in
[Hashes and records](hashes-records.md#sourcehash).

The address of a child in an element starts at the element, so a shared `use` `bracket` in the element `tread` of `flight` has the
use site `bracket` and its parent node is the child `tread`. A list of an instance that names use sites runs through its elements: there
it is `flight/tread/bracket` (provisional, Annex C item 4).

**Child name.** The use site with each `/` replaced by `~`, so it never contains `/`:
`leaf:left~handle:h1`. The child sits under this name in its parent node's `children`.
If two children need the same name, including a baked child and a generated child, the writer refuses the write
and reports the parent and the name. This is a check on the actual edges at write time. The definition still loads.

**Path.** The child's path is UUIDv5(identity namespace, N), where N is the UTF-8 encoding of the
parent node's path followed, for each step, by `/` and its op id and then `/`
and each of its keys:

```text
aad3cf1a-bd58-4c55-825a-21ebfacaa264/handle/sash1
<parent path>/leaf/left/handle/h1
```

The parent node's path is taken as the file writes it. A generated path is written in the RFC 9562
form, 32 lowercase hex digits in groups of 8-4-4-4-12, and a child of a generated child takes that
string as its parent path. Within one parent node the definitions fix which segments of N are op
ids and which are keys, so two addresses never give one N.

**UUIDv5** follows RFC 9562 section 5.5: SHA-1 over the 16 bytes of the namespace followed by N; the
first 16 bytes of the hash, with the high nibble of byte 6 set to 5 and the two high bits of byte 8
set to 10. The identity namespace is `6694cf7f-4e93-5e1a-b699-8a6a365d411b`, which is UUIDv5(URL
namespace `6ba7b811-9dad-11d1-80b4-00c04fd430c8`, `urn:ifcx-param:identity:1`).

**GlobalId.** The IFC GlobalId is the path's 128 bits, most significant first, in 22 characters of
the IFC base-64 alphabet `0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$`: the
first character holds the top 2 bits, each later one 6 bits. The all-zero path gives
`0000000000000000000000`, the all-one path `3$$$$$$$$$$$$$$$$$$$$$`.

**Example.** `handle:sash1` in [casement-in-wall.ifcx](../docs/examples/casement-in-wall.ifcx) has
parent path `aad3cf1a-bd58-4c55-825a-21ebfacaa264`, path `c79d1f0d-8531-5a03-ac5b-b70f4e291478` and
GlobalId `37dHyDXJ5Q0wnRjmzEAHHu`.

**What adds to identity.** `group`, `switch`, `place` (1.1) and `mirror` (1.1) add nothing; a
`repeat` adds its key to the steps inside it. A `use` that a `place` or `mirror` draws has the address of the place where
it is written, with the keys of the `repeat`s around that place. A shared `use` nested in two non-shared uses therefore
gets two paths and two GlobalIds. Two equal keys within one `repeat` are an evaluation error, and so
is placing one `use` twice (1.1), shared or not, which gives a duplicate address: `duplicateKey` at the `id` of the
`use` where it is evaluated the second time. The paths of embedded documents
and baked nodes are in the sketch's [IFCX carrier](../docs/spec-sketch.md#ifcx-carrier) and
[Hashes](hashes-records.md).

## Vectors

[vectors/transforms.json](vectors/transforms.json) holds frames with the axes and transformed
points they give, frames composed innermost first, mirror planes among them, stored placements (a signed zero written as
`0` and those of mirrored children among them), and invalid frames. The orthogonality bound has cases on both sides: the bound and
the double after it, in both signs; long and short axes; the worst frames of the search in
`spec/tools/frame-axes.mjs`; and frames that a fused multiply-add, or another order of the sum, would
judge the other way.
[vectors/identity.json](vectors/identity.json) holds the namespace, use sites, child names, path
preimages, paths and GlobalIds, malformed keys, and GlobalIds of edge paths. Numbers whose binary64
value matters are strings in shortest round-trip form. `spec/tools/vectors.mjs` regenerates and
checks both; [README.md](README.md#checks) says how. `tools/check-resolution.mjs` checks two
more in [vectors/resolution.json](vectors/resolution.json): `frame-axis-underflow` and
`frame-axis-subnormal`, evaluated axes whose sum of squares underflows to 0 or is subnormal.
