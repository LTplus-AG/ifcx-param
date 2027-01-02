# Cut hosts

Normative for v1.1. What an opening takes away from its host, how a host keeps the cut of its openings, and how a reader sees whether the cut is still the right one. This is the
contract behind [Hosts and cutting](../docs/spec-sketch.md#hosts-and-cutting) and
[ADR 0009](../docs/adr/0009-object-interface-anchors-ports-voids.md). Cases are in [vectors/cuts.json](vectors/cuts.json).

An **opening** is a child with a stored `Void`. Its parent is a **host**, as is a node with a derived record that has `cuts`. Different parties may write the
two, so neither can rely on the other having been written in the same step.

## Voids

`interface.voids` maps an id to what the product takes away from its host: one op, or a list of ops. Its field paths are
`#/interface/voids/<id>` for one op and `#/interface/voids/<id>/<i>` for those of a list. An op in a void is an op of a representation entry, with
these differences:

* It has no `material` and no `part`, at any depth, and it is no `mesh`, `use` or `element`. Each is a load error, at the member or at the `op`.
* The ops of one void are a scope of their own for `of`. Their ids are those of the definition, like all others.

**Evaluation.** Every void is evaluated whatever the [bake profile](../docs/spec-sketch.md#ifcx-carrier) asks for, after the last representation
entry and before the envelopes, in id order by UTF-16 code units. A void is in no body key and not in the effective bake profile.
A `use` that is not shared takes no void of the definition it uses; a shared child has its own.

**Child.** A void is baked as one child of the occurrence. A definition that declares one void names it `Void`. One that declares several names each
`Void.<id>`, also when only one of them draws something, so that a name does not depend on a value. The child is invisible, has empty `inherits` and is in
`outputDigest`. A void that draws nothing has no child and cuts nothing.

**One solid.** The records of a void are not stored side by side as those of a representation are. Two or more that are not empty become one solid
by a single kernel `union` in record order, whose failure is at the path of the void. One record is stored as it is, without a call. So the stored mesh
of a void is always one operand.

**`cutOut`.** A definition declares a void instead of a `cutOut` envelope. A `cutOut` in a definition that declares a void is a load error at its
`kind`. A 1.1 definition with a `cutOut` and no void loads and cuts nothing, as in 1.0; a tool advises to declare the void.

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
  A stored list in which an entry does not come after the one before it is no stamp: it is [`recordShape`](hashes-records.md#record-shape) at `/cuts`
  in the record of an instance, and in every record it makes the host [cut pending](#is-the-cut-current).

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
* An entry of `cuts` that does not come after the entry before it, by `child` and then `void`, counts as **changed**. The composed openings may
  be read in any order.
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

An opening can have neither a result nor a `failed` marker. It is then not finished, and the file does not say why. Its void is missing, and no entry of
`cuts` shows that, so a reader warns at the host that an opening may be missing in it.
An occurrence without a result of its own may hold openings that have one. It is not finished, and a reader says that they are not cut from it.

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

## The cut

The cut takes the **stored** meshes: the `BodyBase` of each part, or its `Body` while `baseKnown` is false, and the void of each opening. Nothing is
evaluated again, so a writer that has only the file cuts as the one that made the host does. With no opening, `Body` is the mesh of `BodyBase` byte
for byte, and no kernel is needed.

Before building a stamp, the writer counts the canonical bytes of its `cuts` array, with each path counted for every void.
Over 4,194,304 bytes the host fails with [`limitCutBytes`](limits.md#the-table). A number that is not finite has no canonical bytes and counts none; its
opening is refused below with `voidPlacement`. For scale, 10,000 openings with one void each
and 400 bytes per entry, including its separator, use at most 4,000,002 bytes including brackets. A typical UUID, a short void name,
a SHA-256 digest and an upright placement fit in 400 bytes. The limit applies to one host, not the building.
A pair of `child` and `void` given twice is then refused with `duplicateCut`, as in a [recut](#recutting).

Before a writer makes a cut that it stamps, it checks each `digest` against the output digest of the void mesh as it is stored,
invisible and without inherited material. It does so between steps 2 and 3, so the limits bound what it hashes. A mismatch refuses the cut.

Parts are taken by name, by UTF-16 code units, in every step. The steps are in this order. Everything in 1 to 4 is done before the first kernel call, so a cut that is refused there costs no kernel work.

1. **Placement.** The opening stands upright in its host. Its `transform` turns about z and moves, and nothing else: the third row is
   `[0, 0, 1, 0]`, the third column is 0 elsewhere, the fourth column is `0, 0, 0, 1`, all exactly, and the three
   numbers of its translation, the first three of the fourth row, are finite. With the first two rows `[a, b, 0, 0]` and
   `[c, d, 0, 0]`, each of `|sqrt(a*a + b*b) - 1|`, `|sqrt(c*c + d*d) - 1|` and `|a*c + b*d|` is at most 10^-6, and `a*d - b*c` is above 0. Any other is `voidPlacement`, at the first such opening in the order of `cuts`. A mirrored opening needs no reflection here:
   its stored void is mirrored already.
2. **Limits.** The pairs of triangles, those of the parts times those of the voids, are at most 20,000,000, else `limitCutPairs`. The points of every part
   and void count once towards the vertices of `limitOutput` ([Limits](limits.md#the-table)). A part or a void without a triangle is in no pair and is left
   out of the steps after this.
3. **Overshoot.** Every void is placed, with the [point formula of a frame](transforms-identity.md#frames) and no rounding, and tested as below.
4. **Operands.** Each part is taken apart into its connected solids, since the records of a part are stored side by side: triangles that share a point of
   the list are connected. When each has every edge once in each direction and a positive volume, each is cut by itself, in the order of their first
   triangles. Otherwise the part is one operand as a whole. A void reaches a solid when their axis-parallel boxes share more than a face. The points
   of every operand of every call then count towards `limitOutput`, a void as often as it is an operand. Before they do, the
   [work of all calls](limits.md#counting-the-work-of-a-cut) is counted, and over 40,000,000 units the host fails with `limitCutWork`. It then
   counts towards the work of the file.
5. **Calls.** A solid that a void reaches is the first operand of one `difference`, and the voids that reach it are the others, in the order of `cuts`. A solid that none
   reaches stays as it is. What the kernel gives is checked and counted as the [result of a boolean](limits.md#counting-a-mesh) and then rounded. The solids of a part are
   joined in their order. A part that no void reaches keeps its mesh byte for byte.

A kernel that rejects a call is `kernelBoolean` at the host. One whose work budget ends leaves the host as it was, pending. Either way nothing
of the host is written but the failure, as for any instance that fails.

What a cut reads and makes also counts towards the vertices of the [file](limits.md#watchdogs-and-per-file-limits), each number before its points are
made. When that limit or the one on the work of cuts ends the cut, the host is pending and so is each host after it that an opening still has to cut.

### Which host is cut, and when

An opening is a child occurrence of its host, or a child that the host itself generates, as a shared `use` does. Both cut it alike, in one stamp: `child` is the node
path of either, and the `transform` of a generated one is that of its node.
Several hosts may share an opening occurrence only when they give it the [same context](context.md#host).
Different local view cuts or different declared host bindings are `openingContext` at the opening, in either file order.

Only its generating product may host a generated opening. When a supplied `children` edge of an occurrence or plain node
names such an opening, even one generated several levels down, the writer refuses the file with `generatedOpening` at that host, the first by path in
UTF-16 code units where there are several. A generated child whose void draws nothing has no stored `Void`, so it is no opening and this does not apply to it.

A writer of a file settles its hosts **from the inside out**. A host can be an opening itself, as a window with a vent in it is, and only when it is cut is it known
whether the file holds its void:

1. It evaluates every occurrence first. Then it cuts each host after the openings in it, and a generated host before the one that generates it.
   An occurrence that is a host only by the openings it generates is cut when it is evaluated. The others follow in the
   [order of evaluation](limits.md#watchdogs-and-per-file-limits), each after those of its openings that are hosts too, which are taken by path. This order
   decides which hosts are left when a limit of the file ends the cuts.
2. What becomes of the host of an opening without a result depends on why it has none:
   * The opening is **not finished**: it has neither a result nor a `failed` marker, whatever the reason. It can be pending, since a limit of the file, a watchdog or the work
     budget of a kernel ended its evaluation or its own cut, or since it waits for something else. Or the evaluator does not support something in it, as in a slot candidate.
     It may still take something away from a host that is cut, so that host is pending too. This comes before anything of its cut is looked at.
     A writer says so at the host, once, and names the first such opening by path, in UTF-16 code units. Where a limit of the file has stopped the evaluation, it names [that limit](limits.md#watchdogs-and-per-file-limits) instead. Other hosts are not affected.
   * The opening **failed** and has the marker: its evaluation or its own cut was refused, and doing it again changes nothing. It has no void in the file, cuts nothing and is in
     no stamp. Its host is cut by the others. The message is at the opening.

   A host that is not cut, as listed below, has the same result whatever its openings have. It keeps it when an opening in it is not finished, and when a limit
   of the file or a watchdog ends the evaluation after its own. So does a host in which no opening is left to cut it, since all failed or take nothing away.
3. A host that cannot be cut has no result. The openings in it keep theirs. When a generated host cannot be cut, the instance that generates it has no
   result.
4. Openings that are in each other are refused, at one of them, before anything is evaluated.

These hosts are **not cut**. A writer that leaves one whole although it has an opening with a void, or one that is not finished, says so at its node, every time:

* a node that is no occurrence, a plain host, unless the writer has authority over it and recuts it as [above](#recutting);
* an occurrence of a 1.0 definition, whose record has no `cuts`;
* an [`element`](ops.md#child-elements) with an opening in it;
* a host with no `Body` of its own, where there is nothing to cut.

A cut host may draw other nodes, an `element` or a shared child that is no opening. The cut of the host does not reach them, and a writer says so at each
that draws something, whether or not an opening reaches it. A host that is not cut has openings and no stamp, so a reader shows it as cut pending.

### Overshoot

A void has to reach past the host at a face it opens. A face of the void that lies on a face of the host leaves it to rounding whether a skin of the host
stays, and a kernel need not take such operands. So where a face of a void lies along and over a face of the host, it is at least 1 mm from it at every
point, on either side. Otherwise the cut is refused with `voidOvershoot`, at the first void in the order of `cuts` and then the first part by name, by UTF-16 code units.

The test is made for each triangle `v` of a placed void and each triangle `h` of a part, those without an area left out. With `n` the unit normal of the host triangle `h`
and `m` the unit normal of the void triangle `v`, `v` falls short at `h` when all of these hold:

1. **Along.** `v` rises over `h` by at most 1 in 10: `|n x m| <= 0.1 * |n . m|`.
2. **Over.** Seen along `n`, the two share a convex polygon in the plane of `h` that is wider than 0.00002 m. Its width is the least distance between two
   parallel lines that hold it, one of which runs along an edge of it.
3. **Near.** At some point of that polygon the distance between `h` and `v` along `n` is below 0.000998 m. The height of `v` over `h` is linear
   there, so `v` passes only when its height is at least that at every corner of the polygon, or at most the negative of it at every corner.

Where the numbers come from:

* **0.000998 m** is 1 mm less 2 x 10^-6. A stored coordinate is off by at most 0.5 x 10^-6, so a stored point by at most 0.87 x 10^-6 in any direction, and a
  point between the corners of a triangle by no more. Two surfaces make 1.74 x 10^-6. So a void drawn 1 mm past a face passes whichever way the
  face looks, and one drawn 0.99 mm past it does not. This holds because the distance is taken only where both triangles are. The plane of a
  rounded triangle can be off by any amount past its corners.
* **1 in 10** parts the end of a void from its sides. A side crosses the faces it opens, and a point of the host next to it is as near to it as one likes, which
  is right. A face that rises by more than 1 in 10 is within 1 mm of the surface over a strip of at most 10 mm on each side of where it crosses, so what it
  leaves is an edge and no skin. The splayed reveal of a window and the head of an opening under a pitched roof are such sides.
* **0.00002 m** keeps out faces that only touch at an edge, whose shares are as wide as a rounding.

It holds at every face: at the foot of a wall for a door, and where two parts of a host meet for a niche that ends there. It says nothing of a void that
ends well inside its host. That is a niche, or a hole made for a thinner wall, and the opening is then stale.

An authoring tool has no host to measure. It checks the opening at its defaults and in its flex cases that supply the host.
A tool that samples cases MUST report the range it checked and how many cases there are. The reference tool checks the first eight cases
and the defaults. It looks at each void along the axes on which
it grows with a length that the definition reads of its host, as `host.thickness`. It warns of one that is less than 2 mm deeper than that length, which
cannot be 1 mm past both faces, and of one that ends less than 1 mm from 0 or from that length, where a host that starts at the origin has its faces. It is a
warning and no error, since where the host stands is known only to the file.

## Decisions

Provisional 2027-01-01, in [Annex C](../docs/spec-sketch.md#annex-c-open-items) items 201 to 212:

* **C1.** `base` maps names to digests. One digest cannot say what was cut when a host has parts, as a wall of brick and plaster has already in 1.1, and
  layers add more in 1.2. A single digest now would change every stored hash then.
* **C2.** A host is current only when none of its openings is stale. ADR 0009 defines cut pending by the host's own stamp, which stays as it is:
  this adds a condition for what a reader shows, and no state to the record.
* **C3.** With `baseKnown` false an added void is cut from `Body`, and nothing else is. ADR 0009 refuses only moving and removing.
* **C4.** The child names go by the voids a definition declares, not by those it draws. The entries of `cuts` are compared by name, and a second void
  that is switched on would otherwise rename the first and show it as removed.
* **C5.** The solids of a void are united when it is baked. A reader that recuts with stored voids has only their meshes, and overlapping shells in
  one mesh are no operand a kernel has to take.
* **C6.** `cutOut` is refused only beside a void. Refusing it in every 1.1 definition would refuse files that released readers take.
* **C7.** The cut reads the stored, rounded meshes and not those before rounding, so every writer starts from the same numbers.
* **C8.** Overshoot is measured between triangles and not by the depth of a void, which a void of any shape does not have. It is refused on both sides of a face: a
  hole that stops 0.5 mm before the far side of a wall is as wrong as one that stops on it. It is measured point by point and not at the corners of a
  triangle: the end of a void that slopes across a face has corners far from it and leaves a wedge between them.
  A bound of 1 in 10 on the angle stands for what is an end and what a side. Any bound cuts somewhere: under it a wedge is refused, over it an edge stays.
* **C9.** The comparison of triangles is bounded by `limitCutPairs`, of its own, since two meshes within `limitOutput` can have 10^12 pairs.
  The work of the kernel is bounded by `limitCutWork`, counted before the first call. The points and triangles alone do not tell it: openings over each other
  take far longer than as many apart.
* **C10.** Each connected solid of a part is cut by itself. Side by side they are no operand, and uniting them first would change the mesh of a wall
  without an opening.
* **C11.** A reflection in the placement of an opening is refused. A mirrored instance has its handedness in its mesh.
* **C12.** A stored `cuts` out of its order is not current, and is not sorted by the reader. The order is part of what the stamp is hashed
  from, so a list in another order was not written by the rule, and one reader that sorted it would call current what another refuses.
* **C13.** A host that is cut is pending while an opening in it is not finished, and one with a failed opening is not. A host that is never cut keeps its result, since
  no opening changes it. An opening that is not finished gets its void when the evaluation is taken up again with more
  budget, or by an evaluator that supports it, so a wall cut without it would pass as finished with a hole missing. A failed one stays as it is until someone changes it, and it
  must not keep a whole wall out of the file.
