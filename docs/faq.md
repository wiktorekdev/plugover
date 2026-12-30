# FAQ

## Do the device's own software and drivers work?

They run on the receiver, which sees the real device, so in general yes. Not every maker's software
has been tried. Firmware updates are the exception: do them [on the computer the device is plugged
into](wheels.md#firmware-updates).

## How much delay does it add?

As much as your network, because each USB transfer has to cross it. A cable keeps the delay low and
steady; Wi-Fi takes longer and varies more. The number beside the sender in the Plugover app shows
the time there and back.

## Can two computers use the same device at once?

No. A device is on one receiver at a time, and another one can [take it
over](connecting.md#taking-over-a-device).

## Can a computer be both a sender and a receiver?

Yes. Choose **Both** under **Role** in **Settings**. It cannot lend on a device that it uses from
another sender.

## Does it work outside my home network?

Yes, over Tailscale, another VPN or an open port. See [Over the internet](remote.md).

## Can it replace VirtualHere?

On Linux and Windows it does the same job. Plugover is free and open source, encrypts every
connection and lets you choose what each computer may use. VirtualHere runs on more systems and has
been used with more kinds of devices. [What has been tested](compatibility.md) lists what Plugover
has been tried with.

If you come from VirtualHere, its server is the sender here and its client the receiver.

## How is it different from usbip or usbipd-win?

Plugover uses USB/IP to forward devices, on Windows through usbipd-win and usbip-win2. It adds what
they leave out: pairing, encryption, automatic connections and an app. See [How it
works](how-it-works.md).

## Do I need to stream games?

No. Streaming is one of the things that can connect a device by itself, and you never see it if you
do not stream.

## Does it work with Moonlight?

Yes. The receiver is then the computer that runs Sunshine, Apollo or punktfunk, and the sender is
usually the one you play on. That one has to run Linux or Windows; a phone, TV box or Shield cannot
be a sender.

## How do I move to a new computer?

Save the **Settings file** in **Settings** and load it on the new computer. Pair it again with a new
code, because pairings are not in the file.
