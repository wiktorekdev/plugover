# Android

An Android phone, tablet, TV or TV box can be a sender: devices plugged into it work on your
computer. It cannot be a receiver, so the computer that uses the devices runs Linux or Windows.

The app needs Android 8 or newer and a device with a USB port that takes accessories (USB host).
Most phones need a USB-C adapter or hub for it.

So far the app has been tested only on emulators, with simulated USB devices. If you use it on a real
one, please [say how it went](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml).

## Installing

Download `plugover-android.apk` from the [latest
release](https://github.com/wiktorekdev/plugover/releases/latest) on the Android device and open it.
Android asks whether your browser may install apps; allow it.

On a TV without a browser, use an app that opens web addresses, such as Downloader, and type:

```text
github.com/wiktorekdev/plugover/releases/latest/download/plugover-android.apk
```

## Setting up

1. Open Plugover on the Android device and choose **Add receiver**. It shows a code.
2. On the computer, open Plugover, choose **Add sender** and type the code. If the Android device is
   not on the list, type the address below the code.

   ![The pairing code in the Android app](img/android-code.png)

3. Plug in a device. Android asks whether to open Plugover for it. Check **Always** and choose
   **OK**, and it does not ask about that device again.
4. On the computer, choose **Connect** beside the device.

![The devices plugged into an Android TV box](img/android-devices.png)

The app works by touch, with a remote and with a gamepad.

## Permission for devices

Android lets an app use a USB device only after you agree. Until then the app shows
**Allow in Android** on the device, and receivers see that it needs your permission. Choose the device
to be asked again.

Only the **Always** box makes Android remember it. Without it, Android asks again each time the
device is plugged in or the Android device restarts. The box is there while **Ask when something is
plugged in** is on in **Settings**.

For a webcam, Android also wants the camera permission. Plugover never uses the cameras of the
Android device itself.

## Running in the background

Sharing goes on when you close the app or turn the screen off, and starts again after a restart. A
notification shows which devices are used and has a button to stop. TVs do not show it; use the
**Sharing** switch in the app there.

To save the battery, phones and tablets may stop apps in the background. The app offers to turn that
off for Plugover. If devices still drop out after a while, look for battery settings that the maker
of your device added; [dontkillmyapp.com](https://dontkillmyapp.com) describes them by brand.

## Bluetooth devices, keyboards and mice

Android keeps its own Bluetooth and most wired keyboards and mice to itself. A USB adapter plugged
into the Android device can get around that, because Plugover shares the adapter like any other USB
device:

- **A USB Bluetooth adapter.** Connect it on the computer, then pair the controller, keyboard or
  headset in the computer's own Bluetooth settings. The computer sees them as if the adapter were
  plugged into it. Bluetooth reaches only as far as the adapter, so the devices have to be near the
  Android device.
- **The USB receiver of a wireless keyboard, mouse or controller**, such as Logitech Unifying or the
  Xbox Wireless Adapter. Some keyboard and mouse receivers are hidden like wired ones.

We have not tried this with Plugover yet. If you do, please [say how it
went](https://github.com/wiktorekdev/plugover/issues/new?template=2-works-with.yml).

## What is different on Android

- **Keyboards and mice.** Android hides most USB keyboards and mice from apps, so they are not
  listed. [An adapter](#bluetooth-devices-keyboards-and-mice) may help.
- **Bluetooth.** Only USB devices can be shared. Controllers paired with the Android device stay
  there, unless you use [an adapter](#bluetooth-devices-keyboards-and-mice).
- **Drives.** Android opens a drive as soon as it is plugged in. Eject it in Android's storage
  settings before you connect it on the computer. Android does not say which drive it has open, so
  while it uses one, no drive can be connected.
- **Identical devices.** Apps are not told which port a device is in. Two of the same model can swap
  places after both were unplugged.
- **Updates.** Android asks before it installs one, so a receiver cannot update the app from afar.
  Open **Settings** in the app.
- **While a device is lent**, Android itself cannot use it.
