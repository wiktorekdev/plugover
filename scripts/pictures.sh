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
# The Android app, whose scenes are in src/app/sample.rs: a code and the devices side by side on a phone.
tmp=$(mktemp -d)
trap 'rm -r "$tmp"' EXIT
for theme in light dark; do
    for name in phone-code phone; do
        PLUGOVER_ANDROID=1 "${CARGO_TARGET_DIR:-target}/debug/plugover" window --snap "$tmp/$name.png" --scene "$name" --theme "$theme" --size 372x600 --scale 2 --at 0.5
        magick "$tmp/$name.png" \( +clone -alpha extract -fill black -colorize 100 -fill white -draw 'roundrectangle 0,0,743,1199,44,44' \) -alpha off -compose CopyOpacity -composite \
            -compose Over -fill none -stroke '#8883' -strokewidth 2 -draw 'roundrectangle 1,1,742,1198,43,43' "$tmp/$name.png"
    done
    magick "$tmp/phone-code.png" \( -size 32x1 xc:none \) "$tmp/phone.png" -background none +append "docs/img/android-phone-$theme.png"
done
# And on a television.
for name in devices; do
    PLUGOVER_ANDROID=1 PLUGOVER_TV=1 "${CARGO_TARGET_DIR:-target}/debug/plugover" window --snap "docs/img/android-$name.png" --scene "$name" --size 960x540 --scale 1.5 --at 0.5
done
