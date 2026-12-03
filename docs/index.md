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

Plugover notices when a stream starts in punktfunk, Sunshine and its forks, and a few other apps
([the list](auto-connect.md#which-streams-plugover-sees)).

Start with [Install](install.md).
