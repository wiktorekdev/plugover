# Automations

A receiver can do things by itself: connect a wheel when a game starts,
turn the volume down in the evening, tell you that a mouse needs charging. You put them together in
the **Automations** tab of the Plugover window. They run in the background, also while the window is
closed.

![Cards on the Automations page](img/automations.png)

## Putting one together

1. Drag something from **Starts when** to the empty space. It becomes a card. Choose what it is about,
   such as the game or the device.
2. Drag steps under it. They are done from top to bottom.
3. Press the play button to try it.

Pressing something in the list, without dragging, adds it to the card you used last. Drag a step to
move it, also to another card, and drag it back over the list to delete it. The right mouse button
has **Duplicate**, **Copy as text** and **Delete**; a card can also be [written as a text](automation-files.md),
for example by an AI, and pasted with Ctrl+V. Ctrl+Z takes back the last change. Everything is saved by itself.

A new or changed card waits for the next time. If its game already runs, close and open the game, or
turn the card off and on.

## What can start one

| Start | When |
|---|---|
| **Plugged in** | A device is plugged into its sender |
| **Unplugged** | A device is gone from its sender for more than 3 seconds. Not when the sender itself is off |
| **Sender online**, **Sender offline** | This computer connects to a sender, or has been without it for more than 3 seconds |
| **Time of day** | Between two times, on the days you choose |
| **Shortcut** | You press the keys, in any app |
| **Playing**, **Program open** | A game or another program runs |
| **Streaming** | A streaming app streams from this computer. Only there if you use one |
| **Low battery**, **Charging** | A wireless device says so |
| **PC wakes up**, **Signing in** | After sleep, and once each time you sign in |

On Linux, games come from Steam, Heroic, Lutris and the applications menu; on Windows from Steam, Epic
Games, GOG, Ubisoft Connect, the Xbox app and Heroic. Other programs come from the applications menu or
the Start menu. For anything else, choose its file. **Any game** means those of the stores, as menus
also have launchers that run all the time.

With **Any device**, each device starts the card for itself. Its steps can then be about **The same
device**, the one that started it, and a notification says its name.

On Windows, a shortcut works at once, unless another app has the same keys; the card then says so. On
Linux, KDE, GNOME and Hyprland ask once whether Plugover may have the keys. Other desktops
do not let apps have any; set the shortcut up in the desktop's own settings with
`plugover run <number>`. `plugover automations` lists the numbers.

## Steps

- **Connect**, **Disconnect** and **Reconnect** a device. **Reconnect** unplugs it for a second, for one
  that hangs. **Every device** disconnects all of them. The next step waits until the device is there, up to 10 seconds.
- **If** and **If / else** ask something and do the steps inside only when it is so. A script can answer
  too: it is yes when the script succeeds, and no when it ends with an error (any exit code but 0).
  It has 10 seconds.
- **Wait** a while. Type any time, such as `45 s` or `2 min`.
- **Wait until** something is so, such as a program that is open. It waits 5 minutes at most, or
  for as long as you choose. If it does not happen by then, the steps after it are not done.
- **Open** and **Close** a program. Closing asks it to close, so it can still save. On Windows that is
  what the button in the corner of its window does, so a program without a window stays open.
- **Run a script**, and if you turn that on, another one when the game closes, the device is unplugged
  and so on, after the wait if the card has one. On Windows it can be a `.ps1`, `.bat`, `.cmd`, `.py`
  or `.exe` file.
- **Volume** of the default speakers, and **Sound output**, which chooses other ones. On Linux both work
  through PipeWire.
- **Notify** shows a notification.
- **Web request** opens an address, for example of a smart plug at home. On Linux it needs `curl`.
- **Lock or sleep** locks the screen, puts the computer to sleep or shuts it down.

**If** and **Wait until** can ask more than one thing: press what it asks, then **Ask one more
thing**, and choose whether all of them have to be so or one is enough.

Programs and scripts start with the rights of whoever is signed in, never as administrator. Set up on
Windows while no administrator was logged in, Plugover runs apart from the desktop and cannot open or
close anything there; run setup again as an administrator who is logged in.

A step that does not work is skipped, and a red sign on it says why.

### Names and numbers in texts

Arguments of a script, a notification and a web address can have words in braces, which Plugover fills
in: `{device}`, `{battery}`, `{sender}` and `{id}` (such as `054c:0ce6`) in a card that a device starts,
`{sender}` in one that a sender starts, and `{program}` in one that a game or program starts. So `Charge {device}, {battery}% left` says which
one. In arguments, a filled in name stays one argument even with spaces in it.

## Undoing the steps

A card whose start lasts a while, such as a game that runs, has a last row that says what happens when
it is over. At first that is **leave it as it is**. Choose to undo the steps instead, right away or after
a while, so a short break changes nothing. They are then undone from the last to the first:

| Step | Undone |
|---|---|
| **Connect** | The device goes back to its sender, unless it was connected before |
| **Disconnect** | The devices it disconnected are connected again |
| **Open** | The program is asked to close, unless it was open before |
| **Close** | The program is opened again, if it was open |
| **Volume**, **Sound output** | They are what they were |

The rest cannot be undone, and without a step that can, the row is not there. If Plugover itself stops
in the meantime, devices go back to the sender and the other steps stay as they are.

## Trying one

The play button does the steps now and lights up the one it is at. Waits are at most 2 seconds,
**Wait until** goes on after 10, and **Lock or sleep** is skipped. A card about something that lasts then stays on; press the
button again to undo its steps.
