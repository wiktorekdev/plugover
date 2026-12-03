# Choosing what the relay shares

By default a relay lends every device except those that must never leave it: USB hubs, storage
and network adapters.

To lend only some devices, run on the relay:

```sh
plugover devices                     # what is plugged in
sudo plugover share 046d:c24f on     # once one device is on the list, only listed ones are shared
sudo plugover share 046d:c24f off
sudo plugover share --all            # share everything again
```
