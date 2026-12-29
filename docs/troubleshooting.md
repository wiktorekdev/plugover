# Troubleshooting

Run this on both computers first:

```sh
plugover doctor
```

It checks the setup, the connection and every device, and says what to fix. For a bug report,
attach `plugover doctor --report` from both computers.

Logs:

```sh
plugover logs            # the receiver daemon, or the sender if only that runs here
plugover logs --sender -f # follow the sender's log
```

## Common problems

**The receiver does not find the sender.** Discovery works only on the same local network. Pair by
address: `plugover pair 192.168.1.20`. If that fails too, the sender's firewall may not let your
network in; run `plugover setup --sender --lan <your network>` on the sender. Over a VPN or the
internet, see [Playing away from home](remote.md).

**"The sender pairs only with receivers on its own network or a VPN".** The receiver reached the sender from
an internet address. Get the code with `sudo plugover code --anywhere`, or pair over a VPN.

**"Every vhci port is in use".** Other programs, such as a streaming app's virtual controllers, can
hold all the virtual USB ports. `plugover doctor` lists what holds them.

**A device keeps dropping out.** Almost always the network. Use a cable for both computers;
`plugover doctor` shows the latency and how much it varies.

**"Hung up on the handshake".** The sender runs a Plugover older than 0.10, which this receiver can no
longer talk to. Run `plugover update` on it.

**The wheel works but has no force feedback.** The receiver is missing its driver; see
[Wheels](wheels.md).

**A Bluetooth controller does not show up on the receiver.** The sender needs Linux. A
Linux receiver needs `/dev/uhid`, and a Windows receiver version 0.14; see [Bluetooth](bluetooth.md).
