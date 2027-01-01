#!/usr/bin/env bash
# Builds the project page, with the sandbox and the guide in it, into target/site:
#
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version <the one this asks for> --locked
#   cargo install mdbook --version 0.5.4 --locked
#   ./scripts/build-site.sh
#   python -m http.server --directory target/site
#
# It needs a web server, as browsers don't load WebAssembly from files. A
# build takes minutes; `QUICK=1` makes a much bigger one in far less time.
# For the guide alone, see book/README.md.
set -euo pipefail
cd "$(dirname "$0")/.."

out=target/site
bindgen="${WASM_BINDGEN:-wasm-bindgen}"
mdbook="${MDBOOK:-mdbook}"

# The tool and the crate must be the same version.
wanted=$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"$/\1/p')
found=$("$bindgen" --version 2>/dev/null | cut -d' ' -f2 || true)
if [[ "$found" != "$wanted" ]]; then
    echo "Needs wasm-bindgen $wanted, found ${found:-none}. Install it with:" >&2
    echo "  cargo install wasm-bindgen-cli --version $wanted --locked" >&2
    exit 1
fi

if ! "$mdbook" --version > /dev/null 2>&1; then
    echo "Needs mdbook. Install it with:" >&2
    echo "  cargo install mdbook --version 0.5.4 --locked" >&2
    exit 1
fi

if [[ -n "${QUICK:-}" ]]; then
    export CARGO_PROFILE_WEB_LTO=off CARGO_PROFILE_WEB_CODEGEN_UNITS=16
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo build --locked --profile web --target wasm32-unknown-unknown \
    -p bevy_hrc_lighting --example sandbox

mkdir -p "$out/images"
cp -r site/. "$out/"
cp docs/images/*.png "$out/images/"
"$mdbook" build book --dest-dir "$PWD/$out/guide"
"$bindgen" --target web --no-typescript --remove-name-section --remove-producers-section \
    --out-name sandbox --out-dir "$out/demo" \
    "$CARGO_TARGET_DIR/wasm32-unknown-unknown/web/examples/sandbox.wasm"

# How much there is to load: unpacked for the progress bar, and as a web
# server sends it for the project page.
wasm="$out/demo/sandbox_bg.wasm"
bytes=$(wc -c < "$wasm" | tr -d ' ')
packed=$(($(gzip -c "$wasm" | wc -c) / 1000000 + 1))
sed "s/<html lang=\"en\">/<html lang=\"en\" data-wasm-bytes=\"$bytes\">/" \
    site/demo/index.html > "$out/demo/index.html"
sed "s/<span id=\"size\">[0-9]*</<span id=\"size\">$packed</" \
    site/index.html > "$out/index.html"

echo "Built $out: the sandbox is $((bytes / 1000000)) MB, about $packed MB to download."
