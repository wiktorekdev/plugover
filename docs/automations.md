# Automations

An automation has the receiver do something by itself: connect a wheel and open its software when a
game starts, or tell you that a mouse needs charging. You put them together in the **Automations**
tab of the Plugover app. They run in the background, also with the window closed.

![Cards in the Automations tab](img/automations-light.png#gh-light-mode-only)
![Cards in the Automations tab](img/automations-dark.png#gh-dark-mode-only)

## Making one

1. Drag something from **Starts when** to the empty space. It becomes a card. Choose the program or
   device it is about.
2. Drag steps onto the card. They run from top to bottom.
3. Press the play button to try it.

Clicking a start in the list makes a new card, and clicking a step adds it to the card you used
last. Drag a step to move it, also to another card, or back over the list to delete it. Right-click a card to duplicate, copy or delete
it, and press Ctrl+Z to undo a change. Everything is saved as you go.

An automation you just made or changed waits for the next time its start happens. If its program is
already open, restart it, or turn the card off and on.

## Starts

| Start | When |
|---|---|
| **Plugged in** | A device is plugged into its sender |
| **Unplugged** | A device has been gone from its sender for 3 seconds, while the sender itself is on |
| **App running** | A game or another program runs |
| **Streaming** | A streaming app streams from this computer; shown only if you have one |
| **Low battery** | A wireless device is below the level you choose |
| **Charging** | A wireless device is charging |
| **Time of day** | It is between two times, on the days you choose |

**App running** offers the games installed from Steam, Heroic and Lutris on Linux, and from Steam,
Epic Games, GOG, Ubisoft Connect, the Xbox app and Heroic on Windows, together with the programs in
the applications or Start menu. For anything else, choose its file. **Any game** means the games
from those stores.

With **Any device**, the card runs separately for each device. Its steps can use **The same
device**, which is the one that started it.

You can also start an automation yourself with `plugover run <number>`, for example from a keyboard
shortcut set up in your desktop. `plugover automations` lists the numbers.

## Steps

| Step | What it does |
|---|---|
| **Connect**, **Disconnect** | Connects a device or gives it back. **Disconnect** can also take **Every device** |
| **Reconnect** | Unplugs a device for a second, for one that hangs |
| **If**, **If / else** | Runs the steps inside only when something is true |
| **Wait** | Waits for a time you type, such as `45 s` or `2 min` |
| **Wait until** | Waits until something is true |
| **Open**, **Close** | Opens a program, or asks it to close so it can still save |
| **Run a script** | Runs a file, and if you want, another one when the start is over |
| **Notify** | Shows a notification |
| **Web request** | Opens a web address in the background, for example of a smart plug |

If a step fails, the automation goes on with the next one, and a red mark on the step says what went
wrong.

- **Connect** waits up to 10 seconds for the device before the next step.
- **Run a script** waits until the script ends, for up to a minute. One that takes longer goes on
  beside the next steps.
- **Wait until** gives up after 5 minutes unless you choose another limit, and the steps after it
  are then skipped.
- **If** and **Wait until** can check several things at once. Click the condition, choose **Ask one
  more thing**, and decide whether all of them must be true or one is enough.
- A script can be a condition too. It counts as true when it ends without an error (exit code 0)
  within 10 seconds.
- Programs and scripts run as the user who is signed in, not as an administrator. On Windows,
  scripts can be `.ps1`, `.bat`, `.cmd`, `.py` or `.exe` files.
- On Windows, **Close** works like the button in the corner of a window, so a program without a
  window stays open.
- On Linux, **Web request** needs `curl`.

### Names and numbers in texts

Notifications, script arguments and web addresses can contain words in braces that Plugover fills
in:

| Word | Available when the start is about | Example |
|---|---|---|
| `{device}`, `{sender}` | A device | `DualSense`, `Sim Rig` |
| `{battery}` | A device that reports its battery | `12` |
| `{id}` | A device | `054c:0ce6` |
| `{program}` | A program | `SimHub` |

`Charge {device}, {battery}% left` then names the device that needs it. In script arguments, a name
with spaces stays one argument.

## When the start is over

Some starts last, such as a program that runs or a device that is plugged in. Their cards end with a
row that says what happens afterwards. By default it is **leave it as it is**. You can have the
steps undone instead, right away or after a delay, in which case a short break changes nothing.
Steps are undone from the last to the first:

| Step | Undone |
|---|---|
| **Connect** | The device goes back to its sender, unless it was connected before |
| **Disconnect** | The devices it disconnected are connected again |
| **Open** | The program is asked to close, unless it was open before |
| **Close** | The program is opened again, if it was open |

Other steps cannot be undone, and a card with none of these four has no such row.

## Trying one

The play button runs the steps now and highlights the current one. To keep it short, **Wait** takes
2 seconds at most and **Wait until** 10. If the start is something that lasts, the card stays on
afterwards; press the button again to undo its steps.
