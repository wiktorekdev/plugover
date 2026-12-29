# The Plugover app

On the host, start **Plugover** from the app menu (the Start menu on Windows), or run
`plugover open`. This starts Plugover if it is not running and opens its window. On Linux the
window needs a desktop with glibc 2.31 or newer on x86_64 or aarch64; everything else works
without it, from the [command line](cli.md).

## The tray icon

While Plugover runs, its icon sits in the system tray. Closing the window leaves Plugover
running, so your devices stay connected. Click the icon to open the window again. Its menu has:

- **Return all devices**, which gives them back to the relay until the next stream.
- **Start at login**, on by default. You can also change it in **Settings**.
- **Quit Plugover**, which returns every device and stops Plugover. It stays off until you
  start it again or log in next.

GNOME shows tray icons only with an extension such as AppIndicator. Without one, open Plugover
from the app menu, and stop it with `plugover quit`.

## Devices

Choose a relay from the local network or enter its address, then enter its
six-digit code. To add another computer, choose **Pair relay** in the top bar.

Each relay has one list for USB and Bluetooth devices: those connected to this computer first,
then those still on the relay. Choose **Connect** for a one-time connection. **Return** gives the device back until the next stream or
until you connect it again. Turn on **Auto** to use it automatically.
Choose a row to change the timing or rename a device. With several of the same model and **Auto** on,
**Auto covers** can follow **Only this one**. Where there is no unique serial number, **Only this port** picks the
USB port instead. A computer limited to free devices can see who is using a device but cannot
take it over. If sharing changes while you use a device, **Return** still works. Choose **This device** for an individual
name or **All of this model** to change the name or category for a model.

The USB location belongs to the relay. On Linux, `1-4` means bus 1, port 4.
A dot adds a step through a hub, so `1-4.2` continues to port 2 on that hub.
This identifies the connection, not the USB speed.

- **Bluetooth** lists paired input devices on a Linux relay. Choose **Find devices**
  to look for new ones, then **Pair**. **Use on PC** forwards a connected device
  to this host. **Return** leaves it connected to the relay. Use the device menu after
  returning it. **Disconnect** drops the Bluetooth connection and keeps the pairing.
  **Forget device** removes the pairing. Signal strength appears when BlueZ reports it.
  Choose **Auto-reconnect** in a saved device's menu to have the relay retry every 30 seconds
  by default. Change the interval under **Manage relay**. Disconnecting or forgetting the
  device cancels these retries. BlueZ may also connect on its own.
- Use the relay's **...** menu to rename it on this host, forget it or open **Manage relay**,
  which shows its system, uptime, listening port, paired host count and release, and which devices
  stay there and why. Hubs always do, drives and network adapters until they are turned on. The relay
  decides: see [Choosing what the relay shares](sharing.md).
- The number beside the relay's name is the current round trip. Choose it for graphs of up to an hour of
  round-trip and jitter samples, kept while the window stays open. P50 shows the median and P95 the 95th percentile of the displayed samples. Unexpected dropouts are listed below.
- The details of a wireless device show up to seven days of battery levels seen while the window
  was open. The time left needs a drop of three points over ten minutes without charging.

## Testing the controls

On Linux, and on Windows from version 0.14, choose **Test** beside a connected controller, wheel, pedal set,
shifter or flight stick. Move the controls to see the values reaching the host.
The counter tracks which buttons the host has seen pressed since you opened the
test. Reset it to start another pass.

- **Drift** samples released sticks for three seconds. The dead zone only changes
  the test threshold. The chart magnifies the center five times
  and zooms out for larger movements.
- **Circularity** measures maximum reach in 36 directions. Turn the stick around
  the outer edge until all sectors light up to see the average radial error.
- **Report rate** shows how often input reports reach this computer, live. Keep
  moving a control because the driver may omit unchanged reports. The rate can
  differ from the physical USB polling frequency.
- **Feedback** sends a short pulse to drivers with rumble or constant force. Keep hands
  clear of the wheel first. On Windows it covers PlayStation and Xbox controllers, not wheels.

Close the test to stop reading inputs. Keyboards and mice are excluded.

## Activity

**Activity** keeps the last 200 events until Plugover stops: what connected, disconnected or
failed. Search them, pick a kind or a time range, or choose a relay, device or port in a row to
see only its events. **View events on this port** in a device's details does the same for that
device. From version 0.14, the same thing happening several times in a row is one row with a count.

## Settings

**Diagnostics** runs the same checks as `plugover doctor`. Review the report before
sharing it because it can contain addresses and device names.
From version 0.14, a finding Plugover can put right has a **Fix** button: a kernel module that is
not loaded, a missing permission, a stopped relay, a missing driver or punktfunk plugin. On Linux
it asks for an administrator's password and does what setup would.

Under **Stream detection**, turn off an app whose streams should not connect devices. The
first time you turn on Sunshine or one of its forks, restart it if it is running. The first edit
saves a copy of its configuration next to the original.

The host looks for a new release twice a day. From version 0.14, turn off **Look for updates** to
check only when you ask; `plugover update --notify off` does the same from a terminal.

Under **Notifications** (from version 0.14), choose what this computer tells you through its own
notifications, also while the window is closed: a battery that runs low, and a device that
disconnects while a stream runs, with what happens next.

On Linux, turn off **Round window corners** (from version 0.14) to give the window square ones, like
a theme that has them. A maximized window always does.

Use **Check for updates** and **Install update** in Settings for this computer
or in **Manage relay** for a relay. End active streams first. Older relays need a local setup
upgrade before remote updates are available. Package installations use their package manager.

## On the relay

From version 0.14, a relay with a desktop has the window too. Start **Plugover** from the app menu,
or run `plugover open`. On Linux, choose **Unlock** and enter an administrator's password; it is
asked for once each time the window opens. A computer that is both a host and a relay has a
**Sharing** tab next to the others.

- **Shared** decides whether paired computers may use a device. Turned off while one uses it, the
  device stays there until it is returned; **Take back** returns it now.
- Open a row to choose which of the paired computers may use that device.
- **Share new devices** says whether devices plugged in later are shared by themselves. Drives and
  network adapters are always [turned on one by one](sharing.md#drives-and-network-adapters).
- **Pair a computer** shows a code, how long it works, and the address to type if the other
  computer does not find this one.
- A paired computer's **...** menu unpairs it, and says whether it may take devices others use.
- **Settings** has updates, diagnostics and the window's appearance.

A relay without a desktop does the same from the [command line](cli.md) and from the host. The
relay has no tray icon.
