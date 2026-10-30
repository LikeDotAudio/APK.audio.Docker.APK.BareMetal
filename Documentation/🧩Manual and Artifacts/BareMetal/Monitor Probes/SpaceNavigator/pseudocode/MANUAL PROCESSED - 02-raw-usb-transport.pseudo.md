# 02 · The raw USB transport

**From:** `usb_mouse_streamer/src/main.rs`, function `stream_device` — and the identical block
inside `spacemouse_decoder` and `spacemouse_tui`.

This is the half of the prototype that APK.audio does **not** run today, and the pseudocode is here
so that the choice not to run it is an informed one rather than an omission.

---

```
STREAM-RAW(device) -> frames

    handle <- device.open()             # THIS is where "Access Denied" comes
                                        # from without a udev rule

    # ---------------------------------------------------------------- the cost
    # Detaching the kernel driver takes the puck away from EVERYTHING else on
    # this machine — the window manager, any 3Dconnexion daemon, any other
    # program reading the event node — for as long as this holds the interface.
    # The prototype did it unconditionally and said nothing about it. It is now
    # `transport.detach_kernel`, a decision with its consequence written beside
    # it, and it is why `transport.mode` defaults to the event node instead.
    if on linux and handle.kernel_driver_active(interface 0):
        handle.detach_kernel_driver(0)

    # ------------------------------------------------------------ the endpoint
    config    <- device.active_config_descriptor()
    interface <- first interface of config            # `transport.interface`,
    descr     <- first descriptor of that interface   # −1 meaning "first"
    endpoint  <- first endpoint of descr where
                     direction  == IN
                 and transfer_type == INTERRUPT       # `transport.endpoint`,
                                                      # "auto" meaning this search

    # A puck exposing two HID interfaces — the wireless bodies do — has two
    # candidates here and "the first" is a coin toss. That is the whole reason
    # the interface number and the endpoint address are settings and not this
    # search hardcoded a fourth time.

    handle.claim_interface(descr.interface_number)

    # ------------------------------------------------------------- the reading
    buffer <- 64 bytes                                # `transport.buffer_bytes`
    loop:
        result <- handle.read_interrupt(endpoint.address, buffer,
                                        timeout = 1 second)   # `transport.read_timeout_ms`

        on Ok(length):
            emit buffer[0 .. length]                  # hex, to the terminal;
                                                      # to the decoder in file 03
        on Timeout:
            continue        # NOT an error. A puck nobody is touching sends
                            # nothing, and the timeout is how the loop gets a
                            # chance to notice it has been asked to stop.
        on any other error:
            report it and leave the loop              # device unplugged, most
                                                      # likely — a normal end

    handle.release_interface(descr.interface_number)
```

## What the frames look like

Raw, off the wire, hand resting on the puck and pushing right:

```
Data: 01 2c 00 00 00 00 00
Data: 02 00 00 00 00 00 00
Data: 01 40 00 f8 ff 00 00
```

Seven bytes: a report id and three little-endian signed 16-bit words. Decoding them is file 03.

## Why the event node is the default instead

| | Raw USB (`rawusb`) | Event node (`evdev`) |
| :--- | :--- | :--- |
| Privilege | root, or a udev rule | none — world-readable on this machine |
| Exclusivity | takes the puck from every other program | shares it |
| What you get | the bytes the device sent | axes the kernel already decoded |
| Report map | yours to get right | already applied |
| Worth it when | the question is *what did the device say* | the question is *where is the hand* |

The probe asks the second question, so it reads the second way. The first is kept because when a
new puck body arrives and its axes come out scrambled, the only thing that answers is the bytes.

## Settings this became

| Setting | Default | Note |
| :--- | :--- | :--- |
| `transport.mode` | `evdev` | The whole choice above, in one field |
| `transport.detach_kernel` | `true` | Only reachable on `rawusb`, where it is required |
| `transport.interface` | `-1` | −1 is the prototype's "first interface" |
| `transport.endpoint` | `auto` | "auto" is the endpoint search above |
| `transport.read_timeout_ms` | `1000` | The prototype's one second |
| `transport.buffer_bytes` | `64` | The prototype's buffer, comfortably larger than any report this family sends |
| `transport.grab` | `false` | The evdev equivalent of exclusivity — `EVIOCGRAB`, off, because silently stealing input from the window manager is a support call |
| `transport.drain_to_exhaustion` | `true` | evdev only; see file 03 |
