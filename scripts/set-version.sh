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
# What the README and the site tell people to add: "0.2" for 0.2.0.
sed -i -E "/bevy_hrc_lighting = / s/\"[0-9][^\"]*\"/\"${version%.*}\"/" README.md site/index.html
# Brings Cargo.lock's entries for the two crates up to date, and no others.
cargo update --workspace --quiet
