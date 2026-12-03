# Command line

`plugover <command> --help` explains each command. `plugover --help` lists only the commands for
the roles installed on that computer; the others still work.

**On the host**

| Command | Does |
|---|---|
| `status` | Paired relays, their devices and battery levels |
| `pair`, `forget`, `discover` | Pair with a relay, forget one, find them on the network |
| `attach`, `detach` | Connect a device now, or give it back |
| `auto` | Connect a device by itself, during streams or always |
| `label` | Fix a model's name or kind |
| `desktop` | Keep a keyboard or mouse on the desktop during gamescope streams |
| `session` | Tell Plugover a stream started or stopped |
| `ui` | Open the Plugover page in a browser |

**On the relay**

| Command | Does |
|---|---|
| `code` | Show a pairing code |
| `hosts`, `unpair` | List the paired hosts, or remove one |
| `share` | Choose which devices it lends |
| `devices` | List the USB devices plugged in |
| `bluetooth` | Pair Bluetooth controllers and keyboards |

**Both**

| Command | Does |
|---|---|
| `setup` | Install, change or remove Plugover |
| `update` | Install the newest release |
| `doctor` | Check the setup and say what to fix |
| `logs` | Show the service's log |

Commands that take a device accept its port, its vendor:product id or its name; leave it out and
they ask which one.

Setup installs tab completion for bash, zsh and fish. On Windows, add it to PowerShell with
`plugover completions powershell >> $PROFILE`.
