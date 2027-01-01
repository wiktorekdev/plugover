# Command line

Everything except putting automations together also works in a terminal, so a sender or receiver
does not need a desktop. `plugover --help` lists the commands for the roles this computer has, and
`plugover <command> --help` explains one.

On a Linux sender, `code`, `share`, `allow`, `deny` and `unpair` need `sudo`, and `status` shows more with it. On
Windows, use an administrator terminal.

## On the receiver

| Command | What it does |
|---|---|
| `status` | Shows the paired senders, their devices and battery levels |
| `pair`, `unpair` | [Pairs](pairing.md) with a sender or removes one |
| `discover` | Finds senders on the network |
| `connect`, `return` | [Connects](connecting.md) a device or gives it back |
| `auto` | Turns [Auto-connect](auto-connect.md) on or off for a device |
| `rename` | Changes the [name or kind](names.md) of a device |
| `automations`, `run` | Lists, switches, [exports and imports](automation-files.md) automations, or starts one |
| `games` | Lists the installed games and which of them run |
| `desktop` | Keeps a keyboard or mouse [on the desktop](keyboards.md) during streams |
| `session` | Tells Plugover that a [stream](auto-connect.md#streams) started or stopped |
| `settings` | Exports the settings to a file or imports them, without the pairings |
| `open` | Opens the Plugover app and starts Plugover if it does not run |
| `quit` | Returns every device and stops Plugover |

## On the sender

| Command | What it does |
|---|---|
| `status` | Shows the paired receivers, the devices and what is shared |
| `code` | Shows a [pairing code](pairing.md) |
| `unpair` | Removes a paired receiver |
| `share` | Chooses [which devices it lends](sharing.md) |
| `allow`, `deny` | Chooses what one paired computer [may use and do](sharing.md#devices-in-use) |
| `bluetooth` | Finds, pairs and forgets [Bluetooth devices](bluetooth.md) |
| `open` | Opens the Plugover app |

## On both

| Command | What it does |
|---|---|
| `setup` | [Installs, changes or removes](install.md) Plugover |
| `update` | Installs the newest release |
| `doctor` | Checks the setup and says what to fix |
| `logs` | Shows the log |

## Naming a device

Commands that take a device accept its port (`1-11`), its vendor:product id (`046d:c24f`) or its
name, whole or in part. `status` shows all three. `connect`, `return` and `auto` ask which device
you mean if you leave it out.

## Names from before 0.21.1

`attach`, `detach` and `label` are now `connect`, `return` and `rename`. The old names and their
options still work. One thing changed: `share g29 on` shares that device and leaves the others as
they are. To share nothing else, as it did before, use `share only g29`.

## Tab completion

Setup installs tab completion for bash, zsh, fish and PowerShell. It also completes the names of
devices and senders.

Windows PowerShell, the version that comes with Windows, runs no scripts by default, and completion
does not work there until it does. To allow it, run `Set-ExecutionPolicy RemoteSigned` as an
administrator and then `plugover setup` again. PowerShell 7 needs no change.
