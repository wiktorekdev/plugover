#!/bin/sh
# Draws the pictures of the window in docs/img again, light and dark, from the sample screens in src/window/sample.rs.
set -eu
cd "$(dirname "$0")/.."
cargo build --features window,rune/devtools
for name in devices pair code sharing test automations; do
    for theme in light dark; do
        "${CARGO_TARGET_DIR:-target}/debug/plugover" window --snap "docs/img/$name-$theme.png" --scene "docs-$name" --theme "$theme" --scale 2 --at 0.5
    done
done
