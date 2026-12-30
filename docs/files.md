# Files and services

Everything setup puts on a computer. `plugover setup --uninstall` takes it all away again, except
the kernel modules, which come with the kernel.

In these names, `relay` is the sender and `host` the receiver.

## Linux sender

| What | Where |
|---|---|
| Binary | `/usr/local/bin/plugover`; `/var/lib/plugover/plugover` on SteamOS; `/usr/bin/plugover` from a package |
| Service | `/etc/systemd/system/plugover-relay.service` |
| Signed updater for standalone installs | `/etc/systemd/system/plugover-relay-update.service`, started on demand |
| Update request and progress | `/var/lib/plugover/relay-update.toml` and `relay-update.lock` |
| Pairings, share list and Bluetooth reconnect choices | `/var/lib/plugover/relay.toml`, readable by root only |
| Kernel modules at boot | `/etc/modules-load.d/plugover-usbip-host.conf` |
| Firewall | Rules for TCP 7275 and mDNS in firewalld, ufw (comment `plugover`) or `/etc/nftables.conf` (the original kept as `nftables.conf.plugover-backup`); networks given with `--remote` get TCP 7275 only. `/var/lib/plugover/firewall` records which, for uninstall |
| Window's way in | `/var/lib/plugover/relay.sock`, for root only |
| App menu entry and icon | As on a receiver below, when the sender has a desktop; under `/usr/local/share` when root runs setup |
| Tab completion | `/usr/local/share/{bash-completion/completions,zsh/site-functions,fish/vendor_completions.d}/` |

## Linux receiver

| What | Where |
|---|---|
| Binary | `~/.local/bin/plugover`; `/usr/bin/plugover` from a package |
| Service | `~/.config/systemd/user/plugover-host.service`, a user service |
| Pairings and settings | `~/.config/plugover/host.toml` |
| Daemon socket | `~/.local/state/plugover/host.sock` |
| Kernel modules at boot | `/etc/modules-load.d/plugover-vhci-hcd.conf` |
| Permissions, where needed | udev rules `/etc/udev/rules.d/70-plugover-{vhci,uhid,input}.rules`, and a `plugover` group you are added to |
| App menu entry and icon | `~/.local/share/applications/plugover.desktop` and `~/.local/share/icons/hicolor/scalable/apps/plugover.svg`; under `/usr/share` from a package |
| Automations | `~/.config/plugover/automations.toml`, and `plugover-signed-in` in `$XDG_RUNTIME_DIR` to notice that you signed in |
| Window settings and battery history | `~/.config/plugover/window.toml` and `battery.toml` |
| punktfunk plugin | `~/.config/punktfunk/plugins/vendor/punktfunk-plugin-plugover-<version>.tgz` |
| Sunshine and its forks | A prep command in the app's config (`sunshine.conf` or the fork's own), with a copy of the original next to it |
| Tab completion | `~/.local/share/bash-completion/completions/plugover`, `~/.config/fish/completions/plugover.fish`, and for zsh `/usr/local/share/zsh/site-functions/_plugover` when setup uses sudo anyway |

Parsec and Steam Remote Play are followed by reading their logs; setup changes nothing there. Logs
go to the journal; `plugover logs` shows them.

## Windows

| What | Where |
|---|---|
| Binary | `C:\Program Files\Plugover\`, added to `PATH` |
| Sender | Scheduled task **Plugover relay**, run as SYSTEM at startup |
| Receiver | Scheduled tasks **Plugover host**, started when you log in, and **Plugover window**, which the Start menu entry runs. Set up with no administrator logged in, the receiver runs as SYSTEM at startup instead and has no tray icon |
| Start menu entry | **Plugover**, and on a sender the **Plugover window** task it runs |
| Tab completion | `completion.ps1` beside the binary, and a line that reads it in the `profile.ps1` of each PowerShell for all users |
| Settings, pairings and logs | `C:\ProgramData\Plugover\`, with `automations.toml` for the automations |
| Restarts | `HKLM\SOFTWARE\Plugover`, until the computer restarts, so that devices come back only when Plugover alone did |
| USB/IP | usbipd-win on a sender, the usbip-win2 driver on a receiver. A driver update that has to wait for a restart leaves its installer and `driver-update` in `C:\ProgramData\Plugover\` until then |
| Firewall, on a sender | Rules **Plugover relay** (TCP 7275), **Plugover (mDNS)** and **Plugover (block usbipd)** |

## Network

| Port | What |
|---|---|
| TCP 7275 | The sender, over IPv4 and IPv6. Setup opens it for the networks you name. |
| UDP 5353 | mDNS, so receivers find senders by themselves. Only for the local network. |
| TCP 7276 and 7277 | On Windows, how the window and the commands reach the receiver and the sender. Only from the computer itself, with a token that administrators can read. |
| TCP 3240 | usbipd-win on a Windows sender. Setup blocks it, because it has no authentication. |
