# Files and services

Everything setup puts on a computer. `plugover setup --uninstall` takes it all away again, except
the kernel modules, which come with the kernel.

The panel records the previous and installed versions in `plugover.rollback.toml`
beside the installed binary after an update. This lets it offer the previous
signed release. No download URL or executable is stored there.

## Linux relay

| What | Where |
|---|---|
| Binary | `/usr/local/bin/plugover`; `/var/lib/plugover/plugover` on SteamOS; `/usr/bin/plugover` from a package |
| Service | `/etc/systemd/system/plugover-relay.service` |
| Signed updater for standalone installs | `/etc/systemd/system/plugover-relay-update.service`, started on demand |
| Update request and progress | `/var/lib/plugover/relay-update.toml` and `relay-update.lock` |
| Connected hosts and ports for the local panel | `/var/lib/plugover/relay.live.toml` and `relay.live.lock` |
| Pairings, share list and Bluetooth reconnect choices | `/var/lib/plugover/relay.toml`, readable by root only |
| Kernel modules at boot | `/etc/modules-load.d/plugover-usbip-host.conf` |
| Firewall | Rules for TCP 7275 and mDNS in firewalld, ufw (comment `plugover`) or `/etc/nftables.conf` (the original kept as `nftables.conf.plugover-backup`); networks given with `--remote` get TCP 7275 only. `/var/lib/plugover/firewall` records which, for uninstall |
| Tab completion | `/usr/local/share/{bash-completion/completions,zsh/site-functions,fish/vendor_completions.d}/` |

## Linux host

| What | Where |
|---|---|
| Binary | `~/.local/bin/plugover`; `/usr/bin/plugover` from a package |
| Service | `~/.config/systemd/user/plugover-host.service`, a user service |
| Pairings and settings | `~/.config/plugover/host.toml` |
| Daemon socket | `~/.local/state/plugover/host.sock` |
| Kernel modules at boot | `/etc/modules-load.d/plugover-vhci-hcd.conf` |
| Permissions, where needed | udev rules `/etc/udev/rules.d/70-plugover-{vhci,uhid,input}.rules`, and a `plugover` group you are added to |
| punktfunk console page | `~/.config/punktfunk/plugins/vendor/punktfunk-plugin-plugover-<version>.tgz` |
| Sunshine and its forks | A prep command in the app's config (`sunshine.conf` or the fork's own), with a copy of the original next to it |
| Tab completion | `~/.local/share/bash-completion/completions/plugover`, `~/.config/fish/completions/plugover.fish`, and for zsh `/usr/local/share/zsh/site-functions/_plugover` when setup uses sudo anyway |

Parsec and Steam Remote Play are followed by reading their logs; setup changes nothing there. Logs
go to the journal; `plugover logs` shows them.

## Windows

| What | Where |
|---|---|
| Binary | `C:\Program Files\Plugover\`, added to `PATH` |
| Relay and host daemon | Scheduled tasks **Plugover relay** and **Plugover host**, run as SYSTEM at startup |
| Settings, pairings, logs and local panel status (`relay.live.toml`, `relay.live.lock`) | `C:\ProgramData\Plugover\` |
| USB/IP | usbipd-win on a relay, the usbip-win2 driver on a host |
| Firewall, on a relay | Rules **Plugover relay** (TCP 7275), **Plugover (mDNS)** and **Plugover (block usbipd)** |

## Network

| Port | What |
|---|---|
| TCP 7275 | The relay, over IPv4 and IPv6. Setup opens it for the networks you name. |
| UDP 5353 | mDNS, so hosts find relays by themselves. Only for the local network. |
| TCP 7277 | The Plugover page, on the host, only from the host itself. |
| Temporary loopback port | The local relay panel while `plugover ui --relay` runs. |
| TCP 3240 | usbipd-win on a Windows relay. Setup blocks it, because it has no authentication. |
