-- APK.audio — DataBus timeline delta capture — PostgreSQL mirror.
--
-- Apply:  psql "postgres://USER:PASS@HOST:5432/DB" -f delta-capture.postgres.sql
--
-- One of three mirrors (MariaDB · PostgreSQL · SQL Server). Same tables, same
-- columns, same meanings, same GUIDs. Every point where the dialects diverge
-- is tabulated in the mirrors note, filed in the manual lane as
-- "02_Manual and Artifacts/APK:BareMetal/SQL/MANUAL PROCESSED - MIRRORS.md".
-- Idempotent.
--
-- THIS ENGINE'S DEVIATION: no CLUSTERED index concept, so the timeline index
-- is declared separately from the primary key; and value_num is NUMERIC,
-- which the other two reach only by an explicit CAST. See sec.3.
--
-- IDENTITY IS A GUID, MINTED BY THE LISTENER, NEVER BY THE DATABASE — see the
-- MariaDB mirror's header for the full reasoning. In short: a client-minted
-- UUIDv7 is the SAME value in all three vendors, so the same delta captured
-- into all three can be compared, merged and replayed. Three server-side
-- sequences could not do that.
--
-- BYTEA, NOT THE NATIVE uuid TYPE. Postgres's uuid is 16 bytes and does sort
-- byte-wise, so it would work correctly here — it is deliberately not used, so
-- that all three mirrors store the identical 16 bytes and a dump from one can
-- be loaded into another without a conversion that could reorder anything. The
-- constraint comes from SQL Server (whose UNIQUEIDENTIFIER sorts UUIDv7
-- BACKWARDS); Postgres pays a small ergonomic cost to stay a true mirror.

-- ------------------------------------------------------------- type tree --
-- What KIND of thing a GUID is. A tree — parent_guid points at another row of
-- itself — so a type can be refined without a migration.
CREATE TABLE IF NOT EXISTS bus_type (
    type_guid         BYTEA        NOT NULL PRIMARY KEY,
    parent_guid       BYTEA            NULL REFERENCES bus_type (type_guid),
    slug              VARCHAR(64)  NOT NULL,
    name              VARCHAR(128) NOT NULL,
    depth             INTEGER      NOT NULL DEFAULT 0,
    -- Carried beside parent_guid so "every type under value/" is one indexed
    -- LIKE rather than a recursive CTE. Postgres has had recursive CTEs since
    -- 8.4 and would not need this; it is here because MySQL 5.7 on shared
    -- hosting does not, and the mirrors stay the same shape.
    materialised_path VARCHAR(512) NOT NULL UNIQUE
);
CREATE INDEX IF NOT EXISTS idx_type_parent ON bus_type (parent_guid);

-- ------------------------------------------------------------- identities --
-- Every GUID the capture has minted, and what it is. One place to resolve an
-- unknown GUID found in a log or a bus payload.
CREATE TABLE IF NOT EXISTS bus_identity (
    guid       BYTEA          NOT NULL PRIMARY KEY,
    type_guid  BYTEA          NOT NULL REFERENCES bus_type (type_guid),
    created_at TIMESTAMPTZ(6) NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_identity_type ON bus_identity (type_guid, created_at);

-- ---------------------------------------------------------------- sessions --
-- One row per run of the listener, so that "no deltas" can be READ: a quiet
-- bench and an absent listener leave the same empty range in bus_delta.
CREATE TABLE IF NOT EXISTS bus_session (
    session_guid BYTEA        NOT NULL PRIMARY KEY REFERENCES bus_identity (guid),
    listener     VARCHAR(64)  NOT NULL,
    vendor       VARCHAR(16)  NOT NULL,
    broker_host  VARCHAR(255) NOT NULL,
    -- INTEGER, not SMALLINT. Postgres has no unsigned integers and its SMALLINT
    -- stops at 32767, so a high broker port (49152+) would overflow. MariaDB
    -- says SMALLINT UNSIGNED for the same range; SQL Server also says INT.
    broker_port  INTEGER      NOT NULL,
    bus          VARCHAR(16)  NOT NULL,
    -- TIMESTAMPTZ: Postgres is the only one of the three whose native timestamp
    -- carries a zone. The listener writes UTC to all three regardless; here the
    -- column can prove it.
    started_at   TIMESTAMPTZ(6) NOT NULL,
    heartbeat_at TIMESTAMPTZ(6) NOT NULL,
    ended_at     TIMESTAMPTZ(6)     NULL,
    end_reason   VARCHAR(32)        NULL,
    -- Which edition of this timeline schema wrote the row (PLUGIN.SQL IMPROVEMENTS
    -- #1): readers and the writer stage an upgrade instead of guessing it.
    schema_version SMALLINT           NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS idx_session_span ON bus_session (started_at, ended_at);

-- ------------------------------------------------------------- topic tree --
-- The bus is a tree and is stored as one: one row per SEGMENT, parent_guid
-- pointing up. path_hash carries the unique key, not path — the strictest of
-- the three vendors (SQL Server, 900-byte key over 2-byte NVARCHAR) sets the
-- shape so that all three accept identical traffic.
CREATE TABLE IF NOT EXISTS bus_topic (
    topic_guid      BYTEA        NOT NULL PRIMARY KEY REFERENCES bus_identity (guid),
    parent_guid     BYTEA            NULL REFERENCES bus_topic (topic_guid),
    segment         VARCHAR(255) NOT NULL,
    path            TEXT         NOT NULL,
    path_hash       BYTEA        NOT NULL UNIQUE,
    depth           INTEGER      NOT NULL,
    is_leaf         BOOLEAN      NOT NULL DEFAULT FALSE,
    value_type_guid BYTEA            NULL REFERENCES bus_type (type_guid),
    first_seen_at   TIMESTAMPTZ(6) NOT NULL,
    last_seen_at    TIMESTAMPTZ(6) NOT NULL,
    delta_count     BIGINT       NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_topic_parent ON bus_topic (parent_guid, segment);

-- ------------------------------------------------------------------ deltas --
-- The fact table: ONE ROW PER CHANGE. A republished identical payload moves
-- bus_topic.last_seen_at and writes nothing here.
CREATE TABLE IF NOT EXISTS bus_delta (
    delta_guid      BYTEA          NOT NULL PRIMARY KEY REFERENCES bus_identity (guid),
    session_guid    BYTEA          NOT NULL REFERENCES bus_session (session_guid),
    topic_guid      BYTEA          NOT NULL REFERENCES bus_topic (topic_guid),
    observed_at     TIMESTAMPTZ(6) NOT NULL,
    prev_value      TEXT               NULL,
    value           TEXT               NULL,
    -- DOUBLE PRECISION is Postgres's spelling of MariaDB DOUBLE and SQL Server
    -- FLOAT(53) — the same IEEE 754 binary64 in all three.
    value_num       DOUBLE PRECISION   NULL,
    -- JSONB: real parsed binary JSON, indexable with GIN, and the only one of
    -- the three where that is true. MariaDB's JSON is LONGTEXT with a CHECK;
    -- SQL Server's is NVARCHAR(MAX) with ISJSON(). Queries that reach INTO the
    -- payload are therefore Postgres-only and must not be written into anything
    -- the mirrors share. See the mirrors note.
    value_json      JSONB              NULL,
    value_type_guid BYTEA              NULL REFERENCES bus_type (type_guid),
    value_hash      BYTEA          NOT NULL,
    -- How long prev_value HELD, in microseconds. NULL on first sight, where a
    -- zero would be a lie.
    held_us         BIGINT             NULL,
    qos             SMALLINT       NOT NULL DEFAULT 0,
    -- A real BOOLEAN. MariaDB stores TINYINT(1), SQL Server BIT; only here can
    -- the column refuse a 2.
    retained        BOOLEAN        NOT NULL DEFAULT FALSE,
    bus             VARCHAR(16)    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_delta_topic_time ON bus_delta (topic_guid, observed_at);
CREATE INDEX IF NOT EXISTS idx_delta_time       ON bus_delta (observed_at);
CREATE INDEX IF NOT EXISTS idx_delta_session    ON bus_delta (session_guid);

-- ------------------------------------------------------------------- views --
-- The bus as it stands now. DISTINCT ON is Postgres-only and is used because it
-- is the one formulation the planner turns into a single index scan of
-- idx_delta_topic_time. MariaDB reaches the identical result set by correlated
-- subquery, SQL Server by ROW_NUMBER() — same rows, three plans.
CREATE OR REPLACE VIEW bus_now AS
SELECT DISTINCT ON (d.topic_guid)
        t.path AS topic, t.depth,
        d.value, d.value_num, d.observed_at, d.held_us, d.bus, d.retained
FROM    bus_delta d
JOIN    bus_topic t ON t.topic_guid = d.topic_guid
ORDER BY d.topic_guid, d.observed_at DESC, d.delta_guid DESC;

-- Where the capture was blind.
CREATE OR REPLACE VIEW bus_coverage AS
SELECT  session_guid, listener, vendor, broker_host, broker_port, bus,
        started_at,
        COALESCE(ended_at, heartbeat_at) AS covered_to,
        (ended_at IS NULL)               AS still_open,
        end_reason
FROM    bus_session;
