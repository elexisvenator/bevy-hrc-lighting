#!/usr/bin/env bash
# Prints what CHANGELOG.md says of a version, for its GitHub release:
#   scripts/release-notes.sh 0.2.0
# Fails if it says nothing.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1

notes=$(awk -v heading="## $version" '
    { sub(/\r$/, "") }
    /^## / { inside = $0 == heading; next }
    inside
' CHANGELOG.md)
[[ "$notes" =~ [^[:space:]] ]] || {
    echo "Add a section for $version to CHANGELOG.md, under \"## $version\"" >&2
    exit 1
}
# Without the empty lines at either end.
sed '/./,$!d' <<< "$notes"
