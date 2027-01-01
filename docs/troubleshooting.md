# Troubleshooting

Start with the diagnostics on both computers. In the Plugover app they are under **Settings**; in a
terminal, run:

```sh
plugover doctor
```

They check the setup, the connection and every device, and say what to do about each problem. In the
app, **Fix** repairs what Plugover can repair itself.

## The receiver does not find the sender

The list shows only senders on the same local network. Add the sender [by its
address](pairing.md#if-the-sender-is-not-on-the-list) instead.

If that does not work either, the sender's firewall may not know the receiver's network. Run
`plugover setup --sender --lan <network>` on the sender, for example with `192.168.1.0/24`.

## "The sender pairs only with receivers on its own network or a VPN"

The receiver connects from an internet address, which a normal code does not allow. See [Over the
internet](remote.md).

## "Runs an older Plugover"

Versions up to 0.20 and newer ones cannot use each other's devices. Click **Update** beside the
message in the Plugover app, or run `plugover update` on the sender. They stay paired.

A sender on a current version also shows up like this for ten minutes when your internet address had
several failed connections to it.

## The sender is offline

The Plugover app says why under the sender's name. If it does not answer although it is on, its
firewall may block TCP port 7275.

## A device keeps dropping out

The cause is nearly always the network. Connect both computers by cable, and look at the graph
beside the sender's name to see how much the delay varies.

## A device does not connect

If the message is "every vhci port is in use", other programs hold all virtual USB ports, for
example the virtual controllers of a streaming app. `plugover doctor` lists what holds them.

If the sender uses the device itself, close the program that has it open. A drive has to be
unmounted there first.

## A wheel has no force feedback

The receiver has no driver for it. See [Wheels, pedals and shifters](wheels.md).

## A Bluetooth device does not show up

A Linux receiver needs access to `/dev/uhid`, and a Windows sender cannot share Bluetooth keyboards
and mice. See [Bluetooth](bluetooth.md).

## Logs

```sh
plugover logs                # the receiver, or the sender if only that runs here
plugover logs --sender       # the sender
plugover logs --follow       # keep showing new lines
```

## Reporting a problem

[Open an issue](https://github.com/wiktorekdev/plugover/issues/new/choose) and attach the output of
`plugover doctor --report` from both computers. It contains the checks and recent logs, with
computer names, device names and network addresses, so read it before you post it.
