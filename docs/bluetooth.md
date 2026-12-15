# Bluetooth

Bluetooth controllers and keyboards can be paired with the relay, and hosts use them like USB
devices. Rumble, lights, motion sensors, touchpads and adaptive triggers work, because the host's
own drivers handle the device.

Both the relay and the host need to run Linux.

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

If `plugover doctor` on the host says `/dev/uhid` is not writable, run `plugover setup --host`
again; it adds the rule that allows it.
