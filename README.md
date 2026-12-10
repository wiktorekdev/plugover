<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/plugover-logo-dark.svg">
    <img alt="Plugover" src="docs/img/plugover-logo-light.svg" height="56">
  </picture>
</h1>

[![Release](https://img.shields.io/github/v/release/wiktorekdev/plugover?label=release&color=3f3f46&labelColor=27272a)](https://github.com/wiktorekdev/plugover/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/wiktorekdev/plugover/ci.yml?branch=main&label=CI&labelColor=27272a)](https://github.com/wiktorekdev/plugover/actions/workflows/ci.yml)
[![License](https://img.shields.io/github/license/wiktorekdev/plugover?color=3f3f46&labelColor=27272a)](LICENSE)

Plug a wheel, pedals or controller into the computer next to you and use it on the gaming PC you
stream from. Plugover forwards the real USB device over your network, so force feedback and vendor
software keep working. Devices connect when a stream starts and come back when it ends.

A free, open-source alternative to VirtualHere for Moonlight with Sunshine, Apollo or punktfunk.
Under the hood it is USB/IP, with pairing and encryption added.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/comparison-dark.webp">
  <img alt="Plugover, VirtualHere and plain USB/IP compared by price, open source, encryption, stream handoff and setup. See the text comparison in the guide." src="docs/img/comparison-light.webp" width="760">
</picture>

VirtualHere also shares devices from [Android](https://www.virtualhere.com/android) and
[macOS](https://www.virtualhere.com/osx_server_software). Plugover supports Linux and Windows.
[Text comparison](docs/index.md#compared-with).

## Install

Run on the computer the devices are plugged into (the relay) first, then on the gaming PC (the
host). Setup asks which one it is.

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh
```

```powershell
irm https://github.com/wiktorekdev/plugover/releases/latest/download/installer.ps1 | iex
```

The relay shows a six-digit code; enter it on the host with `plugover pair` or on the Plugover page.

## Guide

[wiktorekdev.github.io/plugover](https://wiktorekdev.github.io/plugover/): pairing, auto-connect,
wheels and their drivers, Bluetooth, which streaming apps it follows, what has been tested, and
troubleshooting. `plugover doctor` says what is wrong on either computer.

Found a bug? [Open an issue](https://github.com/wiktorekdev/plugover/issues/new?template=1-bug.yml)
with `plugover doctor --report` from both computers. Security: [SECURITY.md](SECURITY.md).

[MIT](LICENSE)
