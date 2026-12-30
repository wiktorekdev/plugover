# Bluetooth

Bluetooth controllers and keyboards can be paired with the sender, and receivers use them like USB
devices. Rumble, lights, motion sensors, touchpads and adaptive triggers work, because the receiver's
own drivers handle the device.

The sender needs a Bluetooth adapter. Both computers can run Linux or Windows, with some
[limits on Windows](#on-a-windows-sender).

On the receiver, choose **Bluetooth** beside the sender. Put the device in pairing
mode, select **Find devices**, then **Pair**. Once the device connects to the
sender, choose **Use on PC** to use it on the receiver. For a remembered device,
choose **Reconnect** instead of pairing again.

A device's menu disconnects or forgets it. With **Auto-reconnect** there, the sender keeps looking for
it, every 30 seconds unless you change that under **Manage sender**.

You can also pair on the sender:

```sh
plugover bluetooth scan                 # put the controller in pairing mode first
plugover bluetooth pair <address>
plugover bluetooth forget <address>
```

After that, turn the controller on and it reconnects to the sender by itself, a few seconds later.
Battery level shows in the Plugover window and in `plugover status`.

## On a Windows sender

- **Pairing asks on the sender's screen.** Someone has to be signed in there to confirm it.
- **Keyboards and mice cannot be shared.** Windows keeps the Bluetooth ones for itself. With a USB
  Bluetooth adapter you can share the whole adapter instead: it shows up among the sender's devices.
  The receiver then uses it as its own, so pair the keyboard there. The sender has no Bluetooth
  through it in the meantime.
- **Xbox controllers** lose their Share button, and what a game sends to the motors in the triggers
  goes to the ones in the grips.
- **Programs on the sender still see the controller.** Close Steam and games there, or they react to
  it too.

This was never tried with real Bluetooth devices.
[Tell us how it went](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml)
if you do.

## On a Windows receiver

Windows sees these devices as if they were plugged in with a cable:

- **DualSense, DualSense Edge and DualShock 4** show up as the same controller on USB, so games with
  their own support for them find it, with rumble, lights, motion sensors, touchpad and triggers.
- **Xbox controllers** show up as an Xbox One or Series controller on USB, with the motors in the
  triggers and the Share button. The paddles of an Elite only do what its own profile gives them.
- **Everything else** is passed on as it is.

So far this was tested with simulated controllers, not real ones.
[Tell us how it went](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml)
if you try it.

## On a Linux receiver

If `plugover doctor` on the receiver says `/dev/uhid` is not writable, run `plugover setup --receiver`
again; it adds the rule that allows it.
