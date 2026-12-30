# Contributing

Bug reports, reports of how Plugover ran on your hardware, and pull requests are all welcome. For
something bigger than a fix, open an [idea](https://github.com/wiktorekdev/plugover/issues/new?template=3-idea.yml)
first, so we can agree on the shape before you write it. Security problems go
[privately](https://github.com/wiktorekdev/plugover/security/advisories/new), not in an issue.

## Building and checking

[Building](docs/building.md) has the basics. CI runs these, so run them before you push:

```sh
cargo test --features window
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features window -- -D warnings
cargo clippy --all-targets --features window --target x86_64-pc-windows-gnu -- -D warnings   # the Windows code
cargo clippy --all-targets --target x86_64-unknown-linux-musl -- -D warnings

cd plugin
bun install
bun test
bun run typecheck
```

Leave the version in `Cargo.toml` and `plugin/package.json` as it is; it changes with a release.

## Pull requests

- One change per pull request, with what it changes and why.
- Say what you tested it on: which sender and receiver, which device. USB, kernels and drivers behave
  differently on real hardware than in tests, so this matters more than usual.
- When it changes something users see, update the page in `docs/` that describes it (`mdbook serve`
  shows the result).
- Write for people who use Plugover, not for those who wrote it: in the docs, in error messages and
  in the CLI's help.

By contributing you agree that your work is released under the [GPL-3.0-or-later license](LICENSE).
