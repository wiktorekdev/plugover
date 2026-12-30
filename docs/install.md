# Install

Run the installer on both computers. It downloads and checks the release, then asks which
role this computer has: **sender** where the devices are plugged in, **receiver** where you use them.
You can choose both, or change it later in **Settings**.

**Linux** (x86_64, aarch64 and armv7, so a Raspberry Pi works too):

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh
```

**Windows** (x86_64 and ARM64):

Download the `.exe` from the [latest release](https://github.com/wiktorekdev/plugover/releases/latest)
and open it. If SmartScreen stops it, choose **More info**, then **Run anyway**. Opened again later, it
updates or uninstalls. If you would rather use PowerShell, this does the same,
and SmartScreen does not ask:

```powershell
irm https://github.com/wiktorekdev/plugover/releases/latest/download/installer.ps1 | iex
```

The Linux installer is the same for every distribution. There are also `.deb` packages on the
[releases page](https://github.com/wiktorekdev/plugover/releases/latest), but no repository for them: to
update, download and install the newer one.

## What setup does

It shows its plan first and changes nothing until you agree.

On the **sender** it loads the `usbip-host` kernel module (or installs usbipd-win on Windows), starts
the sender service, and opens TCP port 7275 and mDNS in the firewall for your local network. It asks
which networks to let receivers in from; give more than one with commas, such as
`192.168.1.0/24,10.0.0.0/24`. If Tailscale runs there, it asks whether to let receivers in over it too
([Over the internet](remote.md)). At the end it shows a pairing code.

On the **receiver** it loads `vhci-hcd` (or installs the usbip-win2 driver on Windows) and starts the
receiver daemon as your user, with an icon in the system tray ([The Plugover app](panel.md)). Where needed it adds udev rules and a `plugover` group, so you may plug
devices in and use Bluetooth devices and keyboards from a sender; after joining the group, log out
and back in. It adds Plugover to the app menu, a plugin to punktfunk that tells it when a stream runs, and a prep command to Sunshine and
its forks, if it finds them.

It also installs tab completion for bash, zsh, fish and [PowerShell](cli.md). [Files and services](files.md)
lists everything it touches.

To skip the questions:

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh -s -- --sender --lan 192.168.1.0/24 --yes
```

## SteamOS

The sender keeps its binary in `/var/lib/plugover`, because a SteamOS update wipes `/usr`. Nothing
else is different.

## Updating

```sh
plugover update
```

Run it on the receiver and on every sender. Pairings and settings stay. It only installs a release with
a valid signature. The receiver also looks for new releases twice a day and tells you, but installs
nothing by itself. `plugover update --notify off` stops that.

If the new version does not run, the one from before comes back, and Plugover says what went wrong.

## Removing

```sh
plugover setup --uninstall
```

Add `--purge` to delete pairings and settings too, or `--sender` / `--receiver` to remove only one role.
