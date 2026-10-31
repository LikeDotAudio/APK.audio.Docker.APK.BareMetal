#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🧩 Does the shared database's schema list cover everything its dependants ask for?

`apkaudio` is ONE database serving TWO stacks. The set of schemas it needs is the
union of what its dependants query, and that union is asserted in exactly one
place — the `.sql` files `Dockerfile.node` COPYs into the directory that
`SRC/tools/apply-schemas.sh` (SQL-Schema-Init's entrypoint) applies — and is
verified there only by STARTING the containers. Nothing static knew it.

THE APPLIER THAT RUNS, NOT THE ONE THAT USED TO. This gate read `$SCHEMAS` out
of `apply-schema.php` and the COPYs out of `Dockerfile.php` long after the
Galera cluster moved schema-init onto `sql-cluster-node:local` and
`apply-schemas.sh`; nothing ran the PHP any more, so the gate guarded a list
nobody applied (LOOSE-schema-union-applier). It now reads the applier's own
`SCHEMA_DIR`, the node image's COPYs into it, and proves from the compose file
that some service built on that image runs the applier as its entrypoint.

That is the class behind PLAN-999.01, which was the second instance: the Rust
`Broker-SqlCapture` opens its session against this database and exits 1 while
`bus_type` is missing, nothing on the `up` path applied `delta-capture`, and both
times somebody "fixed" it with a hand-apply that the next volume threw away. The
fix gave `schema-init` an `expect` list. It closed the defect, not the class: a
THIRD stack that queries a table no applied schema creates fails the same way,
at runtime, in a restart loop, against a database that can never satisfy it.

So this reads the SQL that each dependant actually executes, off disk, with no
Docker and no database, and refuses three disagreements:

  1. a dependant queries a table no applied schema file creates  (the class —
     delete a table from the .sql, or a COPY from Dockerfile.node, and this is
     what goes red). The applier reads its expected objects out of the files,
     so what a file creates IS its promise; there is no second list to compare;
  2. the applier is not what runs: no compose service built on the node image
     has it as its entrypoint, or the node image does not COPY it in;
  3. the applier's `SCHEMA_DIR` holds no COPYed `.sql`, or a COPY's source is
     not on disk (the build would fail — but only if run).

WHAT IT DOES NOT DO. It does not compare the three vendor mirrors: the
mariadb/postgres/mssql parity check already exists, one directory up, as
`check-mirror-parity.py` (lane `sql-mirrors`) with `verify-mirrors.sh` as its
deep half. A second one here would be a fourth copy of one rule. PLAN-1001.01.

    python3 test/check-schema-union.py             # names any gap, exits 1
    python3 test/check-schema-union.py --list      # print what it parsed
    python3 test/check-schema-union.py --self-test # prove it can still go red

A THIRD STACK JOINS BY BEING IN A COMPOSE FILE. The dependant set is DERIVED —
every `docker-compose*.yml` under `PODS/` is walked, and a service
carrying `SCAN_DB_*` or `APK_SQL_*` credentials is a client by construction. It
was a hand-written tuple until PLAN-1001.02, which was this file's own defect one
level up: a container nobody had typed in was queried by nobody here, so its
tables were never counted and this gate printed `schema union holds` while
saying nothing at all about it.

WHAT IS STILL WRITTEN DOWN IS THE HALF NOTHING DECLARES: which source tree holds
an image's SQL. `SOURCE_ROOTS` is that map, keyed by image because two services
can run one — and an image that reaches the database and is missing from it is a
FAILURE here, named, not a silent pass. So registration is one half now, and
forgetting it is loud.
"""

import importlib.util
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def _checkout_root(start):
    """The tree that holds `PODS/`, walking up from `start`.

    IT WAS FIVE `..` HOPS AND IT WAS OFF BY ONE. The 2026-09-06 split moved
    every stack's sources under `<stack>/SRC/`, which put this file one
    directory deeper, and five hops then landed on `APK:DOCKERS/` itself --
    every path below resolved to `APK:DOCKERS/APK:DOCKERS/...` and the checker
    died on its first `open()` rather than reporting anything. A marker cannot
    be off by one; a count is off by one every time the tree moves.
    `PODS` is the marker because every path this file reads is under it.
    It was `APK:PODS` until that root was renamed and the checker refused to
    run at all (LOOSE-schema-union-root); `PODS/POD.database` is required too,
    so a stray `PODS` directory higher up is not mistaken for the checkout.
    """
    directory = start
    while True:
        if os.path.isdir(os.path.join(directory, "PODS", "POD.database")):
            return directory
        parent = os.path.dirname(directory)
        if parent == directory:
            return None
        directory = parent


def _sibling(name, attribute):
    """One attribute out of a sibling script whose filename is not an identifier.

    `check-mirror-parity.py` carries hyphens, so it cannot be `import`ed by
    name. It is loaded by path instead of being copied: its `parse_text` is the
    one reader in this repository that knows what a column declaration looks
    like in a CREATE TABLE, and a second copy here would be the drift both
    scripts exist to catch.
    """
    path = os.path.join(HERE, name)
    spec = importlib.util.spec_from_file_location(name.replace("-", "_")[:-3], path)
    if spec is None or spec.loader is None:              # pragma: no cover
        sys.exit(f"check-schema-union: cannot load {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return getattr(module, attribute)


parse_columns = _sibling("check-mirror-parity.py", "parse_text")


REPO_ROOT = _checkout_root(HERE)
if REPO_ROOT is None:                                     # pragma: no cover
    sys.exit("check-schema-union: no PODS/POD.database/ above " + HERE
             + " — this is not a checkout of this repository.")

# WHAT SQL-Schema-Init RUNS, read rather than assumed: the applier script, the
# image that carries it and the schema files, and the compose file that names
# the applier as a service's entrypoint (LOOSE-schema-union-applier).
APPLIER = "PODS/POD.database/DATABASE.server.SQL/SRC/tools/apply-schemas.sh"
DOCKERFILE = "PODS/POD.database/DATABASE.server.SQL/Docker/Dockerfile.node"
CLUSTER_COMPOSE = "PODS/POD.database/DATABASE.server.SQL/Docker/docker-compose.yml"

DOCKERS = "PODS"

# WHO REACHES THE DATABASE IS DERIVED, NOT LISTED. This was a tuple of three
# hand-written entries, and that was the same defect one level up from the one
# this file was written to catch: a container that opens a session against
# `apkaudio` and is never added to the tuple is queried by nobody here, so its
# tables are never counted, the union it widens is never checked, and this gate
# prints `schema union holds` while saying nothing at all about it. Registration
# was two halves -- a schema COPY and a row here -- and forgetting the
# second half was silent. PLAN-1001.02.
#
# THE CREDENTIALS ARE THE EVIDENCE. A container that opens a session has to be
# told WHERE and WHO, and this bench spells that two ways and only two: the PHP
# tier's `SCAN_DB_*` and the Rust capture's `APK_SQL_*`. A service carrying
# either is a client by construction, whatever it is called and whatever stack
# it lives in.
CREDENTIAL = re.compile(r"^\s*(?:SCAN_DB|APK_SQL)_[A-Z0-9_]+\s*:", re.M)

# The database's service name on the compose network — what a client resolves.
# A service that only WAITS for it is a weaker signal and gets its own bucket
# below, because `depends_on` is startup order and order is not a session.
# `sql-proxy` since the Galera cluster replaced the single `mariadb` service
# (`mariadb` survives only as a network alias, which no `depends_on` can name).
DB_SERVICE = "sql-proxy"

# WHAT THE SQL IS IN, keyed by IMAGE rather than by service, because the SQL
# lives in an image and two services can run the same one (the cluster's
# `sql-node-*`, `sql-schema` and `sql-backup` all run `sql-cluster-node:local`). `lang` picks the comment syntax to strip
# before the SQL is read out of the string literals; `roots` are directories, walked for `suffix`.
#
# This is the half of the old tuple that could NOT be derived — nothing in a
# compose file says which directory holds a service's queries — and it is the
# only half left. An image that reaches the database and is missing from here is
# a failure, not a pass; `audit` says so by name.
SOURCE_ROOTS = {
    "broker-sqlcapture:local": {
        "name": "Broker-SqlCapture (Protocol-sql)",
        # Its own repository since the plugins became stacks: PLUGIN.SQL/SRC.
        "roots": (DOCKERS + "/POD.THICK/PLUGINS/PLUGIN.SQL/SRC/src",),
        "suffix": ".rs",
        "lang": "rust",
    },
    "storage-php:local": {
        "name": "Storage-PHP (DATABASE.server.SQL/SRC/db-browser)",
        "roots": (DOCKERS + "/POD.database/DATABASE.server.SQL/SRC/db-browser",),
        "suffix": ".php",
        "lang": "php",
    },
    # Scanalyzer's corpus endpoints left storage-php for their own stack
    # (PLAN-3424.01); its Dockerfile COPYs exactly this directory.
    "scanalyzer-api:local": {
        "name": "Scanalyzer-API (SCANALYZER.Like.audio/Web_Front/public/api)",
        "roots": (DOCKERS + "/POD.THIN/Softapps/SCANALYZER_SUITE/SCANALYZER.Like.audio/Web_Front/public/api",),
        "suffix": ".php",
        "lang": "php",
    },
}

# THE SERVICES THAT WAIT FOR THE DATABASE AND DO NOT TALK TO IT. `depends_on`
# alone must not be read as a session or this gate demands a source tree for
# nginx; but it must not be read as nothing either, or a fourth stack whose
# credentials arrive from an `env_file` slips past `CREDENTIAL` unseen. So an
# ordering-only service has to be named HERE, with the reason, and one that is
# in neither map is the hole this plan is about.
NOT_CLIENTS = {
    "storage-portal:local":
        "nginx. It serves the static portal and proxies /api to storage-php:local; "
        "it is handed no credentials and opens no session. Its `depends_on: mariadb` "
        "is startup order only, and the compose file says so in a comment.",
}

# ---------------------------------------------------------------------------
# Parsing. Every function below takes TEXT, never a path, so --self-test can
# hand it a mutated copy and prove the assertions still fire.
# ---------------------------------------------------------------------------

# The same two spellings check-mirror-parity.py normalises, minus the vendor
# dialects: this side only ever reads the mariadb files the applier applies.
_CREATE_TABLE = re.compile(
    r"CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?[`\"]?(\w+)[`\"]?\s*\(", re.I)
_CREATE_VIEW = re.compile(
    r"CREATE\s+(?:OR\s+REPLACE\s+)?VIEW\s+[`\"]?(\w+)[`\"]?", re.I)

# `SCHEMA_DIR=/opt/apk/schema` in the applier, and the glob it applies.
_SCHEMA_DIR = re.compile(r'^\s*SCHEMA_DIR=["\']?([^"\'\s#]+)', re.M)
_SCHEMA_GLOB = re.compile(r'"\$SCHEMA_DIR"/\*\.sql|\$\{?SCHEMA_DIR\}?/\*\.sql')
_ENTRYPOINT = re.compile(r"^\s*entrypoint:\s*(.+)$", re.M)
_DOCKERFILE_KEY = re.compile(r"^\s*dockerfile:\s*[\"']?([^\"'\s#]+)", re.M)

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


_SERVICE_KEY = re.compile(r"^(\s+)([A-Za-z0-9][\w.-]*):\s*$")
_IMAGE = re.compile(r"^\s*image:\s*[\"']?([^\"'\s#]+)", re.M)


def parse_services(compose):
    """{service name: the text of its block} out of the top-level `services:`.

    BY INDENTATION, NOT BY PyYAML, and the reason is on disk: the macvlan
    override carries `ports: !override`, a custom tag `safe_load` refuses
    outright, so the one file most likely to hide a new client is the one a
    YAML reader cannot open. Nothing below needs the document as data — it
    needs the TEXT of each service, which is what the two regexes above read.
    This is the same trade `staleness.sh` states for the same reason.
    """
    services, name, indent, block = {}, None, None, []
    inside = False
    for line in compose.splitlines():
        if not inside:
            inside = line.rstrip() == "services:"
            continue
        if line.strip() and not line[0].isspace() and not line.lstrip().startswith("#"):
            break                                  # the next top-level key ends the map
        match = _SERVICE_KEY.match(line)
        if match and (indent is None or len(match.group(1)) == indent):
            indent = len(match.group(1))
            if name:
                services[name] = "\n".join(block)
            name, block = match.group(2), []
            continue
        if name is not None:
            block.append(line)
    if name:
        services[name] = "\n".join(block)
    return services


def waits_for_database(block):
    """True if this service's `depends_on` names the database service."""
    body = block.split("depends_on:", 1)
    if len(body) == 1:
        return False
    # Only the depends_on sub-block: the next key at its own indent ends it, and
    # `mariadb` appears as an env VALUE elsewhere in the same service.
    lines = body[1].splitlines()
    depth = None
    for line in lines:
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        here = len(line) - len(line.lstrip())
        if depth is None:
            depth = here
        elif here < depth:
            break
        if re.match(r"^\s*-?\s*" + DB_SERVICE + r"\s*:?\s*$", line):
            return True
    return False


def dependants(composes):
    """Who reaches the database, read off every compose file in the tree.

    Returns (clients, ordered_only), each {image: [<stack>/<service>, ...]}.
    A service that declares credentials and no image is keyed by its own
    address, so it lands in neither map and `audit` names it — which is the
    right answer for a client nothing can trace to a source tree.
    """
    clients, ordered = {}, {}
    for rel, text in sorted(composes.items()):
        stack = rel.split("/")[1]
        for service, block in parse_services(text).items():
            found = _IMAGE.search(block)
            where = f"{stack}/{service}"
            key = found.group(1) if found else where
            if CREDENTIAL.search(block):
                clients.setdefault(key, []).append(where)
            elif waits_for_database(block):
                ordered.setdefault(key, []).append(where)
    return clients, ordered


def created_objects(sql):
    """The tables and views a schema file actually creates."""
    return set(_CREATE_TABLE.findall(sql)) | set(_CREATE_VIEW.findall(sql))


def schema_dir(applier):
    """The directory the applier globs `*.sql` out of, or None if it does not."""
    found = _SCHEMA_DIR.search(applier)
    if not found or not _SCHEMA_GLOB.search(applier):
        return None
    return found.group(1).rstrip("/")


def parse_schemas(applier, dockerfile):
    """What the applier applies, as [(label, in-image path, source path)]:
    every `.sql` the node image COPYs into the applier's SCHEMA_DIR, in the
    name order the applier's glob walks them. Label = basename minus `.sql`,
    the applier's own label."""
    where = schema_dir(applier)
    if where is None:
        return []
    return sorted((os.path.basename(dst)[:-4], dst, src)
                  for dst, src in parse_copies(dockerfile).items()
                  if os.path.dirname(dst.rstrip("/")) == where and dst.endswith(".sql"))


def node_image(compose, dockerfile_rel):
    """The image tag compose builds from `dockerfile_rel`, or None."""
    name = os.path.basename(dockerfile_rel)
    for match in _DOCKERFILE_KEY.finditer(compose):
        if os.path.basename(match.group(1)) != name:
            continue
        image = _IMAGE.search(compose, match.end())
        if image:
            return image.group(1)
    return None


def applier_runners(compose, image, applier_path):
    """Services of `compose` on `image` whose entrypoint names `applier_path`."""
    found = []
    for service, block in parse_services(compose).items():
        img = _IMAGE.search(block)
        entry = _ENTRYPOINT.search(block)
        if img and img.group(1) == image and entry and applier_path in entry.group(1):
            found.append(service)
    return found


def parse_copies(dockerfile):
    """{destination in the image: source in the build context}."""
    return {dst: src for src, dst in
            _COPY_JSON.findall(dockerfile) + _COPY_BARE.findall(dockerfile)}


# `INSERT INTO <table> ( ... )` -- the table, then its column list. Anchored on
# the column list that FOLLOWS THE TABLE NAME, so the `VALUES (...)` group two
# tokens later is not mistaken for one.
_INSERT_COLUMNS = re.compile(
    r"INSERT\s+INTO\s+[`\"]?(\w+)[`\"]?\s*\(([^)]*)\)", re.I)
# Rust wraps a long SQL literal with a trailing backslash, so the captured
# string carries `\` + newline + indentation in the middle of the column list.
_CONTINUED = re.compile(r"\\\s*\n\s*")


def required_columns(text, lang):
    """{table: {column}} for every `INSERT INTO t (a, b, c)` this code executes.

    THE INSERT FORM ONLY, AND THAT IS A DECISION RATHER THAN A FIRST STEP.
    An INSERT column list is unambiguous: every name in it is a column of that
    one table, spelled out, in one place. A SELECT list is not -- `SELECT *`
    names nothing, `SELECT COUNT(*) AS n` names a result and not a column, and a
    join puts two tables' columns in one list with no way to tell from the text
    which came from where. An assertion that cannot be made honestly is declared
    UNMADE here rather than guessed at: `--list` prints what is covered, and a
    reader who wants a SELECT checked writes the INSERT-shaped truth down or
    accepts that this gate is silent about it. PLAN-1001.03.

    It is also where the damage is. The capture WRITES through these lists on
    every flush; a renamed column here is an exception thrown per batch against
    a database that will never satisfy it.
    """
    found = {}
    for literal in _LITERAL[lang].findall(strip_comments(text, lang)):
        if not _SQL_VERB.search(literal):
            continue
        for table, columns in _INSERT_COLUMNS.findall(_CONTINUED.sub(" ", literal)):
            names = {c.strip().strip('`"') for c in columns.split(",")}
            names = {c for c in names if re.fullmatch(r"\w+", c or "")}
            if names:
                found.setdefault(table, set()).update(names)
    return found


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

def audit(applier, dockerfile, compose, schema_texts, dependant_tables, clients=(),
          ordered=(), dependant_columns=None):
    """schema_texts: {in-image path: sql}. dependant_tables: {name: {table}}.
    dependant_columns: {name: {table: {column}}} — the INSERT lists.
    clients / ordered: what `dependants()` read off the compose files.
    Returns a list of failures — empty means the union holds."""
    problems = []
    # THE REGISTRY IS CHECKED BEFORE THE UNION IS. An image that reaches the
    # database and maps to no source tree makes every line below vacuous for it:
    # nothing reads its SQL, so nothing can find it querying a table no applied
    # schema creates, and the summary would count it as covered by saying
    # nothing about it.
    for image, where in sorted(dict(clients).items()):
        seen = ", ".join(where)
        if image in SOURCE_ROOTS:
            continue
        if image in NOT_CLIENTS:
            problems.append(
                f"{image} ({seen}) is registered as a non-client, and it carries "
                f"database credentials — one of the two is wrong")
            continue
        problems.append(
            f"{image} ({seen}) opens a session against the database and no source "
            f"root is mapped to it — its queries are read by nobody, so the union "
            f"it widens is never checked and this gate would pass in silence")
    for image, where in sorted(dict(ordered).items()):
        if image in SOURCE_ROOTS or image in NOT_CLIENTS:
            continue
        problems.append(
            f"{image} ({', '.join(where)}) waits on `{DB_SERVICE}` and is in neither "
            f"SOURCE_ROOTS nor NOT_CLIENTS — say which it is: a client whose SQL "
            f"lives in a tree, or a service that only waits, and why")
    # THE APPLIER MUST BE WHAT RUNS. A list nobody applies is the defect this
    # file was retargeted for (LOOSE-schema-union-applier): every check below
    # is vacuous unless a service on the node image runs the applier.
    copies = parse_copies(dockerfile)
    in_image = [dst for dst, src in copies.items() if src == APPLIER]
    image = node_image(compose, DOCKERFILE)
    if not in_image:
        problems.append(f"{os.path.basename(DOCKERFILE)} does not COPY {APPLIER} "
                        f"into the image — the applier this gate reads never ships")
    elif image is None:
        problems.append(f"no service in {CLUSTER_COMPOSE} is built from "
                        f"{os.path.basename(DOCKERFILE)}")
    elif not any(applier_runners(compose, image, dst) for dst in in_image):
        problems.append(
            f"no service on {image} has {in_image[0]} as its entrypoint — the "
            f"schemas this gate checks are applied by nothing on `up`")

    schemas = parse_schemas(applier, dockerfile)
    if not schemas:
        return problems + [
            f"{APPLIER} applies no COPYed .sql: either its SCHEMA_DIR/*.sql glob "
            f"could not be read, or {os.path.basename(DOCKERFILE)} COPYs nothing "
            f"into that directory"]

    # The applier reads each file's expected objects out of the file itself, so
    # what a file creates is exactly what it promises.
    promised = set()
    for label, path, src in schemas:
        sql = schema_texts.get(path)
        if sql is None:
            problems.append(f"{label}: {path} is COPYed from {src}, which is not on disk")
            continue
        made = created_objects(sql)
        if not made:
            problems.append(f"{label}: {path} creates no table or view at all")
        promised |= made

    for name, wanted in sorted(dependant_tables.items()):
        for missing in sorted(wanted - promised):
            problems.append(
                f"{name} queries `{missing}`, which no schema applied by "
                f"{os.path.basename(APPLIER)} creates — it would fail at runtime, "
                f"against a database that never gains it")

    # ONE NOTCH DOWN FROM THE TABLE. Everything above proves the TABLE a reader
    # names exists; `SELECT held_us FROM bus_now` and `SELECT nonsense FROM
    # bus_now` are the same statement to it. A column dropped or renamed in the
    # schema file therefore reached production as an exception thrown by a live
    # query, against a database that would never satisfy it, with every gate in
    # this repository green -- `check-mirror-parity.py` compares columns BETWEEN
    # the three vendor mirrors, so a column removed from all three at once is
    # drift-free and invisible. PLAN-1001.03.
    declared = {}
    for sql in schema_texts.values():
        for table, columns in parse_columns(sql)["tables"].items():
            declared.setdefault(table, set()).update(columns)
    for name, by_table in sorted((dependant_columns or {}).items()):
        for table, columns in sorted(by_table.items()):
            if table not in declared:
                continue          # the table half above already said so, once
            for missing in sorted(columns - declared[table]):
                problems.append(
                    f"{name} writes `{table}.{missing}`, which no schema file "
                    f"declares on `{table}` — the INSERT would throw on every "
                    f"flush against a database that can never gain the column")
    return problems


# ---------------------------------------------------------------------------

def read(rel):
    with open(os.path.join(REPO_ROOT, rel), encoding="utf-8", errors="replace") as fh:
        return fh.read()


def read_composes():
    """{repository-relative path: text} for every compose file in the tree.

    WALKED, NOT LISTED, for the reason the dependant set is derived at all: a
    stack that arrives with its own compose file is found here by construction,
    and a list of compose files would be the same hand-written registry moved
    one directory up.
    """
    composes = {}
    for dirpath, _dirs, files in os.walk(os.path.join(REPO_ROOT, DOCKERS)):
        for name in files:
            if name.startswith("docker-compose") and name.endswith(".yml"):
                full = os.path.join(dirpath, name)
                composes[os.path.relpath(full, REPO_ROOT)] = read(
                    os.path.relpath(full, REPO_ROOT))
    return composes


def read_tables(clients):
    """({label: tables it names}, {label: {table: {column}}}) per client image.

    Both halves off one walk: the files are the same files, and reading them
    twice to answer two questions about the same string literals is a second
    pass bought for nothing.
    """
    tables, columns = {}, {}
    for image in sorted(clients):
        dep = SOURCE_ROOTS.get(image)
        if dep is None:
            continue                      # audit() names it; nothing to read
        found, wrote = set(), {}
        for root in dep["roots"]:
            absolute = os.path.join(REPO_ROOT, root)
            # A ROOT THAT IS NOT THERE IS A FAILURE, not an empty walk: the
            # Storage-PHP root was `SRC/api` for a release after it was renamed
            # `db-browser`, and this gate passed reading nothing.
            if not os.path.isdir(absolute):
                raise SystemExit(f"  ✗ {dep['name']}: source root {root} does not exist — repoint SOURCE_ROOTS")
            for dirpath, dirs, files in os.walk(absolute):
                # A service's own tests send deliberately bad SQL (`FROM t`,
                # `INTO OUTFILE`) to prove the gate refuses it; they are not
                # what the image runs against the schema.
                dirs[:] = [d for d in dirs if d not in ("tests", "test")]
                for name in files:
                    if not name.endswith(dep["suffix"]):
                        continue
                    with open(os.path.join(dirpath, name),
                              encoding="utf-8", errors="replace") as fh:
                        text = fh.read()
                    found |= required_tables(text, dep["lang"])
                    for table, cols in required_columns(text, dep["lang"]).items():
                        wrote.setdefault(table, set()).update(cols)
        tables[dep["name"]] = found
        columns[dep["name"]] = wrote
    return tables, columns


def gather():
    """Read every input once. Returns (applier, dockerfile, compose,
    schema_texts, tables, clients, ordered, columns)."""
    applier = read(APPLIER)
    dockerfile = read(DOCKERFILE)
    compose = read(CLUSTER_COMPOSE)

    schema_texts = {}
    for _label, path, src in parse_schemas(applier, dockerfile):
        if os.path.isfile(os.path.join(REPO_ROOT, src)):
            schema_texts[path] = read(src)

    clients, ordered = dependants(read_composes())
    tables, columns = read_tables(clients)
    return applier, dockerfile, compose, schema_texts, tables, clients, ordered, columns


# A service that reaches the database and maps to no source tree. Appended to a
# real compose file in memory — the credentials are the whole point, and the
# image name is one nothing in SOURCE_ROOTS or NOT_CLIENTS has ever heard of.
_INTRUDER = """
  zzz-selftest:
    image: zzz-selftest:local
    environment:
      SCAN_DB_HOST: mariadb
      SCAN_DB_NAME: apkaudio
"""


def self_test(applier, dockerfile, compose, schema_texts, tables, composes, clients,
              ordered, columns=None):
    """A gate that cannot go red is not one. Five mutations, in memory, none of
    them touching the tree: add a fourth stack that reaches the database and maps
    to nothing, delete a table a dependant queries from the schema file that
    creates it, drop the COPY that puts that schema in the image, take the
    applier out of the service that runs it, and rename a column a dependant
    INSERTs into. All five must be caught."""
    failures = []

    def red(applier_=applier, dockerfile_=dockerfile, compose_=compose,
            texts=schema_texts, clients_=clients, ordered_=ordered, cols=None):
        return bool(audit(applier_, dockerfile_, compose_, texts, tables,
                          clients_, ordered_, cols))

    # THE MUTATION THIS FILE WAS REWRITTEN FOR. Under the old hand-written
    # tuple this was not merely uncaught, it was unrepresentable: a container
    # nobody had typed in did not exist as far as this gate was concerned.
    # The compose file that declares the database itself — where a new client is
    # likeliest to be written, and the one file whose `services:` map is certain
    # to exist. Inserted at the TOP of that map rather than appended to the file:
    # every compose file here ends in `volumes:` or `networks:`, so an append
    # lands outside `services:` and would test nothing.
    target = sorted(rel for rel in composes
                    if re.search(r"^\s+" + DB_SERVICE + r":\s*$", composes[rel], re.M)
                    and "\nservices:" in composes[rel])[0]
    joined = dict(composes, **{
        target: composes[target].replace("\nservices:\n", "\nservices:\n" + _INTRUDER, 1)})
    intruders, intruder_ordered = dependants(joined)
    if "zzz-selftest:local" not in intruders:
        failures.append(f"a service with database credentials added to {target} "
                        f"was not read as a client at all")
    elif not red(clients_=intruders, ordered_=intruder_ordered):
        failures.append("a fourth stack reaching the database with no source root "
                        "mapped to it was not caught")

    # A TABLE SOME DEPENDANT QUERIES, and the schema that creates it: removing
    # an object nobody reads is, correctly, not a failure.
    queried = set().union(*tables.values()) if tables else set()
    victim = path = src = None
    for _label, p, s in parse_schemas(applier, dockerfile):
        hits = sorted(created_objects(schema_texts.get(p, "")) & queried)
        if hits:
            victim, path, src = hits[0], p, s
            break
    if victim is None:
        failures.append("no dependant queries any table an applied schema creates, "
                        "so the union cannot be tested")
    else:
        # Rename rather than excise: the point is an object the file no longer
        # creates, and a view is renamed by the same edit as a table.
        cut = re.sub(r"(CREATE\s+(?:TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?|(?:OR\s+REPLACE\s+)?VIEW\s+)[`\"]?)"
                     + victim + r"\b", r"\1zzz_gone", schema_texts[path], flags=re.I)
        if cut == schema_texts[path]:
            failures.append(f"self-test could not remove `{victim}` from {path}")
        elif not red(texts=dict(schema_texts, **{path: cut})):
            failures.append(f"deleting `{victim}` from {path} was not caught")

        # DROP THE COPY: the schema exists on disk and is never applied.
        dropped = "\n".join(l for l in dockerfile.splitlines()
                            if not (l.startswith("COPY") and path in l))
        if dropped == dockerfile:
            failures.append(f"self-test could not drop the COPY of {path}")
        elif not red(dockerfile_=dropped):
            failures.append(f"dropping the COPY of {path} from "
                            f"{os.path.basename(DOCKERFILE)} was not caught")

    # THE APPLIER RUNS NOWHERE — LOOSE-schema-union-applier in one edit: the
    # service keeps its name and its image and runs something else.
    benched = re.sub(r"(entrypoint:\s*\[?\s*\"?)[^\"\]\s]*apply-schemas\.sh",
                     r"\1/bin/true", compose)
    if benched == compose:
        failures.append(f"self-test could not take the applier out of {CLUSTER_COMPOSE}")
    elif not red(compose_=benched):
        failures.append("an applier no service runs was not caught")

    # RENAME A COLUMN THE CAPTURE WRITES THROUGH. The mutation PLAN-1001.03
    # names: it is invisible to `check-mirror-parity.py` (which compares the
    # three mirrors to each other, and one rename in the mariadb file is drift
    # it WOULD catch -- but a rename in all three at once is not), and it was
    # invisible here until the column half existed.
    renamed = None
    for name, by_table in sorted((columns or {}).items()):
        for table, cols in sorted(by_table.items()):
            for p, sql in schema_texts.items():
                on_file = parse_columns(sql)["tables"].get(table) or []
                shared = sorted(set(on_file) & cols)
                if shared:
                    renamed = (name, table, shared[0], p, sql)
                    break
            if renamed:
                break
        if renamed:
            break
    if renamed is None:
        failures.append("no dependant INSERTs into a column any schema file "
                        "declares, so the column half cannot be tested")
    else:
        name, table, column, p, sql = renamed
        cut = re.sub(r"(^\s*[`\"]?)" + column + r"([`\"]?\s+\S)",
                     r"\1zzz_gone\2", sql, count=1, flags=re.M)
        if cut == sql:
            failures.append(f"self-test could not rename `{table}.{column}` in {p}")
        elif not red(texts=dict(schema_texts, **{p: cut}), cols=columns):
            failures.append(f"renaming `{table}.{column}` in {p} — which "
                            f"{name} INSERTs into — was not caught")

    for line in failures:
        print("  ✗ self-test: " + line)
    if not failures:
        print(f"  self-test: caught an unmapped fourth stack, a deleted "
              f"`{victim}`, its schema's COPY dropped, an applier nothing runs "
              f"and a renamed `{renamed[1]}.{renamed[2]}` — this gate can still go red.")
    return not failures


def main():
    (applier, dockerfile, compose, schema_texts, tables, clients, ordered,
     columns) = gather()
    schemas = parse_schemas(applier, dockerfile)

    if "--list" in sys.argv:
        print(f"  applier {APPLIER}  →  {schema_dir(applier)}/*.sql")
        image = node_image(compose, DOCKERFILE)
        runners = [svc for dst, src in parse_copies(dockerfile).items() if src == APPLIER
                   for svc in applier_runners(compose, image, dst)]
        print(f"  run by  {', '.join(runners) or '(nothing)'} on {image}")
        for label, path, src in schemas:
            made = created_objects(schema_texts.get(path, ""))
            print(f"  {label:28s} {path}  ← {src}")
            print(f"    creates {' '.join(sorted(made))}")
        for image, where in sorted(clients.items()):
            print(f"  client  {image}  ← {', '.join(where)}")
        for image, where in sorted(ordered.items()):
            print(f"  waits   {image}  ← {', '.join(where)}")
        for name, wanted in sorted(tables.items()):
            print(f"  {name}")
            print(f"    queries {' '.join(sorted(wanted)) or '(nothing)'}")
            for table, cols in sorted(columns.get(name, {}).items()):
                print(f"    writes  {table}({', '.join(sorted(cols))})")
        # WHAT IS NOT ASSERTED, PRINTED WHERE WHAT IS ASSERTED IS. The column
        # half covers INSERT lists and nothing else: a SELECT list can be `*`,
        # an alias, or two tables' columns in one line with nothing in the text
        # to say which came from where. Declared unmade rather than guessed.
        print("  columns are checked for INSERT lists only — SELECT lists, "
              "`SELECT *` and computed aliases are NOT asserted")
        return 0

    if "--self-test" in sys.argv and not self_test(
            applier, dockerfile, compose, schema_texts, tables, read_composes(),
            clients, ordered, columns):
        return 1

    problems = audit(applier, dockerfile, compose, schema_texts, tables, clients,
                     ordered, columns)
    for line in problems:
        print("  ✗ " + line)
    if problems:
        print(f"  {len(problems)} schema-union failure(s). A COPY into the applier's "
              f"SCHEMA_DIR, never a `docker exec` — a hand-apply does not survive "
              f"the next volume.")
        return 1

    covered = sum(len(t) for t in tables.values())
    written = sum(len(c) for by_table in columns.values() for c in by_table.values())
    print(f"  schema union holds: {len(schemas)} schemas applied by "
          f"{os.path.basename(APPLIER)}, {len(clients)} dependant image(s) derived "
          f"from the compose files, {covered} table references and {written} "
          f"INSERT column(s) covered.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
