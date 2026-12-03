# Files and services

## Linux

| What | Where |
|---|---|
| Relay service | `plugover-relay.service` (system) |
| Relay settings and pairings | `/var/lib/plugover/` |
| Host daemon | `plugover-host.service` (user, `~/.config/systemd/user/`) |
| Host settings and pairings | `~/.config/plugover/host.toml` |
| Host daemon socket | `~/.local/state/plugover/host.sock` |
| Binary | `/usr/local/bin/plugover`, `/usr/bin/plugover` from a `.deb`, `/var/lib/plugover/plugover` on a SteamOS relay |

Logs go to the journal; `plugover logs` shows them.

## Windows

| What | Where |
|---|---|
| Relay and host daemon | Scheduled tasks **Plugover relay** and **Plugover host**, run as SYSTEM at startup |
| Settings, pairings and logs | `C:\ProgramData\Plugover\` |
| Binary | `C:\Program Files\Plugover\` |

## Network

| Port | What |
|---|---|
| TCP 7275 | The relay. Setup opens it for the networks you name. |
| TCP 7277 | The Plugover page, on the host, only from the host itself. |
| TCP 3240 | usbipd-win on a Windows relay. Setup blocks it, because it has no authentication. |
