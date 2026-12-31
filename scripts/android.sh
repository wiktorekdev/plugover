#!/bin/bash
# Builds the Android app into dist/:
#   android.sh            plugover-android.apk for every ARM processor, small, for a release
#   android.sh release x86_64    the same build for one processor, to try it in an emulator
#   android.sh debug      the same for trying out: built faster, and only for this computer's emulators
#   android.sh debug arm64-v8a   ... for a phone (also armeabi-v7a, x86_64)
# Needs the Android SDK and NDK (ANDROID_HOME), kotlinc and Java 17 or 21. Rune's own builder does the rest.
# A release is signed with the key in RUNE_ANDROID_KEYSTORE, RUNE_ANDROID_STORE_PASS and
# RUNE_ANDROID_KEY_ALIAS. Android updates an app only with one signed by the same key: keep a backup.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}

# The builder of the same Rune the app is made with.
rev=$(sed -nE 's/^rune = \{.*rev = "([0-9a-f]+)".*/\1/p' Cargo.toml | head -1)
rune=target/rune-cli/$rev
[ -x "$rune/bin/rune" ] || cargo install --locked --git https://github.com/anomalyco/rune --rev "$rev" --root "$rune" rune-cli

# 1.2.3 is 1002003 to Android, which only looks whether the number went up.
IFS=. read -r major minor patch <<<"$version"
mkdir -p target/android dist
manifest=target/android/AndroidManifest.xml
sed -e "s/android:versionCode=\"1\"/android:versionCode=\"$((major * 1000000 + minor * 1000 + patch))\"/" \
    -e "s/android:versionName=\"0.0.0\"/android:versionName=\"$version\"/" android/AndroidManifest.xml >"$manifest"
grep -q "versionName=\"$version\"" "$manifest"

args=(--manifest-path android/Cargo.toml --android-manifest "$manifest" --target-dir target)
case ${1:-release} in
release)
    export PLUGOVER_RELEASE=1
    export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~"
    # Fat link-time optimization, as for the desktop programs, takes minutes longer per processor.
    export CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=4
    args+=(--release --compact --strip symbols --out-dir target/android/release)
    [ -z "${2:-}" ] || args+=(--abi "$2")
    out=target/android/release to=dist/plugover-android.apk
    ;;
debug)
    args+=(--abi "${2:-x86_64}" --out-dir target/android/debug)
    out=target/android/debug to=dist/plugover-android-debug.apk
    ;;
*)
    sed -n '2,7p' "$0" >&2
    exit 1
    ;;
esac
rm -f "$out"/*.apk
"$rune/bin/rune" android build "${args[@]}"
apks=("$out"/*.apk)
[ ${#apks[@]} = 1 ] || { echo "expected one .apk in $out, found: ${apks[*]}" >&2; exit 1; }
cp "${apks[0]}" "$to"
echo "$to"
