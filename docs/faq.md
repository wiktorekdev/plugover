# FAQ

**How much delay does it add?** One trip over your network for each USB transfer, so it depends
on your network. A cable keeps it low and steady; Wi-Fi varies more. `plugover doctor` shows the
latency to each relay and how much it varies.

**Does it work over the internet or a VPN?** It is made for a local network and not tested
further. Pairing by address works wherever the host can reach the relay's port 7275, and the
relay's firewall has to let that network in (`plugover setup --relay --lan`).

**Can two hosts use the same device?** Not at once. A device is on one host at a time; another
host can [take it over](connecting.md#taking-a-device-over).

**Does the maker's software work?** It should, on the host: it sees the real device, not a copy.
It has not been tried with every maker's app yet. Update firmware on the computer the device is
plugged into, though ([why](wheels.md#firmware)).

**Do I need punktfunk?** No. See [which streaming apps Plugover follows](auto-connect.md#which-streams-plugover-sees);
with any other, devices can stay connected all the time.

**Is it free?** Yes, MIT licensed.

**Can it replace VirtualHere?** For game streaming, yes: both forward USB devices over the network.
Plugover is free and open source, pairs and encrypts the connection, and connects devices when a
stream starts. VirtualHere runs on more systems; Plugover runs on Linux and Windows.

**Does it work with Moonlight?** Yes. Moonlight is the client, so the relay usually runs on the
computer you play on and the host on the PC running Sunshine, Apollo or punktfunk. That computer
has to run Linux or Windows: a Shield, phone or TV box can't be the relay yet.

**How is it different from usbip or usbipd-win?** It uses them. Plain USB/IP has no pairing, no
encryption and no idea when you stream; Plugover adds those ([how it works](how-it-works.md)).
