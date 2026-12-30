# FAQ

**How much delay does it add?** One trip over your network for each USB transfer, so it depends
on your network. A cable keeps it low and steady; Wi-Fi varies more. `plugover doctor` shows the
latency to each sender and how much it varies.

**Does it work over the internet or a VPN?** Yes, wherever the receiver can reach the sender's port
7275: over Tailscale or another VPN, or through a forwarded port. [Over the
internet](remote.md) has the steps. Expect more delay than at home.

**Can two receivers use the same device?** Not at once. A device is on one receiver at a time; another
receiver can [take it over](connecting.md#taking-a-device-over).

**Can one computer be both a sender and a receiver?** Yes. Turn the other one on in **Settings**; it then
shares its own devices and uses those of others.

**How do I move to a new computer?** Save the settings with **Copy of the settings** in **Settings**, load them
on the new one and pair it with a new code.

**Does the maker's software work?** It should, on the receiver: it sees the real device, not a copy.
It has not been tried with every maker's app yet. Update firmware on the computer the device is
plugged into, though ([why](wheels.md#firmware)).

**Do I need to stream games?** No. Without a streaming app, connect devices yourself or keep them
connected all the time. If you do stream, see
[which apps Plugover follows](auto-connect.md#which-streams-plugover-sees).

**Is it free?** Yes, MIT licensed.

**Can it replace VirtualHere?** On Linux and Windows, yes: both forward USB devices over the network.
Plugover is free and open source, pairs and encrypts the connection, and lets you choose what each
computer may use. VirtualHere runs on more systems and has been tried with more kinds of devices;
[what has been tested](compatibility.md) with Plugover is mostly wheels and controllers.

**What are sender and receiver called elsewhere?** The sender is VirtualHere's server and the
receiver its client. In file and service names, `relay` is the sender and `host` the receiver.

**Does it work with Moonlight?** Yes. Moonlight is the client, so the sender usually runs on the
computer you play on and the receiver on the PC running Sunshine, Apollo or punktfunk. That computer
has to run Linux or Windows: a Shield, phone or TV box can't be the sender yet.

**How is it different from usbip or usbipd-win?** It uses them. Plain USB/IP has no pairing, no
encryption and no idea when you stream; Plugover adds those ([how it works](how-it-works.md)).
