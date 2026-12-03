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
