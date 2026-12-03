# Install

Install the relay first, then the host. The installer downloads the release, checks it, and asks
which role this computer has.

**Linux** (x86_64, aarch64 and armv7, so a Raspberry Pi works too):

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh
```

**Windows** (PowerShell):

```powershell
irm https://github.com/wiktorekdev/plugover/releases/latest/download/installer.ps1 | iex
```

There are also `.deb` packages on the [releases page](https://github.com/wiktorekdev/plugover/releases/latest).
A WinGet package (`wiktorekdev.Plugover`) is waiting for approval.

## What setup does

On the **relay** it loads the `usbip-host` kernel module (or installs usbipd-win on Windows), starts
the relay service, and opens TCP port 7275 in the firewall for your local network. It asks which
networks to let hosts in from; give more than one with commas, such as `192.168.1.0/24,10.0.0.0/24`.
At the end it shows a pairing code.

On the **host** it loads `vhci-hcd` (or installs the usbip-win2 driver on Windows), starts the host
daemon, adds the Plugover page to the punktfunk console, and hooks into Sunshine if it finds one.

To skip the questions:

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh -s -- --relay --lan 192.168.1.0/24 --yes
```

## SteamOS

The relay keeps its binary in `/var/lib/plugover`, because a SteamOS update wipes `/usr`. Nothing
else is different.

## Updating

```sh
plugover update
```

Run it on the host and on every relay. Pairings and settings stay. It only installs a release with
a valid signature.

## Removing

```sh
plugover setup --uninstall
```

Add `--purge` to delete pairings and settings too, or `--relay` / `--host` to remove only one role.
