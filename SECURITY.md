# Security

## Reporting a vulnerability

Report it privately with **Report a vulnerability** on the [Security
tab](https://github.com/wiktorekdev/plugover/security), not in a public issue. Say which version you
tested and how to reproduce it. Only the latest release gets fixes.

## Pairing

A receiver pairs with a one-time six-digit code. The code is used in a SPAKE2 key exchange, so it
never crosses the network and cannot be guessed from recorded traffic. It works once, for 15
minutes, and the sender closes pairing after five wrong guesses.

A code works only for receivers on a local network or a VPN, which means private, link-local and
Tailscale addresses. A receiver on the internet can use one only if it was made for that, with
**From the internet too** or `plugover code --anywhere`.

## Connections

Every connection to the sender has to prove that it holds the key from pairing. Without it, a
computer gets no list of devices and cannot connect any. An internet address whose connections fail
ten times is turned away for ten minutes; addresses on local networks never are.

The device list and all USB traffic are encrypted with AES-128-GCM in TLS 1.3 records. There is no
TLS handshake. Instead, each side makes a new X25519 key for every connection and sends its public
half. Both derive the encryption keys from what the two halves give, the pairing key and the kind of
connection. Every connection therefore has its own keys, and none can be replayed or passed off as
another. A record that was changed on the way ends the connection. On Linux, the kernel does the
encryption of USB traffic when its `tls` module is loaded, and Plugover does it otherwise.

The X25519 keys are never saved. Someone who records your connections and steals a pairing key
later still cannot read the recordings (forward secrecy). With a stolen pairing key they can connect
as that receiver, until you unpair it.

There is no unencrypted mode. Plugover 0.20 and older had no key exchange, so newer versions do not use
their devices. The only thing a receiver still asks of such a sender is to update itself. That goes
over the older connection, which is encrypted too but without forward secrecy.

## What a paired receiver can do

Pair only computers you trust. A paired receiver can:

- use every device the sender shares, and take over one that another receiver is using
- pair, connect, disconnect and forget the sender's Bluetooth input devices, and set whether the
  sender reconnects them
- read the sender's computer name, system, uptime, Plugover version, number of paired receivers and
  the hardware addresses of its wired network cards
- have the sender install the latest Plugover release, except on Android, where only someone at the
  device can

The sender does not ask before any of these, except that Windows asks there before it pairs a
Bluetooth device. For an update, the sender itself chooses where to download from and checks the
signature and checksum. The receiver cannot supply a file or an address, or choose an older version.

On the sender, you can limit a receiver to some devices, forbid it to take over devices in use,
forbid it to manage the sender, which covers Bluetooth and updates, or unpair it, which ends its
access at once. A receiver cannot change these settings.

Some devices are never lent: USB hubs, the drive the sender runs from, a drive in use there and the
network adapter that carries the connection. Other drives and network adapters are lent only after
someone turns them on at the sender. A paired receiver is told why a device was refused; anyone else
is told nothing.

## On the sender

Changing what the sender shares takes administrator rights. On Linux, the service listens on a
socket that only root can open, and the app has the desktop ask for the password once each time it
opens (`pkexec plugover relay-bridge`). On Windows, the app runs with administrator rights, and the
service accepts requests only from the computer itself, with a token that only administrators can
read.

On Windows, setup blocks usbipd-win's own port, TCP 3240. That port has no authentication, and
blocking it leaves Plugover's pairing as the only way in.

## On the receiver

The controls test can send a short force feedback pulse to a connected controller or wheel. The
receiver limits it to 180 ms at 15% strength. The punktfunk plugin can only report when streams
start and end.

## Releases

`plugover update` installs a release only if its `SHA256SUMS` has a valid signature from the key in
`packaging/release-key.pem` and the file matches its checksum.

## What others on the network can see

Someone who can watch the network sees that two computers run Plugover, which port of the sender a
receiver asks for, and how much traffic flows when. They can also cut a connection. They cannot read
or change what it carries.
