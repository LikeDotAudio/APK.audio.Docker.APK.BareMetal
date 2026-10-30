# APK_BareMetal / SQL — the timeline delta capture of the DataBus

**What this is.** A bare-metal listener that sits on the bus and writes, to SQL,
*when each topic's value changed and what it changed from*. Not a message log —
a **timeline**.

## Why not the message log we had

`APK_BareMetal/MQTT Data base/` was the first attempt: Python, SQLite,
`mqtt_exchange.db`, a table called `mqtt_logs` with one row appended per message
received. Every one of its tables holds **0 rows** — it never ran. It is kept
here as history and is not the thing being restarted.

Its shape was the deeper problem. A retained heartbeat republishing `online`
once a second writes 86,400 identical rows a day, and the question anyone
actually asks the bench — *"what was the sample rate at 14:02, and when did it
last change?"* — needs a scan of all 86,400 to answer. The row count grows with
**traffic**; the information does not grow at all.

A delta capture inverts that. One row per **change**:

    topic                                     prev    value   at            held
    APK.audio/System/Protocols/ptp/offset_ns   —       412     14:01:59.220  —
    APK.audio/System/Protocols/ptp/offset_ns   412     -38     14:02:03.118  3.898s

Rows grow with **change**, which is the thing being studied. "What was it at
14:02" is one indexed row. "How long did it hold" is a column, not a window
function. A day of a stable bench is a handful of rows; a day of a bench in
trouble is loud in the row count itself, which is the signal you wanted.

## Silence has two meanings, and they are recorded apart

The failure mode of every delta capture is that **no rows** is ambiguous:
nothing changed, or nothing was listening. `bus_capture_session` closes that —
one row per listener run, with its start, its last heartbeat and how it ended.
A gap in the deltas that lies inside a live session is *the bench was quiet*. A
gap with no session over it is *we were not watching*, and it is never to be
read as quiet.

## The three vendors are mirrors, on purpose

The same capture is defined three times, in `schema/`:

| File | Vendor |
|---|---|
| `delta-capture.mariadb.sql`  | MariaDB / MySQL |
| `delta-capture.postgres.sql` | PostgreSQL |
| `delta-capture.mssql.sql`    | Microsoft SQL Server |

Same tables, same column names, same meaning, three dialects. They are subtly
different in ways that matter to a capture like this one — timestamp precision,
what `JSON` really stores, how wide a string an index will accept — and those
differences are written down in `MIRRORS.md` rather than left to
be rediscovered at 2am. The listener speaks all three; the bench picks.
