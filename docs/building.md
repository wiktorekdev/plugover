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

## Build the standalone panel without punktfunk

From the repository root on Linux, run:

```sh
(cd ui && bun install --frozen-lockfile && bun run build)
PLUGOVER_UI="$PWD/ui/dist" cargo build --locked
```

The host service serves the files embedded in its own binary. Opening the page with
a newer CLI while an older service is running still shows the older page.
The optional plugin copies the same build when you run `bun run build` in `plugin/`.
