# Privacy policy

Plugover has no accounts, ads, analytics or telemetry, and its developer receives no data from it.
USB traffic goes directly from the sender to the receiver, encrypted.

*Last changed: 1 January 2027.*

## What leaves your computers

**Updates.** The receiver asks GitHub for the number of the latest release a minute after it starts
and then every 12 hours. `plugover update --notify off` turns this off. The Android app asks when you
open it, unless you turn off **Look for updates** in its settings. A receiver or sender also
contacts GitHub when you check for updates or install one, and setup on Windows downloads the USB
drivers from there. These requests contain nothing about you, your devices or your settings. GitHub
sees your IP address, as any website does; see [GitHub's privacy
statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

**The punktfunk plugin.** If setup finds punktfunk, it has punktfunk install Plugover's plugin.
punktfunk may download the packages the plugin needs from a public registry.

**Web requests in automations.** An automation with this step opens the address you gave it.

Plugover sends nothing else over the internet, unless you [connect your computers over
it](remote.md).

## What your computers tell each other

A sender announces its name, addresses, port and a random ID on the local network, so that receivers
can find it. Any computer on that network can see this.

A paired receiver gets the sender's list of devices: their names, USB IDs, ports, serial numbers,
battery levels and Bluetooth addresses, and which receiver uses each. It can also read the sender's
computer name, system, uptime, Plugover version, number of paired receivers and, to [wake
it](connecting.md#waking-a-sender), the hardware addresses of its wired network cards.

The traffic of a connected device goes to the receiver that uses it. For a keyboard, this includes
what you type.

Everything except the announcement is encrypted and goes only to receivers you paired.
[Security](security.md#what-others-on-the-network-can-see) says what others can still see.

## What is stored

These stay on your computers, in the places listed in [Files and services](files.md):

- pairings and their keys
- connection rules and the names you gave devices
- automations, with the programs, scripts and web addresses in them
- window settings, and the battery history of wireless devices
- logs, with computer and device names, network addresses and errors

`plugover setup --uninstall --purge` deletes the pairings and settings, and on Android uninstalling
the app does. On Linux, the logs stay in the system journal until it removes them.

## What Plugover reads

To notice streams, the receiver reads the logs of Sunshine and its forks, Parsec and Steam, and
looks only for streams that start or end. For automations about programs, it reads the lists of
installed games and running programs. The controls test shows what a controller sends. None of this
is stored or sent anywhere.

## What you share yourself

A diagnostics report stays on your computer until you share it. It can contain computer names,
device names and network addresses, so read it first. Anything you post in a GitHub issue is public.

## This website

The website is hosted on GitHub Pages and has no analytics of its own. GitHub sees the IP addresses
of visitors.

## Questions and changes

Ask in [an issue](https://github.com/wiktorekdev/plugover/issues), or privately on the [Security
tab](https://github.com/wiktorekdev/plugover/security). Earlier versions of this page are in [its
history](https://github.com/wiktorekdev/plugover/commits/main/docs/privacy.md).
