#!/bin/sh
# Everything the code must pass. Run from anywhere: sh scripts/check.sh
set -e
cd "$(dirname "$0")/.."
export CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=fallback
cargo fmt --all --check
cargo clippy --all-targets --workspace -q -- -D warnings
cargo test -q -p afterward-core -p afterward-task -p afterward-notify
python3 -I -B -m unittest discover -s scripts -p "test_*.py" -q
