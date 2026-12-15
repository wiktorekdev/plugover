# Auto-connect

An auto-connect rule plugs a device in by itself. In the Plugover window, turn **Auto** on for the
device. From a terminal:

```sh
plugover auto g29 on                  # a name, a port or vendor:product
plugover auto g29 off
```

## When it connects

| Mode | Connects |
|---|---|
| `auto` (default) | During streams, if something on the host reports them. Always, if nothing does. |
| `session` | Only while a stream runs. |
| `always` | All the time. |

```sh
plugover auto g29 on --mode always
```

## Which streams Plugover sees

- **punktfunk**: through its plugin, which setup installs.
- **Sunshine** and the hosts built from it (Apollo, Vibeshine, Vibepollo, Polaris and others):
  setup adds a prep command, so devices are in before the game starts. If the client goes away
  while the game keeps running (Moonlight closed or minimized, the network dropped), devices go
  back after a minute and come back when it reconnects.
- **Parsec** and **Steam Remote Play**: from their logs. Experimental.

For anything else, tell the host yourself, for example from your app's start and stop scripts:

```sh
plugover session start
plugover session stop
```

`--ttl <seconds>` ends the session on its own unless repeated, for scripts that might never get to
say stop.

## One device or every one of a model

A rule is for the model by default, so any G29 on that relay connects. If you have several of the
same model:

- `--port 1-11` follows the one on that USB port.
- `--serial <serial>` follows one device to whichever port it is in. In the window this is
  **Only this one**. It needs a device with its own serial number.
