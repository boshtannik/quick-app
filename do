#!/bin/sh
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR_XTASK:-.target-xtask}"
exec cargo run --quiet --package xtask --bin xtask -- "$@"
