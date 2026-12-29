# Keyboards and mice in games

A keyboard or mouse from a sender behaves like one plugged into the receiver: the desktop gets it.

Some streams run the game on a screen of its own, a headless gamescope (punktfunk's game sessions,
or a Sunshine app launched in gamescope). That screen reads no input devices, so Plugover passes
the sender's keyboards and mice into it while the stream runs. Pads and wheels are not touched;
games read those directly.

To keep a keyboard or mouse on the desktop instead:

```sh
plugover desktop 046d:c52b on
```

This is Linux only.
