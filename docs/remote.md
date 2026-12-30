# Over the internet

Plugover works wherever the receiver can reach the sender on TCP port 7275. The receiver is the one
that connects, so only the sender has to be reachable.

Every USB transfer waits for the network, so the delay you feel is the delay of the connection. A
controller copes with more of it than the force feedback of a wheel. The number beside the sender in
the Plugover app shows it.

## Over Tailscale

[Tailscale](https://tailscale.com) puts your computers on one private network, wherever they are.
Nothing is opened to the internet and no router has to be set up, so this is the best way for most
people.

1. Install Tailscale on the sender and the receiver and sign in to the same account.
2. Set up Plugover on the sender. It lets receivers in over Tailscale if Tailscale is running at
   that moment.
3. On the sender, choose **Add receiver** to get a code. If you installed Tailscale after Plugover,
   choose **Allow** beside **Over Tailscale** there first.
4. On the receiver, choose **Add sender**, type the sender's Tailscale name under **Connect by
   address**, such as `rig.tail1234.ts.net`, and then the code.

When both computers are at home, the receiver may use the local network instead, and it returns to
the Tailscale name when you are away.

Other VPNs work the same way, except that you give setup the VPN's network:

```sh
plugover setup --sender --remote 10.8.0.0/24
```

Setup and updates keep these networks. `--remote none` closes the sender to them again.

## With an open port

Without a VPN, the sender's router has to forward the port.

1. Forward TCP port 7275 on the router to the sender. Do not forward anything else.
2. Open the sender's firewall to every address:

   ```sh
   plugover setup --sender --remote 0.0.0.0/0,::/0
   ```

3. Get a fixed address or a dynamic DNS name for the sender's network.
4. On the sender, choose **Add receiver** and turn on **From the internet too**, or run `sudo
   plugover code --anywhere`.
5. On the receiver, add the sender by that name or address and type the code.

If your provider uses carrier-grade NAT, there is no IPv4 port to forward. IPv6 usually still works:
let TCP port 7275 through to the sender's IPv6 address in the router and use a name with an AAAA
record. An IPv6 address with a port is written in brackets, such as `[2001:db8::20]:7275`.

Anyone on the internet can then see that Plugover runs there, but without pairing they get neither
the list of devices nor a device. An address whose connections keep failing is blocked for ten
minutes. [Security](security.md) has the details.
