# `secrets/` — and why it is empty

**Nothing is read from this directory, and nothing should be put in it.**

Every credential the SQL tooling needs comes from the environment, under the
same names as the GitHub repository secrets, so one command works unchanged on
a bench and in a workflow:

| Variable | Meaning |
|---|---|
| `APK_SQL_VENDOR` | `mariadb` · `postgres` · `mssql` (default `mariadb`) |
| `APK_SQL_HOST` | hostname |
| `APK_SQL_PORT` | default per vendor |
| `APK_SQL_DATABASE` | database name |
| `APK_SQL_USER` | login |
| `APK_SQL_PASSWORD` | password |

Locally: `set -a; . .env; set +a` from the repository root.
`apply-schema.sh` states the same table, and it is the authority.

## Why the password never becomes an argument

`apply-schema.sh` passes the password through the environment or a mode-600
option file, never on the command line — arguments are visible in `ps` to every
user on the box. A file dropped in here would be a third mechanism, with none
of that care and no code reading it.

## Why the folder survives at all

It predates the environment-variable posture and an empty directory named
`secrets` is an invitation, which is the whole reason this file exists. The
`.gitignore` beside it ignores everything except this README, so a credential
dropped here by habit cannot be committed by accident — but it would still be
sitting unencrypted on the disk, so **do not**.

If you find yourself wanting a file here, the answer is `.env` in the repository
root, which is already ignored, or the GitHub secrets.
