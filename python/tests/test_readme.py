# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""The examples of the README, run as they stand."""

import json
import re
import shutil
from pathlib import Path

import pytest

from common import EXAMPLES, ROOT

README = (ROOT / "python" / "README.md").read_text("utf-8")
BLOCKS = re.findall(r"^```python\n(.*?)^```$", README, re.MULTILINE | re.DOTALL)


@pytest.mark.parametrize("block", BLOCKS)
def test_an_example_runs(block: str, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    for file in EXAMPLES.glob("*.json"):
        shutil.copy(file, tmp_path)
    monkeypatch.chdir(tmp_path)
    exec(compile(block, "README.md", "exec"), {})
    for written in tmp_path.glob("*.ifcx"):
        nodes = {node["path"]: node for node in json.loads(written.read_text("utf-8"))["data"]}
        assert "Body" in nodes["handle"]["children"]
