# Privacy policy

Plugover has no accounts, ads, analytics or telemetry. Its developer receives no data from it.
Your USB traffic goes straight from the sender to the receiver, encrypted, and never through a server
of ours.

*Last changed: 29 December 2026.*

## What leaves your computers

**GitHub, for updates.** The receiver asks GitHub for the number of the latest release a minute after
it starts and then every 12 hours. From version 0.14 you can turn this off with **Look for updates**
in Settings, or with `plugover update --notify off`. Plugover also contacts GitHub when you check
for updates or install one, on the receiver or a sender. Setup on Windows downloads the USB/IP driver
from there too. The requests carry nothing about you, your devices or your settings, but GitHub sees
your IP address, as any website does. See
[GitHub's privacy statement](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

**Package registries, for the punktfunk plugin.** If setup finds punktfunk, it has punktfunk install
Plugover's plugin, and punktfunk may download the packages that plugin needs from a public registry.

**Addresses you choose.** An automation with a **Web request** step opens the address you typed there.

Nothing else is sent over the internet unless you use Plugover that way yourself, for example to
[play away from home](remote.md).

## Between your own computers

- **A sender announces itself** on the local network with its computer name, addresses, port and a
  random ID, so receivers can find it. Any computer on that network can see this.
- **A paired receiver** gets the sender's device list: names, USB IDs and ports, serial numbers, battery
  levels, Bluetooth addresses and which receiver uses what. It can also read the sender's computer name,
  system, uptime and Plugover version.
- **A connected device's traffic** goes to the receiver that uses it. For a keyboard this includes what
  you type.

Apart from the announcement, all of this is encrypted and goes only to receivers you paired. What an
outsider can still see is on the [Security](security.md) page.

## What is stored

These stay on your computers:

- pairings with their keys, connection rules and the names you gave devices
- your automations, with the names of the programs, scripts and web addresses in them
- window settings, and battery levels of wireless devices seen while the window was open
- logs, with computer and device names, network addresses and errors

The input
test shows what a controller does live and does not save it.

To notice streams, Plugover reads the logs of Sunshine and its forks, Parsec and Steam on the receiver.
It looks only for streams starting and ending, and sends none of it anywhere. For automations about
a game or program it looks through the list of running programs, and keeps nothing of it.

[Files and services](files.md) says where everything is. `plugover setup --uninstall --purge`
deletes pairings and settings. On Linux, logs stay in the system journal until it removes them.

## What you send yourself

A diagnostics report stays on your computer until you share it. It can contain computer names,
device names and network addresses, so read it first. Anything you post in a GitHub issue is public.

## This website

It is hosted on GitHub Pages and has no analytics of ours. GitHub sees the IP addresses of visitors.

## Questions and changes

Ask in [an issue](https://github.com/wiktorekdev/plugover/issues), or privately on the
[Security tab](https://github.com/wiktorekdev/plugover/security). Every earlier version of this
page is in [its history](https://github.com/wiktorekdev/plugover/commits/main/docs/privacy.md).
