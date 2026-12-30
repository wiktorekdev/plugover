# Security

## Reporting a vulnerability

Report it privately with **Report a vulnerability** on the
[Security tab](https://github.com/wiktorekdev/plugover/security), not in a public issue. Say which
version you tested and how to reproduce it.

Only the latest release gets fixes.

## What Plugover protects, and what it does not

- **Pairing** uses a one-time six-digit code in a SPAKE2 key exchange, so the code never crosses
  the network and cannot be guessed offline. A code works once, for 15 minutes, and the sender
  closes pairing after five wrong guesses. It works only for receivers on a local network or a VPN
  (private, link-local and Tailscale addresses), unless it was made with `plugover code --anywhere`.
- **Every connection** to the sender must prove it holds the key from pairing. Unpaired machines get
  no device list and cannot connect devices. An internet address whose connections fail ten times
  is turned away for ten minutes, so it cannot keep the sender busy; local networks never are.
- **Pair only receivers you trust.** Every paired receiver, including one paired before an
  upgrade, can use any device the sender shares, unless `plugover share --with` allows it only
  some. A sender can also limit a receiver to free devices with `plugover share --with NAME --takeover off`.
  The sender enforces this for takeover requests and reports the restriction in its device list.
  Only the sender itself can change these settings. Over the encrypted connection a receiver can manage the sender's Bluetooth input devices, including
  pairing, disconnecting, forgetting or enabling automatic reconnection. It can read service
  details, request the latest signed Plugover release or restore the previously
  installed signed release. No further approval on the sender is required,
  except that Windows asks there before it pairs a Bluetooth device. When the sender refuses a
  device, for example a drive in use, it tells a paired receiver why; anyone else learns nothing.
  The sender chooses the download location and verifies the signature and checksum.
  The receiver cannot supply a binary, a URL or an arbitrary older version.
  Hubs stay local. Storage and network adapters do too until someone turns one on at the sender;
  the drive the sender runs from, a mounted one and the adapter carrying the
  connection are refused even then. Unpair a receiver on the sender to
  revoke its access.
- **The window on the sender** needs an administrator. On Linux the service listens
  on a socket only root can open, and a window run by anyone else has the desktop ask for the
  password (`pkexec plugover relay-bridge`) once each time it opens. On Windows the window
  runs with administrator rights, and the service takes requests on loopback only with a token
  that administrators can read.
- **On Windows**, setup blocks usbipd-win's own port (TCP 3240), which has no authentication, so
  Plugover's pairing is the only way in.
- **The device list and USB traffic are encrypted** with AES-128-GCM in TLS 1.3 records. There is
  no TLS handshake: both sides derive the keys from the pairing key, a fresh nonce from each side and
  the kind of connection, so every connection gets its own keys and none can be replayed or passed
  off as another. This is the only handshake: receivers and senders older than 0.10 used a weaker one and
  need an update before they work with this one. A record that was tampered with ends the
  connection. On Linux the kernel encrypts USB traffic (kTLS) when its `tls` module is there, and
  Plugover does otherwise.
- **Nothing connects unencrypted.**
- **Releases** are signed: `plugover update` installs only a release whose `SHA256SUMS` carries a
  valid signature from the key in `packaging/release-key.pem`.
- **Not hidden:** that two machines run Plugover, which sender port a receiver asks for, and how much
  traffic flows when. Someone on the network can also cut a connection; they cannot read or change
  it.


The standalone receiver page can request a short feedback test on an attached game
device. The receiver limits this to 180 ms at up to 15% strength. The plugin cannot
send feedback or request software installation. Report-rate measurements return
aggregate timing statistics only.
