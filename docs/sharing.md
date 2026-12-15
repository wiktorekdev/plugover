# Choosing what the relay shares

By default a relay lends every device except those that must never leave it: USB hubs, storage
and network adapters.

On the host, expand **On relay only** and choose **Share** beside a device.
To stop sharing a model, open the device details and choose **Unshare**.
A device already in use stays connected until returned. Changes save immediately
and apply to every device of the same model on all paired hosts.

The first time you turn off a model while sharing everything, the other eligible
models currently connected to the relay become the list to share. New models
stay local. To restore the default, open **Manage relay** and choose **Share all
eligible devices**. Any paired host can change these choices.
To revoke a host's access, unpair it on the relay.

You can also change the list on the relay:

```sh
sudo plugover status             # what is plugged in, and what is shared
sudo plugover share g29 on       # once one device is on the list, only listed ones are shared
sudo plugover share g29 off
sudo plugover share --all        # share everything again
```

A device is named like everywhere else: by its vendor:product id, its port or its name. One that
is not plugged in right now can still be put on the list by its id.
