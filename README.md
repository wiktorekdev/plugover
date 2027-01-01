<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/img/plugover-logo-dark.svg">
    <img alt="Plugover" src="docs/img/plugover-logo-light.svg" height="56">
  </picture>
</h1>

[![Release](https://img.shields.io/github/v/release/wiktorekdev/plugover?label=release&color=3f3f46&labelColor=27272a)](https://github.com/wiktorekdev/plugover/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/wiktorekdev/plugover/ci.yml?branch=main&label=CI&labelColor=27272a)](https://github.com/wiktorekdev/plugover/actions/workflows/ci.yml)
[![License](https://img.shields.io/github/license/wiktorekdev/plugover?color=3f3f46&labelColor=27272a)](LICENSE)

Plugover lets you use USB devices plugged into another computer. It's a free, open-source
alternative to VirtualHere for Windows and Linux, with an Android app for sharing devices from a
phone, tablet or TV box.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/devices-dark.png">
  <img alt="The Plugover window: devices in use on this PC and those still on the sender, each with a button to connect or return it" src="docs/img/devices-light.png" width="760">
</picture>

Plugover uses USB/IP and adds pairing, encrypted connections, per-device sharing rules, and a
desktop app. You can use it on your local network, through Tailscale or over the internet.
With Sunshine, Apollo or punktfunk, devices connect when a stream starts and return when it ends.

**[Read the documentation](https://wiktorekdev.github.io/plugover/)**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/readme-comparison-dark.webp">
  <img alt="Plugover, VirtualHere and plain USB/IP compared in that order. Price: free, paid for two or more devices, free. Open source: GPL-3.0, proprietary, yes. Encryption: always on, SSL with a licence, none built in. Stream integration: built in, not built in, not built in. Installation: same installer, separate downloads, manual setup." src="docs/img/readme-comparison-light.webp" width="760">
</picture>

## Install

Install on both computers. Choose **Sender** on the computer with the USB devices and
**Receiver** on the computer that will use them.

**Linux** (x86-64, arm64, armv7)

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh
```

**Windows** (x86-64, arm64)

Download the `.exe` from the [latest release](https://github.com/wiktorekdev/plugover/releases/latest)
and open it. If SmartScreen stops it, choose **More info**, then **Run anyway**.

**Android** (sender only)

Install `plugover-android.apk` from the [latest
release](https://github.com/wiktorekdev/plugover/releases/latest). The app is new and has been tested
only on emulators: [what to know](https://wiktorekdev.github.io/plugover/android.html).

See also [how releases are made](https://wiktorekdev.github.io/plugover/code-signing.html) and the
[privacy policy](https://wiktorekdev.github.io/plugover/privacy.html).

## License

Copyright (C) 2026 wiktorekdev. Plugover is free software under the
[GNU General Public License](LICENSE), version 3 or later. You can use, change and share it. If you
share a changed version, its source code has to stay open under the same license.
