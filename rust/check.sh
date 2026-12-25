#!/usr/bin/env bash
# Regenerates rust/ from dispatch.bm with buttermilk-rust, fails if generated/ or tests/ changed
# (they must be committed as generated), builds the workspace with warnings as errors, and checks
# that the tests runner prints exactly what buttermilk-reference records for dispatch.bm.
# Usage: check.sh <buttermilk-lang checkout>
set -euo pipefail
bl=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

(cd "$bl/targets/rust" && cargo build -q --release)
"$bl/lean/.lake/build/bin/buttermilk" ir "$root/dispatch.bm" > "$work/program.json"
"$bl/targets/rust/target/release/buttermilk-rust" "$work/program.json" "$here"
if ! git -C "$root" diff --quiet -- rust/generated rust/tests rust/review.md || [ -n "$(git -C "$root" ls-files --others --exclude-standard -- rust/generated rust/tests)" ]; then
  echo "✗ rust/: the generated code differs from dispatch.bm; commit what buttermilk-rust wrote" >&2
  git -C "$root" status --short -- rust >&2
  exit 1
fi

(cd "$here" && RUSTFLAGS=-Dwarnings cargo build -q -p dispatch-generated -p dispatch-tests -p dispatch-agent)
rcode=0; "$bl/lean/.lake/build/bin/buttermilk-reference" "$root/dispatch.bm" > "$work/expected.txt" || rcode=$?
echo "exit $rcode" >> "$work/expected.txt"
code=0; "$here/target/debug/dispatch-tests" > "$work/actual.txt" || code=$?
echo "exit $code" >> "$work/actual.txt"
if cmp -s "$work/expected.txt" "$work/actual.txt"; then
  echo "✓ the generated Rust records what buttermilk-reference records for dispatch.bm ($(wc -l < "$work/expected.txt") lines)"
else
  echo "✗ the generated Rust differs from buttermilk-reference" >&2
  diff "$work/expected.txt" "$work/actual.txt" >&2 || true
  exit 1
fi

# The agent's implementations: the promises' tests and our own. Rune keeps notifications and the
# login item in memory, so the tests neither post to nor register with macOS.
(cd "$here" && RUNE_NOTIFY=memory RUNE_LOGIN_ITEM=memory cargo test -q -p dispatch-agent)
echo "✓ the platform implementations keep their promises and pass their tests"
