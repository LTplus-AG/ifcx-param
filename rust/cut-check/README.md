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

The answer comes from `src/solid.rs`. A host and its openings are convex solids, given by planes, and a point is in the result when it is in a solid of the host
and in no opening. Compared are:

* points all over the box of the host and close to every face, by the winding number of the result;
* both sides of every triangle of the result, one of which is inside and one outside, so a skin between two openings is found;
* that the result is closed;
* its volume and its box, from the host taken apart along the planes of the openings.

The bounds follow from the kernel, which may move a corner by 8 cells of its grid, 7.6 x 10^-6 m, once for a corner and once for the face it goes to, and
from the rounding of stored points. They are in `src/lib.rs`.

```sh
cargo test --locked --manifest-path rust/cut-check/Cargo.toml -- --nocapture
```

The seed is fixed, so every run has the same cases. A failure prints the seed and the number of each scene. `CUT_CHECK_SEED` sets another seed,
`CUT_CHECK_SCENES` how many scenes, and `CUT_CHECK_ONLY` the one scene to run.
