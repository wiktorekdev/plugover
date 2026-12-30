# Plugover

Plugover lets you use a USB device plugged into one computer on another one, over your network. The
other computer sees the real device, as if it were plugged in there, and uses its own drivers for
it. Plugover is free, open source and runs on Linux and Windows.

Two words come up everywhere in these pages:

- The **sender** is the computer the devices are plugged into, such as a laptop, a mini PC or a
  Raspberry Pi.
- The **receiver** is the computer that uses them.

A sender can lend its devices to several receivers, and a receiver can use several senders.

![The Plugover window](img/devices-light.png#gh-light-mode-only)
![The Plugover window](img/devices-dark.png#gh-dark-mode-only)

[First steps](first-steps.md) takes you from installing to a connected device.

## What it does

- Connects a device when you ask for it, [by itself](auto-connect.md), or as part of an
  [automation](automations.md).
- Lets the sender decide [which devices each computer may use](sharing.md).
- Pairs computers with a code once and [encrypts every connection](security.md).
- Lends [Bluetooth controllers](bluetooth.md) as well as USB devices.
- Works at home and [over the internet](remote.md), through Tailscale, another VPN or an open port.

## What it works with

The sender and the receiver can each run Linux or Windows. Phones, tablets and TV boxes cannot be
senders; an [Android sender](https://github.com/wiktorekdev/plugover/issues/13) is being looked
into.

Plugover can forward any USB device except hubs. Drives and network adapters have to be [turned on
first](sharing.md#drives-and-network-adapters). So far it has been used mostly with wheels and
controllers: [What has been tested](compatibility.md) has the list.

If you stream games from the receiver, devices can connect when a stream starts and go back when it
ends. Plugover [follows](auto-connect.md#streams) Sunshine and its forks, such as Apollo, and
punktfunk. Parsec and Steam Remote Play are experimental.

## Compared with other tools

| | Plugover | VirtualHere | Plain USB/IP |
|---|---|---|---|
| Price | Free | Paid for 2+ devices | Free |
| Open source | GPL-3.0 | Proprietary | Yes |
| Encryption | Always on | SSL with a server licence | None built in |
| Stream integration | Built in | Not built in | Not built in |
| Installation | Same installer | Separate server and client downloads | Manual setup |

VirtualHere is [free for one device](https://www.virtualhere.com/usb_server_software); a [server
licence](https://www.virtualhere.com/purchase) adds more devices and
[SSL](https://www.virtualhere.com/ssl_setup). It also has servers for
[Android](https://www.virtualhere.com/android) and
[macOS](https://www.virtualhere.com/osx_server_software), which Plugover does not.
