# Cut check

Random hosts and openings, cut by `ifcx-param` with the kernel of ifc-lite, and compared with an independent answer.
CI runs it in the job `cut-check`. It is not published.

The kernel is `ifc-lite-ifcx-kernel` 41.0.0 over `ifc-lite-geometry` 41.0.0, both from crates.io under MPL-2.0. `Cargo.lock` is
committed and CI builds with `--locked`, so every run tests the same kernel. The adapter implements the `Kernel` of `ifcx-param` 0.6.0, so
that release is in the lock file too, and `src/lib.rs` hands the meshes over.

`tests/parts.rs` cuts walls of one to three layers in one or two parts, some with a second leg: turned, mirrored, with sloping tops and
mitred ends. Each has one to four openings of 3 to 12 corners, tapered, with sloping ends, as niches or through the wall, apart, overlapping,
touching or one in the other. Every third wall has an opening that falls short by construction and must be refused.
`tests/layer.rs` writes files of hosts in hosts, three deep, in which some openings fall short, and looks at every node of the file.
`tests/ordinary.rs` cuts upright walls with one to five rectangular openings in ten layouts, every pair of rectangles on a coarse grid,
and the wall with separate door and window openings from [the plan examples](../param/tests/layer/openings.rs).

The answer comes from `src/solid.rs`. A host and its openings are convex solids, given by planes, and a point is in the result when it is in a solid of the host
and in no opening. Compared are:

* points all over the box of the host and close to every face, by the winding number of the result;
* the place of every triangle of the result: its corners, and the middle of each part that the planes of the host and the openings cut off it, are on the right
  surface, whatever its normal, so a sheet in an opening is found even when a second one the other way round hides it from every sum;
* both sides of every triangle of the result, one of which is inside and one outside, so a skin between two openings is found;
* that no two triangles that face the same way lie over each other, so a sheet on the face that two solids of a host share is found;
* that the result is closed;
* its volume and its box, from the host taken apart along the planes of the openings;
* that the middle of each piece of the host taken apart is in the result, so a small post between openings cannot be missing within what the volume may differ.

The bounds follow from the kernel, which may move a corner by 8 cells of its grid, 7.6 x 10^-6 m, once for a corner and once for the face it goes to, and
from the rounding of stored points. They are in `src/lib.rs`.

A point of the result may be 3.4 x 10^-5 m from the right surface, twice what a face can have moved. The line of two faces that cross at a small angle could
move farther and would then fail. Of the fixed seed no point of a right result is more than 6 x 10^-6 m away. The normal of a triangle less than 1.4 x 10^-4 m high is not looked at, since the rounding
of its corners can turn it by any angle. Its place is.

The check does not see two such thin triangles back to back where both lie on the right surface: they add no edge, no volume and nothing
off the surface. It does not see either:

* a missing piece whose middle is less than 3.4 x 10^-5 m from one of its faces;
* a hollow thinner than about 10^-4 m inside the host that was not cut;
* whether triangles share their points in the list, or four meet at one edge. An edge is judged by where its ends are, and by that it runs as often one way as the other.

`tests/layer.rs` also compares the whole stamp of every host: its entries in order, each with the transform the opening was given and a digest worked out
again from the void in the file, and the code, the message and the marker of every host that is refused.

## What the kernel refuses

With these versions the kernel refuses many cuts whose voids overlap, with `the result is not closed`. It unites voids that meet before it cuts. Where faces of two
voids lie in one plane, look the same way and overlap, each void brings its own triangles for the shared part, and the kernel drops the second copy only when the
triangles are the same. Otherwise both stay, and the surface is not closed. Openings of one family end at the same distance past the wall, so when they overlap,
their ends are such faces.

`refused.json` has three of the smallest such cuts as plain meshes, with the volume of the right result, and `tests/refused.rs` hands them to the kernel.
`wall-1606.json` is scene 1606 of `tests/parts.rs` in the same form. The test lets a kernel refuse it or cut it exactly, and nothing else.

Of ordinary upright walls with one to five openings, of 1,000 for each layout. These are 100 arrangements at random, each in 10 variants: five ways to draw
the wall and its openings, and for each way openings that reach equally far past the wall or not. Variants of one arrangement often fail together, so the numbers are not those of 1,000
independent walls. They compare layouts and kernels, and say nothing of how often real buildings are affected.

| Layout | Refused |
|---|---|
| Apart, each with its own sill and head or all with one | 0 |
| Side by side or one above the other, with a line in common | 0, and 14 of 600 when each void is drawn at an angle of its own: 300 arrangements, 100 for each of three layouts, in two variants |
| Overlapping along the wall, one head | 741 |
| Overlapping along the wall, one sill and head | 730 |
| Overlapping in both directions | 273 |
| One in the other | 236 |

No cut that the kernel made was wrong, here or in the random scenes. The tests accept a refusal only for this reason and only where two voids come within 1 mm of
each other, in an ordinary wall only where two openings overlap or, for the 14 above, share a line, and for the fixed seed only in the scenes they list. The lists and the numbers may get shorter, never longer. A listed scene that is cut fails
the test, so that it is taken off.

```sh
cargo test --locked --manifest-path rust/cut-check/Cargo.toml -- --nocapture
```

The seed is fixed, so every run has the same cases. With another seed the refusals above are counted and do not fail. A failure prints the seed and the number of each scene. `CUT_CHECK_SEED` sets another seed,
`CUT_CHECK_SCENES` how many scenes, and `CUT_CHECK_ONLY` the one scene to run.
