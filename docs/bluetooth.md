# Bluetooth

Bluetooth controllers and other input devices can be paired with the sender, and receivers use them
like USB devices. The receiver's own drivers handle the device, so rumble, lights, motion sensors,
touchpads and adaptive triggers work.

The sender needs a Bluetooth adapter. A Windows sender has some [limits](#on-a-windows-sender), and an
Android sender can only share [a USB Bluetooth
adapter](android.md#bluetooth-devices-and-mice) as a whole, and [keyboards](android.md#keyboards).

## Pairing a device

1. On the receiver, choose **Bluetooth** beside the sender and put the device in pairing mode.
2. Choose **Find devices**, then **Pair** beside the device.
3. Choose **Use on PC**.

The device stays paired with the sender and reconnects to it when you turn it on. If it does not,
choose **Reconnect** beside it, or turn on **Auto-reconnect** in its menu to have the sender keep
looking for it. The menu also disconnects and forgets the device. **Bluetooth retry** under **Manage
sender** sets how often the sender looks.

You can also pair on the sender itself:

```sh
plugover bluetooth scan
plugover bluetooth pair <address>
plugover bluetooth forget <address>
```

## On a Windows sender

- Windows asks on the sender's screen before it pairs a device, so someone has to be signed in
  there.
- Keyboards and mice cannot be shared, because Windows keeps Bluetooth ones for itself. If the
  sender has a USB Bluetooth adapter, you can share the whole adapter instead and pair the keyboard
  with the receiver. The sender then has no Bluetooth through that adapter.
- Xbox controllers lose their Share button, and vibration meant for the triggers goes to the grips.
- Programs on the sender still see the controller. Close Steam and games there, or they react to it
  too.

## On a Windows receiver

Windows sees these devices as if they were connected by cable:

- DualSense, DualSense Edge and DualShock 4 appear as the same controller on USB, with all their
  features, so games that support them recognise them.
- Xbox controllers appear as an Xbox One or Series controller on USB, with trigger vibration and the
  Share button. The paddles of an Elite controller do only what its own profile assigns to them.
- Other devices are passed on unchanged.

## On a Linux receiver

Plugover needs access to `/dev/uhid`, which setup arranges. If **Diagnostics** says it is not
writable, choose **Fix** there or run `plugover setup --receiver` again.
