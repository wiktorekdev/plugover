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

## Waking a sender

A sender that is asleep can be woken over the network. Plugover does it by itself when something
here starts to want one of its devices: a stream or an automation starts, you turn **Auto** on, or
this computer starts. You can also click **Wake it up** under the sender, or run `plugover wake`. A
sender you put to sleep in the meantime stays asleep.

It works when

- the sender is a PC connected by cable, and was connected here at least once before,
- both computers are on the same network at home, not only on a VPN,
- its network card and BIOS allow it. Plugover turns waking on in the card on Linux. In the BIOS it is
  called **Wake-on-LAN** or **Power On By PCI-E**, and on Windows it is in the network card's
  properties in Device Manager, under **Power Management**.

Anyone on your network can wake a computer this way, but only paired receivers get to its devices.
