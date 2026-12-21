#!/usr/bin/env bash
# Build PatchBukkit (Java + Rust) and install it into plugins/.
# Requires: JDK 25+ and a Rust toolchain.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cd patchbukkit
./build.sh "$@"
