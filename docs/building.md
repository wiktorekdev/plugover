# Building

Plugover is written in Rust. To build and test it:

```sh
cargo build --features window
cargo test --features window
```

Without the `window` feature you get only the command line and the background services.
[CONTRIBUTING](https://github.com/wiktorekdev/plugover/blob/main/CONTRIBUTING.md) lists the checks
to run before a pull request.

## The app window

The window is drawn with [Rune](https://github.com/anomalyco/rune). To open the one you built:

```sh
cargo run --features window -- open
```

To see a screen without opening a window, draw it with sample data into a picture.
`src/window/sample.rs` lists the scenes:

```sh
cargo run --features window,rune/devtools -- window --snap devices.png --scene devices
```

`scripts/pictures.sh` draws the pictures in these docs again.

## The Android app

```sh
scripts/android.sh debug            # for an emulator on this computer
scripts/android.sh debug arm64-v8a  # for a phone or TV box
scripts/android.sh                  # for every processor, as in a release
```

This needs the Android SDK with its NDK, `kotlinc` and Java 17 or 21, and leaves an `.apk` in
`dist/`. The screens are in `src/app/` and run on a computer too, with sample data:

```sh
PLUGOVER_ANDROID=1 cargo run --features window,rune/devtools -- window --snap app.png --scene devices --size 412x892
```

`PLUGOVER_TV=1` shows them as on a television, where 960x540 is the size to use.

## Release files

```sh
scripts/build.sh
```

This builds every release file into `dist/`. It needs Rust, cargo-zigbuild, bun and dpkg-deb. The
Linux programs are static, so they run on any distribution. The window needs the desktop's own
graphics drivers, which a static program cannot load, so it is built separately for glibc and packed
inside.

`scripts/sdl-devices.py` updates the list of controllers and wheels taken from SDL and
SDL_GameControllerDB.

## These docs

The docs are built with [mdBook](https://rust-lang.github.io/mdBook/). This shows them at
`http://localhost:3000` and rebuilds them when you save:

```sh
mdbook serve
```
