# Secrets for the SQL delta capture

The capture reads its connection from the environment. The **same six names**
are used by `apply-schema.sh`, by the `apkaudio-sql` listener, and by the
GitHub repository secrets — so nothing has to be rewritten between a bench and a
workflow.

| Name | Example | In the repo? |
|---|---|---|
| `APK_SQL_VENDOR` | `mariadb` | ✅ set |
| `APK_SQL_HOST` | the cPanel MySQL host | ⛔ **not set yet** |
| `APK_SQL_PORT` | `3306` | ✅ set |
| `APK_SQL_DATABASE` | `tandapho_apk_dot_audio` | ✅ set |
| `APK_SQL_USER` | `tandapho_apk-dot-audio` | ✅ set |
| `APK_SQL_PASSWORD` | — | ✅ set |

## The dash/underscore trap

cPanel prefixes both, and it does **not** transliterate them the same way:

    user     tandapho_apk-dot-audio     ← dashes
    database tandapho_apk_dot_audio     ← underscores

They differ by two characters in the middle and are otherwise identical. A
connection built by copying one and editing it will fail with a permissions
error that reads like a privilege problem and is a typo.

## Setting or rotating one

    gh secret set APK_SQL_HOST --repo LikeDotAudio/APK.audio

`gh` reads the value from stdin when the terminal is not a TTY, so prefer
piping a file to it over `--body`, which puts the secret in your shell history
and in `ps`.

## Where credentials must never go

Not in `APK_BareMetal/backend/ComProtocols/apkaudio-sql/config.ini`. The
orchestrator publishes every protocol `config.ini` **retained** to
`APK.audio/System/Protocols/<name>/config`, so anything written there is
readable by anything that can subscribe to the broker. That file carries host,
port and database — which the Protocols window needs to display — and no user
and no password.
