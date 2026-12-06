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

![The Plugover page](img/console.png)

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
| Price | Free | Paid licence for the server | Free |
| Open source | Yes, MIT | No | Yes |
| Connects devices when a stream starts | Yes | No | No, scripts by hand |
| Pairing and encryption | Yes, always | Paid licence, certificates by hand | No |
| Systems | Linux, Windows ([Android relay](https://github.com/wiktorekdev/plugover/issues/13) being researched) | Windows, Linux, macOS, Android and more | Linux, Windows (usbipd-win, usbip-win2) |

Start with [Install](install.md).
