# The three mirrors, and where they are subtly different

The same delta capture is defined three times, in `schema/`. Same tables, same
column names, same GUIDs, same meanings. This file is the list of every place
the vendors do **not** agree, and what the schema does about it.

Everything below was **measured on live servers** (MariaDB 11.4, PostgreSQL 16,
SQL Server 2022), not taken from documentation. `test/verify-mirrors.sh`
re-runs the whole proof.

---

## 1. The one that inverts the design: GUID sort order

**SQL Server's `UNIQUEIDENTIFIER` sorts a time-ordered UUIDv7 backwards.**

It compares by the *last* six bytes first. A UUIDv7's leading 48 bits are the
timestamp and its trailing bytes are random, so ordering by
`UNIQUEIDENTIFIER` orders by the random part:

| Stored as | `ORDER BY` returns | Correct? |
|---|---|---|
| `UNIQUEIDENTIFIER` | `03, 02, 01` | ❌ reverse chronological |
| `BINARY(16)` | `01, 02, 03` | ✅ |

Three v7 values one millisecond apart, tails random, timestamps strictly
ascending. Postgres `uuid` and MariaDB `BINARY(16)` both order correctly.

**What the schema does:** every GUID is `BINARY(16)` / `BYTEA` / `BINARY(16)` —
never `UNIQUEIDENTIFIER`, and never Postgres's native `uuid` either, so that all
three store the identical 16 bytes and a dump from one loads into another
without a conversion that could reorder anything. The primary key index is then
also the timeline index.

Had this gone unmeasured, every range scan in the SQL Server mirror would have
been silently scrambled — returning rows, in the wrong order, with no error.

## 2. Identity: three incompatible generators, so none of them is used

`AUTO_INCREMENT`, `IDENTITY(1,1)` and `GENERATED ALWAYS AS IDENTITY` each count
on their own. The same delta captured into all three would carry three different
ids, and the captures could never be compared, merged or replayed against one
another — which is most of the reason to keep three.

**What the schema does:** the listener mints a UUIDv7 before the INSERT. The
database never generates a key. The same delta has the same GUID everywhere.

## 3. Numbers come back as different *text*

| Vendor | `value_num` of −38 renders as |
|---|---|
| MariaDB | `-38` |
| PostgreSQL | `-38` |
| SQL Server | `-38.0` |

Identical IEEE 754 binary64 storage; different client rendering. **A naive
`diff` of three exports will report a difference that does not exist.** Compare
numerics as numbers, or cast to a fixed format on the way out.

## 4. Types that had to differ to mean the same thing

| Column | MariaDB | PostgreSQL | SQL Server | Why |
|---|---|---|---|---|
| GUID keys | `BINARY(16)` | `BYTEA` | `BINARY(16)` | §1 |
| hashes | `BINARY(32)` | `BYTEA` | `VARBINARY(32)` | — |
| `broker_port` | `SMALLINT UNSIGNED` | `INTEGER` | `INT` | Only MariaDB has unsigned. PG/MSSQL `SMALLINT` stops at 32767 and would overflow a port ≥ 32768 |
| timestamps | `DATETIME(6)` | `TIMESTAMPTZ(6)` | `DATETIME2(6)` | MSSQL holds 100ns; pinned **down** to the 1µs common floor so `held_us` is comparable across benches |
| `retained` | `TINYINT(1)` | `BOOLEAN` | `BIT` | Only Postgres has a true boolean — only there can the column refuse a `2` |
| `value_num` | `DOUBLE` | `DOUBLE PRECISION` | `FLOAT(53)` | Three spellings of IEEE 754 binary64 |
| long text | `LONGTEXT` | `TEXT` | `NVARCHAR(MAX)` | MSSQL is UTF-16 — two bytes per character |

## 5. JSON is only real in one of them

| Vendor | `JSON` is actually | Indexable inside? |
|---|---|---|
| MariaDB | `LONGTEXT` + a validity `CHECK` — an alias, not a type | ❌ |
| PostgreSQL | `JSONB`, parsed binary | ✅ GIN |
| SQL Server | `NVARCHAR(MAX)` + `ISJSON()` check | ❌ |

**Consequence:** queries that reach *into* the payload are Postgres-only and
must never be written into anything the three mirrors share. This is why
`value_num` is a plain materialised column rather than an expression over
`value_json` — the numeric fast path has to exist in all three.

## 6. Index key limits — the strictest vendor sets the shape

| Vendor | Max index key |
|---|---|
| SQL Server | **900 bytes** clustered / 1700 nonclustered, over 2-byte `NVARCHAR` → ~450 chars |
| MariaDB InnoDB | 3072 bytes → 768 chars of `utf8mb4` |
| PostgreSQL | 8191 bytes |

A `UNIQUE` on the topic string would work in Postgres, work for a while in
MariaDB, and start refusing rows in SQL Server the first time a deep panel path
was published. **So the unique key is on a fixed 32-byte `path_hash` in all
three**, and the full path is unindexed text beside it.

## 7. Statement-level dialect

| | MariaDB | PostgreSQL | SQL Server |
|---|---|---|---|
| idempotent create | `CREATE TABLE IF NOT EXISTS` | same | `IF OBJECT_ID(...) IS NULL BEGIN ... END` |
| view replace | `CREATE OR REPLACE VIEW` | same | `CREATE OR ALTER VIEW` |
| batch separator | — | — | `GO` required: `CREATE VIEW` must start its batch |
| binary literal | `x'01ab'` | `'\x01ab'::bytea` | `0x01ab` |
| "latest per group" | correlated subquery + `LIMIT 1` | `DISTINCT ON` | `ROW_NUMBER() OVER (PARTITION BY …)` |
| boolean in `SELECT` | `ended_at IS NULL` | `ended_at IS NULL` | **not allowed** — needs `CASE WHEN … THEN CAST(1 AS BIT) …` |
| recursive tree walk | CTE (MariaDB 10.2+; **absent in MySQL 5.7**) | CTE | CTE |

That last row is why `bus_type` and the topic tree carry a **materialised path**
beside `parent_guid`. The parent pointer is the truth; the path is what makes
"everything under `Protocols/ptp`" a single indexed prefix match instead of a
recursive CTE — and shared cPanel hosting still ships MySQL 5.7, which has no
recursive CTE at all.

---

## Verified parity

`information_schema` on all three live databases, after applying `schema/`:

    columns:  maria=62  postgres=62  mssql=62
    maria vs postgres  → IDENTICAL
    maria vs mssql     → IDENTICAL

and the same fixture loaded into all three returns the same `bus_now` row,
modulo the float rendering in §3.

---

## Keep or shelve — decided 2026-08-29

**Keep, and enforce parity.**

Two of these three have nowhere to run. cPanel offers MySQL/MariaDB and nothing
else, so `delta-capture.postgres.sql` and `delta-capture.mssql.sql` are correct,
proven against live PostgreSQL 16 and SQL Server 2022, and **homeless**. That was
put as a real question — is the three-engine mirror still wanted, and for
whom? — and the answer was to keep it.

Keeping it has a price, and the price is the reason this section exists. A
schema with no deployment does not break; it **decays**. MariaDB gains a column,
nobody remembers the other two, and nothing notices until somebody needs one of
them — which by definition is the worst moment to find out.

So the cost is paid in a check rather than in vigilance:

| | what it proves | when it runs |
|---|---|---|
| `test/check-mirror-parity.py` | the three files *declare* the same tables, columns, views and indexes | by hand (`python3 test/check-mirror-parity.py` in `DATABASE:schema:SQL`) — no Docker, ~20 ms; the root `check.sh sql-mirrors` lane that ran it on every commit is retired |
| `test/verify-mirrors.sh` | the three schemas *work*, and answer one question identically | by hand or in CI — three throwaway containers, minutes |

The static check is the one that closes the decay risk, because it is the one
that runs. Adding a column to one schema and not the others fails it **today**.

Neither file is deleted under any outcome. The §1 measurement above —
`UNIQUEIDENTIFIER` sorting time-ordered GUIDs into reverse order — is the
evidence behind the raw-16-bytes identity decision everything else here rests on,
and it lives in `delta-capture.mssql.sql`.

See `PLAN-03.02`.
