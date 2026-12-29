# Install

Run the installer on both computers. It downloads and checks the release, then asks which
role this computer has: **sender** where the devices are plugged in, **receiver** where you use them.
From version 0.14 you can choose both; before that, run the installer once for each.

**Linux** (x86_64, aarch64 and armv7, so a Raspberry Pi works too):

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh
```

**Windows** (x86_64, and ARM64 from version 0.14):

Download the `.exe` from the [latest release](https://github.com/wiktorekdev/plugover/releases/latest)
and open it. It is not signed with a Windows certificate, so SmartScreen may stop it: choose
**More info**, then **Run anyway**. From version 0.14 setup runs in a window: it asks what the
computer is for, shows its plan, and shows the pairing code at the end. Opened again, it updates or
uninstalls. Or, in PowerShell, setup in the terminal:

```powershell
irm https://github.com/wiktorekdev/plugover/releases/latest/download/installer.ps1 | iex
```

There are also `.deb` packages on the [releases page](https://github.com/wiktorekdev/plugover/releases/latest).

**Code signing policy:** the Windows builds are not signed with a Windows
certificate yet. [How releases are made](code-signing.md) · [Privacy policy](privacy.md)

## What setup does

It shows its plan first and changes nothing until you agree.

On the **sender** it loads the `usbip-host` kernel module (or installs usbipd-win on Windows), starts
the sender service, and opens TCP port 7275 and mDNS in the firewall for your local network. It asks
which networks to let receivers in from; give more than one with commas, such as
`192.168.1.0/24,10.0.0.0/24`. If Tailscale runs there, it asks whether to let receivers in over it too
([Playing away from home](remote.md)). At the end it shows a pairing code.

On the **receiver** it loads `vhci-hcd` (or installs the usbip-win2 driver on Windows) and starts the
receiver daemon as your user, with an icon in the system tray ([The Plugover app](panel.md)). Where needed it adds udev rules and a `plugover` group, so you may plug
devices in and use Bluetooth devices and keyboards from a sender; after joining the group, log out
and back in. It adds Plugover to the app menu, a plugin to punktfunk that tells it when a stream runs, and a prep command to Sunshine and
its forks, if it finds them.

On Linux it also installs tab completion for bash, zsh and fish. [Files and services](files.md)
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
nothing by itself; from version 0.14, `plugover update --notify off` stops that.

From version 0.14 on, Plugover checks that the new version runs. If it does not, the one from before
comes back and runs again, and Plugover says what went wrong.

## Removing

```sh
plugover setup --uninstall
```

Add `--purge` to delete pairings and settings too, or `--sender` / `--receiver` to remove only one role.
