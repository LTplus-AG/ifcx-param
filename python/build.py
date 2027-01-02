# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""Builds the wheel into ``dist/``: checks the notices, copies the licence files and the conformance suite and
runs maturin, which must be on ``PATH``. Arguments go to ``maturin build``."""

import re
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent


def check_notices() -> None:
    """THIRD-PARTY.md names every Cargo dependency the module links, on any platform."""
    command = ["cargo", "tree", "-p", "ifcx-param-py", "--locked", "--target", "all"]
    command += ["-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}"]
    tree = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout
    linked = {line.split()[0] for line in tree.splitlines() if line.strip()}
    named = set(re.findall(r"`([^`]+)`", (HERE / "THIRD-PARTY.md").read_text("utf-8")))
    unnamed = sorted(name for name in linked - named if not name.startswith("ifcx-param"))
    if unnamed:
        sys.exit(f"python/THIRD-PARTY.md does not name {', '.join(unnamed)}")


def copy_licences() -> None:
    maths = ROOT / "rust" / "param" / "src" / "math"
    for file in (ROOT / "LICENSE", ROOT / "LICENSE-CC0-1.0.txt", maths / "NOTICE.md", maths / "LICENSE-libm.txt"):
        shutil.copyfile(file, HERE / file.name)


def copy_suite() -> None:
    """The vector files, as they are. The example files whose definitions some cases name stay out while the
    licence of the stock schemas in them is unclear (docs/README.md, Licence)."""
    suite = HERE / "src" / "ifcx_param" / "suite"
    shutil.rmtree(suite, ignore_errors=True)
    (suite / "vectors").mkdir(parents=True)
    for file in (ROOT / "spec" / "vectors").glob("*.json"):
        shutil.copyfile(file, suite / "vectors" / file.name)


if __name__ == "__main__":
    check_notices()
    copy_licences()
    copy_suite()
    command = ["maturin", "build", "--release", "--locked", "--out", "dist", *sys.argv[1:]]
    sys.exit(subprocess.run(command, cwd=HERE).returncode)
