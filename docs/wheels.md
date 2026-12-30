# Wheels, pedals and shifters

Plugover forwards the wheel itself, so its force feedback is handled by a driver on the
**receiver**, as if it were plugged in there. The sender needs no driver.

If a connected wheel has no force feedback, the Plugover app says so and names the missing driver
when it knows it. After installing the driver, return the wheel and connect it again.

## Drivers on Linux

| Wheel | Driver |
|---|---|
| Logitech G25, G27, G29, G920 | Part of Linux |
| Moza, Cammus, VRS, PXN, Asetek, FFBeast | Part of Linux 6.15 and newer, and of 6.12.24, 6.13.12 and 6.14.3. On older versions, [universal-pidff](https://github.com/JacKeTUs/universal-pidff) |
| Fanatec | [hid-fanatecff](https://github.com/gotzl/hid-fanatecff) |
| Thrustmaster T300RS, T248, TX, TS-XW, TS-PC | [hid-tmff2](https://github.com/Kimplul/hid-tmff2) |
| Simagic | [simagic-ff](https://github.com/JacKeTUs/simagic-ff) |

[Oversteer](https://github.com/berarma/oversteer) sets the rotation range and other options, also on
the receiver.

## Drivers on Windows

Install the maker's driver and app on the receiver. Logitech, Fanatec and Thrustmaster wheels need
them for force feedback. Most direct drive bases need them only for settings such as the rotation
range.

## Pedals and shifters

Pedals and shifters connected to the wheel base come with it. Those with a USB cable of their own
are separate devices, so connect them too.

## Wheels that change modes

Some wheels, such as Thrustmaster's, restart as a different USB device when they are plugged in or
switch modes. Plugover recognises the wheel again and keeps its **Auto** setting.

## Network

Connect both computers by cable. Force feedback needs a steady connection, and it suffers from the
uneven delay of Wi-Fi long before buttons do. **Diagnostics** warns when the connection is uneven.

## Firmware updates

Update firmware on the computer the wheel is plugged into, not over Plugover. The wheel restarts
during an update, and a network problem at that moment could leave it unusable.
