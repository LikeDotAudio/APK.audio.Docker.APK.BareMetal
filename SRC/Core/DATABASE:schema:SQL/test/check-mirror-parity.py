#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🪞 Do the three delta-capture schemas still say the same thing?

`verify-mirrors.sh` beside this file is the deep proof: it spins throwaway
MariaDB, PostgreSQL and SQL Server containers, applies all three schemas, loads
one fixture and asks all three the same question. It is also several minutes of
Docker, so it runs by hand or in CI and not on every commit.

That left the risk this file exists to close. Two of the three schemas have
**nowhere to run** -- cPanel offers MySQL/MariaDB and nothing else -- so
PostgreSQL and SQL Server are correct, proven, and homeless. The failure mode
for a homeless schema is not that it breaks; it is that it **decays**: MariaDB
gains a column, nobody remembers the other two, and the drift is invisible until
somebody needs one of them.

So this is the cheap half, run on every change to `schema/`: parse the three
files, extract what tables, columns, views and indexes each one declares, and
refuse a difference. No Docker, no network, ~20 ms. It cannot tell you the
schemas *work* -- that is what the container run is for -- but it can tell you,
today, that adding a column to one and not the others has happened.

    python3 test/check-mirror-parity.py           # names any drift, exits 1
    python3 test/check-mirror-parity.py --list    # print what it parsed

The keep-or-shelve decision behind maintaining three at all was taken on
2026-08-29 and is written up in the mirrors note -- filed in the manual lane as
`02_Manual and Artifacts/APK:BareMetal/SQL/MANUAL PROCESSED - MIRRORS.md` since
the 2026-08-29 doc migration: keep, and enforce parity. See
PLAN-03.02.
"""

import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SCHEMA = os.path.join(os.path.dirname(HERE), "schema")

ENGINES = {
    "mariadb": "delta-capture.mariadb.sql",
    "postgres": "delta-capture.postgres.sql",
    "mssql": "delta-capture.mssql.sql",
}

# T-SQL has no CREATE TABLE IF NOT EXISTS and qualifies with a schema, so the
# same table is written three ways. Everything below normalises to a bare name.
_CREATE_TABLE = re.compile(
    r"CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?(?:dbo\.)?[`\[\"]?(\w+)[`\]\"]?\s*\(",
    re.I)
# MariaDB writes `CREATE OR REPLACE VIEW`, T-SQL writes `CREATE OR ALTER VIEW`,
# PostgreSQL writes either. Three spellings of one statement.
_CREATE_VIEW = re.compile(
    r"CREATE\s+(?:OR\s+(?:REPLACE|ALTER)\s+)?VIEW\s+(?:dbo\.)?[`\[\"]?(\w+)[`\]\"]?", re.I)
_CREATE_INDEX = re.compile(
    r"CREATE\s+INDEX\s+(?:IF\s+NOT\s+EXISTS\s+)?[`\[\"]?(\w+)[`\]\"]?", re.I)
# MariaDB declares its secondary indexes INSIDE the table, as `KEY name (...)`,
# where the other two use a separate CREATE INDEX. Same index, same name, three
# syntaxes -- so both forms are collected and compared as one set.
_INLINE_KEY = re.compile(r"^\s*(?:KEY|INDEX)\s+[`\[\"]?(\w+)[`\]\"]?\s*\(", re.I)

# Lines inside a CREATE TABLE that declare something other than a column.
_NOT_A_COLUMN = re.compile(
    r"^\s*(PRIMARY\s+KEY|FOREIGN\s+KEY|UNIQUE|KEY|INDEX|CONSTRAINT|CHECK|"
    r"PERIOD|FULLTEXT|SPATIAL)\b", re.I)
_COLUMN = re.compile(r'^\s*[`\["]?(\w+)[`\]"]?\s+\S')


def parse(path):
    """`parse_text` for a file on disk. See below for what it returns."""
    return parse_text(open(path, encoding="utf-8").read())


def parse_text(text):
    """-> {'tables': {table: [columns]}, 'views': [...], 'indexes': [...]}

    A hand-rolled reader rather than a SQL parser on purpose: these three files
    are ours, they are 150-200 lines each, and a dependency for this would cost
    more than it saves. It is deliberately strict -- an unparseable CREATE TABLE
    shows up as a table with no columns, which fails parity loudly instead of
    passing quietly.

    TEXT AND NOT A PATH, because `check-schema-union.py` imports this function
    to answer "does the column this reader SELECTs exist" and its whole design
    is that every parsing function takes text, so its self-test can hand one a
    mutated copy and prove the assertion still fires. `parse` above is the same
    reader with the file opened for it, and it is what this script's own main
    calls. One parser, two callers -- a second column reader over the same three
    files is exactly the drift both scripts exist to catch. PLAN-1001.03.
    """
    # Strip line comments so a commented-out column is not counted.
    text = re.sub(r"--[^\n]*", "", text)

    indexes = set(_CREATE_INDEX.findall(text))
    out = {"tables": {}, "views": sorted(set(_CREATE_VIEW.findall(text))),
           "indexes": indexes}

    for match in _CREATE_TABLE.finditer(text):
        name = match.group(1)
        depth, i = 1, match.end()
        while i < len(text) and depth:
            if text[i] == "(":
                depth += 1
            elif text[i] == ")":
                depth -= 1
            i += 1
        body = text[match.end():i - 1]

        columns, nesting = [], 0
        for line in body.splitlines():
            # Only lines at the top level of the parenthesis declare columns;
            # a wrapped CHECK or a multi-column KEY can span several.
            if nesting == 0:
                inline = _INLINE_KEY.match(line)
                if inline:
                    indexes.add(inline.group(1))
                elif not _NOT_A_COLUMN.match(line):
                    found = _COLUMN.match(line)
                    if found:
                        columns.append(found.group(1))
            nesting += line.count("(") - line.count(")")
        out["tables"][name] = columns

    # UNIQUE constraints are NOT compared by name, and that is a decision rather
    # than an omission. MariaDB has to name one (`UNIQUE KEY uq_topic_path`);
    # PostgreSQL and SQL Server write `UNIQUE` on the column and let the server
    # name it. Three engines, one constraint, and only one of them has a name to
    # compare -- so comparing them by name would report drift on every run and
    # the check would be turned off. The columns they sit on are compared, which
    # is where a real divergence would show.
    out["indexes"] = sorted(n for n in indexes if not n.lower().startswith("uq_"))
    return out


def main():
    parsed = {}
    for engine, filename in ENGINES.items():
        path = os.path.join(SCHEMA, filename)
        if not os.path.isfile(path):
            print(f"❌ missing: {path}")
            return 1
        parsed[engine] = parse(path)

    if "--list" in sys.argv[1:]:
        for engine, schema in parsed.items():
            print(f"\n{engine}:")
            for table, columns in sorted(schema["tables"].items()):
                print(f"    {table:16} {', '.join(columns)}")
            print(f"    views:   {', '.join(schema['views'])}")
            print(f"    indexes: {', '.join(schema['indexes'])}")
        return 0

    reference = "mariadb"          # the one with a real deployment
    drift = []
    ref = parsed[reference]

    for engine in ("postgres", "mssql"):
        other = parsed[engine]
        for kind in ("views", "indexes"):
            missing = sorted(set(ref[kind]) - set(other[kind]))
            extra = sorted(set(other[kind]) - set(ref[kind]))
            for name in missing:
                drift.append(f"{kind[:-1]} {name!r} is in {reference} and not in {engine}")
            for name in extra:
                drift.append(f"{kind[:-1]} {name!r} is in {engine} and not in {reference}")

        missing_tables = sorted(set(ref["tables"]) - set(other["tables"]))
        extra_tables = sorted(set(other["tables"]) - set(ref["tables"]))
        for name in missing_tables:
            drift.append(f"table {name!r} is in {reference} and not in {engine}")
        for name in extra_tables:
            drift.append(f"table {name!r} is in {engine} and not in {reference}")

        for table in sorted(set(ref["tables"]) & set(other["tables"])):
            a, b = ref["tables"][table], other["tables"][table]
            for column in sorted(set(a) - set(b)):
                drift.append(f"{table}.{column} is in {reference} and not in {engine}")
            for column in sorted(set(b) - set(a)):
                drift.append(f"{table}.{column} is in {engine} and not in {reference}")
            if set(a) == set(b) and a != b:
                drift.append(f"{table}: same columns, different order - "
                             f"{reference}={a} {engine}={b}")

    tables = len(ref["tables"])
    columns = sum(len(c) for c in ref["tables"].values())
    if drift:
        print(f"❌ the three delta-capture schemas have drifted apart "
              f"({len(drift)} difference(s)):\n")
        for line in drift:
            print(f"    {line}")
        print("\n    Two of these three have nowhere to run, so nothing else will "
              "notice.\n    Fix the schema, not this check. See the mirrors note in the\n"
              "    manual lane, and PLAN-03.02.")
        return 1

    print(f"✅ mariadb, postgres and mssql declare the same {tables} tables, "
          f"{columns} columns,")
    print(f"   {len(ref['views'])} views and {len(ref['indexes'])} indexes.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
