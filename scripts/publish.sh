#!/usr/bin/env bash
# Publishes both crates to crates.io, the engine first, since the plugin
# depends on it. Leaves out one that's already there at this version.
#   scripts/publish.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1

published() {
    curl -sf -o /dev/null -A "bevy-hrc-lighting-release" \
        "https://crates.io/api/v1/crates/$1/$version"
}

for crate in hrc-lighting bevy-hrc-lighting; do
    if published "$crate"; then
        echo "$crate $version is already on crates.io"
    else
        # Waits until the crate can be downloaded before it returns.
        cargo publish -p "$crate" --locked
    fi
done
