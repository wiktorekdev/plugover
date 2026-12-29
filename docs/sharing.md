# Choosing what the relay shares

By default a relay lends every device except storage and network adapters. Those two are
[turned on one by one](#drives-and-network-adapters). USB hubs never leave the relay.

From version 0.14, the easiest way is the [Plugover window on the relay](panel.md#on-the-relay):
each device has a **Shared** switch, and its details have one for every paired computer.

In a terminal, to lend only some devices, run on the relay:

```sh
sudo plugover status             # what is plugged in, and what is shared
sudo plugover share g29 on       # once one device is on the list, only listed ones are shared
sudo plugover share g29 off
sudo plugover share --all        # share everything again, except storage and network adapters
```

A device is named like everywhere else: by its vendor:product id, its port or its name. One that
is not plugged in right now can still be put on the list by its id. Sharing applies to **every
device of that model**, even if you pick it by port. To choose which one a host connects
automatically, use [Auto-connect](auto-connect.md).

Without a list, turning one device off keeps the others shared, from version 0.14.

The list applies to every paired host. From version 0.14, one computer can be allowed less:

```sh
sudo plugover share dualsense on --with laptop   # laptop may use only the devices you turn on for it
sudo plugover share --with laptop                # what laptop may use
sudo plugover share --all --with laptop          # everything the relay shares again
```

That computer sees the other devices but cannot connect them or take them over.

## Drives and network adapters

From version 0.14, a drive or a network adapter can be shared too, once you turn it on:

```sh
sudo plugover share 0781:5581 on
```

- **Drives:** eject the drive on the computer that uses it before you return it. Losing the
  network, returning it without ejecting, or another computer taking it over is like pulling the
  drive out, and files can be damaged. Auto-connect returns it when the stream ends, so leave
  **Auto** off for a drive you write to.
- **Network adapters:** the relay loses the adapter's connection while another computer uses it.

The relay keeps what it needs itself: the drive it runs from, a drive that is mounted there, and
the adapter that carries the connection to the computer asking.

## Let a computer use free devices only

By default, a computer can take an allowed device from another host. To let a laptop use a
wheel without interrupting a race on another computer, run this on the relay (from 0.14).

```sh
sudo plugover share --with laptop --takeover off
```

This applies to all devices allowed for that computer. It can still connect them when free.
While they are busy the host window shows who is using them and hides **Take over**.
The relay also refuses `attach --take` from older hosts. Use `--takeover on` to allow it again.
Changing the model list with `--all` leaves the takeover setting alone.

## When a change takes effect

Only the relay can change what a computer may use. A device already in use stays connected until it is
returned. To take away a host's access, unpair it on the relay.
