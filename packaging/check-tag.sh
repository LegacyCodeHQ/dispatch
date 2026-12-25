#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(rust/target/release/dispatch --version)
if [[ ! $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ || ${1:-} != "v$version" ]]; then
    echo "Expected release tag v$version" >&2
    exit 1
fi
