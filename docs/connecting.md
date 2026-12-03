# Connecting devices

The quickest way is the Plugover page, in the punktfunk console or opened with `plugover ui`: every
paired relay is listed with its devices. Turn a device on to connect it now, or set it to connect
by itself (see [Auto-connect](auto-connect.md)).

From a terminal:

```sh
plugover status            # relays, their devices and their ports
plugover attach 1-11       # connect the device on port 1-11 now
plugover detach 1-11       # give it back to the relay
```

While a device is connected, the relay cannot use it, and neither can other hosts.

## Taking a device over

If another host has the device, Plugover says which one. To take it anyway:

```sh
plugover attach 1-11 --take
```

The page asks first. When you let go of it, the device goes back to the other host if that host
still wants it.
