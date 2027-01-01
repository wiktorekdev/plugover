# Auto-connect

With **Auto** on, a device connects by itself whenever its sender is there. Turn it on beside the
device in the [Plugover app](panel.md), or in a terminal:

```sh
plugover auto g29 on
plugover auto g29 off
```

Turning it off does not disconnect the device. It stays until you return it, as if you had connected
it yourself.

To connect a device only while a certain program runs, or to do more than connect it, use an
[automation](automations.md).

## When it connects

You can choose this under **Connects** in the device's details, or in a terminal, such as
`plugover auto g29 always`:

| In the app | In a terminal | The device is connected |
|---|---|---|
| **Always** | `always` | Whenever its sender is there |
| **During streams** | `streams` | Only while a stream runs |

If you choose neither, as with `plugover auto g29 on`, it connects during streams when a streaming app here [reports
them](#streams), and always otherwise.

## Several of the same model

**Auto** covers every device of that model on the sender. When there are two or more, **Auto
covers** in the details can narrow it to one. In a terminal:

```sh
plugover auto 1-11 on --only-this
```

This follows the device now on port 1-11. If it has a serial number of its own, it is recognised on
any port; if not, the rule stays with the port. `--serial` and `--port` choose one of the two
yourself.

## Streams

This section matters only if you stream games from the receiver.

| Streaming app | How Plugover knows |
|---|---|
| Sunshine and its forks (Apollo, Vibeshine, Vibepollo, Polaris and others) | Setup adds a command that runs before the game starts |
| punktfunk | Setup installs a plugin |
| Parsec (on Windows), Steam Remote Play | Plugover reads their logs; experimental |

With Sunshine and its forks, a client can go away while the game keeps running, for example when
Moonlight is closed or the network drops. Devices then go back to the sender after a minute and
return when the client does.

If you install Sunshine or a fork after Plugover, turn it on under **Stream detection** in
**Settings**. For punktfunk, run `plugover setup --receiver` again.

For any other app, tell Plugover from the scripts it runs at the start and end of a stream:

```sh
plugover session start
plugover session stop
```

If the second one might never run, add `--ttl <seconds>` to the first. The session then ends by
itself unless `start` is repeated.
