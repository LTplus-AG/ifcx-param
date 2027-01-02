# Context

Normative for v1.1. A context is what a definition reads of the model around it: the thickness of the wall a
door sits in, the height at which a plan is cut. A definition declares each one and the fields it reads, and sees
nothing else ([ADR 0008](../docs/adr/0008-context-through-declared-inputs.md)). `handedness` is a context that every
definition has without declaring it, and nothing here changes it. Codes are in the [registry](error-codes.md).

- [Declaration](#declaration)
- [Fields](#fields)
- [Binding](#binding)
- [Host](#host)
- [View cut](#view-cut)
- [Errors](#errors)
- [Generated children](#generated-children)
- [Outputs of a host](#outputs-of-a-host)
- [Hashes and records](#hashes-and-records)
- [Later releases](#later-releases)
- [Decisions](#decisions)

## Declaration

`context` maps a name of the [shared namespace](grammar-and-lowering.md#lowering) to a declaration:

| Member | Content |
|---|---|
| `from` | `"parent"`: the host, the node that the occurrence is a child of |
| `kind` | `"viewCut"`: the plane at which a plan is cut |
| `class` | only with `from`: the classes the host may have, a list with at least one and none twice; any class when left out |
| `required` | a boolean, `false` by default |
| `provides` | each field that the definition reads, by name, to `{type, from?}`; no field when left out |
| `label`, `description` | as in other declarations |

A declaration has exactly one of `from` and `kind`. The `type` of a field is a value type: a quantity, `integer`, `boolean`,
`string` or an enum of the definition. Its `from` is `{output?, attribute?}` with at least one of the two, and says what
of the host gives it; without `from` it is the host's [output](#outputs-of-a-host) of the field's own name. A view cut
provides `height` alone, a length, without `from`.

```json
"context": {
  "host": { "from": "parent", "class": ["IfcWall"], "required": true,
            "provides": { "thickness": { "type": "length", "from": { "output": "thickness", "attribute": "bsi::ifc::prop::Width" } } } },
  "cut":  { "kind": "viewCut", "provides": { "height": { "type": "length" } } }
}
```

## Fields

An expression reads a field by its path, `host.thickness`, lowered to `{"op": "ref", "args": ["host", "thickness"]}`.
`isBound(host)` is whether the context is bound. Load errors, at the expression: a field that the context does not
declare, a field of a field, a field of a name that is no context, `isBound` of a name that is no context, and the
name of a context on its own anywhere but in `isBound`.

What reads a context belongs to the occurrence, as what reads an instance-scoped input does: `ifc.type` cannot read one,
directly or through a derived value or datum.

## Binding

A context is bound or unbound. A bound one has a value for each field that it was given with the type declared; the
binding lacks the others. An evaluator gets the bindings with the values and computes none of them from the model.

A [flex case](../docs/spec-sketch.md#flex-cases) binds contexts in its `context`, beside `handedness`: each name to an object that maps
fields to typed literals, or to `null`, which leaves it unbound, as leaving out the name does. A name that is no context of the
definition, a field that the context does not declare and a value of another type are load errors of the case.

In a file a reader binds them in [step 4](../docs/spec-sketch.md#steps), after `handedness`, as the next two sections say. No `bind::` key binds a context of 1.1.

## Host

The host of an occurrence is the node it is a child of in the composed file. Each context with `from: "parent"` is bound
to it, unless `class` lists classes and that of the host, the `code` of its `bsi::ifc::class`, is none of them: then
the context is unbound. A subclass has to be listed itself. An occurrence that is no child of a node has no host.

For each field the reader takes the first of these that the host has:

1. the member of the `outputs` of its current derived record that `output` names;
2. its composed attribute that `attribute` names.

When that is not of the field's type (for an output, compare the declared type before converting to [stored form](value-resolution.md)), the binding lacks the field. Geometry is never measured.

An instance that reads its host is evaluated after it. When the host is an instance and has no current result, because
it is pending, failed or not evaluable, the instance is pending and keeps what is stored
([No partial writes](evaluation.md#no-partial-writes)). A host that was evaluated and has no result only because its [cut](cuts.md#which-host-is-cut-and-when) failed
or is pending does not hold up the openings in it, nor any other occurrence that reads it: they read the outputs and the computed properties of that evaluation, and keep their results. A reader compares what they
recorded with what the host's definition gives for its values. An instance cannot be its own host, directly or through others.
It has one parent except for an [opening](cuts.md#which-host-is-cut-and-when). A shared opening waits for every host it reads.
Each must give the same declared contexts, including which are bound, the fields they supply and the local view cut.
A difference is `openingContext` at the opening. This also applies when the only context is a view cut, along every route to a storey.

## View cut

A view cut is bound when the bake profile of the project has a `cutHeight`, the occurrence is within a storey, and it and every node
between them stand upright: their placements turn about z alone and neither scale nor mirror z.
The matrix is affine with z unchanged by its linear part. For first xy row `[c, s]`, the second is `[-s, c]`
and `c*c + s*s = 1`, each within 1e-12 absolute to allow for rounding of composed, stored rotations. `height` is then

`cutHeight - z`, with `z` the sum of the z translations of the placements from the child of the storey down to the occurrence,
added in that order.

So it is a plane in the object frame. In every other case the context is unbound, and a definition that draws a symbol
guards it with `isBound(cut)` or declares it `required`.

## Errors

* A read of a field of an unbound context is `contextUnbound`, and one of a field that the binding lacks is `contextField`.
  Both are evaluation errors at the member that reads, like any error of an expression: what an untaken branch reads is no error, and
  one in a derived value takes effect where that is read.
* A `required` context that is unbound is `contextUnbound` at `#/context/<name>`, before the [checks](evaluation.md#canonical-order),
  the first in name order. A nested definition's is at the use site, `leaf#/context/host`. `required` asks for no field: one that
  the binding lacks is an error only where it is read.

## Generated children

A generated child, and what a `use` that is not shared expands, has no host of its own. The `context` of a `use` lists the contexts of
the definition it stands in that the nested one gets: `"context": ["host"]`. Each keeps its name and its fields. One that is
unbound here is unbound there, and a field lacking here lacks there. A context not listed is unbound in the nested definition, and a `class` there is not tested.

Load errors, at the entry of the list: a name that is no context declared here, or that is a view cut, whose height is measured from
another origin; a name listed twice; and for a `ref`, a nested definition that has no `from: "parent"` context of the name, or has a field in it that is not provided
here with the same type, or is of an enum, since each definition has enums of its own. A `slot` is not known
at load: only a host declaration can receive a binding. A view cut stays unbound even with the same name.
A field that does not arrive with its declared type is missing, including an enum local to another definition.

## Outputs of a host

`interface.outputs` maps an id to `{type, expr, label?, description?}`, with a value type: what the definition gives
to those it hosts, such as the `thickness` of a wall. An `expr` of another type is a load error at `expr`.

Outputs are evaluated after the geometry and before the ports, in id order, and an error in one fails the instance.
The derived record has `outputs`, each id to its value in stored form, exactly when the definition declares `interface.outputs`.
An output may read a context of the host itself, as of any other definition.

## Hashes and records

* The `context` of [`sourceHash`](hashes-records.md#sourcehash) has each declared context that an expression names, in every branch, and
  that is bound, as an object of the fields that are named and that the binding has, in stored form. One that only `isBound` names is `{}`.
  A `use` that passes a context on names every field of it. So a change of a host's field that nothing names
  changes no hash.
* The `context` of a [body key](hashes-records.md#body-key) has of these what the representation reads.
* The record's `context` is that of `sourceHash`, as in 1.0.
* `outputs` enters no hash: `sourceHash` has all that they are computed from.
* The [effective bake profile](hashes-records.md#bake-profile-digest) has the `cutHeight` of the project's, when that has one and the definition
  declares a view cut. A `use` passes no view cut on, so a nested definition does not count.

A new thickness of a wall therefore makes a door that reads it stale, and not a clock on it that does not: a reader finds it by comparing the
record's `context` with the `outputs` of the host.

## Later releases

`kind` `level` and `joins`, and `max`, are 1.2. Each is a load error before it. So is the binding of a context by an `ifcxparam::bind::` key, whose value is
`{"node": {"ref": "<path>"}, "anchor"?: "<anchor id>"}`: the context of 1.1 needs none, and a reader of 1.1 reports such a key as
it does one of an undeclared name.

## Decisions

Provisional 2027-01-01, in [Annex C](../docs/spec-sketch.md#annex-c-open-items) items 59, 61, 64 and 76:

* **X1.** The name of a context stands alone only in `isBound` and in the `context` of a `use`. The sketch let a bare name read the whole binding, which no
  expression could use.
* **X2.** A host of a class that is not listed leaves the context unbound. It is an error only for a required one.
* **X3.** A view cut is not passed on by a `use`.
* **X4.** A field passed on by a `ref` is not of an enum.
* **X5.** Outputs are in the record and in no hash.
* **X6.** An instance whose host has no current result is pending. It does not fall back to the outputs of a stale record.
* **X7.** The type of a `bind::` value is fixed now and used from 1.2 on.
