# Plugover

Use a USB device plugged into one computer on another one, over your network. Plugover forwards the
real device, so the other computer sees it as if it were plugged in there, and the maker's drivers
and software should work with it too. It is a free, open-source alternative to VirtualHere for
Windows and Linux, built on USB/IP.

- The **sender** is the computer the devices are plugged into: a laptop, a mini PC, a Raspberry Pi,
  a Steam Deck.
- The **receiver** is the computer that uses them.

A sender can lend to several receivers, and a receiver can use several senders. Connect a device when you need
it, or turn on [Auto](auto-connect.md) and it is there whenever both computers are on. You choose
[what each computer may use](sharing.md), and every connection is encrypted.

**Playing games from another room?** Force feedback and rumble keep working, and devices can connect
when a stream starts in Sunshine, Apollo or punktfunk and go back when it ends
([the list](auto-connect.md#which-streams-plugover-sees)).

![The Plugover window](img/console.png)

## Works with

- **Devices:** USB devices in general. [What has been tested](compatibility.md) is mostly wheels and
  controllers so far. Drives and network adapters work once you
  [turn them on](sharing.md#drives-and-network-adapters), from version 0.14.
- **Systems:** Linux and Windows, on both the sender and the receiver. A phone, TV box or Shield can't be
  the sender yet; an [Android sender](https://github.com/wiktorekdev/plugover/issues/13) is being
  looked into.
- **Game streaming, if you use it:** Sunshine and its forks (Apollo, Vibeshine, Vibepollo, Polaris)
  and punktfunk, with Moonlight or any other client. Parsec and Steam Remote Play are experimental.

## Compared with

| | Plugover | VirtualHere | Plain USB/IP |
|---|---|---|---|
| Price | Free | Paid for 2+ devices | Free |
| Open source | MIT | Proprietary | Yes |
| Encryption | Always on | SSL with a server licence | None built in |
| Stream integration | Built in | Not built in | Not built in |
| Installation | Same installer | Separate server and client downloads | Manual setup |

Plugover connects and returns USB devices automatically with
[Sunshine, Apollo and punktfunk](auto-connect.md#which-streams-plugover-sees). You can script device
connections with [the VirtualHere client API](https://www.virtualhere.com/client_api) or plain USB/IP.
VirtualHere offers a [free one-device trial](https://www.virtualhere.com/usb_server_software).
A [server licence](https://www.virtualhere.com/purchase) unlocks multiple devices and
[certificate-based SSL](https://www.virtualhere.com/ssl_setup). It also offers servers for
[Android](https://www.virtualhere.com/android) and [macOS](https://www.virtualhere.com/osx_server_software).

Start with [Install](install.md).

## Code signing policy

Windows builds are not signed with a Windows certificate yet. The [code signing policy](code-signing.md) says what will be signed and who
approves it, and the [privacy policy](privacy.md) what Plugover sends and stores.
