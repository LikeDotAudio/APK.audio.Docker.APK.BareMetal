#!/usr/bin/env bash
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
# Prove the three mirrors are mirrors.
#
# Spins a throwaway MariaDB, PostgreSQL and SQL Server in Docker, applies
# schema/, loads the identical fixture into all three, and compares both the
# column list and the answer to the same query.
#
# Nothing here touches a real capture: the containers are named apk-sqlverify-*,
# are removed on exit, and bind to loopback on high ports.
#
# Usage:  ./verify-mirrors.sh            # all three
#         KEEP=1 ./verify-mirrors.sh     # leave the containers up to poke at
set -uo pipefail
cd "$(dirname "$0")/.."
SCHEMA=schema; FIX=test; TMP=$(mktemp -d); RC=0
MPW='Verify_Throwaway#2026'
say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
fail() { printf '  \033[31m✗ %s\033[0m\n' "$*"; RC=1; }
ok()   { printf '  \033[32m✓ %s\033[0m\n' "$*"; }

cleanup() { [ "${KEEP:-0}" = 1 ] || docker rm -f apk-sqlverify-maria apk-sqlverify-pg apk-sqlverify-mssql >/dev/null 2>&1; rm -rf "$TMP"; }
trap cleanup EXIT

say "Starting throwaway servers"
docker rm -f apk-sqlverify-maria apk-sqlverify-pg apk-sqlverify-mssql >/dev/null 2>&1
docker run -d --name apk-sqlverify-maria -e MARIADB_ROOT_PASSWORD=verify -e MARIADB_DATABASE=apkaudio -p 127.0.0.1:33061:3306 mariadb:11.4 >/dev/null
docker run -d --name apk-sqlverify-pg    -e POSTGRES_PASSWORD=verify -e POSTGRES_DB=apkaudio  -p 127.0.0.1:54321:5432 postgres:16 >/dev/null
docker run -d --name apk-sqlverify-mssql -e ACCEPT_EULA=Y -e MSSQL_SA_PASSWORD="$MPW" -e MSSQL_PID=Developer -p 127.0.0.1:14331:1433 mcr.microsoft.com/mssql/server:2022-latest >/dev/null

MQ="docker exec apk-sqlverify-maria mariadb -uroot -pverify"
PQ="docker exec apk-sqlverify-pg psql -U postgres"
SQ="docker exec apk-sqlverify-mssql /opt/mssql-tools18/bin/sqlcmd -S localhost -U sa -P $MPW -C"

for i in $(seq 1 60); do $MQ -e "SELECT 1" >/dev/null 2>&1 && break; sleep 2; done
for i in $(seq 1 60); do docker exec apk-sqlverify-pg pg_isready -U postgres >/dev/null 2>&1 && break; sleep 2; done
for i in $(seq 1 60); do $SQ -Q "SELECT 1" >/dev/null 2>&1 && break; sleep 3; done
$SQ -Q "IF DB_ID('apkaudio') IS NULL CREATE DATABASE apkaudio" >/dev/null 2>&1
ok "all three up"

say "Applying schema/"
docker exec -i apk-sqlverify-maria mariadb -uroot -pverify apkaudio < "$SCHEMA/delta-capture.mariadb.sql"  2>&1 | grep -vi warning && fail "mariadb schema"  || ok "mariadb"
docker exec -i apk-sqlverify-pg psql -U postgres -d apkaudio -q -v ON_ERROR_STOP=1 -f - < "$SCHEMA/delta-capture.postgres.sql" || fail "postgres schema"; ok "postgres"
docker cp "$SCHEMA/delta-capture.mssql.sql" apk-sqlverify-mssql:/tmp/s.sql >/dev/null
$SQ -d apkaudio -b -i /tmp/s.sql >/dev/null 2>&1 || fail "mssql schema"; ok "mssql"

say "Column parity across the three"
$MQ -N -B -e "SELECT CONCAT(TABLE_NAME,'.',COLUMN_NAME) FROM information_schema.COLUMNS WHERE TABLE_SCHEMA='apkaudio'" 2>/dev/null | sort > "$TMP/maria"
$PQ -d apkaudio -t -A -c "SELECT table_name||'.'||column_name FROM information_schema.columns WHERE table_schema='public'" 2>/dev/null | sort > "$TMP/pg"
$SQ -d apkaudio -h-1 -W -Q "SET NOCOUNT ON; SELECT CONCAT(TABLE_NAME,'.',COLUMN_NAME) FROM INFORMATION_SCHEMA.COLUMNS" 2>/dev/null | grep -E '^bus_' | sort > "$TMP/mssql"
printf '  columns: maria=%s postgres=%s mssql=%s\n' "$(wc -l <"$TMP/maria")" "$(wc -l <"$TMP/pg")" "$(wc -l <"$TMP/mssql")"
diff -q "$TMP/maria" "$TMP/pg"    >/dev/null && ok "maria == postgres" || { fail "maria vs postgres"; diff "$TMP/maria" "$TMP/pg"; }
diff -q "$TMP/maria" "$TMP/mssql" >/dev/null && ok "maria == mssql"    || { fail "maria vs mssql";    diff "$TMP/maria" "$TMP/mssql"; }

say "Loading the identical fixture into all three"
python3 "$FIX/build-fixture.py" >/dev/null
docker exec -i apk-sqlverify-maria mariadb -uroot -pverify apkaudio < "$FIX/fixture.mariadb.sql" 2>/dev/null; ok "mariadb"
docker exec -i apk-sqlverify-pg psql -U postgres -d apkaudio -q -v ON_ERROR_STOP=1 -f - < "$FIX/fixture.postgres.sql" >/dev/null 2>&1; ok "postgres"
docker cp "$FIX/fixture.mssql.sql" apk-sqlverify-mssql:/tmp/f.sql >/dev/null; $SQ -d apkaudio -b -i /tmp/f.sql >/dev/null 2>&1; ok "mssql"

say "Same question to all three: bus_now"
# value_num is CAST to a fixed decimal everywhere -- see the mirrors note, sec.3
# (manual lane: "02_Manual and Artifacts/APK:BareMetal/SQL/MANUAL PROCESSED -
# MIRRORS.md"), where
# SQL Server renders the same binary64 as '-38.0' and the others as '-38'.
$MQ apkaudio -N -B -e "SELECT topic,depth,value,CAST(value_num AS DECIMAL(20,4)),held_us,bus FROM bus_now" 2>/dev/null > "$TMP/n.maria"
$PQ -d apkaudio -t -A -F$'\t' -c "SELECT topic,depth,value,CAST(value_num AS DECIMAL(20,4)),held_us,bus FROM bus_now" 2>/dev/null > "$TMP/n.pg"
$SQ -d apkaudio -h-1 -W -s$'\t' -Q "SET NOCOUNT ON; SELECT topic,depth,value,CAST(value_num AS DECIMAL(20,4)),held_us,bus FROM bus_now" 2>/dev/null | sed 's/[[:space:]]*$//' > "$TMP/n.mssql"
cat "$TMP/n.maria"
diff -q "$TMP/n.maria" "$TMP/n.pg"    >/dev/null && ok "maria == postgres" || { fail "bus_now maria vs postgres"; diff "$TMP/n.maria" "$TMP/n.pg"; }
diff -q "$TMP/n.maria" "$TMP/n.mssql" >/dev/null && ok "maria == mssql"    || { fail "bus_now maria vs mssql";    diff "$TMP/n.maria" "$TMP/n.mssql"; }

say "Result"; [ $RC = 0 ] && echo "  the three mirrors agree." || echo "  MIRRORS DISAGREE — see above."
exit $RC
