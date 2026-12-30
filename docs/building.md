# Building

```sh
cargo test
scripts/build.sh    # release files in dist/
```

`scripts/build.sh` needs Rust, cargo-zigbuild, bun and dpkg-deb.

These docs are built with [mdBook](https://rust-lang.github.io/mdBook/):

```sh
mdbook serve        # http://localhost:3000, rebuilds on save
```

To update the controllers and wheels taken from SDL and SDL_GameControllerDB, see
`scripts/sdl-devices.py`.

## The window

The window is drawn with [Rune](https://github.com/anomalyco/rune) and compiled only with the
`window` feature:

```sh
cargo run --features window -- open
cargo run --features window,rune/devtools -- window --snap devices.png --scene devices
```

The second command draws a screen with sample data into a picture without opening a window;
`src/window/sample.rs` lists the scenes. `scripts/pictures.sh` draws the pictures in these docs again. Release builds for Linux are static, which graphics
drivers do not work with, so `scripts/build.sh` builds the window separately for glibc and packs
it inside.
