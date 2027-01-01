# Controllers

A USB controller works on the receiver as if it were plugged in there, with the receiver's own
drivers. [Bluetooth](bluetooth.md) controllers can be paired with the sender.

## Battery

Plugover shows the battery level of devices that report it, in the app and in `plugover status`. Once
a device has been used for a while, point at its battery in the app to see about how long it will
last.
**Notifications** in **Settings** can warn you when one runs low.

On **Linux**, it shows what the device's driver reports as a percentage. DualShock 4 and DualSense
work without anything extra. Xbox One and Series controllers need
[xone](https://github.com/dlundqvist/xone) for the wireless adapter or
[xpadneo](https://github.com/atar-axis/xpadneo) for Bluetooth. The Xbox 360 wireless receiver works,
but without battery levels.

On **Windows**, it works for:

- PlayStation, Xbox, Switch and Steam controllers
- wireless Logitech mice and keyboards
- several Corsair and SteelSeries headsets and mice
- other devices that report their battery in the standard way

Xbox controllers tell Windows only whether the battery is empty, low, medium or full, so their level
is approximate.

## Testing the controls

Choose **Test** beside a connected controller, wheel or set of pedals. It shows every stick,
trigger, pedal and button as the receiver reads it.

![Testing a controller](img/test-light.png#gh-light-mode-only)
![Testing a controller](img/test-dark.png#gh-dark-mode-only)

- **Drift** measures how far the sticks move by themselves. Let go of them for three seconds.
- **Circularity** shows how far a stick reaches in every direction. Turn it slowly along its edge
  until the whole ring is lit.
- **Report rate** shows how often the device sends its state. Keep moving a control, because many
  devices report only changes.
- **Feedback** sends one short pulse. On a wheel, keep your hands clear first.
