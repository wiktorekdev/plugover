# What has been tested

Plugover forwards USB devices without having to know them, so one that is missing here may well
work. This page says what has been tried on real hardware.

**Works**

- Linux as sender and receiver, Windows as receiver
- Logitech G29
- Thrustmaster T248, reported by a user
- DualShock 4, over USB and Bluetooth
- Streams from punktfunk, and from Sunshine on Linux

**Tested only with simulated devices**

- Windows as sender
- [Android](android.md) as sender, in emulators with Android 11, 15 and 16
- Bluetooth on Windows, both as sender and as receiver
- Battery levels and the controls test on Windows
- A Raspberry Pi as a receiver [over a USB cable](cable.md)

**Not tried yet**

- Android phones, tablets and TV boxes, such as the Nvidia Shield
- Raspberry Pi and Steam Deck
- Direct drive wheels
- Drives and network adapters
- Printers, scanners, cameras, audio devices and security keys
- Sunshine on Windows, Parsec and Steam Remote Play

If you use something that is not under **Works**, please [say how it
went](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml), also when it
worked.

## Linux and Windows

[Android](android.md#what-is-different-on-android) has a page of its own. On Linux and Windows, USB
devices, pairing, sharing, auto-connect and automations work the same. These differ:

| | Linux | Windows |
|---|---|---|
| [Bluetooth](bluetooth.md) | Controllers, keyboards and mice | As a sender, [no keyboards or mice](bluetooth.md#on-a-windows-sender) |
| [Battery levels](controllers.md#battery) | What the driver reports | The most common wireless devices |
| [Keyboards and mice in gamescope](keyboards.md) | Yes | gamescope exists only on Linux |
