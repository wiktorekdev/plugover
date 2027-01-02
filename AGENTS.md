# Plugover

Forwards USB devices from a **sender** (where they are plugged in) to a **receiver** (the computer
that uses them).

## Checks

Run the checks in [CONTRIBUTING.md](CONTRIBUTING.md) after changing code. Changes to only text or
pictures need none.

After changing a screen, look at it. This draws it to a file; the scenes are in `sample.rs`:

```sh
cargo run --features window,rune/devtools -- window --snap out.png --scene devices
```

Tests need no root and no USB hardware.

## What the code does not tell you

- People read **sender** and **receiver** everywhere. The code, the services and the settings files
  say `relay` and `host` for the same two. Do not rename them: updates from older versions look for
  the old names, and pairing depends on them.
- The two computers often run different versions, so new fields on the wire or in the API get
  `#[serde(default)]`, and settings files from older versions have to keep loading. Versions before
  0.21 are the exception: a receiver only tells them to update.
- Linux releases are static musl builds, so no dependencies that need C libraries. Only the window
  is built with glibc.
- What setup installs, uninstall removes, and `docs/files.md` lists. A protocol change also updates
  `SECURITY.md`.

## Words

Plugover is for any USB device, and streaming games is an extra. Write short and plain, for people
who use it. Do not promise devices that `docs/compatibility.md` does not list.

A commit message is one plain sentence about the effect, without a prefix.

If you open a pull request, add a line with your tool and model: `**AI:** Codex, gpt-5.5`.

## Releases

Bump the version in `Cargo.toml` and `plugin/package.json`, then push a `vX.Y.Z` tag. The workflow
builds everything and leaves a draft. Write the notes for users, like the earlier ones.
