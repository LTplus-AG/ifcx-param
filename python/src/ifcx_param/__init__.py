# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""Load, evaluate and bake ifcx-param definitions, and write IFCX layers.

The functions and results are those of the npm package ``ifcx-param``: names in Python spelling, and
results as plain dictionaries with the keys of the specification, such as ``sourceHash``. ``bake`` and
``write_layer`` are this package's own.

A call that evaluates takes ``timeout`` in seconds, ``None`` for any time, and raises ``TimeoutError`` when it
runs out. Ctrl-C stops it too. ``max_memory`` is about the most bytes it may add; past it the result is
``pending``. Calls release the GIL, and calls that run at the same time count their memory together.
"""

from __future__ import annotations

import json as _json
from collections.abc import Iterable, Mapping
from typing import Any, Literal, TypeAlias, overload

from . import _native
from ._types import (
    Baked,
    BakedChild,
    BakedShared,
    CaseResult,
    Description,
    Diagnostic,
    Digest,
    Entry,
    Flex,
    FlexGeometry,
    FlexValues,
    IfcAttributes,
    InputState,
    Issue,
    Loaded,
    NotWritten,
    PackageChecked,
    Pin,
    Refused,
    Report,
    RowValues,
    SharedChild,
    TypeNode,
    Written,
)

__all__ = [
    "MAX_MEMORY",
    "Baked",
    "BakedChild",
    "BakedShared",
    "CaseResult",
    "Description",
    "Diagnostic",
    "Digest",
    "Document",
    "Entry",
    "Flex",
    "FlexGeometry",
    "FlexValues",
    "IfcAttributes",
    "InputState",
    "Issue",
    "Loaded",
    "NotWritten",
    "PackageChecked",
    "Pin",
    "Refused",
    "Report",
    "RowValues",
    "SharedChild",
    "TypeNode",
    "Written",
    "__version__",
    "digest",
    "load",
    "write_layer",
]

__version__: str = _native.VERSION
"""The version of the ``ifcx-param`` crate in this package, which is also the package's."""

MAX_MEMORY = 384 * 1024 * 1024
"""The ``max_memory`` of a call by default, as the npm package has it."""

_Json: TypeAlias = str | Mapping[str, Any]
_Handedness: TypeAlias = Literal["normal", "mirrored"]


def _text(doc: _Json) -> str:
    """JSON text as it is, and anything else as JSON text."""
    if isinstance(doc, str):
        return doc
    return _json.dumps(doc, ensure_ascii=False, allow_nan=False, default=_plain)


def _plain(value: object) -> object:
    if isinstance(value, Mapping):
        return dict(value)
    raise TypeError(f"{type(value).__name__} is no JSON value")


def _texts(name: str, docs: Iterable[_Json]) -> list[str]:
    if isinstance(docs, (str, Mapping)):
        raise TypeError(f"{name} must be a list of JSON documents")
    return [_text(doc) for doc in docs]


def _result(text: str | None, member: str | None = None) -> Any:
    """A result parsed, with ``ok``: whether it has ``member``, or ``False`` for a report."""
    result: dict[str, Any] = _json.loads(text or "{}")
    return {"ok": member is not None and member in result, **result}


def _names(name: str, given: Iterable[str]) -> list[str]:
    if isinstance(given, str):
        raise TypeError(f"{name} must be a list of strings")
    return list(given)


def load(
    doc: _Json,
    documents: Iterable[_Json] = (),
    *,
    meshes: Iterable[_Json] = (),
    max_bytes: int | None = None,
    timeout: float | None = None,
    max_memory: int = MAX_MEMORY,
) -> Loaded | Refused:
    """Load a definition document, JSON text or a dictionary, in source or canonical form.

    ``documents`` are the definitions and data packages it pins, in canonical form, and ``meshes`` the
    supplied meshes. Each is found by its digest, which is computed here. ``max_bytes`` cuts each list of a
    report at about that many bytes. Raises ``ValueError`` when one of ``documents`` or ``meshes`` is no JSON.
    """
    given = (_texts("documents", documents), _texts("meshes", meshes))
    document, report = _native.load(_text(doc), *given, max_bytes, (timeout, max_memory))
    if document is None:
        refused: Refused = _result(report)
        return refused
    return {"ok": True, "document": Document(document)}


def digest(doc: _Json) -> Digest | Refused:
    """The document digest of a canonical definition, a data package or a supplied mesh."""
    found, report = _native.digest(_text(doc))
    if found is None:
        refused: Refused = _result(report)
        return refused
    return {"ok": True, "digest": found}


def write_layer(
    layer: _Json,
    documents: Iterable[_Json] = (),
    *,
    meshes: Iterable[_Json] = (),
    timeout: float | None = None,
    max_memory: int = 4 * MAX_MEMORY,
) -> Written | NotWritten:
    """Evaluate and bake the occurrences of ``layer`` and write the IFCX layer.

    ``layer`` has ``header``, ``project``, ``nodes``, ``types``, ``occurrences``, ``schemas`` and
    ``bakeProfile``, as the README describes them. ``documents`` and ``meshes`` are as ``load`` takes
    them. The result has the file as JSON text, ``layer``, and ``issues``: the occurrences without a result,
    which are in the file without one, and warnings. With ``ok: False`` nothing is written, and ``issues`` say why.
    """
    given = (_texts("documents", documents), _texts("meshes", meshes))
    file, report = _native.write_layer(_text(layer), *given, (timeout, max_memory))
    issues = _json.loads(report)["issues"]
    if file is None:
        return {"ok": False, "issues": issues}
    return {"ok": True, "layer": file, "issues": issues}


class Document:
    """A loaded definition document, which :func:`load` gives. Threads may share one."""

    __slots__ = ("_inner",)

    def __init__(self, inner: _native.ParamDocument) -> None:
        self._inner = inner

    @property
    def form(self) -> Literal["source", "canonical"]:
        """The form the document was written in."""
        return self._inner.form()

    @property
    def canonical(self) -> str:
        """The canonical form, in the bytes a writer stores."""
        return self._inner.canonical()

    @property
    def case_count(self) -> int:
        """The number of flex cases the definition holds."""
        return self._inner.case_count()

    def describe(self) -> Description:
        """The inputs, derived values, checks and representations."""
        result: Description = _json.loads(self._inner.describe())
        return result

    @overload
    def flex(
        self,
        values: Mapping[str, Any] = ...,
        *,
        representations: Iterable[str] = ...,
        handedness: _Handedness = ...,
        context: Mapping[str, Any] = ...,
        part: None = ...,
        max_bytes: int | None = ...,
        timeout: float | None = ...,
        max_memory: int = ...,
    ) -> Flex: ...

    @overload
    def flex(
        self,
        values: Mapping[str, Any] = ...,
        *,
        representations: Iterable[str] = ...,
        handedness: _Handedness = ...,
        context: Mapping[str, Any] = ...,
        part: Literal["values"],
        max_bytes: int | None = ...,
        timeout: float | None = ...,
        max_memory: int = ...,
    ) -> FlexValues: ...

    @overload
    def flex(
        self,
        values: Mapping[str, Any] = ...,
        *,
        representations: Iterable[str] = ...,
        handedness: _Handedness = ...,
        context: Mapping[str, Any] = ...,
        part: Literal["geometry"],
        max_bytes: int | None = ...,
        timeout: float | None = ...,
        max_memory: int = ...,
    ) -> FlexGeometry: ...

    def flex(
        self,
        values: Mapping[str, Any] = {},
        *,
        representations: Iterable[str] = (),
        handedness: _Handedness = "normal",
        context: Mapping[str, Any] = {},
        part: Literal["values", "geometry"] | None = None,
        max_bytes: int | None = None,
        timeout: float | None = None,
        max_memory: int = MAX_MEMORY,
    ) -> Flex | FlexValues | FlexGeometry:
        """Evaluate with ``values`` over the defaults, as a flex case writes them.

        ``context`` binds the contexts the definition declares (1.1), each to the fields it provides as typed
        literals: ``{"host": {"thickness": {"q": "300", "u": "mm"}}}``. One left out is unbound.

        ``part`` is ``values`` or ``geometry`` for that part only, and ``max_bytes`` then cuts each of its
        lists and maps at about that many bytes.
        """
        limits = (timeout, max_memory)
        given = (_text(values), _names("representations", representations), handedness, _text(context))
        result: Flex = _json.loads(self._inner.flex(*given, part, max_bytes, limits))
        return result

    def bake(
        self,
        values: Mapping[str, Any] = {},
        *,
        representations: Iterable[str] = ("Body",),
        handedness: _Handedness = "normal",
        context: Mapping[str, Any] = {},
        timeout: float | None = None,
        max_memory: int = MAX_MEMORY,
    ) -> Baked | Refused:
        """Evaluate as :meth:`flex` does and mesh the records.

        ``children`` holds the baked children by name, such as ``Body`` and ``Body.frame``, with the
        attributes an IFCX layer stores. There is no boolean kernel: a definition that needs one is ``pending``.
        """
        limits = (timeout, max_memory)
        given = (_text(values), _names("representations", representations), handedness, _text(context))
        result: Baked | Refused = _result(self._inner.bake(*given, limits), "children")
        return result

    @overload
    def type_node(
        self,
        row: str,
        values: Mapping[str, Any] = ...,
        *,
        catalog: Pin | None = ...,
        part: None = ...,
        max_bytes: int | None = ...,
        timeout: float | None = ...,
        max_memory: int = ...,
    ) -> TypeNode | Refused: ...

    @overload
    def type_node(
        self,
        row: str,
        values: Mapping[str, Any] = ...,
        *,
        catalog: Pin | None = ...,
        part: Literal["values"],
        max_bytes: int | None = ...,
        timeout: float | None = ...,
        max_memory: int = ...,
    ) -> RowValues | Refused: ...

    def type_node(
        self,
        row: str,
        values: Mapping[str, Any] = {},
        *,
        catalog: Pin | None = None,
        part: Literal["values"] | None = None,
        max_bytes: int | None = None,
        timeout: float | None = None,
        max_memory: int = MAX_MEMORY,
    ) -> TypeNode | RowValues | Refused:
        """The type node a writer writes from the row ``row``, with ``values`` beside it.

        ``catalog`` pins the data package the row is in, one of the ``documents`` given to :func:`load`.
        Its properties and ``ifc.type`` are evaluated, and an error there, or a value outside its range or off
        its step, refuses it. ``part="values"`` gives the values alone and evaluates nothing, also of a
        definition without a manufacturer or ``uri``.
        """
        pin = None if catalog is None else (catalog["package"], catalog["digest"])
        limits = (timeout, max_memory)
        node = self._inner.type_node(row, _text(values), pin, part, max_bytes, limits)
        result: TypeNode | Refused = _result(node, "values")
        return result

    def check_package(
        self,
        package: _Json,
        *,
        max_bytes: int | None = None,
        timeout: float | None = None,
        max_memory: int = MAX_MEMORY,
    ) -> PackageChecked | Refused:
        """Check a data package by itself and for this definition, before anything pins it."""
        limits = (timeout, max_memory)
        checked = self._inner.check_package(_text(package), max_bytes, limits)
        result: PackageChecked | Refused = _result(checked, "catalog")
        return result

    def source(self, *, timeout: float | None = None, max_memory: int = 4 * MAX_MEMORY) -> str | None:
        """The source form as JSON text with every quantity in SI, or ``None`` when an expression has no
        text form."""
        return self._inner.source((timeout, max_memory))

    def run_case(
        self,
        index: int,
        *,
        max_bytes: int | None = None,
        timeout: float | None = None,
        max_memory: int = MAX_MEMORY,
    ) -> CaseResult | None:
        """Run flex case ``index`` and compare it bit for bit, or ``None`` past the last."""
        case = self._inner.run_case(index, max_bytes, (timeout, max_memory))
        result: CaseResult | None = None if case is None else _json.loads(case)
        return result
