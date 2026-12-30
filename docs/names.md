# Names and identical devices

Plugover names devices from its own catalog (with the wheel bases its force feedback drivers
know), the USB ID database, about a thousand controllers from
[SDL_GameControllerDB](https://github.com/mdqinc/SDL_GameControllerDB), and what the device says
about itself, in that order. When it gets one wrong, fix the model:

```sh
plugover label 0eb7:0020 --name "CSL DD" --kind wheel
plugover label 0eb7:0020 --reset
```

The kind sets the icon and decides a few things, such as the force feedback check for wheels.

## Two of the same

Two identical pads are two separate devices. In the Plugover window, give each its own name (Player 1,
Player 2) and its own auto-connect rule. If they have their own serial numbers, **Only this one**
follows each pad to any port; if not, the rule follows the port. In a terminal:

```sh
plugover label 1-4 --only-this --name "Player 1"
plugover auto 1-4 on --only-this
```
