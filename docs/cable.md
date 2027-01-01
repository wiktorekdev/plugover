# Over a USB cable

A Raspberry Pi 4, 5 or Zero 2 W can hand a sender's device on over a USB cable. The computer at the
other end of the cable sees the device as if it were plugged in there and needs no Plugover, no
driver for it and no network. That helps with a computer you may not install anything on.

> This is new and experimental. It has been tried with simulated devices and a simulated cable, not
> on a real Raspberry Pi. Please [say how it
> went](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml).

The Raspberry Pi is the receiver here, and the device stays plugged into a [sender](install.md).

## What you need

- A Raspberry Pi 4, 5 or Zero 2 W with Raspberry Pi OS 12 (Bookworm) or newer, on your network
- A USB cable with data lines, from the USB-C port of the Raspberry Pi to the other computer. On the
  Zero 2 W it is the port marked **USB**

The USB-C port is also the one that powers a Raspberry Pi 4 or 5. A strong port on the other computer
may be enough, as nothing else is plugged into the Raspberry Pi. If it restarts or warns of low
voltage, power it through a PoE board or its 5 V pins.

## Setting it up

On the Raspberry Pi, run:

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh -s -- --cable
```

It turns the port into one for the cable, which takes a restart. Then pair with the sender and choose
the device:

```sh
sudo plugover pair
sudo plugover auto g29 on
```

From then on the device connects whenever both ends are there. `sudo plugover connect` and `sudo
plugover return` do it by hand, and the other [commands](cli.md) work with `sudo` too. This receiver
has no window.

## What works

- One device at a time. Return one before you connect another.
- Keyboards, mice, controllers, wheels, drives, serial adapters and card readers. Drives have to be
  [turned on](sharing.md#drives-and-network-adapters) at the sender first.
- Not webcams, sound devices and some network adapters. Plugover says so when you connect one. A
  controller with a headphone jack, such as the DualSense, works without the sound.
- At USB 2 speed, also for a USB 3 device.

## Removing it

`plugover setup --uninstall` also makes the port what it was before, after a restart.
