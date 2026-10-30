# 03 · The report decoder

**From:** `spacemouse_decoder/src/main.rs`, function `decode_spacemouse` — the `match buf[0]` block.

Forty lines of the prototype's eight hundred, and the only forty that could not have been written
without the hardware in hand.

---

## The report map

```
DECODE(frame) -> an axis update, a button update, or nothing

    if length(frame) < 1: return nothing

    switch frame[0]:                         # byte 0 is the report id

        case 0x01:                           # TRANSLATION  `reports.translation_id`
            require length >= 7
            x <- i16 from little-endian frame[1..2]     #  left / right
            y <- i16 from little-endian frame[3..4]     #  push / pull
            z <- i16 from little-endian frame[5..6]     #  lift / press
            return translation(x, y, z)

        case 0x02:                           # ROTATION     `reports.rotation_id`
            require length >= 7
            pitch <- i16 from little-endian frame[1..2]  #  nose up / down
            roll  <- i16 from little-endian frame[3..4]  #  tilt left / right
            yaw   <- i16 from little-endian frame[5..6]  #  twist
            return rotation(pitch, roll, yaw)

        case 0x03:                           # BUTTONS      `reports.button_id`
            mask  <- frame[1]                            # `reports.button_offset`
            left  <- (mask & 0x01) != 0
            right <- (mask & 0x02) != 0
            return buttons(mask)             # the MASK, not two booleans — a
                                             # SpacePilot has fifteen buttons in
                                             # the same byte, which is why
                                             # `reports.button_count` exists

        default:
            return nothing                   # <- SEE BELOW
```

## Three things the prototype got wrong, kept here so they are not copied

**1 · An unknown report id was discarded in silence.** The `default` arm above is empty in the
original. A report id nobody has heard of is the single most useful thing a new puck body can tell
you, and it was being thrown on the floor. Hence `reports.log_unknown`, defaulting to on.

**2 · Translation and rotation arrive as SEPARATE reports, and the CLI drew them as if they did
not.** The decoder prints a fixed-width line with `\r` and no newline, so each report overwrites the
last. A translation report prints translation and blanks the rotation columns; the next rotation
report prints rotation and blanks the translation columns. The terminal therefore never shows six
live axes — it shows three live and three blank, alternating fast enough to look like six. Any
consumer must **hold the last value of the axes it was not just told about**:

```
STATE <- six axes, all zero

on translation(x, y, z):    STATE.x, STATE.y, STATE.z             <- x, y, z
on rotation(p, r, w):       STATE.pitch, STATE.roll, STATE.yaw    <- p, r, w
on buttons(mask):           STATE.buttons                         <- mask

# and publish STATE, never the report — a frame carrying three fresh numbers
# and three blanks is a frame in which the hand is somewhere it has never been.
```

**3 · Byte order was assumed, not named.** `from_le_bytes` is correct for this family, and a
mis-guessed byte order does not fail loudly — it produces plausible numbers that are wrong. Hence
`reports.endian`, named rather than assumed.

## The same decode, through the kernel

The event node hands over the same six numbers already unpacked, one axis per event, which is why
the probe on this bench carries no report map at all:

```
DRAIN(fd) -> keep going?

    # Read to EXHAUSTION, not one event at a time. The six axes arrive as six
    # separate events followed by a SYN, and publishing between them puts a
    # frame on the bus in which the hand is somewhere it has never been.
    # `transport.drain_to_exhaustion`.
    data <- read(fd, EVENT_SIZE * 256)
        on would-block: return keep going
        on any other error: the puck was unplugged — a normal end, not a crash

    for each EVENT_SIZE-byte record in data:
        (seconds, micros, type, code, value) <- unpack("llHHi", record)

        if type in (EV_REL 0x02, EV_ABS 0x03) and code < 6:
            AXES[code] <- value          # 0..2 translate, 3..5 rotate — the
                                         # DEVICE's order, which is why
                                         # AXIS_NAMES is in that order too

        else if type == EV_KEY 0x01 and code in (0x100, 0x101):
            BUTTONS[code - 0x100] <- value

    return keep going
```

`EV_REL` on this puck, `EV_ABS` on some of the family — both are read, because which one a given
unit emits is a kernel-version question and not a thing worth being wrong about.

## Conditioning — what the prototype did not have at all

The prototype published raw counts and scaled them once, at the gauge, against a literal. Every
consumer inventing its own feel is how six axes end up feeling different in four windows, so the
shaping happens **once, at the probe**, and the six settings below apply in this order:

```
CONDITION(axis, raw) -> unit

    if not axis.enabled:      return nothing        # read and discarded
    if axis.invert:           raw <- -raw
    if |raw| <= axis.deadband: return 0.0           # a hand resting on the puck
                                                    # is not news
    unit <- raw / axis.full_scale                   # 350 counts, per the probe.
                                                    # The prototype TUI said 356.
                                                    # Neither is a specification.
    unit <- unit * axis.sensitivity
    switch axis.curve:
        linear:   unit stays
        squared:  unit <- sign(unit) * unit^2       # keep the sign; shrink the
        cubed:    unit <- sign(unit) * |unit|^3     # small movements, so one hand
        gamma:    unit <- sign(unit) * |unit|^gamma # nudges and shoves

    if axis.smoothing > 0:                          # α against the last beat.
        unit <- α * previous + (1-α) * unit         # Zero by default: smoothing
                                                    # buys a calmer picture with
                                                    # latency, and latency on a
                                                    # control surface is FELT
                                                    # long before it is seen.
    if axis.clamp: unit <- clamp(unit, -1, +1)
    return unit
```

Published **beside** the raw count and never instead of it: the raw number is what the hardware
said and is the thing worth logging; the normalised one is a convenience for whoever is panning.
