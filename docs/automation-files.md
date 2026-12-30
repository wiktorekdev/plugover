# Automations as text

Every [automation](automations.md) can be written as a short text, which you can keep, share, edit
by hand or have an AI write. To use an AI, give it the address of this page and describe what you
want.

In the Plugover app, right-click a card and choose **Copy as text**, and press Ctrl+V in the
**Automations** tab to paste one. You can paste an AI's whole answer; Plugover finds the automations
in it.

In a terminal:

```sh
plugover automations export > cards.toml         # all of them
plugover automations export 1 3                  # only these
plugover automations import --check cards.toml   # look for mistakes, change nothing
plugover automations import cards.toml           # add them to the ones here
plugover automations import --replace cards.toml # have only the ones in the file
```

If the text has a mistake, nothing changes and the message names the automation and step. Read an
automation from someone else before you import it, because it can open programs and run scripts on
your computer.

## Example

```toml
[[automation]]
when = { is = "running", program = "EA SPORTS WRC" }
back = 0
steps = [
    { do = "connect", device = "Logitech G29" },
    { do = "open", program = "SimHub" },
    { do = "until", when = { is = "running", program = "SimHub" }, limit = 60 },
    # The lamp, in the evening.
    { do = "if", when = { is = "time", from = "20:00", to = "07:00" }, then = [
        { do = "web", url = "http://192.168.1.20/on" },
    ] },
]

[[automation]]
when = { is = "battery", device = "any", under = 15 }
steps = [{ do = "notify", text = "Charge {device}, {battery}% left" }]
```

The format is [TOML](https://toml.io).

## Fields of an automation

| Field | What it is |
|---|---|
| `when` | What starts it |
| `steps` | What it does, from first to last |
| `back` | Undoes the steps this many seconds after the start is over; `0` is right away. Without it, they stay |
| `on` | `false` turns it off |
| `id`, `at` | Its number and its place in the window. Leave them out of a new one |

## Starts

| `is` | Other fields | When |
|---|---|---|
| `running` | `program` | A program runs. `"any"` is any game |
| `plugged` | `device` | A device is plugged into its sender |
| `unplugged` | `device` | A device is gone from its sender |
| `charging` | `device` | A device is charging |
| `battery` | `device`, `under` | Its battery is below this many percent |
| `time` | `from`, `to`, `days` | It is between two times. `days` is `"every day"`, `"weekdays"`, `"weekends"` or a list such as `["mon", "fri"]`; without it, every day |
| `streaming` | `source` | A streaming app streams. Without `source`, any app |

## Steps

| `do` | Other fields | What it does |
|---|---|---|
| `connect`, `disconnect`, `reconnect` | `device` | Connects, returns or replugs a device. `disconnect` with `"any"` returns every device |
| `open`, `close` | `program` | Opens a program or asks it to close |
| `script` | `path`, `args`, `then` | Runs a file. `then = { path = "…", args = "…" }` runs another when the start is over |
| `notify` | `text` | Shows a notification |
| `web` | `url` | Opens an `http` or `https` address in the background |
| `wait` | `seconds` | Waits |
| `until` | `when`, `limit` | Waits until `when` is true, for at most `limit` seconds, and skips the remaining steps if it never is. Without `limit` it waits as long as it takes |
| `if` | `when`, `then`, `else` | Runs the steps in `then` if `when` is true, and those in `else` if not. `else` is optional |

The `when` of `if` and `until` takes any of the starts above, or a script: `{ is = "script", path =
"…", args = "…" }` is true when the script ends without an error.

To check several things, add `also = [{ is = … }, { is = … }]` to it. All of them must be true, or
only one if you add `any = true`.

## Devices, programs and texts

- **`device`** is the device's name as Plugover shows it, or enough of it to be clear. If two
  devices share a name, use the `vendor:product` id or the port. `"any"` in a start is any device,
  and `"same"` in a step is the one that started the automation.
- **`program`** is the program's name as Plugover shows it, the path of its file, or the name of its
  process ending in `.exe`.
- **`text`**, **`url`** and **`args`** can contain [words in
  braces](automations.md#names-and-numbers-in-texts).
