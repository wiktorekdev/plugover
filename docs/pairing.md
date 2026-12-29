# Pairing

A host can use a relay's devices only after pairing with it once.

1. On the relay, get a code. Setup shows one at the end; later, run `sudo plugover code`
   (on Windows, in an administrator terminal). From version 0.14, **Pair a computer** in the
   Plugover window on the relay shows one too.
2. On the host, enter it: open **Plugover** from the app menu and choose the relay, or run
   `plugover pair`.

The host finds relays on the local network by itself. If it does not (a different subnet, a VPN),
give the address or a name: `plugover pair 192.168.1.20`, `plugover pair rig.tail1234.ts.net`. A
name is kept, so the host still finds the relay after its address changes.

A code works only for hosts on the relay's own network or a VPN, unless you get it with
`sudo plugover code --anywhere`; see [Playing away from home](remote.md).

A code works once, for 15 minutes. After five wrong guesses the relay stops accepting it; get a new
one. The code never crosses the network, so someone listening cannot use it.

## Several relays

Pair each one the same way. Their devices show up side by side. Commands that take a device accept
`--relay <name>` when two relays have the same model plugged in.

## Removing a pairing

`plugover unpair <name>` works on both sides: on the host it removes a relay, on the relay
(`sudo plugover unpair <host>`) a host, which loses the relay's devices at once. `plugover status`
shows the names on either side.
