# Names and identical devices

Plugover names devices from its own catalog, the USB ID database and what the device says about
itself. When it gets one wrong, fix the model:

```sh
plugover label 0eb7:0020 --name "CSL DD" --kind wheel
plugover label 0eb7:0020 --reset
```

The kind sets the icon and decides a few things, such as the force feedback check for wheels.

## Two of the same

Two identical pads are two separate devices. On the page, give each its own name (Player 1,
Player 2) and its own auto-connect rule. If they have their own serial numbers, **Only this one**
follows each pad to any port; if not, the rule follows the port.
