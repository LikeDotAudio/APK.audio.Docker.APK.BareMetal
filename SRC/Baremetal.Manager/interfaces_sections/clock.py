# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""2_Clock: time sources — NTP and a short PTP listen on the wire.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import glob
import json
import os
import shutil
import subprocess

from .common import (
    DASH,
    REPOSITORY_ROOT,
    format_pairs,
    read_link,
    read_text,
    render_frame,
    render_table,
    time_zone,
)
from .here import _ntp_peer, _ntp_state



# --------------------------------------------------------------------------
# 2 · Clock — PTP hardware clocks are what makes an audio network an audio
# network, so they get their own tab rather than a column on Network.
#
# The tab answers two different questions and keeps them in separate blocks.
# `/sys/class/ptp` says which of this machine's NICs *carry* a hardware clock —
# an inventory, true whether or not a wire is plugged in. Only listening says
# which clocks are actually *out there* to lock to. A box with two immaculate
# PHCs and nothing announcing on either port is a specific, common and
# invisible failure, and one table cannot show it.
# --------------------------------------------------------------------------

# How long to listen to the wire, in seconds. `--ptp-seconds 0` skips it.
#
# Long enough to be an answer, short enough to keep this a one-shot report:
# gPTP Sync defaults to 8/s and Announce to 1/s, so six seconds is hundreds of
# chances to hear a Sync and several to hear the Announce that fills in every
# grandmaster column. Everything else in this reporter reads sysfs and is free;
# this is the only part that costs wall-clock time.
PTP_CAPTURE_SECONDS = 6

# Declared rather than derived, because this table has to keep its shape when
# it is empty — and empty is the interesting case. Columns that vanished when
# nothing was heard would make "listened, heard nothing" and "never listened"
# render identically.
PTP_WIRE_HEADERS = [
    'clock', 'port', 'role', 'variant', 'domain', 'on interface', 'heard from',
    'grandmaster', 'gm class', 'gm accuracy', 'time source', 'steps removed',
    'priority', 'sync every', 'sync health', 'jitter', 'lost', 'offset', 'drift',
    'messages',
]


def ptp_monitor_binary():
    """Where `ptp-monitor` is, if it is anywhere.

    PATH is preferred over a build tree on purpose. Listening needs
    CAP_NET_RAW and CAP_NET_BIND_SERVICE, which is a deliberate install step
    (`setcap cap_net_raw,cap_net_bind_service+eip`); a freshly compiled binary
    has neither and would report a permission problem in the shape of a quiet
    network.
    """
    found = shutil.which('ptp-monitor')
    if found:
        return found
    for candidate in ('target/release/ptp-monitor', 'target/debug/ptp-monitor'):
        path = os.path.join(REPOSITORY_ROOT, candidate)
        if os.access(path, os.X_OK):
            return path
    return None


def ptp_wire_capture(seconds):
    """Listen for PTP for `seconds` and return the parsed snapshot, or None.

    The return code is deliberately not the test. `ptp-monitor` exits non-zero
    when no transport would open — and prints the document saying *why* on the
    way out, which is the single most useful thing it can report. The JSON is
    the result; the exit code is a duplicate of one field in it.
    """
    if seconds <= 0:
        return None
    binary = ptp_monitor_binary()
    if not binary:
        return None
    try:
        out = subprocess.run([binary, '--json', '--seconds', str(int(seconds))],
                             capture_output=True, text=True, timeout=seconds + 15)
    except (OSError, subprocess.SubprocessError):
        return None
    try:
        return json.loads(out.stdout)
    except ValueError:
        return None


def ptp_wire_rows(snapshot):
    """One row per clock port heard, in the snapshot's own order."""
    def format_value(value, suffix=''):
        return DASH if value is None else f'{value}{suffix}'

    def measured(value, places, suffix):
        """A measurement, or the dash. `0` is a reading and must survive."""
        return DASH if value is None else f'{value:.{places}f}{suffix}'

    rows = []
    for clock in snapshot.get('clocks', []):
        # A capture from a `ptp-monitor` older than the diagnostics has no
        # block at all, and every column below must read as "not measured"
        # rather than as a fault.
        diagnostics = clock.get('diagnostics') or {}
        gm_class = clock.get('gm_class')
        meaning = clock.get('gm_class_meaning')
        interval = clock.get('sync_interval_s')
        priority = (clock.get('priority1'), clock.get('priority2'))
        iface = clock.get('interface')

        rows.append({
            # A port that has never sent an Announce has no role to state — it
            # is heard but unplaced, which is exactly what `unknown` paints.
            '_row_state': 'online' if clock.get('steps_removed') is not None else 'unknown',
            'clock': format_value(clock.get('clock_id')),
            'port': format_value(clock.get('port')),
            'role': format_value(clock.get('role')),
            'variant': format_value(clock.get('variant')),
            # v1 names its subdomains rather than numbering them, and the name
            # is the authoritative one — the numeric domain beside it is a
            # mapping this column exists to line up, not a fact v1 carries.
            'domain': format_value(clock.get('subdomain') or clock.get('domain')),
            # The capture labels a UDP observation's interface "udp", because
            # a socket bound to every interface cannot say which one it arrived
            # on. That is not an interface name, so it does not go in a column
            # that the PHC table above is joined on.
            'on interface': DASH if iface in (None, 'udp') else iface,
            'heard from': format_value(clock.get('source')),
            'grandmaster': format_value(clock.get('grandmaster')),
            'gm class': DASH if gm_class is None else f'{gm_class} · {meaning}',
            'gm accuracy': format_value(clock.get('gm_accuracy')),
            'time source': format_value(clock.get('time_source')),
            'steps removed': format_value(clock.get('steps_removed')),
            'priority': DASH if None in priority else f'{priority[0]} / {priority[1]}',
            'sync every': DASH if interval is None else '{:.3f}s {}'.format(
                float(interval), 'two-step' if clock.get('two_step') else 'one-step'),
            # The verdict leads the measurements it is drawn from, because it
            # is the column a reader who does not know PTP can act on.
            'sync health': format_value(diagnostics.get('verdict')),
            'jitter': measured(diagnostics.get('sync_jitter_ms'), 3, 'ms'),
            'lost': format_value(diagnostics.get('sync_lost')),
            # "apparent" and not offsetFromMaster: a passive listener never
            # sees the slave's receipt stamp, so this carries this host's own
            # clock error and the path delay along with the master's.
            'offset': measured(
                None if diagnostics.get('apparent_offset_ns') is None
                else diagnostics['apparent_offset_ns'] / 1000.0, 1, 'us'),
            'drift': measured(diagnostics.get('drift_ns_per_s'), 2, 'ns/s'),
            'messages': format_value(clock.get('messages')),
        })
    return rows


def ptp_wire_summary(snapshot, seconds):
    """What the listen actually was — the block's own description.

    An empty table is a real finding, but only if it says which empty it is.
    "Heard nothing" and "was never able to listen" are opposite diagnoses that
    produce the same zero rows, so the distinction lives here rather than in a
    fake row.
    """
    if seconds <= 0:
        return 'Wire capture disabled (--ptp-seconds 0) — this block reports nothing'
    if not ptp_monitor_binary():
        return ('ptp-monitor is not on PATH and has not been built, so nothing '
                'listened to the wire — this is not a quiet network')
    if snapshot is None:
        return 'ptp-monitor produced no readable capture — the wire was not heard'

    listening = snapshot.get('listening', {})
    counts = snapshot.get('counts', {})
    problems = listening.get('problems') or []

    if not listening.get('udp_ports') and not listening.get('l2'):
        return 'Could not listen at all — ' + ('; '.join(problems) or 'no transport opened')

    ifaces = ', '.join(listening.get('interfaces') or []) or 'no interfaces'
    said = ['{} clock(s) heard in a {:.0f}s listen on {} — {} messages ({} UDP, {} Layer 2)'.format(
        len(snapshot.get('clocks') or []), snapshot.get('capture_seconds') or seconds,
        ifaces, counts.get('total', 0), counts.get('udp', 0), counts.get('l2', 0))]

    # Raw AF_PACKET capture sits BELOW netfilter and UDP does not, so Layer 2
    # flowing while UDP reads zero is the signature of a host firewall, not of
    # a network without PTP on it. Worth saying out loud: every other symptom
    # of it is indistinguishable from silence.
    if counts.get('udp_blocked'):
        said.append('UDP sockets open but received NOTHING while Layer 2 flows — '
                    'a host firewall is dropping inbound 319/320 (check: sudo ufw status)')

    # Devices following different grandmasters are not on the same time and
    # cannot exchange audio, however healthy each one looks on its own.
    for conflict in snapshot.get('conflicts') or []:
        said.append('{} grandmasters claimed in domain {} ({}): {}'.format(
            len(conflict.get('grandmasters') or []), conflict.get('domain'),
            conflict.get('variant'), ', '.join(conflict.get('grandmasters') or [])))

    # A grandmaster in holdover keeps announcing and keeps looking healthy;
    # what stops is the traceability of the time it carries. Nothing else in
    # this block would show it.
    for election in snapshot.get('elections') or []:
        for claim in election.get('claims') or []:
            if claim.get('fell_out_of_lock'):
                said.append('{} was class {} and is now {} — free-running, its time is '
                            'no longer traceable'.format(
                                claim.get('grandmaster'), claim.get('best_class'),
                                claim.get('gm_class')))
        # The first election in a domain is the domain appearing. Anything
        # after it is a master that was replaced while we were listening.
        reelections = (election.get('changes') or 0) - 1
        if reelections > 0:
            said.append('the grandmaster in domain {} ({}) changed {} time(s) during '
                        'this listen'.format(election.get('domain'),
                                             election.get('variant'), reelections))

    if problems:
        said.append('partial capture — ' + '; '.join(problems))
    return ' | '.join(said)


def report_clock(ptp_seconds=PTP_CAPTURE_SECONDS):
    rows = []
    for path in sorted(glob.glob('/sys/class/ptp/ptp*')):
        name = os.path.basename(path)
        # A PHC belongs to the NIC that carries it; walking back to the net
        # device is what lets the map join a clock to a port.
        netdev = DASH
        for candidate in glob.glob(f'{path}/device/net/*'):
            netdev = os.path.basename(candidate)
            break
        rows.append({
            '_row_state': 'online',
            'clock': name,
            'device': f'/dev/{name}',
            'name': read_text(f'{path}/clock_name'),
            'on interface': netdev,
            'driver': read_link(f'{path}/device/driver'),
            'max adjustment': read_text(f'{path}/max_adjustment'),
            'pins': read_text(f'{path}/n_pins'),
            'external timestamps': read_text(f'{path}/n_external_timestamps'),
            'periodic outputs': read_text(f'{path}/n_periodic_outputs'),
            'pps': read_text(f'{path}/pps_available'),
        })

    system = format_pairs([
        ('clock source', read_text(
            '/sys/devices/system/clocksource/clocksource0/current_clocksource')),
        ('available sources', read_text(
            '/sys/devices/system/clocksource/clocksource0/available_clocksource')),
        ('rtc', read_text('/sys/class/rtc/rtc0/name')),
        ('time zone', time_zone()),
        ('time sync', _ntp_state()),
        *_ntp_peer(),
    ])

    snapshot = ptp_wire_capture(ptp_seconds)

    return render_frame('Clock', 'The hardware clocks this machine can lock to, and the ones it can hear', {
        'PTP Hardware Clocks': render_table('One per NIC that carries a PHC',
                                     'Clock/PTP', rows),
        'Clocks on the Wire': render_table(ptp_wire_summary(snapshot, ptp_seconds), 'Clock/Wire',
                                    ptp_wire_rows(snapshot) if snapshot else [],
                                    headers=PTP_WIRE_HEADERS),
        'System Clock': render_table('What the kernel is counting with', 'Clock/System', system),
    })
