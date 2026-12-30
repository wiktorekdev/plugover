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

- **punktfunk** reports streams through its plugin, which setup installs.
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

- `plugover auto 1-11 on --only-this` picks the device now on port 1-11. It follows that device to
  any port if it has a serial number of its own, and stays with the port if not.
- `--port 1-11` and `--serial <serial>` choose one of the two yourself.

In the window, open the device's details and choose **Auto covers**.

If the same model is on two senders, use `--sender` to pick one.
