#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Where the dough is kept — the census's three tables, IN MEMORY ONLY.

MEMORY ONLY SINCE 2026-11-27 (owner): THE BUS IS A DATA BUS, NOT A TAPE, AND
NOTHING SYSTEM-RELATED IS STORED. Only real data that belongs forever goes to
disk; a census of System/ topics is not that. The beside-`mqtt_logs` file this
used to share grew to 26.3 GB on the state volume and was deleted. The tables
below now live in one private `:memory:` SQLite connection: the census works
for the life of the process and forgets on restart (thickness starts at zero,
the first census logs no flips because there is nothing to compare). Do not
point this back at a file without the owner asking.

The text below describes the old file-backed design and is kept for history.

Owns: `census_grains`, `census_flips` and `census_rate` inside the SAME SQLite
file `Storage:MQTT/mqtt_db_manager.py` already writes. Three tables and one
file, because a second database beside the first is how this tree ended up with
`MQTT Data base/MQTT Data base/mqtt_exchange.db` — an empty mirror nobody read.

Must not: hold a connection open. Every method opens, writes and closes, so a
supervisor that is killed mid-write leaves a rolled-back transaction rather
than a locked database that the next boot cannot open. The write rate here is
one row per topic CHANGE and one rate sample a minute; a pool would be solving
a problem this does not have.

Must not: forget. `census_grains` is upserted and never deleted — a departed
topic is a row with `departed = 1`, which is the whole point of the ledger. The
retention this file honours is `log_retention_days` on `mqtt_logs`, not on
these, because `mqtt_logs` is a tape and this is a memory.

Non-obvious constraints:
  · THE DATABASE PATH RESOLUTION IS `mqtt_db_manager`'s, and it exists because
    of a colon: the exchange directory is `Storage:MQTT`, and compose splits a
    volume spec on every colon, so the file is persisted through
    `APK_MQTT_DB` pointing into the state volume rather than by mounting the
    directory. Spelling a different default here would put the census's memory
    in a file the bus store is not in.
  · A FAILED WRITE IS SWALLOWED AND COUNTED, never raised. This ledger is a
    record OF the node, not part OF it: a read-only filesystem or a locked
    database must cost the history and not the supervision. `errors` and
    `lastError` are reported so a silent zero is distinguishable from a
    working one.
  · RATE IS SAMPLED, NOT LOGGED. `bus_watch` ticks every second; a row per tick
    is 86,400 rows a day for a curve nobody reads at that resolution. One row a
    minute, carrying the rate AND the running thickness, so the shape is
    recoverable and the file is not the reason the disk fills.
"""
from __future__ import annotations

import os
import sqlite3
import threading
import time

import node_paths

# Same rule as `Storage:MQTT/mqtt_db_manager.py:DATABASE_FILE`. Read through
# `node_paths.MQTT_DIRECTORY` rather than spelled again, because that constant
# already carries both folder spellings — `Storage:MQTT` and the older
# `MQTT Data base` — and a literal here would find neither on the bench that
# has not taken the rename.
DATABASE_FILE = os.environ.get("APK_MQTT_DB") or os.path.join(
    node_paths.MQTT_DIRECTORY, "mqtt_exchange.db")

# One rate row a minute. See the contract.
RATE_SAMPLE_SECONDS = 60.0

SCHEMA = (
    # Every topic ever seen under a watched root, and what became of it. The
    # PRIMARY KEY is the topic, so this table's row count is the number of
    # distinct addresses this node has ever heard — which only goes up.
    """CREATE TABLE IF NOT EXISTS census_grains (
        topic       TEXT PRIMARY KEY,
        payload     TEXT,
        first_seen  TEXT,
        last_seen   TEXT,
        messages    INTEGER,
        bytes       INTEGER,
        retained    INTEGER,
        departed    INTEGER,
        departed_at TEXT
    )""",
    # WHEN A MODULE CHANGED ITS MIND. Append-only, and the one table that
    # answers "AVB is absent — since when", which no snapshot of the bus can.
    """CREATE TABLE IF NOT EXISTS census_flips (
        id           INTEGER PRIMARY KEY AUTOINCREMENT,
        at           TEXT,
        module       TEXT,
        from_verdict TEXT,
        to_verdict   TEXT,
        because      TEXT
    )""",
    # The curve. `thickness` is carried alongside the rate so the accumulator
    # survives a restart: the supervisor reads the last row back at boot and
    # keeps rising from there rather than starting the dough again.
    """CREATE TABLE IF NOT EXISTS census_rate (
        id              INTEGER PRIMARY KEY AUTOINCREMENT,
        at              REAL,
        rate_per_minute REAL,
        thickness       REAL
    )""",
    "CREATE INDEX IF NOT EXISTS idx_census_flips_module ON census_flips (module)",
    "CREATE INDEX IF NOT EXISTS idx_census_grains_departed ON census_grains (departed)",
)


class CensusLedger:
    """The three tables, opened per write."""

    def __init__(self, path: str = ":memory:"):
        # One shared in-memory connection: `:memory:` is private per connection,
        # so per-write connections (the old rule) would each see an empty base.
        self.path = ":memory:"
        self._memory = sqlite3.connect(":memory:", check_same_thread=False)
        self.lock = threading.Lock()
        self.errors = 0
        self.last_error = None
        self.writes = 0
        self.ready = False
        self.last_rate_sample = 0.0
        self._open()

    def _open(self) -> None:
        try:
            with self._connect() as connection:
                for statement in SCHEMA:
                    connection.execute(statement)
            self.ready = True
        except (sqlite3.Error, OSError) as failure:
            self.errors += 1
            self.last_error = str(failure)

    def _connect(self):
        # A timeout rather than the default zero: the bus-to-SQLite agent
        # writes `mqtt_logs` in the same file, and two writers without a
        # timeout is an immediate `database is locked` on the first collision.
        # `with connection:` commits and does NOT close, so handing out the
        # one in-memory connection keeps every caller's `with` unchanged.
        return self._memory

    def _write(self, statement: str, parameters) -> bool:
        if not self.ready:
            return False
        with self.lock:
            try:
                with self._connect() as connection:
                    connection.execute(statement, parameters)
                self.writes += 1
                return True
            except (sqlite3.Error, OSError) as failure:
                self.errors += 1
                self.last_error = str(failure)
                return False

    # ── writing ───────────────────────────────────────────────────────────────

    GRAIN_UPSERT = """INSERT INTO census_grains
                 (topic, payload, first_seen, last_seen, messages, bytes,
                  retained, departed, departed_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT(topic) DO UPDATE SET
                 payload = excluded.payload,
                 last_seen = excluded.last_seen,
                 messages = excluded.messages,
                 bytes = excluded.bytes,
                 retained = excluded.retained,
                 departed = excluded.departed,
                 departed_at = excluded.departed_at"""

    def record_grains(self, rows) -> None:
        """A batch of changed topics, in ONE transaction.

        Batched rather than one call per topic because the caller is draining a
        queue that the retained replay fills 600 deep in a single burst: 600
        transactions is 600 fsyncs, and the whole reason `bus_watch` queues
        these is to keep that off the thread reading the socket.
        """
        if not self.ready or not rows:
            return
        with self.lock:
            try:
                with self._connect() as connection:
                    connection.executemany(self.GRAIN_UPSERT, rows)
                self.writes += len(rows)
            except (sqlite3.Error, OSError) as failure:
                self.errors += 1
                self.last_error = str(failure)

    def record_flip(self, at: str, module: str, was, now: str, because: str) -> None:
        """A module changed verdict. `was` is None the first time it is seen."""
        self._write(
            "INSERT INTO census_flips (at, module, from_verdict, to_verdict, because)"
            " VALUES (?, ?, ?, ?, ?)",
            (at, module, was, now, because))

    def record_rate(self, rate: float, thickness: float) -> None:
        """Sampled, not logged — see the contract."""
        moment = time.time()
        if moment - self.last_rate_sample < RATE_SAMPLE_SECONDS:
            return
        self.last_rate_sample = moment
        self.flush_rate(rate, thickness)

    def flush_rate(self, rate: float, thickness: float) -> None:
        """Write a rate row NOW, ignoring the sample interval.

        Called once on the way out, because the sample interval is also how
        much accumulation a restart loses: the thickness a run reaches is only
        on disk as of its last sample, so a node stopped 59 seconds after one
        comes back having forgotten 59 seconds of dough. On a bench that is
        nothing; on a node restarted in a loop it is the difference between a
        number that rises across restarts and one that keeps starting again.
        """
        self._write(
            "INSERT INTO census_rate (at, rate_per_minute, thickness) VALUES (?, ?, ?)",
            (time.time(), rate, thickness))
        # Bounded in memory too: the TMOG view reaches back 30 days, no further.
        self._write("DELETE FROM census_rate WHERE at < ?", (time.time() - 2592000.0,))

    # ── reading ───────────────────────────────────────────────────────────────

    def resume_thickness(self) -> float:
        """The last thickness written, so a restart continues the dough.

        Zero when there is nothing to resume, which is the honest answer for a
        first boot and for a ledger that could not be opened.
        """
        if not self.ready:
            return 0.0
        try:
            with self._connect() as connection:
                row = connection.execute(
                    "SELECT thickness FROM census_rate ORDER BY id DESC LIMIT 1").fetchone()
            return float(row[0]) if row and row[0] is not None else 0.0
        except (sqlite3.Error, OSError, ValueError):
            return 0.0

    def last_verdicts(self) -> dict:
        """{module: verdict} as the ledger last saw it.

        Read at boot so the first census after a restart does not log a flip
        for every module from `None` — which would make every restart look like
        the whole node changed state at once.
        """
        if not self.ready:
            return {}
        try:
            with self._connect() as connection:
                rows = connection.execute(
                    """SELECT module, to_verdict FROM census_flips
                       WHERE id IN (SELECT MAX(id) FROM census_flips GROUP BY module)"""
                ).fetchall()
            return {module: verdict for module, verdict in rows}
        except (sqlite3.Error, OSError):
            return {}

    def recent_flips(self, limit: int = 40) -> list:
        if not self.ready:
            return []
        try:
            with self._connect() as connection:
                rows = connection.execute(
                    "SELECT at, module, from_verdict, to_verdict, because"
                    " FROM census_flips ORDER BY id DESC LIMIT ?", (limit,)).fetchall()
            return [{"at": at, "module": module, "from": was, "to": now,
                     "because": because} for at, module, was, now, because in rows]
        except (sqlite3.Error, OSError):
            return []

    def tmog_log(self, num_cols: int = 30, t_min_sec: float = 60.0, t_max_sec: float = 2592000.0) -> list:
        """The TMOG LOG — logarithmic compression going backwards in time.
        Credit: David Plummer (Dave's Garage / TaskMgr history scale concept).
        Rightmost column = fine detail (last 60s); Leftmost column = 30 days ago.
        """
        if not self.ready:
            return []
        try:
            now = time.time()
            ratio = t_max_sec / t_min_sec
            bounds = [0.0]
            for k in range(1, num_cols + 1):
                bounds.append(t_min_sec * (ratio ** ((k - 1) / (num_cols - 1))))

            cols = []
            with self._connect() as connection:
                # Get max rate overall to compute height percentage
                max_rate_row = connection.execute("SELECT MAX(rate_per_minute) FROM census_rate").fetchone()
                peak_rate = float(max_rate_row[0]) if max_rate_row and max_rate_row[0] else 1.0

                for k in range(num_cols):
                    inv = num_cols - 1 - k
                    t_newer = now - bounds[inv]
                    t_older = now - bounds[inv + 1]
                    row = connection.execute(
                        "SELECT AVG(rate_per_minute), MAX(rate_per_minute), COUNT(*) "
                        "FROM census_rate WHERE at >= ? AND at < ?",
                        (t_older, t_newer)).fetchone()
                    avg_rate = float(row[0]) if row and row[0] is not None else 0.0
                    max_rate = float(row[1]) if row and row[1] is not None else 0.0
                    count = int(row[2]) if row and row[2] else 0
                    sec_span = bounds[inv + 1] - bounds[inv]

                    # Format human readable label
                    sec = bounds[inv + 1]
                    if sec < 60:
                        label = "%ds" % int(sec)
                    elif sec < 3600:
                        label = "%dm" % int(sec / 60)
                    elif sec < 86400:
                        label = "%dh" % int(sec / 3600)
                    else:
                        label = "%dd" % int(sec / 86400)

                    pct = min(100.0, max(0.0, (avg_rate / peak_rate) * 100.0)) if peak_rate > 0 else 0.0
                    cols.append({
                        "label": label,
                        "avg_rate": round(avg_rate, 1),
                        "max_rate": round(max_rate, 1),
                        "count": count,
                        "span_sec": round(sec_span, 1),
                        "pct": round(pct, 1),
                    })
            return cols
        except (sqlite3.Error, OSError):
            return []

    def report(self) -> dict:
        """What the ledger is, for the `sources` block of the document."""
        document = {"path": self.path, "ready": self.ready, "writes": self.writes,
                    "errors": self.errors}
        if self.last_error:
            document["lastError"] = self.last_error
        if self.ready:
            try:
                with self._connect() as connection:
                    for table in ("census_grains", "census_flips", "census_rate"):
                        try:
                            document[table] = connection.execute(
                                'SELECT COUNT(*) FROM "%s"' % table).fetchone()[0]
                        except sqlite3.Error:
                            document[table] = None   # mqtt_logs is another agent's
                document["sizeBytes"] = 0          # memory only, nothing on disk
                document["memoryOnly"] = True
            except (sqlite3.Error, OSError) as failure:
                document["lastError"] = str(failure)
        return document
