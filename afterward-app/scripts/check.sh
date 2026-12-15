#!/bin/sh
# Everything the code must pass. Run from anywhere: sh scripts/check.sh
set -e
cd "$(dirname "$0")/.."
export CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=fallback
cargo fmt --all --check
cargo clippy --locked --all-targets --workspace -q -- -D warnings
cargo test --locked -q --workspace
python3 -I -B -m unittest discover -s scripts -p "test_*.py" -q
python3 -I -B scripts/check_guards.py
