# Pairing

A receiver has to be paired with a sender once before it can use its devices.

1. On the sender, open Plugover and choose **Add receiver**. It shows a six-digit code.
2. On the receiver, open Plugover, choose **Add sender**, select the sender and type the code.

In a terminal, run `sudo plugover code` on the sender (on Windows, `plugover code` in an
administrator terminal) and `plugover pair` on the receiver.

A code pairs one receiver and works for 15 minutes. After five wrong guesses the sender stops
accepting it, and you need a new one.

## If the sender is not on the list

The receiver finds senders on its own local network. For one on another subnet or behind a VPN, type
its address or name under **Connect by address**, or give it to the command:

```sh
plugover pair 192.168.1.20
plugover pair rig.tail1234.ts.net
plugover pair 192.168.1.20 447371    # with the code, which it asks for otherwise
```

A name is better than an address if the sender has one, because the receiver then still finds it
after its address changes.

A code normally works only for receivers on the sender's local network or a VPN. For a receiver that
connects from the internet, see [Over the internet](remote.md#with-an-open-port).

## Removing a pairing

On the receiver, open the **...** menu beside the sender and choose **Forget**. On the sender, open
the receiver under **Paired receivers** and choose **Unpair**; the receiver loses the sender's devices at once.

In a terminal, `plugover unpair <name>` does this on either side, with `sudo` on a Linux sender.
`plugover status` shows the names.
