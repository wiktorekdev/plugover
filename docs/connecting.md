# Connecting devices

The quickest way is [the Plugover app](panel.md): every paired sender is listed with its devices.
Choose **Connect** to use one now, or turn on **Auto** to have it connect by itself (see [Auto-connect](auto-connect.md)).

From a terminal:

```sh
plugover status            # senders, their devices and their ports
plugover attach g29        # connect it now
plugover detach "Player 1" # give it back to the sender
```

A device can be named by its port (`1-11`), its vendor:product id (`046d:c24f`) or its name, whole
or in part. Leave it out and Plugover asks which one.

While a device is connected, the sender cannot use it, and neither can other receivers.

## Taking a device over

If another receiver has the device, Plugover says which one. To take it anyway:

```sh
plugover attach g29 --take
```

The Plugover window asks first. If your computer can only use [free devices](sharing.md#let-a-computer-use-free-devices-only),
wait for the other computer to return the device. When you let go of it, the device goes back to the other receiver if that receiver
still wants it.
