# Plugover

Plug a wheel, pedals or controller into the computer next to you and use it on the gaming PC you
stream from. Plugover forwards the real USB device over your network, so the gaming PC sees it as if
it were plugged in there: force feedback, rumble and the maker's software keep working.

Two words come up everywhere:

- The **relay** is the computer the devices are plugged into: a laptop, a mini PC, a Raspberry Pi,
  a Steam Deck.
- The **host** is the gaming PC that runs the game and the streaming app.

A relay can lend to several hosts, and a host can use several relays. Devices connect when a stream
starts and go back to the relay when it ends, or stay connected all the time if you prefer.

Plugover follows streams from punktfunk, Sunshine and its forks (Apollo, Vibeshine and others), and
experimentally Parsec and Steam Remote Play. With anything else, keep devices always connected or
tell Plugover yourself with `plugover session start` and `stop`.

Start with [Install](install.md).
