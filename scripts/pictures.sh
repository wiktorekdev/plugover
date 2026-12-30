#!/bin/sh
# Draws the pictures of the window in docs/img again, from the sample screens in src/window/sample.rs.
set -eu
cd "$(dirname "$0")/.."
cargo build --features window,rune/devtools
for name in devices pair code sharing test automations; do
    "${CARGO_TARGET_DIR:-target}/debug/plugover" window --snap "docs/img/$name.png" --scene "docs-$name" --theme light --scale 2 --at 0.5
done
