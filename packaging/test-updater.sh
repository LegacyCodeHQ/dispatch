#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../rust"
sdk=$1
clang -Werror -fobjc-arc -F"$sdk" -framework Sparkle -framework AppKit -Wl,-rpath,"$sdk" ../packaging/test-updater.m -o target/test-updater
target/test-updater
