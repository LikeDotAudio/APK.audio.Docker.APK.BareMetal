#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""A launcher may not report a stale-clear it could not perform.

Owns `rust.py`'s `_scan_for_binary()` and `clear_stale()` -- the pair deciding
whether an orchestrator from a previous run still holds 127.0.0.1:8000, and the
answer that had no name in a list of PIDs: REFUSED.

`rust.py` grants cap_net_raw to the binary it is about to launch, and a process
that execs a capability-carrying file is NON-DUMPABLE: the kernel gates
/proc/<pid>/exe behind CAP_SYS_PTRACE. The grant blinds the check that made it.
EACCES was counted as "somebody else's process", so the clear reported success
against a pid that had held the port for four days. PLAN-286.01.

MUST NOT need root, or touch a process it did not start. `sudo -n setcap` is
unavailable on an ordinary bench, so non-dumpability is produced the way the
kernel produces it for such an exec -- prctl(PR_SET_DUMPABLE, 0) in a child that
has already exec'd. Same ptrace_may_access denial, same EACCES, no privilege.
"""

import errno
import importlib.util
import os
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

# `rust.py` became `Baremetal:Manager/cargo_workspace.py` on 2026-09-04. The
# pair this file owns -- `_scan_for_binary()` and `clear_stale()` -- moved with
# it unchanged; only the module's address changed.
BM = Path(__file__).resolve().parent.parent / "Baremetal:Manager"
spec = importlib.util.spec_from_file_location("apk_rust_py", BM / "cargo_workspace.py")
rust = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rust)

failures = []


def check(label, condition, detail=""):
    if condition:
        print(f"  ok    {label}")
    else:
        print(f"  FAIL  {label}{(' — ' + detail) if detail else ''}")
        failures.append(label)


# --- a child whose /proc/<pid>/exe is a known path, dumpable or not -----------
#
# The interpreter is COPIED rather than symlinked: /proc/<pid>/exe resolves to
# the inode actually executing, and a symlink would resolve back to the system
# python, which is the identity of half the processes on this bench.
CHILD = (
    "import ctypes,sys,time\n"
    "if {dumpable} == 0: ctypes.CDLL(None).prctl(4, 0, 0, 0, 0)\n"  # PR_SET_DUMPABLE
    "sys.stdout.write('up\\n'); sys.stdout.flush()\n"
    "time.sleep(300)\n"
)

spawned = []


def spawn(binary, dumpable, relative=False):
    argv0 = "./" + os.path.basename(binary) if relative else str(binary)
    p = subprocess.Popen([argv0, "-c", CHILD.format(dumpable=int(dumpable))],
                         cwd=os.path.dirname(binary), stdout=subprocess.PIPE, text=True)
    spawned.append(p)
    if p.stdout.readline().strip() != "up":
        raise SystemExit(f"child under {binary} never came up")
    return p


def readable(pid):
    try:
        os.readlink(f"/proc/{pid}/exe")
        return True
    except OSError as e:
        return e.errno not in (errno.EACCES, errno.EPERM)


workdir = tempfile.mkdtemp(prefix="apk-stale-clear-")
try:
    # Two DIFFERENT binaries: the one being cleared, and a bystander that must
    # not be swept up by the corroboration the refused case has to fall back on.
    ours = os.path.join(workdir, "apkaudio-orchestrator")
    theirs = os.path.join(workdir, "apkaudio-komand")
    shutil.copy2(sys.executable, ours)
    shutil.copy2(sys.executable, theirs)

    logged = []
    def log(event, details=None):
        logged.append((event, details or {}))

    # --- nothing running: the ordinary first launch of the day ---------------
    scan = rust._scan_for_binary(ours)
    check("with nothing running the scan is available", scan.available)
    check("with nothing running no pid is claimed", scan.running == [], str(scan.running))
    check("with nothing running nothing is opaque", scan.opaque == [], str(scan.opaque))
    logged.clear()
    check("a first launch is cleared to proceed", rust.clear_stale(ours, "svc", log) is True)
    check("a first launch logs nothing", logged == [], str(logged))

    # --- a DUMPABLE process: the case that already worked --------------------
    plain = spawn(ours, dumpable=True)
    check("a dumpable child is identifiable at all", readable(plain.pid))
    scan = rust._scan_for_binary(ours)
    check("a dumpable child is resolved by /proc/<pid>/exe",
          plain.pid in scan.running, f"running={scan.running} opaque={scan.opaque}")
    plain.send_signal(signal.SIGKILL)
    plain.wait()

    # --- a NON-DUMPABLE process: the whole point of this file ----------------
    blind = spawn(ours, dumpable=False)
    check("the capability-shaped child really is unidentifiable",
          not readable(blind.pid),
          "prctl(PR_SET_DUMPABLE,0) did not deny /proc/<pid>/exe on this kernel; "
          "the rest of this file proves nothing")
    scan = rust._scan_for_binary(ours)
    check("a refused pid is NOT reported as confirmed running",
          blind.pid not in scan.running, str(scan.running))
    check("a refused pid reaches the caller as opaque",
          blind.pid in scan.opaque,
          f"running={scan.running} opaque={scan.opaque} — "
          "EACCES was swallowed as 'not ours', which is the defect")

    logged.clear()
    check("clear_stale REFUSES the launch when it could not look",
          rust.clear_stale(ours, "apkaudio-orchestrator", log) is False)
    check("and says so out loud, naming the pid",
          any(e == "STALE_CLEAR_BLIND" and blind.pid in d.get("pids", [])
              for e, d in logged), str(logged))
    check("and does not also claim a clear",
          not any(e == "STALE_CLEARED" for e, d in logged), str(logged))

    # --- the bystander: a refusal is narrowed, not a blanket -----------------
    #
    # 279 of 523 pids on this bench refuse identification -- almost all of them
    # kernel threads and root daemons. A launcher that refused on any of those
    # would never launch again, and one that killed on any of those is the
    # over-match the whole `_scan_for_binary` header is about.
    other = spawn(theirs, dumpable=False)
    scan = rust._scan_for_binary(ours)
    check("a different binary's refused pid is not a candidate for this one",
          other.pid not in scan.opaque and other.pid not in scan.running,
          f"opaque={scan.opaque}")
    check("the host's other 270-odd refused pids do not become candidates",
          scan.opaque == [blind.pid], f"opaque={scan.opaque}")
    scan = rust._scan_for_binary(theirs)
    check("and the bystander IS a candidate for its own binary",
          other.pid in scan.opaque, f"opaque={scan.opaque}")
    other.send_signal(signal.SIGKILL)
    other.wait()
    blind.send_signal(signal.SIGKILL)
    blind.wait()

    # --- a SECOND CHECKOUT: an absolute argv[0] elsewhere is excluded --------
    #
    # `comm` is a basename, and every checkout of this repository has a binary
    # with that basename. Confirming on `comm` alone refuses to launch because
    # somebody else's tree has a service up, which is a launcher reaching into
    # another working copy all over again -- the exact hazard, inverted.
    elsewhere = os.path.join(workdir, "second-checkout", "apkaudio-orchestrator")
    os.makedirs(os.path.dirname(elsewhere))
    shutil.copy2(sys.executable, elsewhere)
    far = spawn(elsewhere, dumpable=False)
    scan = rust._scan_for_binary(ours)
    check("a same-named refused pid launched absolutely from another tree is excluded",
          far.pid not in scan.opaque, f"opaque={scan.opaque}")

    # --- but a RELATIVE argv[0] proves nothing and stays a candidate ---------
    #
    # rig_up.sh starts `./target/debug/apkaudio-orchestrator`. Reading argv[0]
    # as a mismatch there is the under-match of 2026-08-30, when the launcher
    # booted into the port conflict it exists to prevent.
    near = spawn(ours, dumpable=False, relative=True)
    scan = rust._scan_for_binary(ours)
    check("a relatively-launched refused pid is still a candidate",
          near.pid in scan.opaque, f"opaque={scan.opaque}")
finally:
    for p in spawned:
        if p.poll() is None:
            p.send_signal(signal.SIGKILL)
            p.wait()
    shutil.rmtree(workdir, ignore_errors=True)

print()
if failures:
    print(f"stale clear: {len(failures)} assertion(s) failed")
    sys.exit(1)
print("stale clear: a refusal reaches the caller, and the caller does not launch")
