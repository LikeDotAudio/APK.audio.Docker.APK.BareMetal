#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""A launcher may not report a stale-clear it could not perform.

Owns `rust.py`'s `_scan_for_binary()` and `clear_stale()` -- the pair deciding
whether an orchestrator from a previous run still holds its API port (APK_FRAMES_PORT), and the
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
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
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


def kill_after(proc, delay):
    """SIGKILL and REAP `proc` after `delay` seconds, from a background thread.

    Reaping matters as much as killing: a zombie still has a `/proc/<pid>`
    directory, so an unreaped child would look resident to the very check this
    is here to exercise.
    """
    def go():
        try:
            proc.send_signal(signal.SIGKILL)
            proc.wait()
        except OSError:
            pass
    timer = threading.Timer(delay, go)
    timer.daemon = True
    timer.start()
    return timer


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
    #
    # THE BASENAMES CARRY A RUN-UNIQUE TOKEN, AND THE TOKEN LIVES INSIDE THE
    # FIRST `_COMM_LEN` BYTES. `_could_be()` confirms a refused pid on `comm`,
    # which the kernel truncates to that length -- so a fixture binary literally
    # named `apkaudio-orchestrator` is indistinguishable, to the code under
    # test, from the real orchestrator this bench runs. It has uid 1000, it is
    # non-dumpable because it holds cap_net_raw, and rig_up.sh gives it a
    # relative argv[0], so all three narrowings pass it: the live service became
    # a candidate for the fixture's throwaway copy, and every assertion opening
    # "with nothing running" went red on the one bench where the service works.
    # Two concurrent runs of this file collided the same way. Observed
    # 2026-09-07 against pid 3403157. PLAN-606.01.
    #
    # The token is NOT a way of not looking at the host: the scan below still
    # walks every pid in /proc. It only stops the fixture from claiming a name
    # that something real already answers to.
    token = "apk" + secrets.token_hex(3)          # 9 bytes, well inside _COMM_LEN
    ours = os.path.join(workdir, token + "-orchestrator")
    theirs = os.path.join(workdir, token + "-komand")
    shutil.copy2(sys.executable, ours)
    shutil.copy2(sys.executable, theirs)

    def comm_of(path):
        """What the kernel will put in /proc/<pid>/comm for an exec of `path`."""
        return os.path.basename(path)[: rust._COMM_LEN]

    check("the two fixture binaries are still distinct after comm truncation",
          comm_of(ours) != comm_of(theirs),
          f"{comm_of(ours)!r} == {comm_of(theirs)!r}")
    check("and both are long enough to exercise the truncation at all",
          len(os.path.basename(ours)) > rust._COMM_LEN
          and len(os.path.basename(theirs)) > rust._COMM_LEN,
          f"_COMM_LEN={rust._COMM_LEN} names={os.path.basename(ours)!r},"
          f"{os.path.basename(theirs)!r} — shorten these and the kernel stops "
          "truncating, and `_could_be` stops being tested on the field it uses")
    check("and the run token survives truncation, which is what keeps it unique",
          token in comm_of(ours) and token in comm_of(theirs),
          f"{comm_of(ours)!r} {comm_of(theirs)!r} — a token past byte "
          f"{rust._COMM_LEN} is not there for `comm`, and the host's real "
          "orchestrator is a candidate again")

    logged = []
    def log(event, details=None):
        logged.append((event, details or {}))

    # --- nothing running: the ordinary first launch of the day ---------------
    scan = rust._scan_for_binary(ours)
    check("with nothing running the scan is available", scan.available)
    check("with nothing running no pid is claimed", scan.running == [], str(scan.running))
    # NOT a skip when something IS running. Nothing on this host may answer to
    # a name minted seconds ago, so a hit here is a real collision -- a leftover
    # child of a crashed run of this file, or a token that stopped being unique
    # -- and the rest of the run measures nothing. Fail, and name the pid.
    check("with nothing running nothing is opaque", scan.opaque == [],
          f"{scan.opaque} — a pid already answers to comm={comm_of(ours)!r} as "
          f"uid {os.getuid()}, seconds after that name was minted")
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

    # --- A TRANSIENT: opaque on the first walk, GONE by the report ----------
    #
    # PLAN-756.01. Measured on this bench 2026-09-07: `opaque=[969359,
    # 3403157]`. The second is the live orchestrator and is the point of the
    # refusal; the first had no `/proc` entry at all seconds later. Thirteen
    # sessions share this checkout, so a sibling's build or rig-up answers to
    # `comm` as this user for a moment and is then gone. The launcher refused
    # every launch on that, permanently, and printed a dead pid under the advice
    # `sudo readlink /proc/<pid>/exe`, which for a transient answers nothing.
    #
    # THE FIXTURE IS THE REAL MECHANISM, not a stubbed clock: a genuine
    # non-dumpable child, SIGKILLed and reaped from a timer during the settle
    # window `clear_stale` now pauses for. 0.1s against `OPAQUE_SETTLE_S` leaves
    # the first walk far in front of the kill and the second walk far behind it.
    #
    # `theirs` and not `ours`, so this case is the transient ALONE — `blind` is
    # still up under `ours`, and the point here is that a transient by itself no
    # longer refuses anything. The bystander is not spawned until further down.
    ghost = spawn(theirs, dumpable=False)
    ghost_pid = ghost.pid
    kill_after(ghost, 0.1)
    logged.clear()
    check("a pid that exits during the check does not refuse the launch by itself",
          rust.clear_stale(theirs, "apkaudio-komand", log) is True,
          str(logged))
    check("and it does not reach the log as a live candidate",
          not any(e == "STALE_CLEAR_BLIND" for e, d in logged), str(logged))
    check("and it is reported as the transient it was, by pid",
          any(e == "STALE_CLEAR_TRANSIENT" and ghost_pid in d.get("pids", [])
              for e, d in logged), str(logged))
    check("and the pid it named really is gone",
          not os.path.isdir(f"/proc/{ghost_pid}"))

    # --- and a transient BESIDE a resident: the bench's actual case ----------
    #
    # This is `opaque=[969359, 3403157]` reproduced. The refusal is still taken,
    # because the live one is still there and is still unidentifiable — nothing
    # here widens what may be signalled — but the pid list an operator is told to
    # go and look up now contains only pids that were up when it was printed.
    ghost2 = spawn(ours, dumpable=False)
    ghost2_pid = ghost2.pid
    kill_after(ghost2, 0.1)
    logged.clear()
    check("a resident refused pid still refuses, with a transient beside it",
          rust.clear_stale(ours, "apkaudio-orchestrator", log) is False, str(logged))
    blind_entry = next((d for e, d in logged if e == "STALE_CLEAR_BLIND"), None)
    check("and the refusal names ONLY the pid that is still up",
          blind_entry is not None and blind_entry.get("pids") == [blind.pid],
          f"{blind_entry} — expected pids=[{blind.pid}], not the dead {ghost2_pid}")
    check("and the transient is labelled rather than listed beside it",
          blind_entry is not None and ghost2_pid in blind_entry.get("vanished", []),
          str(blind_entry))

    # --- THE CALLER, which is the only place a refusal can be honoured -------
    #
    # Everything above proves `clear_stale()` says False for the right reason.
    # False is a recommendation until somebody obeys it, and `_may_launch()` is
    # the one place that does. `--force-launch` is the one branch allowed not to
    # -- it is the remedy `STALE_CLEAR_BLIND` prints to an operator who has just
    # been refused, and until now the word appeared in no test, no gate and no
    # baseline: a remedy nobody exercises, offered at the moment the person
    # reading it has no other move. PLAN-755.01.
    #
    # THE MANAGER IS BUILT WITHOUT `__init__`. That constructor calls
    # `find_working_broker()` and opens an MQTT client, and this file may do
    # neither. `_may_launch` reads exactly two attributes and both are set here;
    # if it grows a third this raises `AttributeError` rather than passing, which
    # is the failure mode to want.
    #
    # NOTHING IS LAUNCHED. `_may_launch` returns a boolean and `subprocess.Popen`
    # is its caller's next line, not this one's -- which is why the branch can be
    # covered without binding the API port, held on this bench by the service
    # under test.
    def manager(force):
        m = object.__new__(rust.RustBackendManager)
        m.force_launch = force
        m.format_and_log = log
        return m

    logged.clear()
    check("the caller HONOURS the refusal: a blind pid and no override does not launch",
          manager(False)._may_launch(ours, "apkaudio-orchestrator") is False)
    check("and the refusal is logged as one",
          any(e == "START_REFUSED" for e, d in logged), str(logged))
    check("and a refusal never logs the override",
          not any(e == "START_FORCED" for e, d in logged), str(logged))

    logged.clear()
    check("--force-launch overrides that same refusal and launches",
          manager(True)._may_launch(ours, "apkaudio-orchestrator") is True)
    check("and the override is logged as loudly as the refusal it overrides",
          any(e == "START_FORCED" and d.get("service") == "apkaudio-orchestrator"
              for e, d in logged), str(logged))
    check("and an override never also logs a refusal",
          not any(e == "START_REFUSED" for e, d in logged), str(logged))
    check("and the override is logged BENEATH the blindness it is overriding",
          [e for e, d in logged] == ["STALE_CLEAR_BLIND", "START_FORCED"],
          f"{[e for e, d in logged]} — an operator reading the log must be able "
          "to see WHAT was overridden, not only that something was")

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
    # Deliberately about the WHOLE host, and kept that way: this is the one
    # assertion that measures the narrowing rather than the narrowed. It reads
    # as an equality only because `ours` is a name nothing else on this bench
    # answers to -- see the token above. It is NOT scoped to the temp directory,
    # and must not be: scoping it would stop it proving anything.
    check("the host's other 270-odd refused pids do not become candidates",
          scan.opaque == [blind.pid],
          f"opaque={scan.opaque} expected=[{blind.pid}]")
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
