# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""The conformance suite in the package: its data and its runner."""

import json
import subprocess
import sys
from pathlib import Path

import pytest

from common import EXAMPLES, ROOT
from ifcx_param import _native, conformance

#: The runner itself as the command of another implementation: it gives what `run` gives.
ANSWER = "import sys; from pathlib import Path; from ifcx_param import conformance as c; "
ITSELF = [sys.executable, "-X", "utf8", "-c", ANSWER + "print(c.run(Path(sys.argv[1]).name))"]

#: What the runner says of the counts of a command.
CLAIM = "These counts are what the command says of itself. The runner did not check its results.\n"


def test_the_suite_is_that_of_the_repository_without_the_example_files() -> None:
    vectors = {path.name: path.read_bytes() for path in (ROOT / "spec" / "vectors").glob("*.json")}
    assert {p.name: p.read_bytes() for p in conformance.VECTORS.iterdir()} == vectors
    assert [p.name for p in conformance.VECTORS.parent.iterdir()] == ["vectors"]


def test_every_case_passes_or_waits_for_what_the_package_leaves_out() -> None:
    module = [sys.executable, "-X", "utf8", "-m", "ifcx_param.conformance"]
    done = subprocess.run(module, stdout=subprocess.PIPE, encoding="utf-8")
    print(done.stdout)
    assert done.returncode == 0
    lines = done.stdout.splitlines()[: len(conformance.names()) + 1]
    assert [line.split()[0] for line in lines] == [*conformance.names(), "total"]
    assert all(", fail 0," in line for line in lines)

    # With the example files the same cases run and pass.
    examples = [path.read_text("utf-8") for path in sorted(EXAMPLES.glob("*.ifcx"))]
    left = 0
    for name in conformance.names():
        text = (conformance.VECTORS / name).read_text("utf-8")
        cases = json.loads(_native.run_vectors(name, text, examples))["cases"]
        whole = {case["id"]: case["outcome"] for case in cases}
        for case in json.loads(conformance.run(name))["cases"]:
            if case["outcome"] == whole[case["id"]]:
                continue
            assert (case["outcome"], whole[case["id"]]) == ("notYet", "pass"), case["id"]
            assert f"\n{name} {case['id']}: needs a definition " in done.stdout
            left += 1
    assert left > 0
    assert "two example files that the package leaves out" in done.stdout


def test_a_command_is_judged(capsys: pytest.CaptureFixture[str]) -> None:
    assert conformance.main(["identity.json", "--", *ITSELF]) == 0
    passed = capsys.readouterr().out
    assert conformance.main(["identity.json"]) == 0
    assert capsys.readouterr().out + CLAIM == passed

    # Every case it leaves out fails, and so does a file it says nothing about.
    nothing = [sys.executable, "-c", "print('{\"cases\": []}')"]
    assert conformance.main(["identity.json", "--", *nothing]) == 1
    assert ": the command gave no outcome" in capsys.readouterr().out
    for silent in ("pass", "print('{}')", "raise SystemExit(3)"):
        assert conformance.main(["identity.json", "--", sys.executable, "-c", silent]) == 1
    other = 'print(\'{"cases": [{"id": "none", "outcome": "pass"}]}\')'
    assert conformance.main(["identity.json", "--", sys.executable, "-c", other]) == 1
    assert "no case 'none'" in capsys.readouterr().out

    # No case ran, which is no pass.
    waits = ANSWER + "print(c.run(Path(sys.argv[1]).name).replace('\"pass\"', '\"notYet\"'))"
    assert conformance.main(["identity.json", "--", sys.executable, "-X", "utf8", "-c", waits]) == 3
    assert "run 0, pass 0, fail 0, not yet" in capsys.readouterr().out


def test_a_suite_without_files_is_no_pass(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    for directory in (tmp_path, tmp_path / "none"):
        monkeypatch.setattr(conformance, "VECTORS", directory)
        for args in ([], ["identity.json"], ["--data"]):
            assert conformance.main(args) == 3


def test_wrong_arguments_are_refused(capsys: pytest.CaptureFixture[str]) -> None:
    assert conformance.main(["none.json"]) == 2
    assert conformance.main(["--"]) == 2
    assert conformance.main(["--data"]) == 0
    assert capsys.readouterr().out.strip() == str(conformance.VECTORS)
