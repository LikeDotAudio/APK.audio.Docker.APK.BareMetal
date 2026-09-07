# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
# The one place `backend/Core`'s Python importers get `matrix_log` from.
#
# Owns: resolving the logging call, and nothing else. It re-exports the real
# `oaLogging.Methods.matrix_gate.matrix_log` when that package is importable and
# a no-op with the same signature when it is not.
#
# Why this file exists: `oaLogging` is not in this repository and never has been
# — `git log --all -- '*oaLogging*'` is empty. It belongs to the Thick desktop
# app these importers were lifted out of. Five files here imported it at module
# scope, so every one of them raised ModuleNotFoundError on import, which is why
# `oaFileImportCSV/Tests` could not be collected at all and no lane could run
# them. `PythonAudioConsoleElements/mock_init.py` solves the same problem with a
# `sys.meta_path` hook; this is the same admission written down once.
#
# Must not: become a logger. If logging is wanted here, wire a real one — do not
# grow this fallback into an implementation, or the missing package stops being
# visible.
#
# The signature is fixed by the seven call sites:
#     matrix_log(surface, subsystem, function, message, level)

try:
    from oaLogging.Methods.matrix_gate import matrix_log

    LOGGING_BACKEND = "oaLogging"
except ImportError:
    LOGGING_BACKEND = "none"

    # Inline comment: Logic for matrix_log
    def matrix_log(surface, subsystem, function, message, level):
        """No-op stand-in. See LOGGING_BACKEND to tell which one you have."""
        return None


__all__ = ["matrix_log", "LOGGING_BACKEND"]
