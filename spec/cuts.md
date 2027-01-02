# Cut hosts

Normative for v1.1. How a host keeps the cut of its openings, and how a reader sees whether the cut is still the right one. This is the
contract behind [Hosts and cutting](../docs/spec-sketch.md#hosts-and-cutting) and
[ADR 0009](../docs/adr/0009-object-interface-anchors-ports-voids.md). Cases are in [vectors/cuts.json](vectors/cuts.json).

An **opening** is a child with a stored `Void`. Its parent is a **host**, as is a node with a derived record that has `cuts`. Different parties may write the
two, so neither can rely on the other having been written in the same step.

## The first opening

A reader finds openings from the composed child edges, even on a wall with no record or with a record without `cuts`.
For comparison a missing stamp has no entries. The first opening is therefore **added** and the host is **cut pending**.
This does not establish that the stored body was never cut. The first writer with authority to recut uses the same
rule for `baseKnown` as for any recut.

A reader that recognises the opening or stamp but does not implement 1.1 cutting reports the cut as **unverified**
([ADR 0006](../docs/adr/0006-always-baked-geometry.md)). It must warn that the stored body may lack the opening.
It cannot claim the wall is current or export it as current. A reader that can compare and finds the first opening
reports **cut pending**. In either case it keeps the stored body visible with the warning until it can verify the cut.

## The stamp

The stamp of a host says what its stored `Body` was cut from:

* **`base`**, a member of the [`sourceHash`](hashes-records.md#sourcehash) preimage: an object from the name of each `BodyBase` child to its
  `outputDigest`, `{"BodyBase": "sha256-..."}`. It is absent while `baseKnown` is false.
* **`cuts`**, in the record and in the preimage: one entry `{child, void, digest, transform}` for each void, sorted by `child` and then
  `void`, by UTF-16 code units. `child` is the node path of the opening, `void` the name of its void child, `digest` the `outputDigest` of that
  child, and `transform` the matrix that places the opening in its host, its own `usd::xformop`, or the identity when it has none.

A host with parts has a `BodyBase` child for each `Body` child, with the same [suffix](hashes-records.md): `BodyBase.brick`
beside `Body.brick`. Each part is cut by every void. A part that a cut takes away whole has its `BodyBase` child and no `Body` child.

The `sourceHash` of a plain host, one without a definition, is the digest of
`{"v": "ifcx-param-source/1", "base", "cuts"}`, without `base` while `baseKnown` is false.

## Is the cut current

A reader compares `cuts` with the openings as composed, and evaluates nothing. Two entries are the same void when `child` and `void` are equal.

* A void that only the openings have is **added**, one that only `cuts` has is **removed**, and one in both whose `digest` or `transform` differs
  is **changed**. Numbers of a `transform` are compared as doubles, so `-0` equals `0`, and there is no tolerance.
* Each pair of `child` and `void` occurs once. A repeated pair on either side counts as **changed** once,
  even when the entries agree. No entry can hide an earlier one.
* A host with any of these is **cut pending**.

Comparing paths alone is not enough: an opening that got wider or moved keeps its path.

A host is shown as **current** only when all of these hold:

1. it is not stale itself: its record is that of its present inputs and definition, and `base` names the digests of its stored `BodyBase` children;
2. it is not cut pending;
3. none of its openings is stale.

The third is needed because a party may write the host and not the opening. When a wall gets thicker, its writer recuts it with the stored void, which is still that of
the thin wall. Then every entry of `cuts` matches, and the void does not reach through the wall. The host is right by its own record,
and the opening is the one that is out of date. A reader that cannot tell whether an opening is stale, because it does not have its definition,
says so and does not call the host current.

A host that is not current keeps its stored `Body` in display, clash and quantities, marked as out of date. An exporter refuses it
([ADR 0012](../docs/adr/0012-ifc4-export.md)).

## Recutting

Only a writer with authority over the host recuts it.

1. It reads the host and its openings once, and cuts what it read. If the composed openings repeat a pair of `child` and
   `void`, even with identical entries, the writer MUST refuse the recut with `duplicateCut` at the first repeated pair in
   the order of `cuts`. This check precedes the base check. A repeat confined to the old stamp counts as a change,
   so a writer with a known base can replace that stamp from a composition with unique pairs.
2. **The stamp names what was read**, not what stands in the file when the result is written. When an opening changed in between, the host is then cut pending, which is
   true.
3. With `baseKnown` true, `Body` is `BodyBase` minus every void, in the order of `cuts`. It is never cut from an earlier `Body`, from which
   a void that was removed, moved or made smaller would stay missing.
4. With `baseKnown` false there is no uncut geometry. Added voids are cut from the stored `Body` and join `cuts`. When a void was changed
   or removed, the recut is refused with `baseUnknown`, at the first such void in the order of `cuts`, and nothing is written.
5. `BodyBase`, `Body` and the record are written together or not at all. A cut that does not finish, because a [watchdog or the work budget of the
   kernel](limits.md) ends it or the kernel rejects it, writes none of them, so the stamp never names a cut that was not made. The host stays as it
   was, and out of date.

`baseKnown` is true only when an evaluator made the `BodyBase`, or the writer knows that the geometry was never cut. It does not go from false to true by recutting.

A writer with authority over both writes the opening and the recut host in one step. A writer without authority over the host writes only the
opening. Moving or removing an opening of a host with `baseKnown` false is refused with the same code by a writer that has both, before it writes anything.

## Decisions

Provisional 2027-01-01, in [Annex C](../docs/spec-sketch.md#annex-c-open-items) items 201 to 203:

* **C1.** `base` maps names to digests. One digest cannot say what was cut when a host has parts, as a wall of brick and plaster has already in 1.1, and
  layers add more in 1.2. A single digest now would change every stored hash then.
* **C2.** A host is current only when none of its openings is stale. ADR 0009 defines cut pending by the host's own stamp, which stays as it is:
  this adds a condition for what a reader shows, and no state to the record.
* **C3.** With `baseKnown` false an added void is cut from `Body`, and nothing else is. ADR 0009 refuses only moving and removing.
