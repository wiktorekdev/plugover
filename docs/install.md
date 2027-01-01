# Install

Install Plugover on both computers. Setup asks which role each one has: **sender** where the devices
are plugged in, **receiver** where you use them. A computer can have both roles, and you can change
them later in **Settings**.

## Linux

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh
```

The installer works on any distribution with systemd, on x86-64, ARM64 and 32-bit ARM (ARMv7). On
32-bit ARM Plugover has no window, only the [command line](cli.md).

The sender needs the `usbip-host` kernel module and the receiver `vhci-hcd`. Most distributions
include both; some keep them in a separate package, usually called `linux-modules-extra` or `usbip`.

The [latest release](https://github.com/wiktorekdev/plugover/releases/latest) also has `.deb`
packages. After installing one, run `plugover setup` to choose the role.

## Windows

Download the `.exe` for your processor, `x86_64` or `aarch64` (ARM), from the [latest
release](https://github.com/wiktorekdev/plugover/releases/latest) and open it. If SmartScreen stops
it, choose **More info**, then **Run anyway**.

You can also install from PowerShell, where SmartScreen does not ask:

```powershell
irm https://github.com/wiktorekdev/plugover/releases/latest/download/installer.ps1 | iex
```

## Android

An Android phone, tablet or TV box can be a sender. [Android](android.md) says how to install the
app and what is different there.

## For a computer without Plugover

A Raspberry Pi can be the receiver for a computer you cannot install anything on, and hand the
devices on to it [over a USB cable](cable.md).

## What setup does

Setup shows its plan first and changes nothing until you agree. [Files and services](files.md) lists
everything it adds.

On the **sender** it:

- prepares USB sharing: the `usbip-host` module on Linux,
  [usbipd-win](https://github.com/dorssel/usbipd-win) on Windows
- installs a service that starts with the computer
- lets your local network in through the firewall, on TCP port 7275 and mDNS, and receivers [over
  Tailscale](remote.md#over-tailscale) if it runs there
- shows a pairing code

On the **receiver** it:

- prepares virtual USB ports: the `vhci-hcd` module on Linux, the
  [usbip-win2](https://github.com/vadimgrn/usbip-win2) driver on Windows
- installs Plugover to run in the background when you sign in
- on Linux, gives your user the rights to plug devices in, which may take signing out and back in
- if it finds Sunshine, one of its forks or punktfunk, has them tell Plugover when a stream runs

Both get Plugover in the app menu and tab completion in the terminal.

## Without questions

Options passed to the installer go to setup:

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh -s -- --sender --lan 192.168.1.0/24 --yes
```

`--lan` names the networks receivers may connect from, separated by commas. `plugover setup --help`
lists the other options.

## Updating

Open **Settings** and choose **Check for updates**, or run `plugover update`. Update the receiver
and every sender; a receiver can also [update its senders](panel.md#senders). Pairings and settings
stay.

Plugover installs only releases with a valid signature. If a new version does not work, the previous
one comes back.

The receiver looks for new releases twice a day and tells you about them, but installs nothing by
itself. `plugover update --notify off` turns this off.

If you installed a `.deb`, update by installing the newer one.

## Removing

```sh
plugover setup --uninstall
```

This removes both roles; add `--sender` or `--receiver` to remove only one. Pairings and settings
are kept for a later install unless you add `--purge`. On Windows you can also open the installer
again. The USB drivers it installed stay, and you can remove them in the Windows settings under
**Apps**.
