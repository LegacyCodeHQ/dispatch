#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../rust"
sdk=$1
clang -fobjc-arc -F"$sdk" -c ../packaging/updater.m -o target/updater.o
cargo rustc --locked -p dispatch --bin dispatch --features production \
    --config 'profile.distribution.inherits="release"' --profile distribution -- \
    -C link-arg="$PWD/target/updater.o" -L "framework=$sdk" -l framework=Sparkle \
    -l framework=AppKit -C link-arg=-Wl,-rpath,@executable_path/../Frameworks
