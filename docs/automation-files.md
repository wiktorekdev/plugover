# Automations as text

An automation is also a short text that you can keep, send to someone, or write
yourself or with an AI. Give the AI the address of this page and say what you want.

- In the window, right-click a card and choose **Copy as text**. Paste a text on the canvas with Ctrl+V;
  the whole answer of an AI is fine too.
- In a terminal:

```sh
plugover automations export > cards.toml       # all of them, or: export 1 3
plugover automations import cards.toml         # adds them to the ones here
plugover automations import --check cards.toml # only says whether they are right
plugover automations import --replace cards.toml
```

With a mistake in the text nothing changes, and the message says which automation and step it is in.
Look at a card from someone else before you keep it: it can open programs and run scripts that are on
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
    # Quiet in the evening.
    { do = "if", when = { is = "time", from = "20:00", to = "07:00" }, then = [
        { do = "volume", percent = 30 },
    ], else = [
        { do = "volume", percent = 70 },
    ] },
]

[[automation]]
when = { is = "battery", device = "any", under = 15 }
steps = [{ do = "notify", text = "Charge {device}, {battery}% left" }]
```

The format is [TOML](https://toml.io).

## An automation

| Field | What it is |
|---|---|
| `when` | What starts it |
| `steps` | What is done, from first to last |
| `back` | Undo the steps this many seconds after what started it is over; 0 is right away. Without it they stay |
| `on` | `false` turns it off |
| `id`, `at` | Its number and its place in the window. Leave them out of a new one |

## What starts it: `is`

| `is` | More fields | When |
|---|---|---|
| `running` | `program` | A game or program runs. `"any"` is any game |
| `plugged`, `unplugged` | `device` | A device is plugged into its sender, or gone from it |
| `charging` | `device` | |
| `battery` | `device`, `under` | Its battery is under this many percent |
| `online`, `offline` | `sender` | This computer is connected to a sender, or lost it |
| `time` | `from`, `to`, `days` | Between two times. `days` is `"every day"`, `"weekdays"`, `"weekends"` or a list such as `["mon", "fri"]`; without it, every day |
| `streaming` | `source` | A streaming app streams. Without `source`, any |
| `shortcut` | `keys` | Such as `"ctrl+alt+d"` or `"super+f9"` |
| `wake`, `start` | | The computer wakes up, or you sign in |

## Steps: `do`

| `do` | More fields | What it does |
|---|---|---|
| `connect`, `disconnect`, `reconnect` | `device` | `disconnect` with `"any"` is every device |
| `open`, `close` | `program` | |
| `script` | `path`, `args`, `then` | Runs a file. `then = { path = "…", args = "…" }` runs another when what started it is over |
| `volume` | `percent` | 0 turns the sound off |
| `output` | `speakers` | Where sound goes |
| `notify` | `text` | |
| `web` | `url` | Opens an `http` or `https` address without showing it |
| `wait` | `seconds` | |
| `power` | `to` | `"lock"`, `"sleep"` or `"off"` |
| `if` | `when`, `then`, `else` | Does the steps in `then` if it is so, and those in `else`, if there are any, when it is not |
| `until` | `when`, `limit` | Waits until it is so, for `limit` seconds at most. If it does not happen, the steps after it are not done. Without `limit` it waits for as long as it takes |

`if` and `until` ask one of the things in the table above, except `shortcut`, `wake` and `start`, or
`{ is = "script", path = "…", args = "…" }`, which is so when the script ends without an error. They can
ask more: `also = [{ is = … }, { is = … }]`. All have to be so then, or one with `any = true`.

## Names

- `device`: its name as Plugover shows it, or a clear part of it. `"any"` is any device, and `"same"` in
  a step is the one that started the automation. When two devices have the same name, write
  its `vendor:product` id or its port.
- `program`: its name as the window shows it, the path of its file, or the name of its process ending in
  `.exe`.
- `sender`, `speakers`: their name, or a clear part of it.
- Texts, addresses and arguments can have [words in braces](automations.md#names-and-numbers-in-texts).
