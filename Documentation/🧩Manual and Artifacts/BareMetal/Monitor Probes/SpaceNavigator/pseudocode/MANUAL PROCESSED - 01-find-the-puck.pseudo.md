# 01 · Finding the puck

**From:** the opening ~40 lines of `usb_mouse_streamer/src/main.rs`, `spacemouse_decoder/src/main.rs`
and `spacemouse_tui/src/main.rs` — the same block, three times — and `find_puck()` in
`spacenavigator_probe.py`.

There are two ways to find a 3Dconnexion puck on a Linux machine and the prototype used one of
them. Both are written out, because the choice between them is a **setting** now
(`device.match` and `transport.mode`) and a setting whose two answers are not both written down is
a setting nobody can choose.

---

## A · By USB descriptor — what the prototype did

```
FIND-BY-DESCRIPTOR() -> device or nothing

    for each device on the USB bus:
        descriptor <- device.descriptor()

        # Opening is what fails without privilege, and it fails PER DEVICE.
        # The prototype opened every device on the machine just to read two
        # strings off it, and swallowed each failure — so on a machine where
        # the puck needs a udev rule, this loop reports "no SpaceMouse found"
        # rather than "found it, could not open it", which are very different
        # problems with the same symptom.
        handle <- try device.open()   # may be nothing; keep going either way

        manufacturer <- handle ? handle.manufacturer_string() : "N/A"
        product      <- handle ? handle.product_string()      : "N/A"

        if lowercase(manufacturer) contains "3dconnexion"
        or lowercase(product) contains "spacemouse"
        or lowercase(product) contains "spacenavigator":
            return device

    return nothing
```

**The fallback, kept.** When that finds nothing, the prototype printed every USB device on the
machine as a numbered table and asked for an index. It is crude and it is the only thing that works
on a bench with an unlisted unit, so it survives as `device.match = index`:

```
ASK-WHICH-ONE() -> device
    rescan the bus                      # deliberately a second scan: the first
                                        # loop consumed its iterator
    print: index, vendor id, product id, manufacturer, product
    read an index from the operator
    return the device at that index     # refuse out of range; do not wrap
```

**What it costs.** `device.open()` on every device on the machine, once per program start, to read
a string. On a laptop that is a webcam, a fingerprint reader and a bluetooth radio being opened by
a program that wants none of them.

## B · By sysfs — what the probe does, and what runs on this bench

```
FIND-BY-SYSFS() -> (event node, identity) or nothing

    for each path in sorted(/sys/class/input/event*):

        vendor <- read(path/device/id/vendor)      # skip this path if unreadable
        if lowercase(vendor) != "046d":            # 3Dconnexion ships under
            continue                               # Logitech's id and never left

        product <- lowercase(read(path/device/id/product))
        name    <- read(path/device/name)
        if product not in KNOWN-PUCKS:             # c626, c621, c623, c625,
            continue                               # c627, c628, c62b, and the
                                                   # wireless bodies

        node <- "/dev/input/" + basename(path)
        return (node, { name, vendor, product, model: KNOWN-PUCKS[product] })

    return nothing
```

**Why this one wins by default.** It opens nothing to decide, it needs no privilege, and it never
touches a device that is not the puck. It also answers the question the descriptor scan cannot: the
event node is assigned in **plug order**, so `/dev/input/event25` is true until somebody reboots
with a different USB device attached — which is why the node is found rather than configured, and
why pinning it (`device.match = node`) is documented as a decision to re-pin it after the next
reboot.

## What both of them do not do

Neither identifies a *specific* puck. Two SpaceNavigators on one machine are two devices with the
same vendor id, the same product id and the same product string, and both loops take the first one.
The USB serial number would separate them; no unit on this bench reports a useful one. It is worth
knowing before somebody puts two on a bench and cannot work out why only one of them publishes.

## Settings this became

| Setting | Default | What it selects |
| :--- | :--- | :--- |
| `device.match` | `auto` | Which of the two searches, or one of three manual pins |
| `device.vendor_id` | `046d` | The vendor half of `vid_pid` matching |
| `device.product_id` | `c626` | The product half — the table of known bodies |
| `device.product_match` | `3dconnexion\|spacemouse\|spacenavigator` | The descriptor scan's substring test, exactly as the prototype wrote it |
| `device.node` | *(blank)* | `/dev/input/eventN`, pinned |
| `device.index` | `0` | The manual-selection fallback's index |
| `device.reconnect` / `device.reconnect_ms` | `true` / `2000` | Whether a puck going away is a temporary end. The prototype had no answer to this: a device unplugged ended the program |
