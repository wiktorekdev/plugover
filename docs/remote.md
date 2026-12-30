# Over the internet

Plugover is made for a local network, but it works wherever the receiver can reach the sender on TCP
port 7275. The receiver is the one that connects, so it is the sender's side that has to be reachable.

Every USB transfer makes one trip to the other computer and back, so the delay you feel is the
delay of the link. A controller copes with more of it than a wheel's force feedback does.
`plugover doctor` on the receiver shows the latency and how much it varies.

## Over Tailscale

This is the way to go. Tailscale puts your computers on one private network through any router,
so nothing is opened to the internet, and it works when the sender is the one away from home (a
laptop in a hotel, say) where you cannot forward a port. Other VPNs work the same way.

1. Install Tailscale on the sender and on the receiver, signed in to the same account.
2. Set the sender up. When Tailscale already runs there, setup lets receivers in over it. If Plugover was there
   first, run `plugover setup --sender` again.
3. On the sender, choose **Add receiver** in Plugover to get a code. On the receiver, choose **Add sender** and
   type the sender's Tailscale name, such as `rig.tail1234.ts.net`, and the code. The receiver does not
   find senders over a VPN by itself. In a terminal, that is `sudo plugover code` and
   `plugover pair rig.tail1234.ts.net`.

The receiver keeps the name, so it finds the sender after its address changes. If the name stops
answering while the sender is on the same LAN, the receiver finds it there, and tries the name again
once the LAN address stops working.

For another VPN, pass its network to `--remote` instead.

## With an open port

If the sender sits on a network whose router you control:

1. Forward TCP 7275 on that router to the sender. Nothing else: not mDNS, and on Windows never
   usbipd's port 3240.
2. On the sender: `plugover setup --sender --remote 0.0.0.0/0,::/0`.
3. Give the sender's network a fixed address or a dynamic DNS name.
4. A pairing code works from the internet only if you ask for that: turn on **From the internet too** under
   the code, or run `sudo plugover code --anywhere`. Then on the receiver, add the sender by its name or
   address, such as `home.example.org`.

Some internet providers put you behind carrier-grade NAT (CGNAT): there is no port to forward on
IPv4. IPv6 usually still works there. Let TCP 7275 through to the sender's IPv6 address in the
router and use a name that has an AAAA record. To give an IPv6 address by hand, put it in
brackets when it has a port: `plugover pair [2001:db8::20]:7275`.

What an open port gives away: anyone can see that something answers on 7275, and that it is
Plugover. Without the key from pairing they get no device list and no devices; see
[Security](security.md). An address whose connections keep failing is turned away for ten
minutes. On Linux, `plugover doctor` on the sender warns while its port is open to every address.
