# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""The layer writer. `rust/param/tests/layer.rs` tests what it writes; this tests the binding."""

import json

import ifcx_param
from common import CUBE, CUT, layer_of, loaded


def test_a_layer_holds_its_documents_and_meshes() -> None:
    document = loaded(CUBE)
    result = ifcx_param.write_layer(layer_of(document, ["one", "two"]), [document.canonical])
    assert result["ok"], result
    assert result["issues"] == []
    file = json.loads(result["layer"])
    nodes = {node["path"]: node for node in file["data"]}
    baked = document.bake()
    assert baked["ok"]
    body = baked["children"]["Body"]
    for path in ("one", "two"):
        assert nodes[path]["children"] == {"Body": body["path"]}
        record = nodes[path]["attributes"]["ifcxparam::derived"]
        assert record["outputDigest"] == {"Body": body["outputDigest"]}
        assert record["sourceHash"] == baked["sourceHash"]
        assert record["evaluator"] == f"ifcx-param@{ifcx_param.__version__}"
    assert nodes[body["path"]]["attributes"] == body["attributes"]
    embedded = [n["attributes"].get("ifcxparam::definition") for n in file["data"]]
    assert document.canonical in embedded


def test_an_occurrence_without_a_kernel_is_reported() -> None:
    document = loaded(CUT)
    result = ifcx_param.write_layer(layer_of(document, ["cut"]), [document.canonical])
    assert result["ok"]
    [issue] = result["issues"]
    assert (issue["node"], issue["pending"]) == ("cut", True)
    nodes = {node["path"]: node for node in json.loads(result["layer"])["data"]}
    assert "children" not in nodes["cut"]
    assert not {"ifcxparam::derived", "ifcxparam::stale"} & nodes["cut"]["attributes"].keys()


def test_an_invalid_input_writes_nothing() -> None:
    document = loaded(CUBE)
    unknown = ifcx_param.write_layer(layer_of(document, ["one"]))
    assert not unknown["ok"] and "layer" not in unknown
    assert unknown["issues"][0]["diagnostic"]["code"] == "unresolved"
    empty = ifcx_param.write_layer({})
    assert not empty["ok"] and empty["issues"][0]["diagnostic"]["pointer"] == "/header"
