# The Plugover panel

## On the gaming computer

Run `plugover ui` on the host. On Windows, use an administrator terminal. The
page opens in your browser and works without punktfunk.

The first time you open the panel, it searches for relays. Choose **Pair** beside
the computer with your USB devices, or enter its address and choose **Continue**.
Enter the six-digit code from the relay. To add another computer later, choose
**Pair relay** in **Overview**.

In **Devices**, turn on auto-connect for the devices you want.

![Devices with auto-connect enabled for a wheel and one controller](img/devices.png)

For a one-time connection, choose **Connect** in **Overview**.
**Return** gives it back until the next stream or until you connect it again.

- **Relays** lists paired computers. Open the menu beside one to pair again,
  remove it or manage Bluetooth devices on supported systems.
- **Network** plots the last 30 round-trip and jitter samples collected while the page is open.
- **Activity** keeps the last 200 events in the host service until it restarts.
- **Diagnostics** runs the same checks as `plugover doctor`. Review the report before
  sharing it because it can contain addresses and device names.
- **Integrations** edits the stream commands for Sunshine and its forks. Finish your
  stream first and restart the streaming app after making changes. The first edit saves
  a copy of the configuration next to the original.
- **Updates** checks GitHub and can start the signed updater. Reopen the panel after
  the service restarts. If the installer needs a password, run `plugover update`
  in a terminal. Package installations use their package manager.

Run `plugover tray` in your desktop session to open the panel or return connected
devices from the system tray. On Linux the desktop needs StatusNotifierItem support.
Quitting the tray leaves Plugover running.

## On the computer with the USB devices

Run `sudo plugover ui --relay` on Linux or `plugover ui --relay` in an administrator
terminal on Windows. On Linux, open the printed link on that computer within a minute.
Keep the terminal open. Press Ctrl+C to stop the panel without stopping the relay.

Choose **Generate pairing code** for a new host on the local network or VPN.
To limit sharing, switch off **Share all eligible devices**, select the models
to share and choose **Save sharing**. Each choice covers every device with that USB ID.
Use **Refresh** to see newly paired hosts or changed devices. Unpairing a host
takes back its devices.

![Local relay controls for pairing and USB sharing](img/relay-panel.png)
