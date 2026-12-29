# Plugover

Plug a wheel, pedals or controller into the computer next to you and use it on the gaming PC you
stream from. Plugover forwards the real USB device over your network, so the gaming PC sees it as if
it were plugged in there: force feedback and rumble keep working, and so should the maker's
software.

- The **relay** is the computer the devices are plugged into: a laptop, a mini PC, a Raspberry Pi,
  a Steam Deck.
- The **host** is the gaming PC that runs the game and the streaming app.

A relay can lend to several hosts, and a host can use several relays. Devices connect when a stream
starts and go back to the relay when it ends, or stay connected all the time if you prefer.

Plugover notices when a stream starts in punktfunk, Sunshine and its forks such as Apollo, and a
few other apps ([the list](auto-connect.md#which-streams-plugover-sees)). It is a free, open-source
alternative to VirtualHere, built on USB/IP.

![The Plugover window](img/console.png)

## Works with

- **Streaming:** Sunshine and its forks (Apollo, Vibeshine, Vibepollo, Polaris) and punktfunk, with
  Moonlight or any other client. Parsec and Steam Remote Play are experimental.
- **Devices:** wheels, pedals, controllers and other USB input devices. Hubs, storage and network
  adapters stay on the relay ([why](sharing.md)).
- **Systems:** Linux and Windows, on both the relay and the host. A phone, TV box or Shield can't be
  the relay yet; an [Android relay](https://github.com/wiktorekdev/plugover/issues/13) is being
  looked into.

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

Windows builds are not signed yet; we are applying to the [SignPath Foundation](https://signpath.org/)
for free code signing. The [code signing policy](code-signing.md) says what will be signed and who
approves it, and the [privacy policy](privacy.md) what Plugover sends and stores.
