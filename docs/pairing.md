# Pairing

A receiver can use a sender's devices only after pairing with it once.

1. On the sender, get a code. Setup shows one at the end; later, run `sudo plugover code`
   (on Windows, in an administrator terminal), or choose **Add receiver** in the Plugover window there.
2. On the receiver, enter it: open **Plugover** from the app menu and choose the sender, or run
   `plugover pair`.

The receiver finds senders on the local network by itself. If it does not (a different subnet, a VPN),
give the address or a name: `plugover pair 192.168.1.20`, `plugover pair rig.tail1234.ts.net`. A
name is kept, so the receiver still finds the sender after its address changes.

A code works only for receivers on the sender's own network or a VPN, unless you turn on **From the
internet too** under it, or get it with `sudo plugover code --anywhere`; see [Over the internet](remote.md).

A code works once, for 15 minutes. After five wrong guesses the sender stops accepting it; get a new
one. The code never crosses the network, so someone listening cannot use it.

## Several senders

Pair each one the same way. Their devices show up side by side. Commands that take a device accept
`--sender <name>` when two senders have the same model plugged in.

## Removing a pairing

`plugover unpair <name>` works on both sides: on the receiver it removes a sender, on the sender
(`sudo plugover unpair <receiver>`) a receiver, which loses the sender's devices at once. `plugover status`
shows the names on either side.
