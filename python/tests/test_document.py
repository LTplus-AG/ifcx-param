# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""The document API, against the examples of the specification."""

import json
import re
from typing import Any

import pytest

import ifcx_param
from common import BUNDLE, CUBE, CUT, EXAMPLES, ROOT, cube, definition, example, loaded

SOURCES = [p.name for p in sorted(EXAMPLES.glob("*.json")) if '"form": "source"' in example(p.name)]


def test_the_version_is_that_of_the_crate() -> None:
    cargo = (ROOT / "Cargo.toml").read_text("utf-8")
    version = re.search(r'^version = "(.+)"$', cargo, re.MULTILINE)
    assert version and ifcx_param.__version__ == version[1]


@pytest.mark.parametrize("name", SOURCES)
def test_an_example_loads_and_its_flex_cases_pass(name: str) -> None:
    result = ifcx_param.load(example(name), BUNDLE)
    if not result["ok"]:
        # An example of a later release, which this evaluator does not cover yet.
        assert result["unsupported"] and not result["diagnostics"], result
        pytest.skip(f"{len(result['unsupported'])} members are not supported yet")
    document = result["document"]
    assert document.form == "source"
    assert document.describe()["id"] == json.loads(example(name))["id"]
    assert document.case_count == len(json.loads(example(name)).get("flex", []))
    for index in range(document.case_count):
        case = document.run_case(index)
        assert case is not None and case.get("pass") is True, case
    assert document.run_case(document.case_count) is None

    # The canonical form is the same definition, and the source form gives it again.
    again = loaded(document.canonical)
    assert (again.form, again.canonical) == ("canonical", document.canonical)
    source = document.source()
    assert source is not None and loaded(source).canonical == document.canonical


def test_a_document_that_does_not_load_gives_its_report() -> None:
    wrong = definition([cube("a", "size + 1")])
    result = ifcx_param.load(wrong)
    assert not result["ok"]
    entry = result["diagnostics"][0]
    assert entry["diagnostic"]["kind"] == "load"
    assert entry["pointer"] == "/representations/0/ops/0/x/1"
    assert result["unsupported"] == []

    broken = ifcx_param.load("{")
    assert not broken["ok"] and broken["diagnostics"][0]["diagnostic"]["code"]
    ref = {"definition": "example.org/test/none@1.0.0", "digest": f"sha256-{'0' * 64}"}
    unpinned = ifcx_param.load(definition([{"id": "u", "op": "use", "ref": ref, "values": {}}]))
    assert not unpinned["ok"]
    assert [e["diagnostic"].get("code") for e in unpinned["diagnostics"]] == ["unresolved"]


def test_a_check_that_cannot_be_computed_has_the_code_of_its_error() -> None:
    check = {"expr": "= share < 2", "severity": "error", "message": {"en": "Small"}}
    derived = {"share": {"type": "dimensionless", "expr": "= 1 m / (size - 2 m)"}}
    document = loaded(definition([cube("a", "size")], checks={"small": check}, derived=derived))

    def failed(size: str) -> list[Any]:
        result = document.flex({"size": {"q": size, "u": "m"}})
        assert result["checks"] == {"small": "fail"}
        return [e["diagnostic"] for e in result["diagnostics"]]

    assert failed("2.1") == [{"kind": "evaluation", "check": "#/checks/small"}]
    assert failed("2") == [
        {
            "kind": "evaluation",
            "code": "divisionByZero",
            "path": "#/derived/share/expr",
            "at": "#/checks/small",
            "check": "#/checks/small",
        }
    ]


def test_flex_gives_values_and_geometry() -> None:
    warning = {"small": {"expr": "= size < 2 m", "severity": "warning", "message": {"en": "Large"}}}
    derived = {"area": {"type": "area", "expr": "= size * size"}}
    document = loaded(definition([cube("a", "size")], checks=warning, derived=derived))
    result = document.flex({"size": {"q": "3", "u": "m"}}, representations=["Body"])
    assert result["derived"] == {"area": 9}
    # A warning is no diagnostic: the instance evaluates.
    assert result["checks"] == {"small": "fail"} and result["diagnostics"] == []
    assert result["sourceHash"].startswith("sha256-")
    assert len(result["records"]["representations"]["Body"]) == 1

    values = document.flex(representations=["Body"], part="values")
    assert "records" not in values and values["derived"] == {"area": 1}
    geometry = document.flex(representations=["Body"], part="geometry")
    assert "derived" not in geometry and "records" in geometry

    outside = document.flex({"size": {"q": "9", "u": "m"}})
    assert outside["diagnostics"][0]["diagnostic"]["code"] == "range"
    assert "sourceHash" not in outside


def test_flex_gives_the_state_of_the_inputs_and_the_ifc_attributes() -> None:
    size = {"type": "length", "default": {"q": "1", "u": "m"}, "range": [{"q": "0.1", "u": "m"}, {"q": "5", "u": "m"}]}
    grooved = {"type": "boolean", "default": False, "ui": {"enabled": "= size > 2 m"}}
    document = loaded(
        definition(
            [cube("a", "size")],
            inputs={"size": size, "grooved": grooved},
            ifc={"occurrence": {"Tag": "= concat(\"P\", \"1\")"}},
            properties={"org.example::prop::Size": "= size"},
        )
    )
    result = document.flex(part="values")
    assert result["ui"] == {"grooved": {"enabled": False}}
    assert result["ifc"] == {"occurrence": {"Tag": "P1"}}
    assert "ui" not in document.flex({"size": True})
    assert document.describe()["properties"] == {"org.example::prop::Size": {"type": "length"}}


def test_bake_meshes_the_records() -> None:
    result = loaded(CUBE).bake({"size": {"q": "2", "u": "m"}})
    assert result["ok"], result
    body = result["children"]["Body"]
    assert body["attributes"]["ifcxparam::baked"] == {"outputDigest": body["outputDigest"]}
    mesh = body["attributes"]["usd::usdgeom::mesh"]
    assert len(mesh["points"]) == 8 and len(mesh["faceVertexIndices"]) == 36
    assert {x for point in mesh["points"] for x in point} == {0, 2}
    flexed = loaded(CUBE).flex({"size": {"q": "2", "u": "m"}}, representations=["Body"])
    assert result["sourceHash"] == flexed["sourceHash"]


def test_a_boolean_is_pending() -> None:
    document = loaded(CUT)
    assert "sourceHash" in document.flex(representations=["Body"])
    result = document.bake()
    assert not result["ok"] and "children" not in result
    assert result["diagnostics"] == [] and len(result["pending"]) == 1


def test_a_material_node_is_the_edge_of_its_part() -> None:
    part = {**cube("a", "size"), "material": "= wood"}
    wood = {"type": "material", "default": {"uri": "https://example.org/material"}}
    inputs = {**CUBE["inputs"], "wood": wood}
    document = loaded(definition([part], inputs=inputs))
    by_uri, by_node = document.bake(), document.bake({"wood": {"ref": "oak"}})
    assert by_uri["ok"] and by_node["ok"]
    [without] = by_uri["children"].values()
    [edge] = by_node["children"].values()
    assert "inherits" not in without
    assert edge["inherits"] == {"material": "oak"}
    assert edge["outputDigest"] != without["outputDigest"]


def test_a_row_gives_its_type_node() -> None:
    document = loaded(example("wall-basin.json"))
    package = json.loads(example("wall-basin-catalog.json"))
    found = ifcx_param.digest(package)
    assert found["ok"]
    catalog: ifcx_param.Pin = {
        "package": f"{package['id']}@{package['version']}",
        "digest": found["digest"],
    }
    row = sorted(package["rows"])[0]
    node = document.type_node(row, catalog=catalog)
    assert node["ok"], node
    assert node["attributes"]["bsi::ifc::prop::TypeName"] == row
    assert node["attributes"]["ifcxparam::ifc"] == {"type": {"PredefinedType": "WASHHANDBASIN"}}
    assert node["attributes"]["bsi::ifc::prop::Width"] == node["values"]["width"]
    values = document.type_node(row, catalog=catalog, part="values")
    assert values["ok"] and values["values"] == node["values"] and "attributes" not in values
    assert not document.type_node("no such row", catalog=catalog)["ok"]

    assert document.check_package(package) == {"ok": True, "catalog": True}
    del package["rows"]
    refused = document.check_package(package)
    assert not refused["ok"] and refused["diagnostics"]


def test_flex_binds_the_contexts_and_gives_the_outputs() -> None:
    provides = {"thickness": {"type": "length"}}
    document = loaded(
        {
            "form": "source",
            "kind": "definition",
            "id": "example.org/test/reveal",
            "version": "1.0.0",
            "language": "ifcx-param/1.1",
            "inputs": {},
            "context": {"host": {"from": "parent", "class": ["IfcWall"], "provides": provides}},
            "interface": {
                "outputs": {"depth": {"type": "length", "expr": "= if(isBound(host), host.thickness, 1 m)"}}
            },
            "representations": [],
        }
    )
    assert document.flex()["outputs"] == {"depth": 1}
    thick = {"host": {"thickness": {"q": "300", "u": "mm"}}}
    assert document.flex(context=thick)["outputs"] == {"depth": 0.3}
    with pytest.raises(ValueError, match="/wall"):
        document.flex(context={"wall": {}})


def test_what_is_no_json_raises() -> None:
    with pytest.raises(ValueError, match="documents"):
        ifcx_param.load(CUBE, ["{"])
    with pytest.raises(ValueError, match="meshes"):
        ifcx_param.load(CUBE, meshes=["{"])
    with pytest.raises(TypeError, match="documents"):
        ifcx_param.load(CUBE, BUNDLE[0])
    with pytest.raises(ValueError):
        loaded(CUBE).flex({"size": float("nan")})
    with pytest.raises(TypeError):
        loaded(CUBE).flex({"size": object()})
    handedness: Any = "left"
    with pytest.raises(ValueError, match="handedness"):
        loaded(CUBE).flex(handedness=handedness)
