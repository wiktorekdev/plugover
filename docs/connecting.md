# Connecting devices

In the [Plugover app](panel.md), choose **Connect** beside a device to use it on this computer and
**Return** to give it back. In a terminal:

```sh
plugover status              # senders, their devices and their ports
plugover connect g29         # connect a device
plugover return g29          # give it back
```

You can name a device by its port on the sender (`1-11`), its vendor:product id (`046d:c24f`) or its
name, whole or in part. Without a name, Plugover asks which one. If two senders have the same
device, add `--sender <name>`.

While a device is connected, neither the sender nor any other receiver can use it. To have it
connect without asking, use [Auto-connect](auto-connect.md).

If the network drops out, the device comes back by itself once the sender can be reached again. You
can turn this off under **Reconnect after a dropout** in [Settings](panel.md#settings).

## Taking over a device

When another receiver has the device, Plugover shows which one and offers **Take over** instead of
**Connect**. In a terminal, that is:

```sh
plugover connect g29 --take
```

The other receiver loses the device at once. When you return it, it goes back there if that receiver
still wants it.

A sender can [forbid a receiver to take over devices](sharing.md#devices-in-use). It then has to
wait until the device is free.
