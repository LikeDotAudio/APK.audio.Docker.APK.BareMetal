#!/usr/bin/env bash
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
# Can the tables be reached?
#
# Answers that in stages, so a failure says WHICH stage failed rather than just
# "could not connect" -- the four causes look identical from the outside and
# have completely different fixes:
#
#   1 config    the APK_SQL_* variables are set
#   2 DNS       the host resolves
#   3 socket    the port is open (cPanel Remote MySQL must allow your IP)
#   4 auth      the credentials are accepted
#   5 schema    the five tables and two views exist
#   6 integrity every GUID resolves and both trees walk
#
# Reads the SAME variable names as the GitHub secrets and apply-schema.sh.
# Locally:  set -a; . .env; set +a; ./test-connection.sh
#
# Read-only. It writes nothing and is safe against a live capture.
set -uo pipefail
cd "$(dirname "$0")"
RC=0
ok()   { printf '  \033[32m✓\033[0m %s\n' "$*"; }
bad()  { printf '  \033[31m✗\033[0m %s\n' "$*"; RC=1; }
note() { printf '    \033[2m%s\033[0m\n' "$*"; }
stage(){ printf '\n\033[1m%s\033[0m\n' "$*"; }

stage "1 · configuration"
VENDOR="${APK_SQL_VENDOR:-mariadb}"
# No credentials at all is "not configured here", not "broken". Say SKIPPED and
# exit clean -- a bench without the secrets should not report a red connection
# it was never asked to make. A PARTIAL set is still a failure, because that is
# a misconfiguration rather than an absence.
if [ -z "${APK_SQL_HOST:-}${APK_SQL_USER:-}${APK_SQL_PASSWORD:-}${APK_SQL_DATABASE:-}" ]; then
  printf '  \033[2m— skipped: no APK_SQL_* credentials in the environment\033[0m\n'
  printf '    set -a; . .env; set +a   (or supply the GitHub secrets)\n'
  exit 0
fi
for v in APK_SQL_HOST APK_SQL_DATABASE APK_SQL_USER APK_SQL_PASSWORD; do
  [ -n "${!v:-}" ] && ok "$v set" || { bad "$v is not set"; }
done
[ $RC = 0 ] || { echo; echo "  Set them, or: set -a; . .env; set +a"; exit 1; }
case "$VENDOR" in
  mariadb)  PORT="${APK_SQL_PORT:-3306}" ;;
  postgres) PORT="${APK_SQL_PORT:-5432}" ;;
  mssql)    PORT="${APK_SQL_PORT:-1433}" ;;
  *) bad "APK_SQL_VENDOR=$VENDOR (expected mariadb|postgres|mssql)"; exit 1 ;;
esac
ok "vendor $VENDOR, port $PORT"

stage "2 · DNS"
if getent hosts "$APK_SQL_HOST" >/dev/null 2>&1; then
  ok "$APK_SQL_HOST → $(getent hosts "$APK_SQL_HOST" | awk '{print $1}' | head -1)"
else bad "$APK_SQL_HOST does not resolve"; exit 1; fi

stage "3 · socket"
if timeout 8 bash -c "cat < /dev/null > /dev/tcp/$APK_SQL_HOST/$PORT" 2>/dev/null; then
  ok "port $PORT open"
else
  bad "port $PORT closed or filtered"
  note "On cPanel this is almost always Remote MySQL: the host allows only"
  note "listed client addresses. Add this machine's public IP there."
  note "Public IP: $(timeout 8 curl -s https://api.ipify.org 2>/dev/null || echo unknown)"
  exit 1
fi

stage "4 · authentication"
case "$VENDOR" in
  mariadb)
    CNF=$(mktemp); chmod 600 "$CNF"; trap 'rm -f "$CNF"' EXIT
    printf '[client]\nhost=%s\nport=%s\nuser=%s\npassword=%s\n' \
      "$APK_SQL_HOST" "$PORT" "$APK_SQL_USER" "$APK_SQL_PASSWORD" > "$CNF"
    Q() { mariadb --defaults-extra-file="$CNF" "$APK_SQL_DATABASE" -N -B -e "$1" 2>&1 | grep -v '^mysql: \[Warning\]'; }
    ;;
  postgres) Q() { PGPASSWORD="$APK_SQL_PASSWORD" psql -h "$APK_SQL_HOST" -p "$PORT" -U "$APK_SQL_USER" -d "$APK_SQL_DATABASE" -t -A -F$'\t' -c "$1" 2>&1; } ;;
  mssql)    Q() { SQLCMDPASSWORD="$APK_SQL_PASSWORD" sqlcmd -S "$APK_SQL_HOST,$PORT" -U "$APK_SQL_USER" -d "$APK_SQL_DATABASE" -h-1 -W -s$'\t' -Q "SET NOCOUNT ON; $1" 2>&1; } ;;
esac
WHO=$(Q "SELECT 1")
if [ "$(printf '%s' "$WHO" | head -1)" = "1" ]; then
  ok "authenticated as $APK_SQL_USER"
  note "server: $(Q 'SELECT VERSION()' 2>/dev/null | head -1)"
else
  bad "authentication failed"
  note "$(printf '%s' "$WHO" | head -2)"
  note "cPanel spells the USER with dashes and the DATABASE with underscores."
  exit 1
fi

stage "5 · schema"
for t in bus_type bus_identity bus_session bus_topic bus_delta; do
  N=$(Q "SELECT COUNT(*) FROM $t" 2>/dev/null | head -1 | tr -d ' \r')
  if [ -n "$N" ] && [ "$N" -ge 0 ] 2>/dev/null; then ok "$t — $N rows"; else bad "$t missing (run ./apply-schema.sh)"; fi
done
for v in bus_now bus_coverage; do
  Q "SELECT COUNT(*) FROM $v" >/dev/null 2>&1 && ok "$v (view)" || bad "$v missing"
done

stage "6 · integrity"
ORPHAN=$(Q "SELECT COUNT(*) FROM bus_delta d LEFT JOIN bus_identity i ON i.guid=d.delta_guid WHERE i.guid IS NULL" 2>/dev/null | head -1 | tr -d ' \r')
[ "${ORPHAN:-0}" = "0" ] && ok "every delta GUID resolves in bus_identity" || bad "$ORPHAN delta GUIDs unresolvable"
BROKEN=$(Q "SELECT COUNT(*) FROM bus_topic c LEFT JOIN bus_topic p ON p.topic_guid=c.parent_guid WHERE c.parent_guid IS NOT NULL AND p.topic_guid IS NULL" 2>/dev/null | head -1 | tr -d ' \r')
[ "${BROKEN:-0}" = "0" ] && ok "topic tree walks — no dangling parent pointers" || bad "$BROKEN broken parent pointers"

stage "result"
[ $RC = 0 ] && echo "  the tables can be reached." || echo "  SOMETHING IS WRONG — see above."
exit $RC
