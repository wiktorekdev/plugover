# Auto-connect

An auto-connect rule plugs a device in by itself. In the Plugover window, turn **Auto** on for the
device. From a terminal:

```sh
plugover auto g29 on                  # a name, a port or vendor:product
plugover auto g29 off
```

To connect it only while a certain game or program is open, or to do more than connect, use an
[automation](automations.md).

## When it connects

| Mode | Connects |
|---|---|
| `always` | Whenever the sender is there. |
| `session` | Only while a stream runs. |
| `auto` (default) | Always, unless something on the receiver reports streams: then only during those. |

In the window these are **Always** and **During streams**, under **Connects** in the device's
details. Until you choose there, `auto` applies.

```sh
plugover auto g29 on --mode always
```

## Which streams Plugover sees

This part matters only if you stream games from the receiver.

- **punktfunk** reports streams through its plugin, which setup installs. From 0.14 the
  plugin renews a stream every 10 seconds. If it stops reporting for 40 seconds, its stream
  ends. Auto keeps waiting for streams until the plugin reports again or you restart Plugover.
- **Sunshine** and the hosts built from it (Apollo, Vibeshine, Vibepollo, Polaris and others):
  setup adds a prep command, so devices are in before the game starts. If the client goes away
  while the game keeps running (Moonlight closed or minimized, the network dropped), devices go
  back after a minute and come back when it reconnects.
- **Parsec** and **Steam Remote Play**: from their logs. Experimental.

For anything else, tell the receiver yourself, for example from your app's start and stop scripts:

```sh
plugover session start
plugover session stop
```

`--ttl <seconds>` ends the session on its own unless repeated, for scripts that might never get to
say stop.

## One device or every one of a model

A rule is for the model by default, so any G29 on that sender connects. If you have several of the
same model:

- `plugover auto 1-11 on --only-this` picks the device now on port 1-11. It follows the
  device by its unique serial number, or uses the port if the number is missing or repeated.
  Use the same option with `off` to remove that individual rule.
- `--port 1-11` follows the one on that USB port.
- `--serial <serial>` follows one device to whichever port it is in. In the window this is
  **Only this one**. It needs a device with its own serial number.

In the window, expand a device with **Auto** on and choose **Auto covers**. It is there when the
sender has more than one of the model, or when the rule is already for one device. If a second device turns up with the same
serial number, Plugover pauses the serial rule. Choose a port to tell the devices apart.

If the same model is on two senders, use `--sender` to pick one. When a port rule and a serial
rule both apply, Plugover connects whenever either rule calls for it. `always` takes priority,
then `auto`, then `session`. The window edits the rule that takes priority.
For a tie it edits the serial rule. The other rule stays in place if you remove this one.
