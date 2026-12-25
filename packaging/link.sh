#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../rust"
sdk=$1
clang -fobjc-arc -F"$sdk" -c ../packaging/updater.m -o target/updater.o
# Cargo fingerprints linker arguments but does not track external object contents.
object="target/updater-$(shasum -a 256 target/updater.o | cut -d' ' -f1).o"
mv target/updater.o "$object"
cargo rustc --locked -p dispatch --bin dispatch --features production \
    --config 'profile.distribution.inherits="release"' --profile distribution -- \
    -C link-arg="$PWD/$object" -L "framework=$sdk" -l framework=Sparkle \
    -l framework=AppKit -C link-arg=-Wl,-rpath,@executable_path/../Frameworks
