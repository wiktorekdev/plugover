#!/bin/sh
# Draws the pictures of the window in docs/img again, light and dark, from the sample screens in src/window/sample.rs.
set -eu
cd "$(dirname "$0")/.."
cargo build --features window,rune/devtools
for name in devices pair code sharing test automations; do
    # No higher than what is on it.
    size=1040x700
    [ "$name" = devices ] && size=1040x510
    for theme in light dark; do
        "${CARGO_TARGET_DIR:-target}/debug/plugover" window --snap "docs/img/$name-$theme.png" --scene "docs-$name" --theme "$theme" --size "$size" --scale 2 --at 0.5
    done
done
# The Android app, on a television. Its scenes are in src/app/sample.rs.
for name in devices code; do
    PLUGOVER_ANDROID=1 PLUGOVER_TV=1 "${CARGO_TARGET_DIR:-target}/debug/plugover" window --snap "docs/img/android-$name.png" --scene "$name" --size 960x540 --scale 1.5 --at 0.5
done
