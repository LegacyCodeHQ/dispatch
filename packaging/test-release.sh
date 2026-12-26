#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
bin=rust/target/release/dispatch
tag="v$("$bin" --version)"
bash packaging/check-tag.sh "$tag"
for invalid in "v0.0.0-invalid" "${tag#v}" "$tag-rc1" "v1/../../test" ""; do
    if bash packaging/check-tag.sh "$invalid" 2>/dev/null; then
        echo "Unexpected tag accepted: $invalid" >&2
        exit 1
    fi
done
python3 -B -m unittest discover -s packaging -p test_bump.py
python3 packaging/test_feed.py
