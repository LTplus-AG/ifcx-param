#!/usr/bin/env bash
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Builds the bench and runs it twice. Fails if the two runs count differently, and after the tables if a
# case was not counted.
set -euo pipefail
cd "$(dirname "$0")"
# The paths below are in this workspace, wherever other builds of the machine go.
unset CARGO_TARGET_DIR
out=target/op-bench
mkdir -p "$out"
cargo build --release --locked -p op-bench-guest --target wasm32-unknown-unknown
cargo build --release --locked
guest=target/wasm32-unknown-unknown/release/op_bench_guest.wasm
runs=()
for run in 1 2; do
  ./target/release/ifcx-param-op-bench "$guest" "$out/counts-$run.txt" "$out/times-$run.txt" 2> "$out/progress-$run.txt" &
  runs+=($!)
done
failed=0
for run in "${runs[@]}"; do wait "$run" || failed=1; done
rustc --version
echo "guest: $(wc -c < "$guest") bytes"
echo
echo "== wasm instructions, the same in both runs"
cmp "$out/counts-1.txt" "$out/counts-2.txt"
cat "$out/counts-1.txt"
echo
echo "== native microseconds of evaluation and bake, run 1 | run 2: rough, whatever else the machine does included"
paste -d '|' "$out/times-1.txt" <(sed 's/.*| //; s/^/ /' "$out/times-2.txt")
if [ "$failed" = 1 ]; then
  echo
  echo "== a run failed; how each ended"
  tail -n 1 "$out/progress-1.txt" "$out/progress-2.txt"
  exit 1
fi
