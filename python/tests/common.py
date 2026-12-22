# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""Definitions the tests share."""

from pathlib import Path
from typing import Any

import ifcx_param
from ifcx_param import Document

ROOT = Path(__file__).resolve().parents[2]
EXAMPLES = ROOT / "docs" / "examples"


def example(name: str) -> str:
    return (EXAMPLES / name).read_text("utf-8")


#: Every canonical definition and package the examples pin.
BUNDLE = [example(p.name) for p in sorted(EXAMPLES.glob("*.json")) if '"form":"canonical"' in example(p.name)]


def cube(op: str, size: str) -> dict[str, Any]:
    side = ["= 0 m", f"= {size}"]
    return {"id": op, "op": "block", "x": side, "y": side, "z": side}


def definition(ops: list[dict[str, Any]], **members: Any) -> dict[str, Any]:
    """A source definition with an input ``size`` of 1 m and the ops ``ops``."""
    return {
        "form": "source",
        "kind": "definition",
        "id": "example.org/test/cube",
        "version": "1.0.0",
        "language": "ifcx-param/1.0",
        "class": "IfcPlate",
        "inputs": {
            "size": {
                "type": "length",
                "default": {"q": "1", "u": "m"},
                "range": [{"q": "0.1", "u": "m"}, {"q": "5", "u": "m"}],
            }
        },
        "representations": [{"identifier": "Body", "ops": ops}],
        **members,
    }


CUBE = definition([cube("a", "size")])
CUT = definition(
    [cube("a", "2 * size"), cube("b", "size"), {"id": "d", "op": "difference", "of": ["a", "b"]}]
)


def loaded(doc: str | dict[str, Any], documents: list[str] = BUNDLE) -> Document:
    result = ifcx_param.load(doc, documents)
    assert result["ok"], result
    return result["document"]


def layer_of(document: Document, paths: list[str]) -> dict[str, Any]:
    """The input of a layer with an occurrence of ``document`` at each of ``paths``."""
    described = document.describe()
    found = ifcx_param.digest(document.canonical)
    assert found["ok"]
    pin = {
        "definition": f"{described['id']}@{described['version']}",
        "digest": found["digest"],
    }
    uri = "https://identifier.buildingsmart.org/uri/buildingsmart/ifc/4.3/class/IfcProject"
    return {
        "header": {
            "id": "test",
            "dataVersion": "1.0.0",
            "author": "test",
            "timestamp": "2026-12-22T00:00:00Z",
        },
        "project": "project",
        "nodes": [
            {
                "path": "project",
                "attributes": {"bsi::ifc::class": {"code": "IfcProject", "uri": uri}},
                "children": {path: path for path in paths},
            }
        ],
        "occurrences": [{"path": path, "ref": pin} for path in paths],
    }
