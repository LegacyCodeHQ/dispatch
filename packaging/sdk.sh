#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p rust/target
cd rust/target
version=$(cat ../../packaging/sparkle-version)
sha=d1ab0b72bb04127d1bc3c530a65521a69399149c772d18937e4b5a18a73ade98
archive=Sparkle-$version.tar.xz
if [[ ! -f "$archive" ]]; then
    curl -fsSL --proto '=https' "https://github.com/sparkle-project/Sparkle/releases/download/$version/$archive" -o "$archive.part"
    mv "$archive.part" "$archive"
fi
echo "$sha  $archive" | shasum -a 256 -c -
mkdir -p sparkle-$version
tar xf "$archive" -C sparkle-$version
