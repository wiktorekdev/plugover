# Choosing what the relay shares

By default a relay lends every device except those that must never leave it: USB hubs, storage
and network adapters.

To lend only some devices, run on the relay:

```sh
sudo plugover status             # what is plugged in, and what is shared
sudo plugover share g29 on       # once one device is on the list, only listed ones are shared
sudo plugover share g29 off
sudo plugover share --all        # share everything again
```

A device is named like everywhere else: by its vendor:product id, its port or its name. One that
is not plugged in right now can still be put on the list by its id.

The list applies to every paired host, and only the relay can change it. A device already in
use stays connected until it is returned. To take away a host's access, unpair it on the relay.
