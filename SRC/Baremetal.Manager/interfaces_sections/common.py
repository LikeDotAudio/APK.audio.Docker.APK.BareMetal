# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Shared readers and the frame shape every interfaces report section uses.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import json
import os
import re
import shutil
import socket
import subprocess
import time

import node_paths


# THE DEPTH IS NOT COUNTED HERE ANY MORE. This file spent three reorganisations
# carrying its own chain of `dirname` calls, and under `backend/Reporters/` it
# was one level too deep and wrote its frames into `APK:BareMetal/` instead of
# the hub. `node_paths` owns the layout now, so moving this file is an edit
# there rather than a silently wrong output path here.
REPOSITORY_ROOT = node_paths.REPOSITORY_ROOT
DISPLAY_DIRECTORY = node_paths.INTERFACES_DIRECTORY
TOPIC_ROOT = 'APK.audio/Gui/Display/Interfaces'

# Kernel-managed interfaces that are software constructs, not a path a wire can
# land on. They stay in the report — a bridge IS part of the connection map —
# but the `kind` column says what they are so the map can tell them apart.
VIRTUAL_PREFIXES = ('veth', 'br-', 'docker', 'virbr', 'tap', 'tun', 'vnet')

DASH = '-'


# --------------------------------------------------------------------------
# Reading the machine — every helper degrades to DASH rather than raising,
# because a reporter that dies on one unreadable sysfs node reports nothing.
# --------------------------------------------------------------------------

def natural_key(name):
    """Sort gpiochip9 before gpiochip10 — digit runs compare as numbers."""
    return [int(part) if part.isdigit() else part.lower()
            for part in re.split(r'(\d+)', name)]


def read_text(path, default=DASH):
    try:
        with open(path, 'r', encoding='utf-8', errors='replace') as fh:
            value = fh.read().strip()
        return value or default
    except OSError:
        return default


def read_link(path, default=DASH):
    try:
        return os.path.basename(os.readlink(path)) or default
    except OSError:
        return default


def run(argv, default=''):
    """Run a tool if it exists. Absence is normal, not an error."""
    if not shutil.which(argv[0]):
        return default
    try:
        out = subprocess.run(argv, capture_output=True, text=True, timeout=10)
    except (OSError, subprocess.SubprocessError):
        return default
    return out.stdout if out.returncode == 0 else default


def human_bytes(count):
    try:
        count = float(count)
    except (TypeError, ValueError):
        return DASH
    for unit in ('B', 'KB', 'MB', 'GB', 'TB', 'PB'):
        if count < 1024 or unit == 'PB':
            return f'{count:.1f} {unit}' if unit != 'B' else f'{int(count)} B'
        count /= 1024
    return DASH


def human_duration(seconds):
    try:
        seconds = int(float(seconds))
    except (TypeError, ValueError):
        return DASH
    days, rem = divmod(seconds, 86400)
    hours, rem = divmod(rem, 3600)
    minutes = rem // 60
    if days:
        return f'{days}d {hours}h {minutes}m'
    if hours:
        return f'{hours}h {minutes}m'
    return f'{minutes}m'


def addresses_by_interface():
    """{ifname: [{'family','address','prefix','scope'}]} — `ip` first, /proc after.

    `ip -j` is the clean answer and is present on essentially every modern
    Linux. The /proc fallback keeps a stripped container reporting IPv4 at
    least, rather than showing every interface as address-less.
    """
    table = {}
    raw = run(['ip', '-j', 'addr', 'show'])
    if raw:
        try:
            for entry in json.loads(raw):
                name = entry.get('ifname')
                if not name:
                    continue
                for info in entry.get('addr_info', []):
                    table.setdefault(name, []).append({
                        'family': info.get('family', DASH),
                        'address': info.get('local', DASH),
                        'prefix': info.get('prefixlen', DASH),
                        'scope': info.get('scope', DASH),
                    })
            return table
        except ValueError:
            table = {}

    # /proc/net/if_inet6 is hex; IPv4 has no per-interface /proc file, so this
    # fallback reaches for the one thing that is always parseable.
    for line in read_text('/proc/net/if_inet6', '').splitlines():
        parts = line.split()
        if len(parts) < 6:
            continue
        packed, _index, prefix, _scope_id, _flags, name = parts[:6]
        grouped = ':'.join(packed[i:i + 4] for i in range(0, 32, 4))
        try:
            pretty = socket.inet_ntop(socket.AF_INET6, socket.inet_pton(socket.AF_INET6, grouped))
        except (OSError, ValueError):
            pretty = grouped
        table.setdefault(name, []).append({
            'family': 'inet6',
            'address': pretty,
            'prefix': int(prefix, 16),
            'scope': DASH,
        })
    return table


def default_route():
    """(interface, gateway) for the route this machine leaves by — its zone."""
    raw = run(['ip', '-j', 'route', 'show', 'default'])
    if raw:
        try:
            routes = json.loads(raw)
            if routes:
                return routes[0].get('dev', DASH), routes[0].get('gateway', DASH)
        except ValueError:
            pass
    for line in read_text('/proc/net/route', '').splitlines()[1:]:
        parts = line.split()
        if len(parts) > 2 and parts[1] == '00000000':
            gw = parts[2]
            octets = [gw[i:i + 2] for i in range(0, 8, 2)][::-1]
            return parts[0], '.'.join(str(int(o, 16)) for o in octets)
    return DASH, DASH


def time_zone():
    """`America/Toronto`, not `Toronto` — the basename alone is ambiguous."""
    try:
        target = os.path.realpath('/etc/localtime')
    except OSError:
        return DASH
    _, marker, zone = target.partition('/zoneinfo/')
    return zone if marker else read_text('/etc/timezone')


def nameservers():
    found = [line.split()[1] for line in read_text('/etc/resolv.conf', '').splitlines()
             if line.startswith('nameserver') and len(line.split()) > 1]
    return ', '.join(found) if found else DASH


# --------------------------------------------------------------------------
# Frame shape — OcaBin holding OcaTable blocks, the shape the frames engine
# already renders for every Discovered display.
# --------------------------------------------------------------------------

def render_frame(name, summary, blocks):
    return {
        name: {
            'type': 'OcaBin',
            'description': {'En': summary},
            'behavior': {'overflow_ns': 'auto'},
            'blocks': blocks,
        }
    }


# WHEN THIS REPORT WAS TRUE. One stamp for the whole pass, taken at import
# rather than per table, because this script is a one-shot CLI and the tables
# describe a single sweep of one machine — a per-table `time.time()` would date
# the USB tree a few milliseconds after the network tree and imply a sequence
# that is not a fact about the bench.
#
# IT IS HERE BECAUSE THE FRAMES WERE UNDATED, AND A SNAPSHOT THAT CANNOT SAY
# HOW OLD IT IS GETS READ AS NOW. Nothing schedules this reporter (see the
# module docstring), so `APK:OS/Interfaces/<node>/` is a hand-run snapshot that
# can be days old — and on 2026-09-05 the committed USB tree was drawing three
# devices that had been unplugged, every row still marked `_row_state: online`,
# with no field anywhere in the file a reader could have checked.
#
# `OcaTable.jsx` has read `snapshot_at` since 2026-08-07: past
# `SNAPSHOT_TRUSTED_S` it draws the rows `unknown` instead of green and its
# tooltip says how old they are. Its own comment says an absent stamp is
# treated as stale — which is the right default and is not the same as being
# able to say WHEN. That is what this supplies.
REPORT_STAMP = int(time.time())


def render_table(summary, topic, rows, headers=None):
    """An OcaTable. Headers are derived from the rows so a column can never
    be declared and then never filled — the report says what it found.

    Carries `snapshot_at` because these rows are a claim about a moment. See
    the constant above for why the whole report shares one."""
    if headers is None:
        headers = []
        for row in rows:
            for key in row:
                if key not in headers and not key.startswith('_'):
                    headers.append(key)
    return {
        'type': 'OcaTable',
        'description': {'En': summary},
        'topic': f'{TOPIC_ROOT}/{topic}',
        'headers': headers,
        'data': rows,
        'snapshot_at': REPORT_STAMP,
    }


def format_pairs(items):
    """Key/value rows — the shape for facts about one thing, not a list of many."""
    return [{'property': key, 'value': value} for key, value in items]
