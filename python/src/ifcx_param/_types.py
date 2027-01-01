# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""The shapes of the results: the interfaces of the npm package's ``index.d.ts``, and those of ``bake`` and
``write_layer``."""

from __future__ import annotations

from typing import TYPE_CHECKING, Any, Literal, NotRequired, TypedDict

if TYPE_CHECKING:
    from . import Document


class Diagnostic(TypedDict, total=False):
    """The members of ``spec/evaluation.md``, Diagnostics, that apply."""

    kind: Literal["load", "evaluation", "validation"]
    #: A registry code; absent for a check that is false. Beside ``check`` it is the error that reached the check.
    code: str
    path: str
    at: str
    check: str
    attribute: str
    pointer: str


class Entry(TypedDict):
    """A diagnostic and its message. For an error inside expression text also the JSON Pointer of the string
    and offsets in UTF-16 code units, which differ from Python's where the text holds a character past
    U+FFFF."""

    diagnostic: Diagnostic
    message: str
    pointer: NotRequired[str]
    start: NotRequired[int]
    end: NotRequired[int]


class Report(TypedDict):
    """The failures, then apart from them the constructs this evaluator does not implement yet."""

    diagnostics: list[Entry]
    unsupported: list[Entry]
    #: The JSON Pointer of each list or map that was cut, to the number of entries it has in all.
    truncated: NotRequired[dict[str, int]]
    #: What a watchdog stopped, or a boolean without a kernel. Neither a failure nor unsupported.
    pending: NotRequired[list[Entry]]


class Refused(Report):
    ok: Literal[False]


class Loaded(TypedDict):
    ok: Literal[True]
    document: Document


class Digest(TypedDict):
    ok: Literal[True]
    digest: str


# `class` and `pass` are keywords, so the class syntax cannot name them.
_Class = TypedDict("_Class", {"class": NotRequired[str]})
_Pass = TypedDict("_Pass", {"pass": NotRequired[bool]})


class Description(_Class):
    """Declarations are as the canonical form writes them."""

    form: Literal["source", "canonical"]
    id: NotRequired[str]
    version: NotRequired[str]
    language: NotRequired[str]
    inputs: dict[str, dict[str, Any]]
    derived: dict[str, dict[str, Any]]
    #: Each datum (1.1): the ``axis`` it is normal to, its labels, and as ``input`` the input that an ``offset`` takes
    #: as its whole ``by``, a labelled dimension. Absent when the definition declares none.
    datums: NotRequired[dict[str, dict[str, Any]]]
    #: The contexts that it declares (1.1), as written. Absent when it declares none.
    context: NotRequired[dict[str, dict[str, Any]]]
    checks: dict[str, dict[str, Any]]
    #: Each with the ``type`` of its value, unless no declared type has its dimension.
    properties: dict[str, dict[str, Any]]
    representations: list[str]
    envelopes: list[str]


Outcomes = dict[str, Literal["pass", "fail"]]


class InputState(TypedDict, total=False):
    """What ``ui.enabled`` and ``ui.visible`` of an input come to. A member whose expression ends in an error is
    absent: take it as true."""

    enabled: bool
    visible: bool


class IfcAttributes(TypedDict, total=False):
    """As ``ifcxparam::ifc`` stores them. Only a generated instance, which has no type node, has ``type``."""

    type: dict[str, Any]
    occurrence: dict[str, Any]


class FlexValues(Report):
    """Each derived value and check that evaluated, and the outputs of an instance that evaluated. A check of
    severity ``warning`` that is false is only in ``checks``."""

    derived: dict[str, Any]
    #: The signed offset in metres of each datum (1.1) that evaluated.
    datums: NotRequired[dict[str, float]]
    checks: Outcomes
    #: The inputs that declare ``ui.enabled`` or ``ui.visible``. Absent when the values were rejected
    #: or a watchdog stopped this work or that of the derived values: keep what was shown last.
    ui: NotRequired[dict[str, InputState]]
    sourceHash: NotRequired[str]
    properties: NotRequired[dict[str, Any]]
    ports: NotRequired[dict[str, Any]]
    #: The ``interface.outputs`` (1.1) by id, when the definition declares them.
    outputs: NotRequired[dict[str, Any]]
    ifc: NotRequired[IfcAttributes]


class FlexGeometry(Report):
    sourceHash: NotRequired[str]
    records: NotRequired[dict[str, Any]]
    partition: NotRequired[dict[str, Any]]
    sharedChildren: NotRequired[dict[str, SharedChild]]


class Flex(FlexValues):
    records: NotRequired[dict[str, Any]]
    partition: NotRequired[dict[str, Any]]
    sharedChildren: NotRequired[dict[str, SharedChild]]


class SharedChild(_Class):
    """A generated instance. ``properties``, ``ports`` and ``ifc`` are not in a geometry result.

    One of ``frames`` can be a mirror plane, ``{"mirror": {"x": ...}}``. Those of a mirrored child start with the
    plane x = 0 of its own, so that composed in order they give its rigid placement.
    """

    frames: list[Any]
    records: dict[str, Any]
    partition: dict[str, Any]
    properties: NotRequired[dict[str, Any]]
    ports: NotRequired[dict[str, Any]]
    #: The ``interface.outputs`` (1.1) by id, when the definition declares them.
    outputs: NotRequired[dict[str, Any]]
    ifc: NotRequired[IfcAttributes]
    #: Absent for the child of an ``element`` (1.1), which has ``class`` and, when it names one, ``material``.
    sourceHash: NotRequired[str]
    material: NotRequired[dict[str, str]]
    sharedChildren: NotRequired[dict[str, SharedChild]]


class BakedChild(TypedDict):
    #: As an IFCX layer stores them, the mesh under ``usd::usdgeom::mesh``.
    attributes: dict[str, Any]
    #: ``material``, the path of the material node, when the material was given as ``{"ref": <path>}``. Absent for
    #: a material that is a URI, and for an envelope.
    inherits: NotRequired[dict[str, str]]
    outputDigest: str
    path: str


class BakedShared(_Class):
    #: The value of ``usd::xformop`` in the parent.
    placement: dict[str, Any]
    children: dict[str, BakedChild]
    #: Absent for the child of an ``element`` (1.1), which has ``class`` and, when it names one, ``material``.
    sourceHash: NotRequired[str]
    material: NotRequired[dict[str, str]]
    sharedChildren: NotRequired[dict[str, BakedShared]]


class Baked(Report):
    ok: Literal[True]
    checks: Outcomes
    children: dict[str, BakedChild]
    sourceHash: str
    sharedChildren: NotRequired[dict[str, BakedShared]]


class Pin(TypedDict):
    package: str
    digest: str


class RowValues(TypedDict):
    ok: Literal[True]
    values: dict[str, Any]
    #: The tables that did not check the values, each with the instance-scoped inputs left open.
    unchecked: dict[str, list[str]]


class TypeNode(RowValues):
    #: In stored form, with the evaluated properties that belong on a type node, and ``ifcxparam::ifc`` when the
    #: definition declares ``ifc.type``. The writer adds the class and the materials and slots not given.
    attributes: dict[str, Any]


class PackageChecked(TypedDict):
    ok: Literal[True]
    #: False for a lookup package.
    catalog: bool


class CaseResult(Report, _Pass):
    """``pass``, ``actual`` and ``mismatches`` are absent when the case reached an unsupported construct or a
    watchdog, which decides nothing."""

    index: int
    expected: dict[str, Any]
    actual: NotRequired[dict[str, Any]]
    mismatches: NotRequired[list[str]]


class Issue(TypedDict):
    """What :func:`ifcx_param.write_layer` found at a node, or without one at a place of its input."""

    diagnostic: Diagnostic
    message: str
    node: NotRequired[str]
    pointer: NotRequired[str]
    start: NotRequired[int]
    end: NotRequired[int]
    pending: NotRequired[Literal[True]]


class Written(TypedDict):
    ok: Literal[True]
    layer: str
    issues: list[Issue]


class NotWritten(TypedDict):
    ok: Literal[False]
    issues: list[Issue]
