# The Plugover app

Start **Plugover** from the app menu, or run `plugover open`. Closing the window leaves Plugover
running, so devices stay connected.

## On the receiver

![The devices of a sender](img/devices.png)

**Connect** uses a device now and **Return** gives it back. **Auto** connects it by itself; see
[Auto-connect](auto-connect.md). Choose a row to rename the device or to change when it connects.

- **Add sender** pairs another computer.
- The number beside the sender's name is how long a trip there and back takes. Choose it for a graph
  of the average and the slowest trips.
- **Bluetooth** manages the [wireless devices](bluetooth.md) of a sender.
- **Test** shows what a [controller, wheel or pedals](controllers.md#testing-the-controls) send.
- The **...** menu renames or forgets the sender. **Manage sender** updates it, and says which devices
  it keeps to itself and why.
- **Automations** has the receiver [do things by itself](automations.md).

### The tray icon

Click it to open the window. Its menu returns all devices, or quits Plugover until you start it or
sign in again. GNOME shows tray icons only with an extension such as AppIndicator.

## On the sender

![What a sender shares](img/sharing.png)

On Linux, choose **Unlock** and enter an administrator's password.

**Shared** says whether paired computers may use a device. Choose a row to decide it for each of them;
see [Choosing what the sender shares](sharing.md). **Add receiver** shows a
[pairing code](pairing.md).

A sender without a desktop does the same from the [command line](cli.md).

## Settings

- **Role** makes this computer a receiver, a sender or both.
- **Diagnostics** checks the setup and says what is wrong. **Fix** puts right what Plugover can. The
  report can have addresses and device names in it, so read it before you share it.
- **Stream detection** is only for [streaming games](auto-connect.md#which-streams-plugover-sees) from
  this computer.
- **Check for updates** turns into **Update** when there is a newer version. To update a sender, open
  **Manage sender**. A version from a `.deb` package is
  updated by installing the newer `.deb`.
- **Start at login** has Plugover connect devices and run automations from the moment you sign in. Without
  it, Plugover starts when you open it.
- **Settings file** saves names, **Auto**, automations, notifications and appearance to a file, and
  loads them on another computer. Pairings are not in it: pair there with a new code, and the rest is as it was.
