---
status: draft
date: 2026-12-04
decision-makers: Louis Trümpler
---

# Context only through declared inputs bound to published references

**Release:** v1.1, specified in [Context](../../spec/context.md). The reserved `handedness` context is v1.0; the `level` and `joins` kinds
are v1.2.


## Context and Problem Statement

A door needs its wall's thickness; a wall needs a path and level heights. GDL scripts read
view, scale and story globals, so the same stored values draw differently
([02](../research/02-gdl-pythonparts.md)). CATIA scaled because parts bind to published
skeleton geometry, not faces ([04](../research/04-catia-mcad-codecad.md)).

## Considered Options

* Declared, typed context inputs bound to named published references
* Host element only
* No context

## Decision Outcome

Chosen option: "declared context inputs". A definition lists its context inputs by name, each
either the parent host (`from: "parent"`) or of one kind (`viewCut`, `level`, `joins`), with
the fields it reads from each. A path is an input of type `path`, not context.
The evaluator receives resolved values only; nothing else in the model is readable. A cycle
inside one definition is a load error; a cycle through `bind::` keys across nodes is a
validation error. In a document that declares `ifcx-param/1.0`, `handedness` is the only
context, and a `context` member on a definition or a `use` op is a load error.

* **Host from the parent.** A hosted occurrence is a child of its host, as in hello-wall (the public
  IFCX sample). A shared opening occurrence must get the same [context](../../spec/context.md#host) from every parent,
  including its local view cut (1.1, provisional).
* **Other context** binds through
  `ifcxparam::bind::<definitionKey>::<contextName>` to a node and an optional anchor
  (`{node: {ref: <path>}, anchor?}`). Several bindings of one kind are allowed by name
  (`base: level`, `top: level`).
* **Values come from interface outputs, anchors and parameters only.** A parametric host
  provides its `interface.outputs` (a wall's `thickness`), recorded in its derived record; a
  plain host provides a declared attribute (for example `bsi::ifc::prop::Width`). Measured
  geometry is never read.
* **Passing on** (v1.1, provisional since 2027-01-01). A generated child has no host of its own. A `use` lists in its `context` the host contexts
  that the nested definition gets; nothing is passed by itself, and a view cut never is
  ([decisions](../../spec/context.md#decisions)).
* **View cut** (v1.1), a context of kind `viewCut`, is fed by the project's bake profile; its
  `height` is a local plane in the object frame. Hosted placements are upright in v1.1.
* **Joins** (v1.2) are a list of `{end, plane: {point, normal}, mode: butt | miter}`,
  applied as `clips` on solids ([0015](0015-materials-and-layer-sets.md)).
* **`handedness`** (`normal` or `mirrored`) is a reserved context every definition may
  read ([0003](0003-expression-language-units-and-geometric-types.md)).
* `isBound(context)` tests an optional context; reading an unbound one is an error, and so is an unbound one that is
  `required`. A host of a class that the declaration does not list leaves it unbound (provisional since 2027-01-01).

Resolved context values enter `sourceHash`. `handedness` enters it when an expression names
it, and always for an element produced by a `use`. The
preimage is in [Hashes and records](../../spec/hashes-records.md).

### Consequences

* The evaluator receives only the host values the definition declares, and a
  change to a referenced host value changes `sourceHash`.
* A host change requires re-evaluating dependents. The proposed ifc-lite
  runtime would track bindings to find them
  ([0021](implementation/0021-runtime-ownership-and-performance.md)).
