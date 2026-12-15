# The Plugover panel

## On the gaming computer

Run `plugover ui` on the host. On Windows, use an administrator terminal. The
page opens in your browser and works without punktfunk.

## Devices

Choose a relay from the local network or enter its address, then enter its
six-digit code. To add another computer, choose **Pair relay** in the top bar.

Each relay has one list for USB and Bluetooth devices. Choose **Connect** for a
one-time connection. **Return** gives the device back until the next stream or
until you connect it again. Turn on **Auto-connect** to use it automatically.
Expand a row to change the timing or rename a device. Names save automatically
half a second after you stop typing. Choose **This device** for an individual name
or **All of this model** to change the name or category for a model.

The USB location belongs to the relay. On Linux, `1-4` means bus 1, port 4.
A dot adds a step through a hub, so `1-4.2` continues to port 2 on that hub.
This identifies the connection, not the USB speed.

On Linux, choose **Test** beside a connected controller, wheel, pedal set,
shifter or flight stick. Move the controls to see the values reaching the host.
The counter tracks which buttons the host has seen pressed since you opened the
test. Reset it to start another pass.

- **Drift** samples released sticks for three seconds. The dead zone only changes
  the test threshold. The chart magnifies the center five times
  and zooms out for larger movements.
- **Circularity** measures maximum reach in 36 directions. Turn the stick around
  the outer edge until all sectors light up to see the average radial error.
- **Report rate** counts input reports reaching Linux over three seconds. Keep
  moving a control because the driver may omit unchanged reports. The rate can
  differ from the physical USB polling frequency.
- **Feedback** is available in the standalone page for drivers with rumble or
  constant force. Keep hands clear of the wheel before sending a pulse.

Close the test to stop reading inputs. Keyboards and mice are excluded.

- **Bluetooth** lists paired input devices on a Linux relay. Choose **Find devices**
  to look for new ones, then **Pair**. **Use on PC** forwards a connected device
  to this host. **Return** leaves it connected to the relay. Use the device menu after returning it. **Disconnect** drops
  the Bluetooth connection and keeps the pairing. **Forget device** removes the pairing.
  Signal strength appears when BlueZ reports it. Choose **Auto-reconnect** in a
  saved device's menu to have the relay retry every 30 seconds by default. Change
  the interval under **Manage relay → Bluetooth retry**. Disconnecting or
  forgetting the device cancels these retries. BlueZ may also connect on its own.
- Expand **On relay only** and choose **Share** to make a model available.
  Choose **Unshare** in device details to stop new connections. The choice
  applies immediately to all paired hosts. See [device sharing](sharing.md)
  for what happens to other models. Older relays may need an update.
- Use the relay menu to rename it on this host, forget it or open **Manage relay**.
  The latter shows the system, uptime, listening port, paired host count and release.
- The graphs show up to an hour of round-trip and jitter samples while the page
  stays open. Use the range buttons and move the pointer or press the arrow keys
  on a graph. P50 shows the median and P95 the 95th percentile of the displayed
  samples. Red lines mark disconnections, including manual returns.

## Activity and settings

**Activity** keeps the last 200 events in the host service until it restarts.
Choose **View events on this port** in device details to narrow the log to
the current relay, port and model. Your filters stay in place when you switch
tabs. Select an event to see the details recorded at the time, including the streaming
app and network measurements when available. Choose a value to filter the log.
Focus the search field to see suggestions. Use the arrow keys and Enter to choose one. You can also
combine filters and text in the search box, for example
`type:device relay:"Sim Rig" device:G29 port:1-1 since:1h`. Use `source:punktfunk` for stream sources or `model:046d:c24f` for USB IDs. The time ranges
are `15m`, `1h`, `24h` and `7d`. **Pause** stops refreshing the list while
the host continues logging events.

Open **Settings** to run diagnostics, set up streaming apps or check for updates.
Your choice of theme, compact rows, network graphs, activity refresh interval
and battery alerts is saved in this browser. Device details show up to seven
days of battery readings collected here. The runtime estimate needs a drop of
at least three percentage points over ten minutes without charging.
Diagnostics runs the same checks as `plugover doctor`. Review the report before
sharing it because it can contain addresses and device names.

Finish your stream before changing the stream commands for Sunshine or its
forks. Restart the streaming app after making changes. The first edit saves a
copy of its configuration next to the original.

Use **Check for updates** and **Install update** in Settings for this machine
or in **Manage relay** for the selected relay. End active streams first.
Reopen the local panel with `plugover ui` or `sudo plugover ui --relay` after
the service restarts. On supported versions, **Roll back** downloads the
previous signed release recorded by the page. That release must still be
available online. Older relays need a local setup upgrade before remote updates
are available. Package installations use their package manager.

Run `plugover tray` in your desktop session to open the panel or return connected
devices from the system tray. On Linux the desktop needs StatusNotifierItem support.
Quitting the tray leaves Plugover running.

## On the computer with the USB devices

Run `sudo plugover ui --relay` on Linux or `plugover ui --relay` in an administrator
terminal on Windows. On Linux, open the printed link on that computer within a minute.
Keep the terminal open. Press Ctrl+C to stop the panel without stopping the relay.

If you manage the relay over SSH, the command also prints an `ssh -N -L` line. Run it
on the computer you are sitting at, keep it open, then open the printed link there.

**Paired hosts** shows which computers are online and what they use. Select the
device icons beside a host to list only those devices. Unpairing a host takes
back its devices.

Choose **Pair host**, then **Generate pairing code**, for a new host on the local
network or VPN. The window closes the code when it expires or a host uses it.

Use **Share** or **Unshare** beside a device. The change applies immediately to
every device of that model. **New models** decides whether models you plug in
later are shared or stay local. The page refreshes every few seconds.
