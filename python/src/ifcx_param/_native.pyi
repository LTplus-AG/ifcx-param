# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The module rust/param-py builds.
from typing import Literal, TypeAlias, final

_Limits: TypeAlias = tuple[float | None, int]

VERSION: str

@final
class ParamDocument:
    def form(self) -> Literal["source", "canonical"]: ...
    def canonical(self) -> str: ...
    def describe(self) -> str: ...
    def flex(
        self,
        values: str,
        representations: list[str],
        handedness: str,
        context: str,
        part: str | None,
        max_bytes: int | None,
        limits: _Limits,
    ) -> str: ...
    def bake(self, values: str, representations: list[str], handedness: str, context: str, limits: _Limits) -> str: ...
    def type_node(
        self,
        row: str,
        values: str,
        catalog: tuple[str, str] | None,
        part: str | None,
        max_bytes: int | None,
        limits: _Limits,
    ) -> str: ...
    def check_package(self, text: str, max_bytes: int | None, limits: _Limits) -> str: ...
    def source(self, limits: _Limits) -> str | None: ...
    def case_count(self) -> int: ...
    def run_case(self, index: int, max_bytes: int | None, limits: _Limits) -> str | None: ...

def load(
    text: str,
    documents: list[str],
    meshes: list[str],
    max_bytes: int | None,
    limits: _Limits,
) -> tuple[ParamDocument | None, str | None]: ...
def write_layer(
    input: str, documents: list[str], meshes: list[str], limits: _Limits
) -> tuple[str | None, str]: ...
def run_vectors(name: str, source: str, carriers: list[str]) -> str: ...
def digest(text: str) -> tuple[str | None, str | None]: ...
