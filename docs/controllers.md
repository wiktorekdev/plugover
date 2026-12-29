# Controllers

Any USB controller works: the receiver's drivers see the real device. Plugover knows several hundred
controllers from SDL's lists, so Plugover shows them as controllers with a proper name even when
the device does not say what it is.

## Battery

Controllers that report their battery show it in the Plugover window and in `plugover status`, both over USB
and Bluetooth: DualShock 4, DualSense and others whose Linux driver reports a percentage.
Below 15% it shows as low.

From version 0.14 it works on Windows too, for DualShock 4 and DualSense over USB, and for wireless
Logitech mice and keyboards through their receiver. So far it was tested there with simulated
devices, not real ones.

Xbox One and Series controllers report it through [xone](https://github.com/dlundqvist/xone) (the
wireless adapter) or [xpadneo](https://github.com/atar-axis/xpadneo) (Bluetooth), if the receiver has
them. Not tested yet.

The Xbox 360 wireless receiver works, but its controllers' battery is not shown yet.

## Testing the controls

On a Linux receiver, and on Windows from version 0.14, choose **Test** beside a connected pad, wheel or pedals in the Plugover window. It
shows the sticks, triggers, pedals and buttons as the receiver reads them, so you can check a device
before a game does. Xbox, PlayStation and Nintendo pads show the labels printed on their buttons.
There are also tests for stick drift, circularity, report rate and rumble; see
[The Plugover app](panel.md#testing-the-controls).
