# Keyboards and mice during streams

A keyboard or mouse from a sender works like one plugged into the receiver. This page is about one
exception, on Linux.

Some game streams run the game on a separate hidden screen, a headless gamescope. punktfunk does
this for its game sessions, and a Sunshine app can be started this way. Such a screen does not see
the computer's keyboards and mice, so Plugover passes those from the sender into it while the stream
runs. Controllers and wheels need no such help, because games read them directly.

To keep one on the desktop instead, open its details in the Plugover app and set **During streams**
to **Stays with this computer**, or run:

```sh
plugover desktop 046d:c52b on
```
