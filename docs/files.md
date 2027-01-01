# Files and services

This page lists everything Plugover adds to a computer. In file and service names, `relay` is the
sender and `host` is the receiver.

`plugover setup --uninstall` removes all of it, except pairings and settings, which go too if you
add `--purge`, and the USB drivers setup installed on Windows.

## Linux sender

| What | Where |
|---|---|
| Program | `/usr/local/bin/plugover`; on SteamOS, where updates wipe `/usr`, `/var/lib/plugover/plugover` |
| Service | `/etc/systemd/system/plugover-relay.service` |
| Update service, runs only during an update | `/etc/systemd/system/plugover-relay-update.service` |
| Helper that asks a desktop not to sleep, runs only while a device is in use | `plugover-awake-….service`, which systemd keeps in memory |
| Pairings, sharing and Bluetooth choices | `/var/lib/plugover/relay.toml`, readable only by root, and an empty `relay.lock` |
| Open pairing code | `/var/lib/plugover/pairing.toml` |
| Update request and progress | `/var/lib/plugover/relay-update.toml` and `relay-update.lock` |
| Socket for the Plugover app | `/var/lib/plugover/relay.sock`, only for root |
| Kernel modules loaded at boot | `/etc/modules-load.d/plugover-usbip-host.conf` |
| Firewall rules for TCP 7275 and mDNS | In firewalld, ufw or `/etc/nftables.conf`, whose original is kept as `nftables.conf.plugover-backup`. `/var/lib/plugover/firewall` records them for updates and uninstalling |
| App menu entry and icon | The same as on a receiver, if the sender has a desktop |
| Tab completion | In `/usr/local/share`, for bash, zsh and fish |

## Linux receiver

| What | Where |
|---|---|
| Program | `~/.local/bin/plugover` |
| Service, for your user | `~/.config/systemd/user/plugover-host.service` |
| Pairings, connection rules and names | `~/.config/plugover/host.toml`, and an empty `host.lock` |
| Connected devices, to keep them when Plugover restarts | `~/.config/plugover/host.plugged.toml` |
| Automations | `~/.config/plugover/automations.toml`, and a copy called `automations.unread.toml` if it could not be read |
| Window settings and battery history | `~/.config/plugover/window.toml` and `battery.toml` |
| Socket for the app and commands | `~/.local/state/plugover/host.sock` |
| Kernel modules loaded at boot | `/etc/modules-load.d/plugover-vhci-hcd.conf` |
| Permissions, where needed | `/etc/udev/rules.d/70-plugover-{vhci,uhid,input}.rules` and the group `plugover` |
| App menu entry | `~/.local/share/applications/plugover.desktop` |
| Icon | `~/.local/share/icons/hicolor/scalable/apps/plugover.svg` |
| Tab completion | `~/.local/share/bash-completion/completions/plugover`, `~/.config/fish/completions/plugover.fish` and `/usr/local/share/zsh/site-functions/_plugover` |
| punktfunk plugin | `~/.config/punktfunk/plugins/vendor/punktfunk-plugin-plugover-<version>.tgz` |
| Sunshine and its forks | A prep command in the app's configuration file, with a copy of the original beside it |

The `.deb` package puts the program in `/usr/bin` and the menu entry, icon and tab completion in
`/usr/share`. Logs go to the system journal, and the log of the last setup to `plugover-setup.log` in
the temporary folder.

## Linux receiver for a USB cable

| What | Where |
|---|---|
| Program and tab completion | The same as on a sender |
| Service | `/etc/systemd/system/plugover-cable.service` |
| Pairings, settings and connected devices | `/var/lib/plugover-cable/`, only for root |
| Socket for the commands | `/run/plugover-cable/api.sock`, only for root |
| Kernel modules loaded at boot | `/etc/modules-load.d/plugover-libcomposite.conf` |
| The port for the cable | Three lines at the end of `/boot/firmware/config.txt`, on a Raspberry Pi |

## Windows

| What | Where |
|---|---|
| Program and tab completion | `C:\Program Files\Plugover\`, which is added to `PATH`. A line in the PowerShell profile for all users loads the completion |
| Pairings, settings, automations and logs | `C:\ProgramData\Plugover\` |
| Log of the last setup | `plugover-setup.log` in the temporary folder |
| Sender | Scheduled task **Plugover relay**, which runs as SYSTEM when Windows starts |
| Receiver | Scheduled task **Plugover host**, which runs when you sign in |
| Start menu entry | **Plugover**, which opens the app through the scheduled task **Plugover window** |
| USB drivers | usbipd-win on a sender, usbip-win2 on a receiver |
| Firewall rules | **Plugover (mDNS)**, and on a sender **Plugover relay** for TCP 7275 and **Plugover (block usbipd)** |
| Networks the firewall is open to | `C:\ProgramData\Plugover\firewall` |
| Registry | `HKLM\SOFTWARE\Plugover`, which tells a restart of Plugover from one of Windows |
| Sunshine, its forks and punktfunk | A prep command or a plugin, as on Linux |

If no administrator is signed in when you set up a receiver, **Plugover host** runs as SYSTEM when
Windows starts instead. It then has no tray icon, and automations cannot open or close programs on
the desktop. To change that, sign in as an administrator and run setup again.

An update of the usbip-win2 driver may have to wait until Windows restarts. Until then its installer
and a file called `driver-update` are in `C:\ProgramData\Plugover\`.

## Android

The app keeps everything in its own storage, which Android deletes with the app. **Start over** in
its settings deletes the pairings and settings without uninstalling it.

| What | File |
|---|---|
| Settings of the app | `app.toml` |
| Pairings and sharing choices | `relay.toml` |
| Open pairing code | `pairing.toml` |
| A downloaded update, until it is installed | `update/` |

None of it goes into Android's backups.

## Network ports

| Port | Used for |
|---|---|
| TCP 7275 | Connections to the sender, over IPv4 and IPv6. Setup opens it for your local network and the networks you name |
| UDP 5353 | mDNS, with which receivers find senders on the local network |
| UDP 9 | Wake-on-LAN, which a receiver sends to wake a sender. No port has to be open for it |
| TCP 7276 and 7277 | On Windows, how the app and commands reach the receiver and the sender. Reachable only from the computer itself |
| TCP 3240 | On a Windows sender, usbipd-win. Setup blocks it for other computers |
