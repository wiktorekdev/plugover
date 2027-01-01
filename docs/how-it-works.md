# How it works

Plugover forwards devices with USB/IP, a protocol that is part of Linux. The sender passes the USB
traffic of a device to the network, and the receiver plugs in a virtual USB device that carries it.
On Windows, the same protocol runs through [usbipd-win](https://github.com/dorssel/usbipd-win) on
the sender and [usbip-win2](https://github.com/vadimgrn/usbip-win2) on the receiver.

Android has nothing like it built in, so there the app itself reads and writes the device through
Android's USB access and speaks USB/IP.

USB/IP itself has no pairing and no encryption, and someone has to connect every device by hand.
Plugover adds the rest in three parts:

- A **service on the sender** lists the devices, lends them to paired receivers only, and takes them
  back when a receiver returns them or disappears.
- A **background program on the receiver** keeps a connection to every sender, connects devices by
  your rules and runs automations.
- The **Plugover app** is a separate window that talks to these two. Closing it, or a crash in it,
  does not affect connected devices.

While a device is lent, the sender asks the desktop, or Windows, not to fall asleep by itself. The
Linux service runs outside every session, so it starts a small helper as each logged-in user. Where
one end is on Wi-Fi, the receiver also sends 33 tiny pings a second, because a Wi-Fi radio dozes off
after a tenth of a second of silence.

Senders announce themselves on the local network with mDNS, as `_plugover._tcp`, and receivers
connect to them on TCP port 7275. Every connection has to prove that it holds the key from pairing
and is encrypted. [Security](security.md) describes how.

## Bluetooth

A Bluetooth device is not a USB device, so it takes another path. The sender reads and writes the
paired device through the system's input drivers and passes its reports on.

A Linux receiver recreates the device from them through the kernel's uhid interface, with the same
ids and description, so its driver treats it like one paired with the receiver.

On Windows, recreating a Bluetooth device would take a driver signed by Microsoft. The receiver
makes a USB device of it instead, and translates the reports of PlayStation and Xbox controllers to
what they use on a cable. For Xbox controllers that is Microsoft's [GIP
protocol](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-gipusb/e7c90904-5e21-426e-b9ad-d82adeee0dbc).

## Over a USB cable

On a [receiver for a cable](cable.md) Plugover makes the device on the computer's own USB port,
through FunctionFS, a part of Linux. Its description is that of the real device, without what
FunctionFS does not know, and every request that comes over the cable goes to the real one.

## Keyboards and mice in gamescope

A headless gamescope reads no input devices. While a stream runs on one, the receiver takes the
keyboards and mice that came from a sender away from the desktop and sends their events to gamescope
through libei. [Keyboards and mice during streams](keyboards.md) says how to change that.
