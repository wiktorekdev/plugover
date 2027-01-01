# The Plugover app

Open **Plugover** from the app menu, or run `plugover open`. What you see depends on the computer's
role: a receiver shows the devices it can use, a sender shows what it shares, and a computer with
both roles shows both.

Closing the window leaves Plugover running, so devices stay connected.

## Devices

![The devices of a sender](img/devices-light.png#gh-light-mode-only)
![The devices of a sender](img/devices-dark.png#gh-dark-mode-only)

The receiver lists every paired sender with its devices.

- **Connect** starts using a device and **Return** gives it back.
- **Auto** connects it [by itself](auto-connect.md).
- **Test** shows what a controller, wheel or pedals [send](controllers.md#testing-the-controls).
- Choosing a row opens the details, where you can rename the device and change when it connects.

### Senders

The number beside a sender's name is the time a message takes to get there and back. Choose it to
see a graph.

**Bluetooth** pairs and connects the sender's [wireless devices](bluetooth.md). The **...** menu
renames or forgets the sender, and **Manage sender** updates it and shows which devices it keeps to
itself, with the reason.

### The tray icon

While Plugover runs, it has an icon in the system tray. Choose it to open the window. Its menu can
return all devices, turn **Start at login** on or off and quit Plugover. GNOME shows tray icons only
with an extension such as AppIndicator.

## Automations

The **Automations** tab has the receiver connect devices, open programs and more when something
happens. It has [a page of its own](automations.md).

## Sharing

![What a sender shares](img/sharing-light.png#gh-light-mode-only)
![What a sender shares](img/sharing-dark.png#gh-dark-mode-only)

The sender lists what is plugged into it, with a **Shared** switch for each device, and the
receivers paired with it. **Add receiver** shows a [pairing code](pairing.md). [Sharing](sharing.md)
explains the choices.

On Linux, choose **Unlock** first and enter an administrator's password.

## Settings

- **Check for updates** looks for a newer version and then turns into **Update**. The same step can
  update the receiver's senders right after it.
- **Update all** appears when senders run an older version than this receiver. A sender that is off is
  left out, and one on Android is updated on the device itself.
- **Role** makes this computer a receiver, a sender or both.
- **Start at login** has Plugover connect devices and run automations from the moment you sign in.
  With it off, Plugover starts when you open it.
- **Reconnect after a dropout** connects a device you connected yourself again when the network or
  its cable dropped out. It does not when you return the device, when someone takes it back or over,
  or when a stream ends. With it off, only devices with **Auto** come back.
- **Stream detection** lists the streaming apps on this computer and whether Plugover [follows
  them](auto-connect.md#streams).
- **Notifications** tell you about a low battery or a device that was lost.
- **Settings file** saves device names, **Auto**, automations, notifications and appearance to a
  file, and loads them again, also on another computer. Pairings are not in it.
- **Diagnostics** checks the setup and says what is wrong; **Fix** repairs what Plugover can. The
  report can contain addresses and device names, so read it before you share it.
