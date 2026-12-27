#!/bin/sh
set -eu
cd "$(dirname "$0")/../GeneralsRust"
cargo build --locked -p generals_main --bin balance_lab
exec python3 ../BalanceLab/lab.py "$@"
