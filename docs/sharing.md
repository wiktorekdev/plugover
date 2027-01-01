# Sharing

The sender decides what it lends. At first that is every device plugged into it, except drives and
network adapters, which you [turn on one by one](#drives-and-network-adapters). USB hubs always stay
with the sender.

## Choosing devices

Open the [Plugover app on the sender](panel.md#sharing) and use the **Shared** switch beside a
device. The details of a device have a switch for each paired receiver, so one computer can use
fewer devices than another. A receiver still sees the devices it may not use, but cannot connect
them.

A switch covers every device of that model. **Share new devices** sets whether models you plug in
later are shared from the start.

In a terminal:

```sh
sudo plugover status                             # what is plugged in and what is shared
sudo plugover share g29 off                      # stop sharing a device
sudo plugover share g29 on                       # share it
sudo plugover share only g29 dualsense           # share these and nothing else
sudo plugover share all                          # share everything again, except drives and network adapters
sudo plugover deny laptop g29                    # one receiver may not use it
sudo plugover allow laptop g29                   # and may again
sudo plugover allow laptop all                   # it may use everything shared here
sudo plugover allow laptop                       # what that receiver may do
```

After `share only`, devices you plug in later are not shared until you turn them on or run `share
all`. A device that is not plugged in can be named by its vendor:product id. On Windows, leave out `sudo` and use an administrator terminal.

## Drives and network adapters

Losing the connection to one of these can cost data or access to the sender, so each has to be
turned on by itself.

**Drives.** Eject the drive on the receiver before you return it. If the network drops, the drive is
returned without ejecting or another computer takes it over, it is as if it were pulled out, and
files being written can be damaged. For the same reason, do not have a drive connect only during
streams: it is returned as soon as the stream ends.

**Network adapters.** The sender loses the connection it has through the adapter while a receiver
uses it. Keep another way to reach the sender.

The sender refuses to lend what it needs itself: the drive it runs from, a drive in use there and
the adapter that carries the connection to the receiver. Unmount a drive on the sender before you
connect it elsewhere.

## Devices in use

A receiver may [take over](connecting.md#taking-over-a-device) a device that another one is using.
To forbid that to one computer, open it under **Paired receivers** and turn off **Take over
devices**, or run:

```sh
sudo plugover deny laptop takeover
```

## Managing the sender

A receiver may also pair, disconnect and forget the sender's [Bluetooth devices](bluetooth.md) and
have the sender install an update. To forbid that to one computer, such as a friend's, turn off
**Manage this sender** in the same place, or run:

```sh
sudo plugover deny laptop manage
```

It can still use the devices you share with it, also the Bluetooth ones. `plugover allow` takes the
same words and turns it on again.

## Taking devices back

If you stop sharing a device while a receiver uses it, the receiver keeps it until it returns it.
**Take back** beside the device returns it at once, and no receiver connects it again by itself until
its next stream. To take everything away from a computer, [unpair
it](pairing.md#removing-a-pairing).
