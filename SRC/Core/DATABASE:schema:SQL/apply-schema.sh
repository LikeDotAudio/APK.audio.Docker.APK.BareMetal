#!/usr/bin/env bash
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
# Apply the delta-capture schema to a real database.
#
# Reads its connection from the environment, using the SAME names as the GitHub
# repository secrets, so the identical command works on your machine and in a
# workflow with nothing changed:
#
#   APK_SQL_VENDOR    mariadb | postgres | mssql   (default: mariadb)
#   APK_SQL_HOST      hostname
#   APK_SQL_PORT      default per vendor
#   APK_SQL_DATABASE  database name
#   APK_SQL_USER      login
#   APK_SQL_PASSWORD  password
#
# Locally, `set -a; . .env; set +a` in the repo root will supply them.
#
# The password is never passed as a command-line argument -- it goes through the
# environment or a mode-600 option file, because arguments are visible in `ps`
# to every user on the box.
set -euo pipefail
cd "$(dirname "$0")"

VENDOR="${APK_SQL_VENDOR:-mariadb}"
HOST="${APK_SQL_HOST:?APK_SQL_HOST is not set}"
DB="${APK_SQL_DATABASE:?APK_SQL_DATABASE is not set}"
USER="${APK_SQL_USER:?APK_SQL_USER is not set}"
PASS="${APK_SQL_PASSWORD:?APK_SQL_PASSWORD is not set}"

case "$VENDOR" in
  mariadb)  PORT="${APK_SQL_PORT:-3306}" ;;
  postgres) PORT="${APK_SQL_PORT:-5432}" ;;
  mssql)    PORT="${APK_SQL_PORT:-1433}" ;;
  *) echo "unknown APK_SQL_VENDOR: $VENDOR (expected mariadb|postgres|mssql)" >&2; exit 2 ;;
esac

FILE="schema/delta-capture.${VENDOR}.sql"
[ -f "$FILE" ] || { echo "missing $FILE" >&2; exit 2; }

echo "Applying $FILE"
echo "  → ${VENDOR} ${USER}@${HOST}:${PORT}/${DB}"

case "$VENDOR" in
  mariadb)
    # A mode-600 defaults file, not --password= on the command line.
    CNF=$(mktemp); chmod 600 "$CNF"
    trap 'rm -f "$CNF"' EXIT
    printf '[client]\nuser=%s\npassword=%s\nhost=%s\nport=%s\n' "$USER" "$PASS" "$HOST" "$PORT" > "$CNF"
    mariadb --defaults-extra-file="$CNF" "$DB" < "$FILE"
    ;;
  postgres)
    PGPASSWORD="$PASS" psql -h "$HOST" -p "$PORT" -U "$USER" -d "$DB" \
      -v ON_ERROR_STOP=1 -f "$FILE"
    ;;
  mssql)
    SQLCMDPASSWORD="$PASS" sqlcmd -S "${HOST},${PORT}" -U "$USER" -d "$DB" -b -i "$FILE"
    ;;
esac

echo "Applied. Verify with:  ./test/verify-mirrors.sh   (throwaway containers, touches nothing real)"
