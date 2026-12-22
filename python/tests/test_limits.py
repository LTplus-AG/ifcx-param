# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

"""A call ends at its time, at its memory and on Ctrl-C, and lets other threads run."""

import json
import signal
import threading
import time

import pytest

import ifcx_param
from common import BUNDLE, CUBE, cube, definition, example, layer_of, loaded

#: More than any machine writes in the few seconds the tests give it.
LONG = 60.0


@pytest.fixture(scope="module")
def big() -> tuple[str, list[str]]:
    """A layer of many occurrences with many records each, which takes far longer than the tests wait."""
    document = loaded(definition([cube(f"b{i}", "size") for i in range(300)]))
    layer = layer_of(document, [f"o{i}" for i in range(20_000)])
    return json.dumps(layer), [document.canonical]


def test_time_runs_out(big: tuple[str, list[str]]) -> None:
    start = time.monotonic()
    with pytest.raises(TimeoutError, match="within 1 s"):
        ifcx_param.write_layer(*big, timeout=1.0)
    assert 1.0 <= time.monotonic() - start < LONG


def test_every_call_takes_a_time_limit() -> None:
    document = loaded(CUBE)
    with pytest.raises(TimeoutError):
        ifcx_param.load(CUBE, timeout=0)
    with pytest.raises(TimeoutError):
        document.flex(representations=["Body"], timeout=0)
    with pytest.raises(TimeoutError):
        document.bake(timeout=0)
    # Enough time changes nothing.
    assert document.bake(timeout=LONG) == document.bake()
    with pytest.raises(ValueError, match="timeout"):
        document.bake(timeout=-1)


def test_memory_runs_out() -> None:
    result = ifcx_param.load(CUBE, max_memory=0)
    assert not result["ok"] and result["diagnostics"] == [] and result["pending"]
    flex = loaded(CUBE).flex(representations=["Body"], max_memory=0)
    assert flex["pending"] and "sourceHash" not in flex


def test_ctrl_c_stops_a_call(big: tuple[str, list[str]]) -> None:
    timer = threading.Timer(0.5, signal.raise_signal, [signal.SIGINT])
    start = time.monotonic()
    timer.start()
    # Without a look at the signals the call would raise TimeoutError.
    with pytest.raises(KeyboardInterrupt):
        ifcx_param.write_layer(*big, timeout=LONG)
    assert time.monotonic() - start < LONG / 2


def test_other_threads_run_meanwhile(big: tuple[str, list[str]]) -> None:
    raised: list[BaseException] = []

    def call() -> None:
        try:
            ifcx_param.write_layer(*big, timeout=1.0)
        except TimeoutError as e:
            raised.append(e)

    thread = threading.Thread(target=call)
    thread.start()
    turns = 0
    while thread.is_alive():
        time.sleep(0.01)
        turns += 1
    assert len(raised) == 1 and turns > 10


def test_a_type_node_waits_for_its_turn_within_its_time() -> None:
    """A signal handler interrupts a call that holds the document, and calls ``type_node`` on it itself."""
    package = json.loads(example("wall-basin-catalog.json"))
    row = package["rows"]["B600"]
    package["rows"] |= {f"R{i}": {**row, "articleNumber": f"A{i}", "gtin": None} for i in range(9000)}
    packages = [json.dumps({**package, "version": f"1.0.{i}"}) for i in range(5)]
    document = loaded(example("wall-basin.json"), [*BUNDLE, *packages])
    pins: list[ifcx_param.Pin] = []
    for i, text in enumerate(packages):
        found = ifcx_param.digest(text)
        assert found["ok"]
        pins.append({"package": f"{package['id']}@1.0.{i}", "digest": found["digest"]})
    waited: list[bool] = []

    def handler(*_: object) -> None:
        try:
            document.type_node("B600", catalog=pins[0], part="values", timeout=0.05)
            waited.append(False)
        except TimeoutError:
            waited.append(True)

    before = signal.signal(signal.SIGINT, handler)
    try:
        for pin in pins:
            timer = threading.Timer(0.01, signal.raise_signal, [signal.SIGINT])
            timer.start()
            assert document.type_node("B600", catalog=pin, part="values")["ok"]
            timer.join()
    finally:
        signal.signal(signal.SIGINT, before)
    if not any(waited):
        pytest.skip("each package was read before the signal came")


def test_threads_share_a_document() -> None:
    document = loaded(CUBE)
    expected = document.bake()
    found: list[object] = []
    threads = [threading.Thread(target=lambda: found.append(document.bake())) for _ in range(8)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    assert found == [expected] * 8
