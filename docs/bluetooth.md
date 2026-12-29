# Bluetooth

Bluetooth controllers and keyboards can be paired with the relay, and hosts use them like USB
devices. Rumble, lights, motion sensors, touchpads and adaptive triggers work, because the host's
own drivers handle the device.

The relay needs to run Linux and to have a Bluetooth adapter; from version 0.14 the **Bluetooth**
button shows only when it has one. The host can run Linux, or Windows from version 0.14.

On the host, choose **Bluetooth** beside the relay. Put the device in pairing
mode, select **Find devices**, then **Pair**. Once the device connects to the
relay, choose **Use on PC** to use it on the host. For a remembered device,
choose **Reconnect** instead of pairing again.

You can also pair on the relay:

```sh
plugover bluetooth scan                 # put the controller in pairing mode first
plugover bluetooth pair <address>
plugover bluetooth forget <address>
```

After that, turn the controller on and it reconnects to the relay by itself, a few seconds later.
Battery level shows in the Plugover window and in `plugover status`.

## On a Windows host

Windows sees these devices as if they were plugged in with a cable:

- **DualSense, DualSense Edge and DualShock 4** show up as the same controller on USB, so games with
  their own support for them find it, with rumble, lights, motion sensors, touchpad and triggers.
- **Xbox controllers** show up as a wired Xbox 360 controller, which every game knows. The Share
  button, the paddles and the motors in the triggers do nothing there.
- **Everything else** is passed on as it is.

So far this was tested with simulated controllers, not real ones.
[Tell us how it went](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml)
if you try it.

## On a Linux host

If `plugover doctor` on the host says `/dev/uhid` is not writable, run `plugover setup --host`
again; it adds the rule that allows it.
