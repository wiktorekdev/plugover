# What has been tested

**Works:** Linux sender and receiver, Windows receiver, punktfunk, Sunshine on Linux, Logitech G29,
DualShock 4 over USB and Bluetooth.

**Not tested yet:** printers, scanners, cameras, audio devices, USB keys, Raspberry Pi, Steam Deck, Windows sender, Sunshine on Windows, Parsec, Steam Remote Play,
direct drive wheels.

Tried something from the second list, or a device not mentioned here?
[Tell us how it went](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml),
whether it worked or not.

## Linux and Windows

Forwarding USB devices, pairing and auto-connect work the same on both. The rest:

| | Linux | Windows |
|---|---|---|
| [Bluetooth controllers](bluetooth.md) | Sender and receiver | Sender and receiver, with [limits](bluetooth.md#on-a-windows-sender); not tested with real controllers yet |
| [Battery levels](controllers.md#battery) | Yes | The [common wireless devices](controllers.md#battery) |
| [Testing the controls](controllers.md#testing-the-controls) | Receiver | Receiver |
| [Missing force feedback driver](wheels.md) warning | Receiver | Receiver |
| [Keyboards and mice in gamescope](keyboards.md) | Receiver | No gamescope there |
| Tab completion | Installed by setup | Installed by setup [for PowerShell](cli.md) |
