#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🧩 Does the shared database's schema list cover everything its dependants ask for?

`apkaudio` is ONE database serving TWO stacks. The set of schemas it needs is the
union of what its dependants query, and until this file that union was asserted
in exactly one place — the `$SCHEMAS` array inside `apply-schema.php`, baked into
an image — and verified only by STARTING the containers. Nothing static knew it.

That is the class behind PLAN-999.01, which was the second instance: the Rust
`Broker-SqlCapture` opens its session against this database and exits 1 while
`bus_type` is missing, nothing on the `up` path applied `delta-capture`, and both
times somebody "fixed" it with a hand-apply that the next volume threw away. The
fix gave `schema-init` an `expect` list. It closed the defect, not the class: a
THIRD stack that queries a table nobody added to `$SCHEMAS` fails the same way,
at runtime, in a restart loop, against a database that can never satisfy it.

So this reads the SQL that each dependant actually executes, off disk, with no
Docker and no database, and refuses three disagreements:

  1. a dependant queries a table no `$SCHEMAS` entry promises  (the class);
  2. an `expect` entry names an object its own schema file does not create
     (the promise outruns the file — delete a table from the .sql and this
     is what goes red);
  3. `$SCHEMAS` names an in-image path no `COPY` in `Dockerfile.php` puts
     there (the PHP catches this at runtime with exit 2 — but only if run).

WHAT IT DOES NOT DO. It does not compare the three vendor mirrors: the
mariadb/postgres/mssql parity check already exists, one directory up, as
`check-mirror-parity.py` (lane `sql-mirrors`) with `verify-mirrors.sh` as its
deep half. A second one here would be a fourth copy of one rule. PLAN-1001.01.

    python3 test/check-schema-union.py             # names any gap, exits 1
    python3 test/check-schema-union.py --list      # print what it parsed
    python3 test/check-schema-union.py --self-test # prove it can still go red

A THIRD STACK JOINS BY ADDING A ROW TO `DEPENDANTS` BELOW, beside its row in
`$SCHEMAS`. That is the whole registration, and forgetting one half is what this
file exists to catch.
"""

import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO_ROOT = os.path.abspath(os.path.join(HERE, "..", "..", "..", "..", ".."))

APPLY_SCHEMA = "APK:DOCKERS/Server:Storage:SQL database/SRC/api/bin/apply-schema.php"
DOCKERFILE = "APK:DOCKERS/Server:Storage:SQL database/Docker/Dockerfile.php"

# Every container that opens a session against `apkaudio`. `lang` picks the
# comment syntax to strip before the SQL is read out of the string literals;
# `roots` are directories, walked for `suffix`.
DEPENDANTS = (
    {
        "name": "Broker-SqlCapture (Protocol-sql)",
        "roots": ("APK:DOCKERS/APK:BareMetal/SRC/Protocol/Protocol-sql/src",),
        "suffix": ".rs",
        "lang": "rust",
    },
    {
        "name": "Scanalyzer Web_Front API (public/api)",
        "roots": ("APK:DOCKERS/APK:audio:WebPortal/SRC/APK:Softapps/SCAN/Web_Front/public/api",),
        "suffix": ".php",
        "lang": "php",
    },
    {
        "name": "APK:API PHP tier (api/)",
        "roots": ("APK:DOCKERS/Server:Storage:SQL database/SRC/api",),
        "suffix": ".php",
        "lang": "php",
    },
)

# ---------------------------------------------------------------------------
# Parsing. Every function below takes TEXT, never a path, so --self-test can
# hand it a mutated copy and prove the assertions still fire.
# ---------------------------------------------------------------------------

# The same two spellings check-mirror-parity.py normalises, minus the vendor
# dialects: this side only ever reads the mariadb file `$SCHEMAS` points at.
_CREATE_TABLE = re.compile(
    r"CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?[`\"]?(\w+)[`\"]?\s*\(", re.I)
_CREATE_VIEW = re.compile(
    r"CREATE\s+(?:OR\s+REPLACE\s+)?VIEW\s+[`\"]?(\w+)[`\"]?", re.I)

# One `array( 'label' => …, 'path' => …, 'expect' => array(…) )` entry.
_SCHEMA_ENTRY = re.compile(
    r"'label'\s*=>\s*'([^']+)'.*?"
    r"'path'\s*=>\s*'([^']+)'.*?"
    r"'expect'\s*=>\s*array\(([^)]*)\)", re.S)
_QUOTED = re.compile(r"'([^']+)'")

# COPY in both spellings: the JSON form every path with a colon in it must use,
# and the bare shell form.
_COPY_JSON = re.compile(r'^COPY\s+\[\s*"((?:[^"\\]|\\.)*)"\s*,\s*"((?:[^"\\]|\\.)*)"\s*\]', re.M)
_COPY_BARE = re.compile(r"^COPY\s+(?!\[)(\S+)\s+(\S+)\s*$", re.M)

# A table name is read only out of a string literal that carries a SQL verb —
# help text saying "load APK_SQL_* from an env file" is not a query, and a log
# line saying "seeded from bus_now" is not one either. Both are in this tree.
_LITERAL = {
    "rust": re.compile(r'"(?:[^"\\]|\\.)*"', re.S),
    "php": re.compile(r"""('(?:[^'\\]|\\.)*'|"(?:[^"\\]|\\.)*")""", re.S),
}
_SQL_VERB = re.compile(r"\b(?:SELECT|INSERT|UPDATE|DELETE|REPLACE)\b", re.I)
# The negative lookbehind is `ON DUPLICATE KEY UPDATE <column>`, which names a
# COLUMN in every INSERT in the Web_Front API and would otherwise read as a table.
_TABLE_REF = re.compile(
    r"(?<!KEY )\b(?:FROM|INTO|UPDATE|JOIN)\s+[`\"]?([A-Za-z_][A-Za-z0-9_.]*)[`\"]?", re.I)
_BLOCK_COMMENT = re.compile(r"/\*.*?\*/", re.S)


def strip_comments(text, lang):
    """Drop what a comment says, so only what the code EXECUTES is read."""
    text = _BLOCK_COMMENT.sub(" ", text)
    if lang == "rust":
        return "\n".join(l for l in text.splitlines() if not l.lstrip().startswith("//"))
    # `(^|\s)` before the marker so an `https://host` inside a string survives.
    return "\n".join(re.sub(r"(^|\s)(//|#).*$", "", l) for l in text.splitlines())


def created_objects(sql):
    """The tables and views a schema file actually creates."""
    return set(_CREATE_TABLE.findall(sql)) | set(_CREATE_VIEW.findall(sql))


def parse_schemas(php):
    """`$SCHEMAS`, as [(label, in-image path, expected objects)]."""
    body = php.split("$SCHEMAS", 1)[-1]
    return [(label, path, set(_QUOTED.findall(expect)))
            for label, path, expect in _SCHEMA_ENTRY.findall(body)]


def parse_copies(dockerfile):
    """{destination in the image: source in the build context}."""
    return {dst: src for src, dst in
            _COPY_JSON.findall(dockerfile) + _COPY_BARE.findall(dockerfile)}


def required_tables(text, lang):
    """The tables a dependant's own SQL names. Qualified names are engine
    catalogs — `information_schema.TABLES` is not this database's to create."""
    found = set()
    for literal in _LITERAL[lang].findall(strip_comments(text, lang)):
        if _SQL_VERB.search(literal):
            found |= {t for t in _TABLE_REF.findall(literal) if "." not in t}
    return found


# ---------------------------------------------------------------------------
# The audit itself: pure, over text that is already read.
# ---------------------------------------------------------------------------

def audit(php, dockerfile, schema_texts, dependant_tables):
    """schema_texts: {in-image path: sql}. dependant_tables: {name: {table}}.
    Returns a list of failures — empty means the union holds."""
    problems = []
    schemas = parse_schemas(php)
    if not schemas:
        return ["$SCHEMAS could not be parsed out of apply-schema.php at all"]

    copies = parse_copies(dockerfile)
    promised, present = set(), set()
    for label, path, expect in schemas:
        promised |= expect
        if path not in copies:
            problems.append(
                f"{label}: $SCHEMAS names {path}, which no COPY in Dockerfile.php "
                f"puts in the image")
        sql = schema_texts.get(path)
        if sql is None:
            problems.append(f"{label}: {path} has no source file on disk to read")
            continue
        made = created_objects(sql)
        present |= made
        for missing in sorted(expect - made):
            problems.append(
                f"{label}: expect names `{missing}`, which {path} does not create")

    for name, wanted in sorted(dependant_tables.items()):
        for missing in sorted(wanted - promised):
            problems.append(
                f"{name} queries `{missing}`, which no $SCHEMAS entry promises — "
                f"it would fail at runtime, against a database that never gains it")
        for missing in sorted((wanted & promised) - present):
            problems.append(
                f"{name} queries `{missing}`, which is promised but created by no "
                f"schema file")
    return problems


# ---------------------------------------------------------------------------

def read(rel):
    with open(os.path.join(REPO_ROOT, rel), encoding="utf-8", errors="replace") as fh:
        return fh.read()


def gather():
    """Read every input once. Returns (php, dockerfile, schema_texts, tables)."""
    php = read(APPLY_SCHEMA)
    dockerfile = read(DOCKERFILE)
    copies = parse_copies(dockerfile)

    schema_texts = {}
    for _label, path, _expect in parse_schemas(php):
        src = copies.get(path)
        if src and os.path.isfile(os.path.join(REPO_ROOT, src)):
            schema_texts[path] = read(src)

    tables = {}
    for dep in DEPENDANTS:
        found = set()
        for root in dep["roots"]:
            for dirpath, _dirs, files in os.walk(os.path.join(REPO_ROOT, root)):
                for name in files:
                    if name.endswith(dep["suffix"]):
                        with open(os.path.join(dirpath, name),
                                  encoding="utf-8", errors="replace") as fh:
                            found |= required_tables(fh.read(), dep["lang"])
        tables[dep["name"]] = found
    return php, dockerfile, schema_texts, tables


def self_test(php, dockerfile, schema_texts, tables):
    """A gate that cannot go red is not one. Two mutations, in memory, neither
    touching the tree: delete a table from the schema file that promises it, and
    delete a promise a dependant depends on. Both must be caught."""
    failures = []
    label, path, expect = parse_schemas(php)[-1]
    victim = sorted(created_objects(schema_texts[path]))[0]

    # Rename rather than excise: the point is an object the file no longer
    # creates, and a view is renamed by the same edit as a table.
    cut = re.sub(r"(CREATE\s+(?:TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?|(?:OR\s+REPLACE\s+)?VIEW\s+))"
                 + victim + r"\b", r"\1zzz_gone", schema_texts[path], flags=re.I)
    if cut == schema_texts[path]:
        failures.append(f"self-test could not remove `{victim}` from {path}")
    elif not audit(php, dockerfile, dict(schema_texts, **{path: cut}), tables):
        failures.append(f"deleting `{victim}` from {path} was not caught")

    wanted = sorted(set().union(*tables.values()) & expect)
    if not wanted:
        failures.append(f"no dependant depends on {label}, so the promise cannot be tested")
    else:
        dropped = php.replace("'" + wanted[0] + "'", "'zzz_gone'", 1)
        if dropped == php:
            failures.append(f"self-test could not drop `{wanted[0]}` from $SCHEMAS")
        elif not audit(dropped, dockerfile, schema_texts, tables):
            failures.append(f"dropping `{wanted[0]}` from $SCHEMAS was not caught")

    for line in failures:
        print("  ✗ self-test: " + line)
    if not failures:
        print(f"  self-test: caught a deleted `{victim}` and a dropped "
              f"`{wanted[0]}` — this gate can still go red.")
    return not failures


def main():
    php, dockerfile, schema_texts, tables = gather()

    if "--list" in sys.argv:
        for label, path, expect in parse_schemas(php):
            made = created_objects(schema_texts.get(path, ""))
            print(f"  {label:14s} {path}")
            print(f"    expect  {' '.join(sorted(expect))}")
            print(f"    creates {' '.join(sorted(made))}")
        for name, wanted in sorted(tables.items()):
            print(f"  {name}")
            print(f"    queries {' '.join(sorted(wanted)) or '(nothing)'}")
        return 0

    if "--self-test" in sys.argv and not self_test(php, dockerfile, schema_texts, tables):
        return 1

    problems = audit(php, dockerfile, schema_texts, tables)
    for line in problems:
        print("  ✗ " + line)
    if problems:
        print(f"  {len(problems)} schema-union failure(s). A row in $SCHEMAS, never a "
              f"`docker exec` — a hand-apply does not survive the next volume.")
        return 1

    covered = sum(len(t) for t in tables.values())
    print(f"  schema union holds: {len(parse_schemas(php))} schemas, "
          f"{len(DEPENDANTS)} dependants, {covered} table references covered.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
