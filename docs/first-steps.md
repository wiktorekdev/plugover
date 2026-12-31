# First steps

You need two computers on the same network: the **sender**, where the devices are plugged in, and
the **receiver**, which will use them.

## 1. Install Plugover on both

On Linux, run this in a terminal:

```sh
curl -fsSL https://github.com/wiktorekdev/plugover/releases/latest/download/installer.sh | sh
```

On Windows, download the `.exe` from the [latest
release](https://github.com/wiktorekdev/plugover/releases/latest) and open it. If SmartScreen stops
it, choose **More info**, then **Run anyway**.

Setup asks what the computer is. Choose **Sender** on one and **Receiver** on the other.

The sender can also be a phone, tablet or TV box with [Android](android.md).

## 2. Get a code on the sender

Setup shows a pairing code when it is done. For a new one, open Plugover on the sender and choose
**Add receiver**.

![A pairing code on the sender](img/code-light.png#gh-light-mode-only)
![A pairing code on the sender](img/code-dark.png#gh-dark-mode-only)

## 3. Pair on the receiver

Open Plugover on the receiver and choose **Add sender**. Select the sender from the list and type
the code.

![Choosing a sender](img/pair-light.png#gh-light-mode-only)
![Choosing a sender](img/pair-dark.png#gh-dark-mode-only)

## 4. Connect a device

The sender's devices are now listed on the receiver. Choose **Connect** beside one to use it, and
**Return** to give it back. Turn on **Auto** to have it connect by itself from now on.

![The devices of a sender](img/devices-light.png#gh-light-mode-only)
![The devices of a sender](img/devices-dark.png#gh-dark-mode-only)

If something does not work, open **Settings** and run **Diagnostics**, or see
[Troubleshooting](troubleshooting.md).
