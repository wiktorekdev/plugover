# Names and identical devices

Plugover knows the names of many devices and otherwise uses the one the device reports. You can
change it under **Display name** in the device's details, for this device or for every one of its
model.

In a terminal, `label` does the same:

```sh
plugover label g29 --name "Racing wheel"
plugover label 0eb7:0020 --kind wheel
plugover label 0eb7:0020 --reset
```

The kind sets the icon and what Plugover checks; for a wheel, that is whether force feedback works.
`--reset` goes back to what Plugover detects.

## Two of the same

Two identical devices show up separately. To tell them apart, open the details of each and give it a
name of its own, such as "Player 1" and "Player 2". With **Auto** on, **Auto covers** there makes
the rule apply to only that device.

In a terminal, both take `--only-this`:

```sh
plugover label 1-4 --only-this --name "Player 1"
plugover auto 1-4 on --only-this
```

A device with a serial number of its own keeps its name and rule on any port. One without is
recognised by its port, so plug it into the same one each time.
