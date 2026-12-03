# Pairing

A host can use a relay's devices only after pairing with it once.

1. On the relay, get a code. Setup shows one at the end; later, run `sudo plugover code`
   (on Windows, in an administrator terminal).
2. On the host, enter it: in the punktfunk console under **Plugover**, on the page `plugover ui`
   opens, or with `plugover pair`.

The host finds relays on the local network by itself. If it does not (a different subnet, a VPN),
give the address: `plugover pair 192.168.1.20`.

A code works once, for 15 minutes. After five wrong guesses the relay stops accepting it; get a new
one. The code never crosses the network, so someone listening cannot use it.

## Several relays

Pair each one the same way. Their devices show up side by side. Commands that take a device accept
`--relay <name>` when two relays have the same model plugged in.

## Removing a pairing

On the host, `plugover forget <relay>`. On the relay, `sudo plugover hosts` lists the paired hosts
and `sudo plugover unpair <host>` removes one; it loses the relay's devices at once.
