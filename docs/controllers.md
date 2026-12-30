# Controllers

Any USB controller works: the receiver's drivers see the real device. Plugover knows several hundred
controllers, so they have a proper name even when the device does not say what it is.

## Battery

Controllers that report their battery show it in the Plugover window and in `plugover status`, both over USB
and Bluetooth: DualShock 4, DualSense and others whose Linux driver reports a percentage.
Below 15% it shows as low.

On Windows it works for PlayStation, Xbox, Switch and Steam controllers, for wireless Logitech mice and
keyboards, for several Corsair and SteelSeries headsets and mice, and for devices that report their
battery the standard way. Xbox controllers only tell Windows whether it is empty, low, medium or full.
So far this was tested with simulated devices, not real ones.

On Linux, Xbox One and Series controllers report it through [xone](https://github.com/dlundqvist/xone) (the
wireless adapter) or [xpadneo](https://github.com/atar-axis/xpadneo) (Bluetooth), if the receiver has
them. Not tested yet.

The Xbox 360 wireless receiver works, but on Linux its controllers' battery is not shown yet.

## Testing the controls

Choose **Test** beside a connected pad, wheel or pedals in the Plugover window. It shows the sticks,
triggers, pedals and buttons as the receiver reads them.

![Testing a controller](img/test.png)

- **Drift** watches the sticks for three seconds after you let go of them.
- **Circularity** shows how far a stick reaches all around. Turn it along its edge until every part of
  the ring is lit.
- **Report rate** is how often the device reports. Keep moving a control, because many report only
  changes.
- **Feedback** sends a short pulse. Keep your hands off a wheel first. On Windows a wheel needs
  [its driver](wheels.md#windows-receivers) for this.
