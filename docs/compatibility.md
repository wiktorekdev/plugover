# What has been tested

**Works:** Linux relay and host, Windows host, punktfunk, Sunshine on Linux, Logitech G29,
DualShock 4 over USB and Bluetooth.

**Not tested yet:** printers, scanners, cameras, audio devices, USB keys, Raspberry Pi, Windows relay, Sunshine on Windows, Parsec, Steam Remote Play,
direct drive wheels.

Tried something from the second list, or a device not mentioned here?
[Tell us how it went](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml),
whether it worked or not.

## Linux and Windows

Forwarding USB devices, pairing and auto-connect work the same on both. The rest:

| | Linux | Windows |
|---|---|---|
| [Bluetooth controllers](bluetooth.md) | Relay and host | Host, from version 0.14; not tested with real controllers yet |
| [Battery levels](controllers.md#battery) | Yes | PlayStation and wireless Logitech devices, from version 0.14 |
| [Testing the controls](controllers.md#testing-the-controls) | Host | Host, from version 0.14; the feedback test covers PlayStation and Xbox controllers |
| [Missing force feedback driver](wheels.md) warning | Host | Host, from version 0.14 |
| [Keyboards and mice in gamescope](keyboards.md) | Host | No gamescope there |
| Tab completion | Installed by setup | Installed by setup [for PowerShell](cli.md), from version 0.14 |
