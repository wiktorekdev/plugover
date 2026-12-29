# Troubleshooting

Run this on both computers first:

```sh
plugover doctor
```

It checks the setup, the connection and every device, and says what to fix. For a bug report,
attach `plugover doctor --report` from both computers.

Logs:

```sh
plugover logs            # the host daemon, or the relay if only that runs here
plugover logs --relay -f # follow the relay's log
```

## Common problems

**The host does not find the relay.** Discovery works only on the same local network. Pair by
address: `plugover pair 192.168.1.20`. If that fails too, the relay's firewall may not let your
network in; run `plugover setup --relay --lan <your network>` on the relay. Over a VPN or the
internet, see [Playing away from home](remote.md).

**"The relay pairs only with hosts on its own network or a VPN".** The host reached the relay from
an internet address. Get the code with `sudo plugover code --anywhere`, or pair over a VPN.

**"Every vhci port is in use".** Other programs, such as a streaming app's virtual controllers, can
hold all the virtual USB ports. `plugover doctor` lists what holds them.

**A device keeps dropping out.** Almost always the network. Use a cable for both computers;
`plugover doctor` shows the latency and how much it varies.

**"Hung up on the handshake".** The relay runs a Plugover older than 0.10, which this host can no
longer talk to. Run `plugover update` on it.

**The wheel works but has no force feedback.** The host is missing its driver; see
[Wheels](wheels.md).

**A Bluetooth controller does not show up on the host.** The relay needs Linux. A
Linux host needs `/dev/uhid`, and a Windows host version 0.14; see [Bluetooth](bluetooth.md).
