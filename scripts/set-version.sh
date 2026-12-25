#!/usr/bin/env bash
# Sets the version of both crates: scripts/set-version.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1

# The two lines of Cargo.toml marked "# release".
sed -i -E "/# release\$/ s/version = \"[^\"]*\"/version = \"$version\"/" Cargo.toml
[ "$(grep -cE "version = \"$version\".*# release\$" Cargo.toml)" = 2 ] || {
    echo "Couldn't find both version lines in Cargo.toml" >&2
    exit 1
}
# Brings Cargo.lock's entries for the two crates up to date, and no others.
cargo update --workspace --quiet
