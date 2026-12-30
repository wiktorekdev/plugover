# Command line

`plugover <command> --help` explains each command. `plugover --help` lists only the commands for
the roles installed on that computer; the others still work.

**On the receiver**

| Command | Does |
|---|---|
| `status` | Paired senders, their devices and battery levels |
| `pair`, `unpair`, `discover` | Pair with a sender, remove one, find them on the network |
| `attach`, `detach` | Connect a device now, or give it back |
| `auto` | Connect a device by itself, always or during streams |
| `label` | Fix a model's name or kind, or name one device |
| `desktop` | Keep a keyboard or mouse on the desktop during gamescope streams |
| `session` | Tell Plugover a stream started or stopped |
| `games` | List the games installed here and which of them run |
| `automations`, `run` | List the [automations](automations.md) here, turn them on or off, export or import them [as text](automation-files.md), or start one now |
| `open` | Open the Plugover window, and start Plugover if it is not running |
| `settings` | Save the settings here to a file, or load them from one, without the pairings |
| `quit` | Return every device and stop Plugover |

**On the sender**

| Command | Does |
|---|---|
| `status` | Whether the sender runs, paired receivers, and which devices it lends |
| `code` | Show a pairing code |
| `unpair` | Remove a paired receiver |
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

Setup installs tab completion for bash, zsh, fish and PowerShell. It
completes commands and options, and the names of the devices and senders paired at that moment.

The Windows PowerShell that comes with Windows runs no scripts until you allow it, so setup leaves it
alone then. PowerShell 7 does, and so does Windows PowerShell after
`Set-ExecutionPolicy RemoteSigned`; run `plugover setup` again after that. It asks
Plugover only about names and commands, not about options.
