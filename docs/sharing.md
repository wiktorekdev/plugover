# Choosing what the sender shares

By default a sender lends every device except storage and network adapters. Those two are
[turned on one by one](#drives-and-network-adapters). USB hubs never leave the sender.

In the [Plugover window on the sender](panel.md#on-the-sender), each device has a **Shared** switch,
and its details have one for every paired computer. In a terminal:

```sh
sudo plugover status             # what is plugged in, and what is shared
sudo plugover share g29 on       # once one device is on the list, only listed ones are shared
sudo plugover share g29 off
sudo plugover share --all        # share everything again, except storage and network adapters
```

A device is named like everywhere else: by its vendor:product id, its port or its name. One that
is not plugged in right now can still be put on the list by its id. Sharing applies to **every
device of that model**, even if you pick it by port. To choose which one a receiver connects
automatically, use [Auto-connect](auto-connect.md).

Without a list, turning one device off keeps the others shared.

The list applies to every paired receiver. One computer can be allowed less:

```sh
sudo plugover share dualsense on --with laptop   # laptop may use only the devices you turn on for it
sudo plugover share --with laptop                # what laptop may use
sudo plugover share --all --with laptop          # everything the sender shares again
```

That computer sees the other devices but cannot connect them or take them over.

## Drives and network adapters

A drive or a network adapter is shared once you turn it on:

```sh
sudo plugover share 0781:5581 on
```

- **Drives:** eject the drive on the computer that uses it before you return it. Losing the
  network, returning it without ejecting, or another computer taking it over is like pulling the
  drive out, and files can be damaged. Auto-connect returns it when the stream ends, so leave
  **Auto** off for a drive you write to.
- **Network adapters:** the sender loses the adapter's connection while another computer uses it.

The sender keeps what it needs itself: the drive it runs from, a drive in use there (mounted on Linux,
with something open on Windows), and the adapter that carries the connection to the computer asking.

## Let a computer use free devices only

By default, a computer can take an allowed device from another receiver. To let a laptop use a
wheel without interrupting a race on another computer, run this on the sender:

```sh
sudo plugover share --with laptop --takeover off
```

It can still connect them when they are free. `--takeover on` allows taking over again. In the window it
is in the computer's **...** menu.

## When a change takes effect

Only the sender can change what a computer may use. A device already in use stays connected until it is
returned. To take away a receiver's access, unpair it on the sender.
