# How releases are made

Every release is built from the public source code by GitHub Actions, never on someone's own
computer.

1. A version tag starts the [release
   workflow](https://github.com/wiktorekdev/plugover/blob/main/.github/workflows/release.yml), which
   builds all files.
2. After the maintainer approves it, the workflow writes the checksums of the files to `SHA256SUMS`,
   signs that with Plugover's own key and adds a build attestation.
3. The maintainer publishes the files on the [releases
   page](https://github.com/wiktorekdev/plugover/releases).

`plugover update` checks the signature and the checksum before it installs anything.

You can check a downloaded file against the attestation with the [GitHub
CLI](https://cli.github.com):

```sh
gh attestation verify <file> --repo wiktorekdev/plugover
```

The Android app is also signed with a key of its own, because Android updates an app only with one
signed by the same key.

The Windows files are not signed with a Windows certificate, which is why SmartScreen may warn about
them.

On Windows, setup also downloads [usbipd-win](https://github.com/dorssel/usbipd-win) or
[usbip-win2](https://github.com/vadimgrn/usbip-win2) from their own releases and compares them with
a checksum built into Plugover.

If a file looks wrong, report it privately on the [Security
tab](https://github.com/wiktorekdev/plugover/security).
