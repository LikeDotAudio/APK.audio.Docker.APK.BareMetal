# 04 · The visualiser

**From:** `spacemouse_tui/src/main.rs` — ratatui, crossterm, a producer thread and a 50 ms tick.

The TUI is the part of the prototype that a browser window replaces outright. What survives is its
**structure**, which was right, and one decision in its drawing, which was not.

---

## The structure, which was right

```
main:
    device <- FIND-THE-PUCK()              # file 01
    channel <- new channel

    spawn thread:                          # THE PRODUCER
        STREAM-RAW(device)                 # file 02
        for each frame:
            send DECODE(frame) down the channel     # file 03
        on error: send Log(the error) — never panic in the producer

    enter the terminal's alternate screen

    loop:                                  # THE CONSUMER
        draw(state)

        timeout <- 50ms - time since last tick
        if a key is ready within timeout and it is 'q': leave

        while a message is waiting (non-blocking):
            fold it into state              # translation / rotation / buttons
            append a line to the log         # capped at 20 lines

    restore the terminal
```

**Why the split matters, and it is the same split the shell uses.** The USB read blocks for up to a
second at a time. Drawing on the same thread would mean a UI that freezes for a second every time
the hand comes off the puck — a display that is only responsive while the device is busy, which is
exactly backwards. So the device is read on one side, the picture is painted on a fixed tick on the
other, and the channel between them coalesces: several frames arriving inside one tick are folded
into one state and painted once.

The shell's version of the same split is the **bus**. The probe is the producer, the beat is
`pacing.rate_hz`, and the window is one of any number of consumers — which is the improvement, and
the whole argument of the probe's own header: wire the puck to a canvas and you get one canvas that
pans; wire it to the bus and you get a six-axis controller every surface can subscribe to.

## The decision that was not right

```
# ratatui's Gauge fills from the LEFT, so the TUI mapped -356..356 onto 0..100:
percent <- clamp(((value + 356) / 712) * 100, 0, 100)
```

A puck at rest therefore sits at **half full**, and half full is what a meter looks like when
something *is* happening. The eye has to be told, every time, that the middle is nothing.

A control surface is not a level meter. The window draws it centre-zero instead — the bar grows out
from the middle in the direction the hand moved, so a puck at rest is a flat line and any bar at all
means a hand is on it. And the **deadband is drawn as a band**, because the most common question
about a puck that "isn't working" is whether it is moving at all or moving and being discarded, and
that is the boundary that answers it. See `APK:DOCKERS/APK:audio:WebPortal/SRC/APK:OS/SpaceMouse/axes/draw-axis-meters.js`.

## What each piece became

| TUI | Now |
| :--- | :--- |
| Three translation gauges + three rotation gauges | Six centre-zero bars with the deadband drawn, `diag.meters` |
| The event log, capped at 20 | The live column's log, capped at `diag.log_lines` |
| The button mask panel | Two state chips beside the meters |
| The raw hex of `usb_mouse_streamer` | `diag.raw_hex`, off by default |
| `'q'` to quit | The window closes; the pulse in `mount-space-mouse.js` drops the subscriptions with it |
| `run_rust.py`'s three-way menu | Nothing — it existed because there were three programs |

## And what the window will not do

It does not open the device. A browser cannot claim a USB interrupt endpoint on behalf of a Python
probe, and the honest version of the window is one that says so: every live number on it arrives
from the probe's telemetry topic, and when the probe is not running the meters are **flat and
labelled offline** rather than frozen on their last value.

That is deliberate and it is this shell's own recurring defect stated in the negative. A pane that
goes blank is a bug somebody reports in the first minute. A pane showing a plausible, frozen picture
is a pane that gets believed.
