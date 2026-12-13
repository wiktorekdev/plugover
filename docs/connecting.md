# Connecting devices

Open the [Plugover panel](panel.md) with `plugover ui` or from the punktfunk console.
In **Overview**, choose **Connect** beside a device to use it now, or **Return** to give
it back to the relay. In **Devices**, choose which devices [connect automatically](auto-connect.md).

From a terminal:

```sh
plugover status            # relays, their devices and their ports
plugover attach g29        # connect it now
plugover detach "Player 1" # give it back to the relay
```

A device can be named by its port (`1-11`), its vendor:product id (`046d:c24f`) or its name, whole
or in part. Leave it out and Plugover asks which one.

While a device is connected, the relay cannot use it, and neither can other hosts.

## Taking a device over

If another host has the device, Plugover says which one. To take it anyway:

```sh
plugover attach g29 --take
```

The page asks first. When you let go of it, the device goes back to the other host if that host
still wants it.
