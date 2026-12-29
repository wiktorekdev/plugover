# Wheels, pedals and shifters

Plugover forwards the wheel itself, not its inputs, so force feedback is handled by the driver on
the **receiver**, as if the wheel were plugged in there. The sender needs nothing.

That also means the receiver needs the wheel's driver, even if the wheel was never plugged into it.

## Linux receivers

| Wheel | Driver |
|---|---|
| Logitech G25, G27, G29, G920 | In the kernel. |
| Moza, Cammus, VRS, PXN, Asetek, FFBeast | In the kernel since Linux 6.15 (also 6.12.24, 6.13.12, 6.14.3). On older kernels, [universal-pidff](https://github.com/JacKeTUs/universal-pidff). |
| Fanatec | [hid-fanatecff](https://github.com/gotzl/hid-fanatecff) |
| Thrustmaster T300RS, T248, TX, TS-XW, TS-PC | [hid-tmff2](https://github.com/Kimplul/hid-tmff2) |
| Simagic | [simagic-ff](https://github.com/JacKeTUs/simagic-ff) |

When a connected wheel has no force feedback, `plugover status`, `plugover doctor` and the
Plugover window say so and name the driver if Plugover knows it. After installing a driver, connect
the wheel again: one click in the Plugover window, no need to touch the cable.

[Oversteer](https://github.com/berarma/oversteer) works on the receiver for rotation range and other
settings.

## Windows receivers

Install the maker's driver and app on the receiver, even though the wheel is plugged in elsewhere.
Logitech (G HUB), Fanatec and Thrustmaster wheels need the driver for force feedback; for most
direct drive bases it is only the app for settings such as rotation range. From version 0.14,
Plugover warns about a wheel without force feedback here too. No direct drive wheel has been tried with
Plugover yet, so [tell us how it goes](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml).

## Firmware

Update firmware on the computer the wheel is plugged into, not over Plugover. During an update the
wheel restarts as a different device, and a network hiccup at that moment can leave it half
updated.

## Network

Use a cable for both computers. Force feedback suffers from Wi-Fi jitter more than buttons do;
`plugover doctor` warns when the link is uneven.

## Mode switches

Some wheels restart as a different USB device when they switch modes (Thrustmaster does this at
start). Plugover follows the switch as long as it stays the same kind of device.

## Pedals and shifters

Ones plugged into the wheel base come along with it. Ones with their own USB cable are separate
devices; connect them too.
