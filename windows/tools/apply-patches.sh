#!/usr/bin/env bash
# Applies windows/patches/<submodule>/*.patch to the vendored originals.
# The submodules point at the untouched upstream repositories; these patches
# are the only Windows changes made to them. Idempotent.
set -euo pipefail
HERE="$(cd "$(dirname "$0")/.." && pwd)"
for dir in "$HERE"/patches/*/; do
  name="$(basename "$dir")"
  repo="$HERE/vendor/$name"
  for p in "$dir"*.patch; do
    if git -C "$repo" apply --reverse --check "$p" 2>/dev/null; then
      echo "already applied: $name/$(basename "$p")"
    else
      git -C "$repo" apply "$p"
      echo "applied: $name/$(basename "$p")"
    fi
  done
done
