-- APK.audio — DataBus timeline delta capture — Microsoft SQL Server mirror.
--
-- Apply:  sqlcmd -S HOST,1433 -U USER -P PASS -d DB -i delta-capture.mssql.sql
--
-- One of three mirrors (MariaDB · PostgreSQL · SQL Server). Same tables, same
-- columns, same meanings, same GUIDs. This is the mirror that diverges most;
-- every divergence is commented where it happens and tabulated in the mirrors
-- note, filed in the manual lane as "02_Manual and Artifacts/APK:BareMetal/
-- SQL/MANUAL PROCESSED - MIRRORS.md".
--
-- THIS ENGINE'S DEVIATION: the widest of the three. NVARCHAR rather than
-- TEXT/VARCHAR, DATETIME2 rather than TIMESTAMP, an explicit CLUSTERED index
-- choice the other two make implicitly, and no native UUID type -- GUIDs are
-- UNIQUEIDENTIFIER here and CHAR/uuid elsewhere. See sec.1 and sec.3.
-- Idempotent.
--
-- IDENTITY IS A GUID, MINTED BY THE LISTENER, NEVER BY THE DATABASE.
--
-- BINARY(16) — NOT UNIQUEIDENTIFIER. This is the single most important line in
-- the file and it was measured, not assumed. SQL Server compares
-- UNIQUEIDENTIFIER by its LAST six bytes first, so a set of time-ordered
-- UUIDv7 keys — whose trailing bytes are random — sorts into an order with no
-- relation to time. Tested on 2022 with three v7 values one millisecond apart:
--
--     ORDER BY uniqueidentifier -> 03, 02, 01      (reverse chronological)
--     ORDER BY binary(16)       -> 01, 02, 03      (correct)
--
-- Stored as BINARY(16) the key compares left to right, a UUIDv7 sorts by time,
-- and the primary key index IS the timeline index. Storing these as
-- UNIQUEIDENTIFIER would silently scramble every range scan in this schema.
--
-- GO is sqlcmd's batch separator, not T-SQL. It is required because CREATE VIEW
-- must be the first statement of its batch — the one syntactic rule that shapes
-- this file and neither of the others.

SET NOCOUNT ON;
GO

-- ------------------------------------------------------------- type tree --
-- What KIND of thing a GUID is. A tree, so a type can be refined without a
-- migration.
--
-- No CREATE TABLE IF NOT EXISTS in T-SQL: the existence test is a catalogue
-- query wrapped round the whole statement. Same idempotence, four more lines.
IF OBJECT_ID('dbo.bus_type', 'U') IS NULL
BEGIN
    CREATE TABLE dbo.bus_type (
        type_guid         BINARY(16)    NOT NULL,
        parent_guid       BINARY(16)        NULL,
        slug              NVARCHAR(64)  NOT NULL,
        name              NVARCHAR(128) NOT NULL,
        depth             INT           NOT NULL CONSTRAINT df_type_depth DEFAULT 0,
        -- NVARCHAR(512) is 1024 bytes — under the 1700-byte nonclustered key
        -- limit, so the UNIQUE below is legal here. It would NOT be legal as a
        -- clustered key (900 bytes). The primary key is the GUID, which is why
        -- there is room for this one.
        materialised_path NVARCHAR(512) NOT NULL,
        CONSTRAINT pk_bus_type PRIMARY KEY (type_guid),
        CONSTRAINT uq_type_path UNIQUE (materialised_path),
        CONSTRAINT fk_type_parent FOREIGN KEY (parent_guid) REFERENCES dbo.bus_type (type_guid)
    );
    CREATE INDEX idx_type_parent ON dbo.bus_type (parent_guid);
END
GO

-- ------------------------------------------------------------- identities --
IF OBJECT_ID('dbo.bus_identity', 'U') IS NULL
BEGIN
    CREATE TABLE dbo.bus_identity (
        guid       BINARY(16)   NOT NULL,
        type_guid  BINARY(16)   NOT NULL,
        created_at DATETIME2(6) NOT NULL,
        CONSTRAINT pk_bus_identity PRIMARY KEY (guid),
        CONSTRAINT fk_identity_type FOREIGN KEY (type_guid) REFERENCES dbo.bus_type (type_guid)
    );
    CREATE INDEX idx_identity_type ON dbo.bus_identity (type_guid, created_at);
END
GO

-- ---------------------------------------------------------------- sessions --
-- One row per run of the listener, so that "no deltas" can be READ.
IF OBJECT_ID('dbo.bus_session', 'U') IS NULL
BEGIN
    CREATE TABLE dbo.bus_session (
        session_guid BINARY(16)    NOT NULL,
        listener     NVARCHAR(64)  NOT NULL,
        vendor       NVARCHAR(16)  NOT NULL,
        broker_host  NVARCHAR(255) NOT NULL,
        -- INT: SQL Server has no unsigned integers and SMALLINT stops at 32767,
        -- so a high broker port (49152+) would overflow. Postgres says INTEGER
        -- for the same reason; MariaDB expresses it as SMALLINT UNSIGNED.
        broker_port  INT           NOT NULL,
        bus          NVARCHAR(16)  NOT NULL,
        -- DATETIME2(6), not the default (7). SQL Server holds 100ns and the
        -- other two stop at 1us, so precision is pinned DOWN to the common
        -- floor. A capture whose resolution changes with the vendor is a
        -- capture whose held_us cannot be compared across benches, which is
        -- most of the point of keeping three mirrors.
        started_at   DATETIME2(6)  NOT NULL,
        heartbeat_at DATETIME2(6)  NOT NULL,
        ended_at     DATETIME2(6)      NULL,
        end_reason   NVARCHAR(32)      NULL,
        -- Which edition of this timeline schema wrote the row (PLUGIN.SQL IMPROVEMENTS
        -- #1): readers and the writer stage an upgrade instead of guessing it.
        schema_version SMALLINT          NOT NULL DEFAULT 1,
        CONSTRAINT pk_bus_session PRIMARY KEY (session_guid),
        CONSTRAINT fk_session_identity FOREIGN KEY (session_guid) REFERENCES dbo.bus_identity (guid)
    );
    CREATE INDEX idx_session_span ON dbo.bus_session (started_at, ended_at);
END
GO

-- ------------------------------------------------------------- topic tree --
-- The bus is a tree and is stored as one: one row per SEGMENT.
--
-- This is the vendor that forced path_hash on all three. NVARCHAR is UTF-16 —
-- two bytes per character — and the clustered key limit is 900 bytes, so a
-- UNIQUE on the full path would cap topics at ~450 characters and start
-- refusing rows the first time a deep panel path was published. A fixed
-- 32-byte hash is the same constraint in every mirror.
IF OBJECT_ID('dbo.bus_topic', 'U') IS NULL
BEGIN
    CREATE TABLE dbo.bus_topic (
        topic_guid      BINARY(16)    NOT NULL,
        parent_guid     BINARY(16)        NULL,
        segment         NVARCHAR(255) NOT NULL,
        -- NVARCHAR(MAX): SQL Server's TEXT. Cannot be indexed, which is exactly
        -- why path_hash exists.
        path            NVARCHAR(MAX) NOT NULL,
        path_hash       VARBINARY(32) NOT NULL,
        depth           INT           NOT NULL,
        -- BIT, not a boolean: it cannot stand alone in a WHERE clause and
        -- cannot be SELECTed as the result of a comparison. See bus_coverage.
        is_leaf         BIT           NOT NULL CONSTRAINT df_topic_is_leaf DEFAULT 0,
        value_type_guid BINARY(16)        NULL,
        first_seen_at   DATETIME2(6)  NOT NULL,
        last_seen_at    DATETIME2(6)  NOT NULL,
        delta_count     BIGINT        NOT NULL CONSTRAINT df_topic_delta_count DEFAULT 0,
        CONSTRAINT pk_bus_topic PRIMARY KEY (topic_guid),
        CONSTRAINT uq_topic_path UNIQUE (path_hash),
        CONSTRAINT fk_topic_parent   FOREIGN KEY (parent_guid)     REFERENCES dbo.bus_topic (topic_guid),
        CONSTRAINT fk_topic_identity FOREIGN KEY (topic_guid)      REFERENCES dbo.bus_identity (guid),
        CONSTRAINT fk_topic_vtype    FOREIGN KEY (value_type_guid) REFERENCES dbo.bus_type (type_guid)
    );
    CREATE INDEX idx_topic_parent ON dbo.bus_topic (parent_guid, segment);
END
GO

-- ------------------------------------------------------------------ deltas --
-- The fact table: ONE ROW PER CHANGE.
IF OBJECT_ID('dbo.bus_delta', 'U') IS NULL
BEGIN
    CREATE TABLE dbo.bus_delta (
        delta_guid      BINARY(16)    NOT NULL,
        session_guid    BINARY(16)    NOT NULL,
        topic_guid      BINARY(16)    NOT NULL,
        observed_at     DATETIME2(6)  NOT NULL,
        prev_value      NVARCHAR(MAX)     NULL,
        value           NVARCHAR(MAX)     NULL,
        -- FLOAT(53) is SQL Server's spelling of IEEE 754 binary64 — the same
        -- storage as MariaDB DOUBLE and Postgres DOUBLE PRECISION.
        value_num       FLOAT(53)         NULL,
        -- SQL Server has no JSON TYPE (through 2022): JSON is NVARCHAR(MAX)
        -- with an ISJSON() check. Same as MariaDB in substance; unlike Postgres,
        -- which stores parsed JSONB and can index inside it. Queries that reach
        -- INTO the payload are Postgres-only and must not be written into
        -- anything the three mirrors share.
        value_json      NVARCHAR(MAX)     NULL,
        value_type_guid BINARY(16)        NULL,
        value_hash      VARBINARY(32) NOT NULL,
        held_us         BIGINT            NULL,
        qos             TINYINT       NOT NULL CONSTRAINT df_delta_qos      DEFAULT 0,
        retained        BIT           NOT NULL CONSTRAINT df_delta_retained DEFAULT 0,
        bus             NVARCHAR(16)  NOT NULL,
        CONSTRAINT pk_bus_delta PRIMARY KEY (delta_guid),
        CONSTRAINT ck_delta_json CHECK (value_json IS NULL OR ISJSON(value_json) = 1),
        CONSTRAINT fk_delta_topic    FOREIGN KEY (topic_guid)      REFERENCES dbo.bus_topic (topic_guid),
        CONSTRAINT fk_delta_session  FOREIGN KEY (session_guid)    REFERENCES dbo.bus_session (session_guid),
        CONSTRAINT fk_delta_identity FOREIGN KEY (delta_guid)      REFERENCES dbo.bus_identity (guid),
        CONSTRAINT fk_delta_vtype    FOREIGN KEY (value_type_guid) REFERENCES dbo.bus_type (type_guid)
    );
    CREATE INDEX idx_delta_topic_time ON dbo.bus_delta (topic_guid, observed_at);
    CREATE INDEX idx_delta_time       ON dbo.bus_delta (observed_at);
    CREATE INDEX idx_delta_session    ON dbo.bus_delta (session_guid);
END
GO

-- ------------------------------------------------------------------- views --
-- The bus as it stands now. ROW_NUMBER() where Postgres says DISTINCT ON and
-- MariaDB uses a correlated subquery with LIMIT 1: T-SQL has neither, and its
-- TOP cannot be correlated the way MariaDB's LIMIT can.
CREATE OR ALTER VIEW dbo.bus_now AS
SELECT  t.path AS topic, t.depth,
        r.value, r.value_num, r.observed_at, r.held_us, r.bus, r.retained
FROM    (
            SELECT d.*,
                   ROW_NUMBER() OVER (PARTITION BY d.topic_guid
                                      ORDER BY d.observed_at DESC, d.delta_guid DESC) AS rn
            FROM   dbo.bus_delta d
        ) r
JOIN    dbo.bus_topic t ON t.topic_guid = r.topic_guid
WHERE   r.rn = 1;
GO

-- Where the capture was blind.
--
-- still_open is a CASE, not the bare `ended_at IS NULL` the other two mirrors
-- write: SQL Server has no boolean expression in a SELECT list — a predicate
-- lives only in WHERE/JOIN/CHECK — so the same fact costs an explicit CASE and
-- comes back as BIT rather than as a true boolean.
CREATE OR ALTER VIEW dbo.bus_coverage AS
SELECT  session_guid, listener, vendor, broker_host, broker_port, bus,
        started_at,
        COALESCE(ended_at, heartbeat_at) AS covered_to,
        CASE WHEN ended_at IS NULL THEN CAST(1 AS BIT) ELSE CAST(0 AS BIT) END AS still_open,
        end_reason
FROM    dbo.bus_session;
GO
