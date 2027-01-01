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
# What the README, the site and the guide tell people to add: "0.2" for 0.2.0.
minor=${version%.*}
sed -i -E "/bevy_hrc_lighting = / s/\"[0-9][^\"]*\"/\"$minor\"/" README.md site/index.html \
    book/src/quick-start.md
# Which Bevy it's for has to be written by hand.
for readme in README.md crates/bevy_hrc_lighting/README.md; do
    grep -q "^| $minor |" "$readme" || {
        echo "Add a row for $minor to the table of versions in $readme" >&2
        exit 1
    }
done
# Brings Cargo.lock's entries for the two crates up to date, and no others.
cargo update --workspace --quiet
