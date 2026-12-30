# How releases are made

Every file is built from the public source code by GitHub Actions, never on someone's own computer.

1. A version tag starts the
   [release workflow](https://github.com/wiktorekdev/plugover/blob/main/.github/workflows/release.yml).
2. It publishes the files on the [releases page](https://github.com/wiktorekdev/plugover/releases) with
   a build attestation and `SHA256SUMS`, signed with Plugover's own key.
3. `plugover update` checks that signature before it installs anything
   ([Security](security.md)).

The Windows builds have no Windows certificate, so SmartScreen may warn about them.

On Windows, setup also downloads [usbipd-win](https://github.com/dorssel/usbipd-win) or
[usbip-win2](https://github.com/vadimgrn/usbip-win2) from their own releases and checks them against a
checksum fixed in Plugover.

If a file looks wrong, report it privately on the
[Security tab](https://github.com/wiktorekdev/plugover/security).
