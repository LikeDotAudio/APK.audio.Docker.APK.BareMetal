#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The Rust workspace manager — one build, one launch, one supervisor.

Owns: building the bare-metal Rust crates, launching `apkaudio-orchestrator`,
clearing the stale process still holding its port, health-checking it, and
granting the network capabilities it and `ptp-monitor` cannot work without.
Reached as `--build`, `--run`, `--test` and `--mqtt`; `--target` (or
`APK_RUST_TARGET`) picks the workspace out of `TARGETS`. Every message it
publishes carries the servername, the root, and the topic it went to.

Must not: identify a running process by a name somebody typed. Identity here is
`/proc/<pid>/exe`, and a kernel REFUSAL to read it is a third answer rather than
a failure — the grant below makes this launcher's own service non-dumpable, so
the caps blind the check that runs beside them.

Must not: name a crate where a folder is meant. The `ComProtocols/apkaudio-*`
directories became `Protocol-*` without the crates being renamed, so cargo stays
green while a hard-coded path goes stale in silence.

Non-obvious constraints:
  · SETCAP IS SPLIT WITH `grant-net-caps.sh`, AND NEITHER HALF IS REDUNDANT.
    This file APPLIES the caps, unprivileged, after every build — the xattr
    lives on the inode and every relink drops it, so a one-shot grant is a
    per-build ritual. The shell script is what makes that apply succeed:
    `--install` writes the narrow `/etc/sudoers.d/apkaudio-setcap` rule the
    `sudo -n` here depends on. Root enables once; this grants every build.
    Neither calls the other, and neither can: one requires root, one must not
    have it.
  · THAT SUDOERS RULE MATCHES ON THE EXACT CAPABILITY STRING AND THE EXACT
    BINARY PATHS. Changing `caps` in `grant_capabilities()` without changing
    `CAPS` in the shell script raises no error — `sudo -n` simply fails, and
    PTP and AVB then report two symptoms that never mention capabilities.
"""

import os
import re
import sys
import time
import json
import errno
import signal
import socket
import shutil
import subprocess
import argparse
import collections

try:
    import paho.mqtt.client as mqtt
    MQTT_AVAILABLE = True
except ImportError:
    MQTT_AVAILABLE = False

MODULES_DIRECTORY = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, MODULES_DIRECTORY)
import node_paths

# `SCRIPT_DIR` is the NODE root, not this file's directory — the name is kept
# because a dozen references below read it, and the value now comes from
# `node_paths` so that moving this file cannot change where cargo is run.
SCRIPT_DIR = node_paths.NODE_ROOT
REPO_ROOT = node_paths.REPOSITORY_ROOT
MQTT_DATABASE_DIRECTORY = node_paths.MQTT_DIRECTORY

# ---------------------------------------------------------------------------
# Target workspace resolution
# ---------------------------------------------------------------------------
# ONE Rust Core tree: `Core/` at the node root. It was `backend/Core` until the
# 2026-09-04 flattening dissolved `backend/`, after which this constant pointed
# at a directory that did not exist and every build said so only as a cargo
# error about a missing manifest.
#
# This script previously existed in two forked copies that hard-coded OPPOSITE
# defaults, so which backend you built depended on which file you happened to
# run. A second 'apkaudio' target survived that merge, pointing under
# apps/APK.audio/ -- a path carrying two dead reorgs, neither level of which
# has existed for some time. 'auto' tried it FIRST and fell through on
# os.path.exists every time, so the fork it described was already gone. Do not
# add a target back without a directory to point it at.
#
# The target is still explicit: pass --target, or set APK_RUST_TARGET.
# ---------------------------------------------------------------------------
TARGETS = {
    'baremetal': node_paths.CORE_WORKSPACE,
}

RUST_CORE_DIR = None
ORCHESTRATOR_DIRECTORY = None
ACTIVE_TARGET = None


def resolve_target(name='auto'):
    """Selects the Rust Core workspace. Returns (target_name, core_dir)."""
    global RUST_CORE_DIR, ORCHESTRATOR_DIRECTORY, ACTIVE_TARGET

    # One target left, so 'auto' resolves to it rather than ordering a list.
    # Kept as a name because --target and APK_RUST_TARGET are documented and
    # 'auto' is their default; a second tree would restore the search here.
    chosen = 'baremetal' if name == 'auto' else name
    if chosen not in TARGETS:
        raise SystemExit(f"cargo_workspace: unknown --target {chosen!r}; "
                         f"known targets: {', '.join(sorted(TARGETS))}")

    ACTIVE_TARGET = chosen
    RUST_CORE_DIR = TARGETS[chosen]
    # `ORCHESTRATOR:hunter:VISA` since the Core crates took the taxonomy; the bare
    # `orchestrator` is the older spelling, kept behind it.
    ORCHESTRATOR_DIRECTORY = next(
        (candidate for candidate in (os.path.join(RUST_CORE_DIR, 'ORCHESTRATOR:hunter:VISA'),
                                     os.path.join(RUST_CORE_DIR, 'orchestrator'))
         if os.path.isdir(candidate)),
        os.path.join(RUST_CORE_DIR, 'ORCHESTRATOR:hunter:VISA'))
    return chosen, RUST_CORE_DIR


resolve_target(os.environ.get('APK_RUST_TARGET', 'auto'))

# 🔒 Order matters, and it was backwards. find_working_broker() returns the
# FIRST entry that answers, and the loopback was fourth of four - so on any bench
# with an internet route this manager published to test.mosquitto.org and never
# reached the mosquitto listening on this very machine. That is the same defect
# `MQTT Data base/config.ini` was fixed for in PLAN-06.01, sitting in a second
# file, and failing over to a public unauthenticated broker turns a local outage
# into a disclosure - the outage being the moment nobody is watching.
#
# The list itself now lives in `mqtt_broker_discovery`, beside this file. It was
# copied into three chains - here and the two Monitor Probes - and the three
# copies had ALREADY drifted: this one was public-first, theirs were not. One
# list is the fix for the class, not just for this file. See PLAN-101.01.
#
# This chain passes `allow_public=True`, so APK_ALLOW_PUBLIC_BROKERS can put the
# public brokers back on the end. The probes do not, and cannot.
# `mqtt_broker_discovery` sits beside this file in `Baremetal:Manager/`, not at
# the node root where it lived until 2026-09-04.
sys.path.insert(0, MODULES_DIRECTORY)
import mqtt_broker_discovery


def broker_candidates():
    """The candidate list: loopback first, public brokers only behind the opt-in."""
    return mqtt_broker_discovery.candidates(allow_public=True)


def find_working_broker(specified_broker=None, specified_port=None):
    """Scans the local broker first; public brokers only if opted in."""
    if specified_broker and specified_broker not in ("127.0.0.1", "localhost", None):
        brokers_to_test = [(specified_broker, specified_port or 1883, "User Specified Broker")] + broker_candidates()
    else:
        brokers_to_test = broker_candidates()

    for host, port, description in brokers_to_test:
        try:
            sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            sock.settimeout(2.0)
            result = sock.connect_ex((host, port))
            sock.close()
            if result == 0:
                return host, port, description
        except Exception:
            pass

    return "127.0.0.1", 1883, "Local Loopback Fallback"

# ---------------------------------------------------------------------------
# Binary location
# ---------------------------------------------------------------------------
# The repo's .cargo/config.toml redirects every cargo build to <repo>/target
# (the colon in "APK:BareMetal/backend" breaks the LD_LIBRARY_PATH cargo builds from a
# per-workspace target dir), so <workspace>/target never exists and guessing
# it means a green build followed by "Binary not found". Ask cargo where it
# actually writes, and keep the old guesses as fallbacks.
# ---------------------------------------------------------------------------
_TARGET_DIRECTORY_CACHE = {}


def cargo_target_dir(crate_dir):
    """Returns cargo's configured target directory for crate_dir, or None.

    Asking cargo is also how `CARGO_TARGET_DIR` is honoured: cargo gives that
    variable precedence over `build.target-dir` and `cargo metadata` reports the
    winner, so there is deliberately no environment read here. PLAN-1056.01.

    WHEN THE ASK FAILS THIS RETURNS None RATHER THAN GUESSING, and that is the
    stated posture for this site: locate_binary owns the fallback ladder, and it
    has two rungs (crate-local, then RUST_CORE_DIR) that only make sense once,
    in one place. A None here means "cargo could not be asked", not "cargo has
    nothing" -- locate_binary still ends in None if no rung holds a file, so a
    caller never mistakes an unanswerable ask for a missing build.
    """
    if crate_dir not in _TARGET_DIRECTORY_CACHE:
        try:
            result = subprocess.run(
                ["cargo", "metadata", "--format-version", "1", "--no-deps"],
                cwd=crate_dir, capture_output=True, text=True, check=True)
            _TARGET_DIRECTORY_CACHE[crate_dir] = json.loads(result.stdout).get("target_directory")
        except Exception:
            _TARGET_DIRECTORY_CACHE[crate_dir] = None
    return _TARGET_DIRECTORY_CACHE[crate_dir]


def locate_binary(crate_dir, name, mode):
    """Finds a built binary, preferring cargo's configured target directory."""
    roots = []
    configured = cargo_target_dir(crate_dir)
    if configured:
        roots.append(configured)
    roots.append(os.path.join(crate_dir, "target"))
    if RUST_CORE_DIR:
        roots.append(os.path.join(RUST_CORE_DIR, "target"))

    for root in roots:
        for candidate in (os.path.join(root, mode, name),
                          os.path.join(root, mode, name + ".exe")):
            if os.path.exists(candidate):
                return candidate
    return None


# ---------------------------------------------------------------------------
# Clearing a leftover process
# ---------------------------------------------------------------------------
# Both services are kill-then-launch: an orchestrator from a previous run still
# owns its API port (APK_FRAMES_PORT) and every agent socket, so a new one boots into "Address
# already in use" and serves no API. Observed live — PID 1341306 held the port
# for six and a half hours running a binary that had already been replaced
# underneath it.
#
# The kill is anchored to the RESOLVED BINARY PATH, not the bare name, and that
# is the whole point of this function. `pkill -f apkaudio-orchestrator` matches
# against the entire command line of every process on the machine, so it also
# matches an editor with that file open, a `tail` on its log, a `grep` for it,
# and — the one that actually costs something — the same binary running out of a
# second checkout. A launcher that reaches into another working copy and kills
# what it finds there is worse than the port conflict it was fixing.
#
# NOT `pkill -f` EITHER, AND THAT IS THE SECOND HALF OF THIS LESSON. Anchoring
# the pattern at `^<realpath>` fixed the over-match and introduced an
# under-match: a command line is whatever the LAUNCHER typed, and this repo's
# own bench script starts the orchestrator as `./target/debug/apkaudio-
# orchestrator`. An absolute-anchored pattern does not match a relative argv[0],
# so on 2026-08-30 `pgrep -f` returned rc=1 — "nothing running, ordinary first
# launch" — against an orchestrator that was holding 127.0.0.1:8000 at that
# moment. The launcher then booted into the port conflict it exists to prevent,
# and reported the clear as a success.
#
# So the identity of a process is not a string anybody typed. It is
# `/proc/<pid>/exe`, which the kernel resolves to the inode actually executing.
# That cannot over-match another checkout (a different path is a different
# binary) and cannot under-match a relative launch (argv is never consulted).
#
# AND THE THIRD TIME, THE ANSWER WAS RIGHT AND THE ERROR HANDLING WAS NOT.
# `readlink("/proc/<pid>/exe")` has three outcomes, not two: it resolves, the
# process is gone (ENOENT/ESRCH), or THE KERNEL REFUSES (EACCES). The refusal
# is not "somebody else's process" and it is not a rare case here — it is the
# process this launcher is looking for. `grant_capabilities()` below runs
# `setcap cap_net_raw,… +eip` on the very binary it is about to start, and a
# process that execs a file carrying capabilities is NON-DUMPABLE: the kernel
# gates /proc/<pid>/exe behind CAP_SYS_PTRACE, so the launcher cannot read the
# exe of its own service, running as its own user. THE GRANT BLINDS THE CHECK.
# Measured 2026-09-03: pid 24461 had held 127.0.0.1:8000 since 2026-08-30
# 16:23, uid 1000, and the scan returned [].
#
# Note what does NOT reveal this: `getcap` on the binary today. Capabilities
# are an xattr on the inode and every cargo relink drops them, so the file can
# be bare while the process that exec'd it four days ago is still non-dumpable.
# The state belongs to the exec, not to the file you can see.
#
# So a refusal is carried out to the caller as its own answer. It cannot simply
# fail the launch on sight — 279 of 523 pids on an ordinary bench refuse, nearly
# all of them kernel threads and root daemons — so it is narrowed by the two
# things that stay readable on a non-dumpable process: the REAL UID from
# /proc/<pid>/status, and `comm`, which the kernel sets from the exec'd file's
# basename. That narrowing took 279 candidates to exactly 1, and it is a filter
# over an already-refused set, never an identity: a second checkout's
# orchestrator has the same `comm`, which is why an opaque pid is REPORTED and
# never signalled.
# ---------------------------------------------------------------------------

# Kernel TASK_COMM_LEN is 16 bytes including the NUL, so `comm` is the exec'd
# file's basename truncated to 15 characters: "apkaudio-orches".
_COMM_LEN = 15

# available: /proc could be read at all.
# running:   confirmed — /proc/<pid>/exe resolved to this binary.
# opaque:    the kernel refused to say, and the pid could be this binary.
ProcScan = collections.namedtuple("ProcScan", "available running opaque")


def _proc_text(pid, name):
    """A /proc file's contents, or None when it cannot be read."""
    try:
        with open(os.path.join("/proc", str(pid), name), "r") as handle:
            return handle.read()
    except OSError:
        return None


def _could_be(pid, uid, target):
    """Could this unidentifiable pid be a process running `target`?

    Every field used here survives non-dumpability: /proc/<pid>/status,
    /proc/<pid>/comm and /proc/<pid>/cmdline stay world-readable when
    /proc/<pid>/exe stops being.

    `comm` is the kernel's own copy of the exec'd file's basename, not a string
    the launcher chose, so it is the strongest of the three — but a basename is
    shared with every other checkout, so it can only ever CONFIRM a candidate.

    argv[0] is the opposite and is used only in that direction: it may EXCLUDE,
    never confirm. An absolute argv[0] resolving to a different file is a second
    checkout and is dropped. A RELATIVE argv[0] proves nothing and is kept — the
    bench script launches `./target/debug/apkaudio-orchestrator`, and treating
    that as a mismatch is exactly the under-match of 2026-08-30. This assumes a
    launcher passes the binary as argv[0], which both of ours do; a process that
    spoofed argv[0] absolutely would be wrongly excluded, and nothing readable
    on a non-dumpable process can tell that apart.
    """
    if _proc_text(pid, "comm") != os.path.basename(target)[:_COMM_LEN] + "\n":
        return False

    status = _proc_text(pid, "status") or ""
    for line in status.splitlines():
        if line.startswith("Uid:"):
            # Real, Effective, Saved, Filesystem. The real uid is who started it.
            if line.split()[1] != str(uid):
                # Not one this script started, and not one it could signal.
                return False
            break
    else:
        return False

    argv0 = (_proc_text(pid, "cmdline") or "").split("\0")[0]
    if os.path.isabs(argv0) and os.path.realpath(argv0) != target:
        return False
    return True


def _scan_for_binary(binary_path):
    """Sorts every pid on this host into: runs this binary, refused to say, or not it.

    Returns a ProcScan. `available` is False when there is no /proc to read — a
    caller must be able to tell "nothing is running" from "I could not look",
    because those two lead to opposite decisions about launching. `opaque` is
    that same distinction one pid at a time, and it is the one that was missing.
    """
    target = os.path.realpath(binary_path)
    if not os.path.isdir("/proc"):
        return ProcScan(available=False, running=[], opaque=[])
    mine, uid = os.getpid(), os.getuid()
    running, opaque = [], []
    for entry in os.listdir("/proc"):
        if not entry.isdigit() or int(entry) == mine:
            continue
        pid = int(entry)
        try:
            link = os.readlink(os.path.join("/proc", entry, "exe"))
        except OSError as e:
            if e.errno in (errno.EACCES, errno.EPERM) and _could_be(pid, uid, target):
                opaque.append(pid)
            # Anything else vanished mid-scan or is a kernel thread with no exe.
            continue
        # THE ` (deleted)` SUFFIX IS A CASE THIS FUNCTION EXISTS FOR.
        # `--run` rebuilds before it launches, so by the time the stale process
        # is looked for, its binary has ALREADY been replaced on disk and the
        # kernel reports its exe as "<path> (deleted)". Comparing that string
        # to the new path misses — and it misses precisely the process holding
        # the port, running code that no longer exists anywhere. Observed
        # 2026-08-30: PID 2822125 held 127.0.0.1:8000 against a rebuilt
        # orchestrator, the scan returned [], and the launch below failed with
        # "Address already in use (os error 98)".
        if link.endswith(" (deleted)"):
            link = link[: -len(" (deleted)")]
        if os.path.realpath(link) == target:
            running.append(pid)
    return ProcScan(available=True, running=running, opaque=opaque)


# HOW LONG TO WAIT BEFORE RE-TAKING AN OPAQUE SET.
#
# A SINGLE /proc WALK CANNOT TELL A TRANSIENT FROM A RESIDENT — PLAN-756.01.
# Measured on this bench 2026-09-07: `opaque=[969359, 3403157]`. The second is
# the live orchestrator, which is the whole point of the refusal. The first was
# ALREADY GONE by the time it was looked up — no `/proc/969359` seconds later —
# and thirteen agent sessions run against this one checkout, so a sibling's
# build or a sibling's rig-up fits. The launcher was therefore refusing every
# launch here and printing a dead pid as something to go and identify, with the
# advice `sudo readlink /proc/<pid>/exe`, which for a transient answers nothing.
#
# Half a second because it is long enough for a build step's child to have
# exited and short enough that it is not felt in front of a launch that is about
# to spend minutes in cargo. It is paid ONLY when the first scan came back
# opaque, which on a clean bench is never.
OPAQUE_SETTLE_S = 0.5


def _settle_opaque(binary_path, first_opaque):
    """Re-take an opaque set after a pause. `(still, vanished, second)`.

    THIS NEVER WIDENS WHAT MAY BE SIGNALLED, which is the property that makes it
    safe to do at all. An opaque pid is still never signalled; intersecting two
    scans can only make the opaque set SMALLER, so the worst case is a process
    that started between the two walks and is missed this launch — and it will
    be a resident by the next one, which is exactly what a transient is not.

    `_could_be()` is untouched, deliberately. Its over-report is what stops a
    second checkout's orchestrator being killed on a shared `comm`; narrowing it
    to fix a transient would re-open the under-match of 2026-08-30.
    """
    time.sleep(OPAQUE_SETTLE_S)
    second = _scan_for_binary(binary_path)
    if not second.available:
        # /proc stopped being readable between the two walks. Nothing has been
        # learned, so nothing is dropped: the first answer stands.
        return list(first_opaque), [], second
    live = set(second.opaque)
    still, vanished = [], []
    for pid in first_opaque:
        if pid in live:
            still.append(pid)
        elif not os.path.isdir(os.path.join("/proc", str(pid))):
            vanished.append(pid)
        # Else it is still on this host and is no longer opaque — the kernel
        # answered this time. `second` has already sorted it into `running` or
        # into neither, and `second` is what the caller goes on to use.
    return still, vanished, second


def clear_stale(binary_path, service, log):
    """Clears leftover processes running `binary_path`. True when it is safe to launch.

    FALSE MEANS DO NOT LAUNCH, and callers must honour it. It is returned when
    the clear could not be performed — no /proc, a pid the kernel refused to
    identify, or a SIGTERM that outlived its 5s grace — never when nothing was
    running. A first launch with nothing running is the normal case, not a
    failure, and returns True in silence; that is how the first run of the day
    came to look broken.

    An opaque pid is reported and never signalled. It is a candidate on uid and
    `comm`, and `comm` is a name a second checkout's copy of this binary shares
    — killing on that is the over-match the header above spent three paragraphs
    ending.
    """
    scan = _scan_for_binary(binary_path)
    if not scan.available:
        # No /proc on this host. Say so rather than launching into a port
        # conflict that will be blamed on the binary.
        log("STALE_CLEAR_UNAVAILABLE", {
            "service": service,
            "error": "/proc is not readable; cannot identify processes by binary",
        })
        return False

    if scan.opaque:
        # THE REFUSAL IS RE-TAKEN BEFORE IT IS REPORTED — PLAN-756.01. See
        # `_settle_opaque`: a pid that was opaque once and is gone half a second
        # later was never something an operator could go and identify.
        still, vanished, second = _settle_opaque(binary_path, scan.opaque)
        if second.available:
            scan = second._replace(opaque=still)
        if vanished:
            # Reported, not silent. A transient that answers to this binary's
            # `comm` as this user is worth knowing about even though it no
            # longer blocks anything — and it is the thing the refusal below
            # used to list beside a live pid, under advice that could not work.
            log("STALE_CLEAR_TRANSIENT", {
                "service": service,
                "binary": os.path.realpath(binary_path),
                "pids": vanished,
                "message": "these pids matched this binary's name and user on "
                           "the first /proc walk and had exited by the second "
                           f"({OPAQUE_SETTLE_S}s later). They are NOT holding "
                           "anything and there is nothing to identify — "
                           "/proc/<pid> is already gone. Thirteen sessions "
                           "share this checkout; a sibling's build or rig-up "
                           "looks exactly like this.",
            })
        if still:
            log("STALE_CLEAR_BLIND", {
                "service": service,
                "binary": os.path.realpath(binary_path),
                "pids": still,
                "vanished": vanished,
                "message": "the kernel refused /proc/<pid>/exe for a process that "
                           "matches this binary's name and runs as this user — it "
                           "is non-dumpable, which is what granting it "
                           "cap_net_raw does. It is NOT signalled, because that "
                           "name is shared with any other checkout's copy. "
                           "Every pid listed was still up when this was printed. "
                           "Identify it with:  sudo readlink /proc/<pid>/exe  "
                           "then kill it, or re-run with --force-launch to launch "
                           "anyway and accept the port conflict.",
            })
            return False

    if not scan.running:
        # Nothing matched. The ordinary first launch.
        return True

    pids = scan.running
    for pid in pids:
        try:
            os.kill(pid, signal.SIGTERM)
        except OSError as e:
            log("STALE_CLEAR_FAILED", {"service": service, "pid": pid, "error": str(e)})
    log("STALE_CLEARED", {"service": service, "binary": os.path.realpath(binary_path),
                          "pids": pids})

    # SIGTERM returns as soon as the signal is queued, not when the process has
    # gone. Launching into that gap is the same port conflict again, with a race
    # in front of it. `not pids` was the old test here and it read a None — "I
    # could not look" — as "they are gone", which is this function's whole
    # defect a second time, inside the wait for its own fix.
    deadline = time.time() + 5.0
    while time.time() < deadline:
        scan = _scan_for_binary(binary_path)
        if scan.available and not scan.running and not scan.opaque:
            return True
        time.sleep(0.1)
    log("STALE_STILL_RUNNING", {
        "service": service,
        "pids": scan.running,
        "opaque": scan.opaque,
        "message": "SIGTERM sent 5s ago and the process is still up; "
                   "launching now would lose the port race.",
    })
    return False


class RustBackendManager:
    def __init__(self, release=False, servername=None, root=None, topic=None, broker=None, port=None,
                 force_launch=False):
        self.release = release
        self.force_launch = force_launch
        self.servername = servername or os.environ.get("SERVER_NAME", socket.gethostname() or "APKAudioServer")
        self.root = root or os.environ.get("TOPIC_ROOT", "APK.audio/System")
        self.topic = topic or f"{self.root}/RustBackend"
        
        self.broker, self.port, self.broker_description = find_working_broker(broker, port)
        self.orchestrator_process = None
        self.mqtt_client = None

        self._init_mqtt()

    def _init_mqtt(self):
        if MQTT_AVAILABLE:
            try:
                try:
                    self.mqtt_client = mqtt.Client(client_id=f"RustManager_{self.servername}_{os.getpid()}", callback_api_version=mqtt.CallbackAPIVersion.VERSION1)
                except AttributeError:
                    self.mqtt_client = mqtt.Client(client_id=f"RustManager_{self.servername}_{os.getpid()}")
                
                self.mqtt_client.connect_async(self.broker, self.port, 60)
                self.mqtt_client.loop_start()
                self.format_and_log("MQTT_CONNECTED", {"broker": f"{self.broker}:{self.port}", "description": self.broker_description})
            except Exception as e:
                self.format_and_log("MQTT_INIT_WARNING", {"warning": f"Could not connect to MQTT broker ({e}). Offline log mode active."})

    def format_message(self, event_type, details=None, custom_topic=None):
        """Constructs a message dict containing servername, root, and publishing topic."""
        target_topic = custom_topic or self.topic
        message = {
            "servername": self.servername,
            "root": self.root,
            "topic": target_topic,
            "timestamp": time.time(),
            "event": event_type,
            "details": details or {}
        }
        return message

    def format_and_log(self, event_type, details=None, custom_topic=None):
        """Creates message with servername, root, topic, logs to stdout and publishes over MQTT if available."""
        message = self.format_message(event_type, details, custom_topic)
        log_line = f"📡 [Server: {message['servername']} | Root: {message['root']} | Topic: {message['topic']}] {event_type}: {json.dumps(message['details'])}"
        print(log_line)

        if self.mqtt_client:
            try:
                self.mqtt_client.publish(message['topic'], json.dumps(message), retain=False)
            except Exception as e:
                print(f"⚠️ MQTT Publish Error: {e}")
        return message

    def check_rust_installed(self):
        installed = shutil.which("cargo") is not None
        if not installed:
            self.format_and_log("RUST_CHECK_FAILED", {"error": "Rust / Cargo is not installed or not in PATH."})
            return False
        self.format_and_log("RUST_CHECK_SUCCESS", {"status": "Cargo detected in PATH."})
        return True

    def build_orchestrator(self):
        """Compiles the Rust orchestrator binary and KOMAND agent."""
        if not self.check_rust_installed():
            return False

        self.format_and_log("BUILD_START", {"component": "Rust Orchestrator", "release": self.release})
        command = ["cargo", "build"]
        if self.release:
            command.append("--release")

        try:
            result = subprocess.run(command, cwd=ORCHESTRATOR_DIRECTORY, check=True)
            self.format_and_log("BUILD_SUCCESS", {"component": "Rust Orchestrator"})
            
            # Build apkaudio-komand agent
            komand_directory = os.path.abspath(os.path.join(RUST_CORE_DIR, '..', 'apkaudio-komand'))
            if os.path.exists(os.path.join(komand_directory, "Cargo.toml")):
                self.format_and_log("BUILD_START", {"component": "apkaudio-komand", "release": self.release})
                subprocess.run(command, cwd=komand_directory, check=True)
                self.format_and_log("BUILD_SUCCESS", {"component": "apkaudio-komand"})

            # Network capabilities, re-granted on every build BECAUSE OF EVERY
            # BUILD. File capabilities live on the inode and `cargo build`
            # writes a new one, so a grant made by hand yesterday is gone the
            # moment anything is recompiled — which makes it a ritual, and
            # rituals are forgotten exactly when a measurement matters.
            #
            # `sudo -n` is deliberate: it never prompts. On a bench with the
            # sudoers snippet installed (see grant-net-caps.sh) this succeeds
            # silently on every build and the whole problem disappears. Without
            # it, it fails instantly and the note below is what the operator
            # gets.
            mode = "release" if self.release else "debug"
            self.grant_capabilities(mode)

            return True
        except subprocess.CalledProcessError as e:
            self.format_and_log("BUILD_FAILED", {"component": "Rust Orchestrator / KOMAND", "error": str(e)})
            return False

    def grant_capabilities(self, mode):
        """Grants CAP_NET_RAW / CAP_NET_BIND_SERVICE to the binaries that need them.

        Two binaries, not one. `apkaudio-orchestrator` runs the AVB/AVDECC and
        PTP agents in-process, and `ptp-monitor` is the standalone scanner the
        Clock window's data comes from — it was never granted anything here, so
        a bench that ran this script still could not take a PTP capture.

        Says out loud when the grant did not happen. This is the part that was
        actually missing: without the caps, AVB reports `raw packet capture
        denied` and PTP reports `no transport could be opened`, and neither of
        those sentences points at `setcap`. Two downstream symptoms of one
        upstream cause, and the cause was the only thing not being printed.
        """
        caps = "cap_net_raw,cap_net_admin,cap_net_bind_service+eip"

        # The FOLDER is `Protocol-ptp`; the CRATE inside it is still
        # `apkaudio-ptp`. The 23 `ComProtocols/apkaudio-*` directories were
        # renamed to `Protocol-*` without renaming the crates, so cargo stayed
        # green and every hard-coded folder path went stale in silence. This
        # one did: `locate_binary` returned None, `if ptp_monitor:` dropped it,
        # and ptp-monitor was left ungranted on a bench where the orchestrator
        # beside it was granted — which is the exact defect this method was
        # written to end. Name the folder, never the crate.
        targets = []
        missing = []
        for crate_directory, name in (
                (ORCHESTRATOR_DIRECTORY, "apkaudio-orchestrator"),
                # Resolved through `node_paths` since the crate became its own
                # repository, `APK:plugin:PTP/SRC`; the `ComProtocols` spelling
                # it replaced had not existed since 2026-09-04.
                (node_paths.crate_named("ptp") or os.path.abspath(os.path.join(
                    RUST_CORE_DIR, "..", "ComProtocols", "Protocol-ptp")), "ptp-monitor")):
            binary = locate_binary(crate_directory, name, mode)
            (targets if binary else missing).append(binary or name)

        # A binary that cannot be FOUND used to be indistinguishable from one
        # that does not need granting. It is not the same thing, and the
        # difference is a whole transport: say so before the agents report
        # their downstream symptoms.
        if missing:
            self.format_and_log("CAPABILITIES_BINARY_MISSING", {
                "message": "not found in any target directory, so it was never "
                           "granted cap_net_raw. If it was built, the crate "
                           "path below is stale — check the folder name.",
                "binaries": missing,
                "mode": mode,
            })

        if not targets:
            return

        ungranted = []
        for binary_path in targets:
            result = subprocess.run(["sudo", "-n", "setcap", caps, binary_path],
                                    capture_output=True)
            if result.returncode == 0:
                self.format_and_log("CAPABILITIES_GRANTED",
                                    {"caps": caps, "binary": binary_path})
            else:
                ungranted.append(binary_path)

        if not ungranted:
            return

        # One loud line naming the CAUSE, before the two agents get to report
        # their own symptoms further down the log.
        self.format_and_log("CAPABILITIES_DENIED", {
            "message": "caps not granted — PTP and AVB will see nothing. "
                       "The agents below will report 'no transport could be "
                       "opened' and 'raw packet capture denied'; this is why. "
                       "The NICs will not even join 224.0.1.129 or the L2 gPTP "
                       "group, so the frames are dropped before any socket "
                       "could see them.",
            "caps": caps,
            "binaries": ungranted,
        })
        self.format_and_log("CAPABILITIES_NOTE", {
            "message": "Grant them now:  sudo " + os.path.join(
                os.path.dirname(os.path.abspath(__file__)), "grant-net-caps.sh")
                + "   —  or install the one-time sudoers snippet it offers, "
                  "after which this script grants them itself on every build.",
        })

    def build_core_library(self):
        """Compiles oaRustCore library."""
        if not self.check_rust_installed():
            return False

        self.format_and_log("BUILD_START", {"component": "oaRustCore", "release": self.release})
        command = ["cargo", "build"]
        if self.release:
            command.append("--release")

        try:
            result = subprocess.run(command, cwd=RUST_CORE_DIR, check=True)
            self.format_and_log("BUILD_SUCCESS", {"component": "oaRustCore"})
            return True
        except subprocess.CalledProcessError as e:
            self.format_and_log("BUILD_FAILED", {"component": "oaRustCore", "error": str(e)})
            return False

    def _may_launch(self, binary_path, service):
        """Clears any stale copy of `service`, and answers whether to start a new one.

        The one place the refusal is honoured. `clear_stale()` returning False
        means the clear could not be PERFORMED — not that nothing was running —
        and launching over that produces `Address already in use` from a binary
        that is fine, which is how four days of stale orchestrator got blamed on
        the orchestrator. `--force-launch` is the deliberate override, and it is
        logged as loudly as the refusal it overrides.
        """
        if clear_stale(binary_path, service, self.format_and_log):
            return True
        if self.force_launch:
            self.format_and_log("START_FORCED", {
                "service": service,
                "message": "--force-launch: starting over a clear that could not "
                           "be performed. Expect 'Address already in use'.",
            })
            return True
        self.format_and_log("START_REFUSED", {
            "service": service,
            "binary": binary_path,
            "message": "the stale-clear could not be performed, so nothing is "
                       "launched. A launcher that cannot see whether its own "
                       "service is running must say so, not guess. "
                       "See the line above; --force-launch overrides.",
        })
        return False

    def start_orchestrator(self):
        """Launches the Rust orchestrator process and KOMAND agent."""
        if not self.build_orchestrator():
            self.format_and_log("START_FAILED", {"reason": "Build failed before launch."})
            return None

        mode = "release" if self.release else "debug"
        environment = os.environ.copy()
        environment["MQTT_HOST"] = self.broker
        environment["MQTT_PORT"] = str(self.port)
        environment["SERVER_NAME"] = self.servername

        # Start apkaudio-komand SCPI translator process
        komand_directory = os.path.abspath(os.path.join(RUST_CORE_DIR, '..', 'apkaudio-komand'))
        komand_binary = locate_binary(komand_directory, "apkaudio-komand", mode)
        if komand_binary:
            self.format_and_log("SERVICE_LAUNCHING", {"service": "apkaudio-komand", "binary": komand_binary, "broker": f"{self.broker}:{self.port}"})
            try:
                if self._may_launch(komand_binary, "apkaudio-komand"):
                    self.komand_process = subprocess.Popen([komand_binary], cwd=komand_directory, env=environment)
                    self.format_and_log("SERVICE_STARTED", {"service": "apkaudio-komand", "pid": self.komand_process.pid, "broker": f"{self.broker}:{self.port}"})
            except Exception as e:
                self.format_and_log("START_FAILED", {"service": "apkaudio-komand", "error": str(e)})

        # Launch apkaudio-orchestrator binary
        binary_path = locate_binary(ORCHESTRATOR_DIRECTORY, "apkaudio-orchestrator", mode)
        if not binary_path:
            searched = cargo_target_dir(ORCHESTRATOR_DIRECTORY) or os.path.join(ORCHESTRATOR_DIRECTORY, "target")
            self.format_and_log("START_FAILED", {"reason": f"Binary apkaudio-orchestrator not found in {os.path.join(searched, mode)}"})
            return None

        self.format_and_log("SERVICE_LAUNCHING", {"service": "apkaudio-orchestrator", "binary": binary_path, "broker": f"{self.broker}:{self.port}"})
        try:
            # A leftover orchestrator still owns the API port (APK_FRAMES_PORT) and
            # the agents' sockets, so the new one boots with "Address already in
            # use" and no API. Clear it first, exactly as komand is cleared above.
            # Anchored to this binary's path — see clear_stale.
            if not self._may_launch(binary_path, "apkaudio-orchestrator"):
                return None
            command = [binary_path, "--mqtt-host", self.broker, "--mqtt-port", str(self.port)]
            process = subprocess.Popen(command, cwd=ORCHESTRATOR_DIRECTORY, env=environment)
            self.orchestrator_process = process
            self.format_and_log("SERVICE_STARTED", {"service": "apkaudio-orchestrator", "pid": process.pid, "binary": binary_path, "broker": f"{self.broker}:{self.port}"})
            return process
        except Exception as e:
            self.format_and_log("START_FAILED", {"service": "apkaudio-orchestrator", "error": str(e)})
            return None

    def stop_orchestrator(self):
        """Stops the orchestrator process if running."""
        if self.orchestrator_process and self.orchestrator_process.poll() is None:
            pid = self.orchestrator_process.pid
            self.format_and_log("SERVICE_STOPPING", {"pid": pid})
            self.orchestrator_process.terminate()
            try:
                self.orchestrator_process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.orchestrator_process.kill()
            self.format_and_log("SERVICE_STOPPED", {"pid": pid})

    def test_all(self):
        """Runs unit and integration tests for all Rust backend components."""
        if not self.check_rust_installed():
            return False

        self.format_and_log("TEST_SUITE_START", {"mode": "STANDALONE"})
        command = ["cargo", "test"]
        if self.release:
            command.append("--release")

        success = True
        for name, path in [("Core", RUST_CORE_DIR), ("Orchestrator", ORCHESTRATOR_DIRECTORY)]:
            if os.path.exists(os.path.join(path, "Cargo.toml")):
                self.format_and_log("COMPONENT_TEST_START", {"component": name, "path": path})
                result = subprocess.run(command, cwd=path)
                if result.returncode != 0:
                    success = False
                    self.format_and_log("COMPONENT_TEST_FAILED", {"component": name, "path": path, "returncode": result.returncode})
                else:
                    self.format_and_log("COMPONENT_TEST_PASSED", {"component": name, "path": path})
        return success

def main():
    parser = argparse.ArgumentParser(description="APK.audio Rust Backend Manager")
    parser.add_argument('--build', action='store_true', help="Build all Rust backend components")
    parser.add_argument('--run', action='store_true', help="Build and launch the Rust Orchestrator service")
    parser.add_argument('--test', action='store_true', help="Run standalone test mode for Rust backend services")
    parser.add_argument('--mqtt', action='store_true', help="Launch the APK:BareMetal MQTT Exchange Agent")
    parser.add_argument('--target', choices=['auto', 'baremetal'],
                        default=os.environ.get('APK_RUST_TARGET', 'auto'),
                        help="Which Rust Core workspace to build/run (default: auto, env: APK_RUST_TARGET)")
    parser.add_argument('--release', action='store_true', help="Use release mode for build/run")
    parser.add_argument('--force-launch', action='store_true',
                        help="Launch even when the stale-process clear could not be "
                             "performed (see STALE_CLEAR_BLIND). Expect a port conflict.")
    parser.add_argument('--servername', default=None, help="Server name metadata for published messages")
    parser.add_argument('--root', default=None, help="Root hierarchy topic prefix")
    parser.add_argument('--topic', default=None, help="Topic path to publish messages to")
    parser.add_argument('--broker', default="127.0.0.1", help="MQTT broker host IP/hostname")
    parser.add_argument('--port', type=int, default=1883, help="MQTT broker port")
    args = parser.parse_args()

    target, core_dir = resolve_target(args.target)
    if not os.path.exists(os.path.join(core_dir, 'Cargo.toml')):
        print(f"[cargo_workspace] WARNING: target '{target}' has no Cargo.toml at {core_dir}", file=sys.stderr)

    manager = RustBackendManager(
        release=args.release,
        servername=args.servername,
        root=args.root,
        topic=args.topic,
        broker=args.broker,
        port=args.port,
        force_launch=args.force_launch
    )

    manager.format_and_log("TARGET_SELECTED", {"target": target, "core_dir": core_dir})

    if args.mqtt:
        mqtt_agent_path = os.path.join(MQTT_DATABASE_DIRECTORY, "mqtt_agent.py")
        manager.format_and_log("LAUNCH_MQTT_AGENT", {"agent_path": mqtt_agent_path})
        if not os.path.exists(mqtt_agent_path):
            print(f"[cargo_workspace] ERROR: mqtt_agent.py not found at {mqtt_agent_path}", file=sys.stderr)
            sys.exit(1)
        sys.exit(subprocess.call([sys.executable, mqtt_agent_path]))
    elif args.test:
        sys.exit(0 if manager.test_all() else 1)
    elif args.build:
        manager.build_core_library()
        manager.build_orchestrator()
    elif args.run:
        process = manager.start_orchestrator()
        if process:
            try:
                process.wait()
            except KeyboardInterrupt:
                manager.stop_orchestrator()
    else:
        process = manager.start_orchestrator()
        if process:
            try:
                process.wait()
            except KeyboardInterrupt:
                manager.stop_orchestrator()

if __name__ == '__main__':
    main()

