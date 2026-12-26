#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../rust"
sdk=$1
clang -fobjc-arc -F"$sdk" -c ../packaging/updater.m -o target/updater.o
# Cargo fingerprints linker arguments but does not track external object contents.
object="target/updater-$(shasum -a 256 target/updater.o | cut -d' ' -f1).o"
mv target/updater.o "$object"
clang -Werror -fobjc-arc -F"$sdk" -framework Sparkle -framework AppKit -Wl,-rpath,"$sdk" ../packaging/test-updater.m -o target/test-updater
target/test-updater
rustc --edition=2024 --crate-name dispatch_updater --crate-type rlib ../packaging/bridge.rs -o target/libdispatch_updater.rlib
bridge="target/libdispatch_updater-$(shasum -a 256 target/libdispatch_updater.rlib | cut -d' ' -f1).rlib"
mv target/libdispatch_updater.rlib "$bridge"
cargo rustc --locked -p dispatch --bin dispatch --features production \
    --config 'profile.distribution.inherits="release"' --profile distribution -- \
    --cfg dispatch_sparkle --extern "dispatch_updater=$PWD/$bridge" \
    -C link-arg="$PWD/$object" -L "framework=$sdk" -l framework=Sparkle \
    -l framework=AppKit -C link-arg=-Wl,-rpath,@executable_path/../Frameworks
