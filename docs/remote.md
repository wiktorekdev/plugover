# Playing away from home

Plugover is made for a local network, but it works wherever the host can reach the relay on TCP
port 7275. The host is the one that connects, so it is the relay's side that has to be reachable.

Every USB transfer makes one trip to the other computer and back, so the delay you feel is the
delay of the link. A controller copes with more of it than a wheel's force feedback does.
`plugover doctor` on the host shows the latency and how much it varies.

## Over Tailscale

This is the way to go. Tailscale puts your computers on one private network through any router,
so nothing is opened to the internet, and it works when the relay is the one away from home (a
laptop in a hotel, say) where you cannot forward a port. Other VPNs work the same way.

1. Install Tailscale on the relay and on the host, signed in to the same account.
2. Run `plugover setup --relay` on the relay again. It sees Tailscale and asks whether to let hosts
   in over it. Without questions:
   `plugover setup --relay --remote 100.64.0.0/10,fd7a:115c:a1e0::/48 --yes`.
3. Get a code on the relay (`sudo plugover code`; on Windows, `plugover code` in an administrator
   terminal) and pair by the relay's Tailscale name:
   `plugover pair rig.tail1234.ts.net`. The host does not find relays over a VPN by itself.

The host keeps the name, so it finds the relay after its address changes. If the name stops
answering while the relay is on the same LAN, the host finds it there, and tries the name again
once the LAN address stops working.

For another VPN, pass its network to `--remote` instead.

## With an open port

If the relay sits on a network whose router you control:

1. Forward TCP 7275 on that router to the relay. Nothing else: not mDNS, and on Windows never
   usbipd's port 3240.
2. On the relay: `plugover setup --relay --remote 0.0.0.0/0,::/0`.
3. Give the relay's network a fixed address or a dynamic DNS name.
4. A pairing code works from the internet only if you ask for that:
   `sudo plugover code --anywhere`. Then on the host: `plugover pair home.example.org`.

Some internet providers put you behind carrier-grade NAT (CGNAT): there is no port to forward on
IPv4. IPv6 usually still works there. Let TCP 7275 through to the relay's IPv6 address in the
router and use a name that has an AAAA record. To give an IPv6 address by hand, put it in
brackets when it has a port: `plugover pair [2001:db8::20]:7275`.

What an open port gives away: anyone can see that something answers on 7275, and that it is
Plugover. Without the key from pairing they get no device list and no devices; see
[Security](security.md). An address whose connections keep failing is turned away for ten
minutes. On Linux, `plugover doctor` on the relay warns while its port is open to every address.
