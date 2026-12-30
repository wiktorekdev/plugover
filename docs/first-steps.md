# First steps

You need two computers on the same network. The one with the devices plugged in is the **sender**,
the one that will use them is the **receiver**.

## 1. Install on both

On Linux:

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh
```

On Windows, download the `.exe` from the
[latest release](https://github.com/wiktorekdev/plugover/releases/latest) and open it. If SmartScreen
stops it, choose **More info**, then **Run anyway**.

Choose **Sender** on one computer and **Receiver** on the other. More about it is in
[Install](install.md).

## 2. Get a code on the sender

Setup shows it at the end. Later, open Plugover there and choose **Add receiver**.

![A pairing code on the sender](img/code.png)

## 3. Pair on the receiver

Open Plugover, choose the sender from the list and type the code.

![Choosing a sender](img/pair.png)

## 4. Connect a device

Choose **Connect** beside a device. This computer now sees it as if it were plugged in here. Turn on
**Auto** to have it connect by itself, and choose **Return** to give it back.

![The devices of a sender](img/devices.png)

If something does not work, open **Settings** and run **Diagnostics**, or see
[Troubleshooting](troubleshooting.md).
