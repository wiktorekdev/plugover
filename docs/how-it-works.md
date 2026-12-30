# How it works

USB/IP, which is part of Linux, does the actual forwarding: the sender hands a device's USB traffic
to the network and the receiver plugs in a virtual USB device that carries it. On Windows the same
protocol runs through [usbipd-win](https://github.com/dorssel/usbipd-win) on a sender and
[usbip-win2](https://github.com/vadimgrn/usbip-win2) on a receiver.

Plain USB/IP has no pairing, no encryption and no idea when you stream. Plugover adds those:

- **The sender service** lists its devices, lends them only to paired receivers, and takes them back
  when a receiver lets go or disappears.
- **The receiver daemon** keeps a connection to every paired sender, follows streams, and plugs devices
  in and out by your rules. It also shows the tray icon. The Plugover window is a separate process that talks to it, so closing the window, or a crash in it, never drops a device.
- **Every connection** proves it holds the key from pairing and is encrypted. See
  [Security](security.md).

Senders announce themselves on the local network over mDNS (`_plugover._tcp`) and listen on TCP
port 7275.

## Bluetooth

A Bluetooth device is not USB, so it takes a different path. The sender reads and writes the
paired device through hidraw, or on Windows through its HID and Xbox controller drivers, and a Linux receiver recreates it with uhid, with the same ids and
report descriptor. The receiver's driver then treats it like a controller paired with the receiver
itself.

A Windows receiver makes a USB device of it instead, because recreating a Bluetooth
one takes a driver signed by Microsoft. PlayStation controllers show up as if they were on a cable,
with their reports translated both ways, and so do Xbox controllers, which speak Microsoft's
[own protocol](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-gipusb/) there.

## Keyboards and mice in gamescope

A headless gamescope reads no input devices. While a stream runs on one, the receiver daemon takes
the keyboard and mouse it plugged in for itself, so the desktop stops seeing them, and sends their
events to gamescope through libei.
