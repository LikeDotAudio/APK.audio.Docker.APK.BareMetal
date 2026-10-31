#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""SPLINK: INTERFACES — the machine reporter.

Owns: the interface census of the Linux box it runs on — every physical I/O path
it can find, one frame per kind — written into `APK:OS/Interfaces/<node>/` for
the frames engine. Nothing is baked in; /sys, /proc and /dev are read live.

Must not: be mistaken for a service. NOTHING RUNS THIS — no importer, no
shell-out, no `check.sh` lane, no GitHub workflow, no `.claude/` hook, no systemd
unit or timer, no cron entry, no Re-Cycle mission. The only caller is a person
typing the Usage line below, so the cadence is never-unless-asked and
`APK:OS/Interfaces/APK-Shop/` is one hand-run snapshot of one bench. The `topic`
key on every table is decoration to match: nothing publishes to
`APK.audio/Gui/Display/Interfaces/…` and nothing subscribes. The honest options
are a scheduler (PLAN-36.02) or deletion.

Must not: write flat into `APK:OS/Interfaces/`. One directory per node, named
from the hostname in this report's own `Here/Identity` table and never from a
separate `socket.gethostname()` — a flat write is a second machine silently
overwriting the first (PLAN-36.02).

Non-obvious constraints:
  · REPO_ROOT IS THIS FILE'S DEPTH. Three `dirname`s must land on the repository
    root, so moving this file moves where it writes, and one level too deep
    resolves inside `APK:BareMetal/` and reports nothing wrong while doing it.
  · The frames have three readers and every one of them finds this output by
    PATH, not by import — which is why the node folder name is data:
    `.apk.scripts/build_interfaces_drawing.py` (hand-run too, into
    Interfaces.dxf/.cir/.json), the APK:OS frames engine via
    `APK:OS/Interfaces/display.json` and `APK:OS/system/trees/Interfaces.json`,
    and `read-discovered-clocks.js`, the Clock pane, which lists this folder and
    reads `<node>/2_Clock/clock.json` out of it.

Usage — `--stdout` prints and writes nothing, `--out DIR` writes elsewhere,
`--node NAME` names the folder, `--ptp-seconds 0` skips the PTP wire listen:
    M="APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/Baremetal.Manager"
    python3 "$M/interfaces_report.py"
"""

import argparse
import glob
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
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


# --------------------------------------------------------------------------
# Reading the machine's own body — heat, air, light and colour. These live
# beside the network helpers because they answer the same question the first
# tab asks: what is this node, physically, right now.
# --------------------------------------------------------------------------

HWMON_ROOT = '/sys/class/hwmon'
LED_ROOT = '/sys/class/leds'

# hwmon files are all integers in a fixed unit per prefix. One table beats a
# chain of ifs, and an unknown prefix falls through to the raw count rather
# than being silently dropped.
HWMON_UNITS = {
    'temp': lambda v: f'{v / 1000:.1f} °C',
    'fan': lambda v: f'{int(v)} rpm',
    'in': lambda v: f'{v / 1000:.3f} V',
    'power': lambda v: f'{v / 1_000_000:.1f} W',
    'curr': lambda v: f'{v / 1000:.3f} A',
    'energy': lambda v: f'{v / 1_000_000:.1f} J',
}


def read_int(path, default=None):
    raw = read_text(path, '')
    try:
        return int(raw)
    except ValueError:
        return default


def hwmon_readings(prefixes):
    """Every hwmon channel whose name starts with one of `prefixes`.

    The kernel exposes one directory per chip and one file per channel, so
    this is the whole story on temperature, air and power without shelling
    out to lm-sensors — which is not installed on every node and should not
    have to be.
    """
    rows = []
    for chip_directory in sorted(glob.glob(os.path.join(HWMON_ROOT, 'hwmon*')), key=natural_key):
        chip = read_text(os.path.join(chip_directory, 'name'))
        for path in sorted(glob.glob(os.path.join(chip_directory, '*_input')), key=natural_key):
            channel = os.path.basename(path)[:-len('_input')]
            prefix = channel.rstrip('0123456789')
            if prefix not in prefixes:
                continue
            value = read_int(path)
            if value is None:
                continue
            label = read_text(os.path.join(chip_directory, channel + '_label'), DASH)
            formatter = HWMON_UNITS.get(prefix, lambda v: str(v))
            rows.append({
                'chip': chip,
                'sensor': label if label != DASH else channel,
                'channel': channel,
                'reading': formatter(value),
            })
    return rows


def fan_rows():
    """Fans, with the PWM duty that is driving them where the chip exposes one.

    A fan reading 0 rpm is not a missing fan — it is a fan the board has
    parked, which is worth seeing next to its duty cycle.
    """
    rows = []
    for chip_directory in sorted(glob.glob(os.path.join(HWMON_ROOT, 'hwmon*')), key=natural_key):
        chip = read_text(os.path.join(chip_directory, 'name'))
        for path in sorted(glob.glob(os.path.join(chip_directory, 'fan*_input')), key=natural_key):
            channel = os.path.basename(path)[:-len('_input')]
            rpm = read_int(path)
            if rpm is None:
                continue
            index = channel[len('fan'):]
            label = read_text(os.path.join(chip_directory, channel + '_label'), DASH)
            duty = read_int(os.path.join(chip_directory, 'pwm' + index))
            enable = read_int(os.path.join(chip_directory, 'pwm%s_enable' % index))
            rows.append({
                'chip': chip,
                'fan': label if label != DASH else channel,
                'speed': f'{rpm} rpm',
                'duty': f'{round(duty / 255 * 100)}%' if duty is not None else DASH,
                'control': {0: 'full speed', 1: 'manual', 2: 'automatic'}.get(enable, DASH),
            })
    return rows


def led_rows():
    """Every LED the kernel can see, as a colour rather than a raw number.

    LED class names are `device:colour:function`, and an RGB LED adds
    `multi_index`/`multi_intensity`. Both are folded into one hex swatch so a
    keyboard backlight and a chassis logo read the same way in the table.
    """
    rows = []
    for led_directory in sorted(glob.glob(os.path.join(LED_ROOT, '*')), key=natural_key):
        name = os.path.basename(led_directory)
        device, _, rest = name.partition(':')
        colour_token, _, function = rest.partition(':')
        maximum = read_int(os.path.join(led_directory, 'max_brightness'), 0) or 0
        level = read_int(os.path.join(led_directory, 'brightness'), 0) or 0

        index = read_text(os.path.join(led_directory, 'multi_index'), '').split()
        intensity = read_text(os.path.join(led_directory, 'multi_intensity'), '').split()
        if index and len(index) == len(intensity):
            channels = dict(zip(index, intensity))
            try:
                scale = maximum or 255
                red, green, blue = (
                    min(255, round(int(channels.get(part, 0)) * 255 / scale))
                    for part in ('red', 'green', 'blue'))
                colour = f'#{red:02X}{green:02X}{blue:02X}'
            except (TypeError, ValueError):
                colour = DASH
        else:
            colour = colour_token or DASH

        rows.append({
            'led': name,
            'device': device or DASH,
            'function': function or colour_token or DASH,
            'colour': colour,
            'brightness': f'{round(level / maximum * 100)}%' if maximum else DASH,
            'trigger': _active_trigger(os.path.join(led_directory, 'trigger')),
        })
    return rows


def _active_trigger(path):
    """The trigger file lists every option with the live one in [brackets]."""
    match = re.search(r'\[([^\]]+)\]', read_text(path, ''))
    return match.group(1) if match else DASH


def gsetting(schema, key):
    """One GSettings value, unquoted. Absent schema, absent key, absent
    session bus — all of them are normal on a headless node, all of them
    come back as DASH rather than an exception."""
    raw = run(['gsettings', 'get', schema, key]).strip()
    if not raw or raw.startswith('No such'):
        return DASH
    return raw.strip("'\"") or DASH


def cpu_model():
    for line in read_text('/proc/cpuinfo', '').splitlines():
        if line.startswith(('model name', 'Model name', 'Processor', 'Hardware')):
            return line.partition(':')[2].strip() or DASH
    return DASH


def cpu_field(key):
    for line in read_text('/proc/cpuinfo', '').splitlines():
        if line.lower().startswith(key.lower()):
            return line.partition(':')[2].strip() or DASH
    return DASH


def cpu_megahertz():
    """The live clock, averaged over the cores that report one — a single
    core's number swings too hard to mean anything on its own."""
    speeds = []
    for path in glob.glob('/sys/devices/system/cpu/cpu[0-9]*/cpufreq/scaling_cur_freq'):
        value = read_int(path)
        if value:
            speeds.append(value / 1000)
    if not speeds:
        for line in read_text('/proc/cpuinfo', '').splitlines():
            if line.lower().startswith('cpu mhz'):
                try:
                    speeds.append(float(line.partition(':')[2]))
                except ValueError:
                    pass
    return f'{sum(speeds) / len(speeds):.0f} MHz' if speeds else DASH


def cpu_topology():
    """(sockets, cores per socket, threads per core) straight out of sysfs."""
    packages, cores = set(), set()
    siblings = None
    for cpu_directory in glob.glob('/sys/devices/system/cpu/cpu[0-9]*/topology'):
        package = read_text(os.path.join(cpu_directory, 'physical_package_id'), '')
        core = read_text(os.path.join(cpu_directory, 'core_id'), '')
        if package:
            packages.add(package)
        if core:
            cores.add((package, core))
        if siblings is None:
            listing = read_text(os.path.join(cpu_directory, 'thread_siblings_list'), '')
            if listing:
                siblings = len(re.split(r'[,-]', listing))
    return (len(packages) or DASH,
            len(cores) or DASH,
            siblings or DASH)


def cpu_caches():
    """L1d/L1i/L2/L3 totals — each level counted once per unique cache, not
    once per CPU that shares it."""
    totals, seen = {}, set()
    for index in sorted(glob.glob('/sys/devices/system/cpu/cpu[0-9]*/cache/index*'), key=natural_key):
        shared = read_text(os.path.join(index, 'shared_cpu_list'), '')
        level = read_text(os.path.join(index, 'level'), '')
        kind = read_text(os.path.join(index, 'type'), '')
        size = read_text(os.path.join(index, 'size'), '')
        if not level or (level, kind, shared) in seen:
            continue
        seen.add((level, kind, shared))
        name = 'L' + level + {'Data': 'd', 'Instruction': 'i'}.get(kind, '')
        try:
            kilobytes = int(size.rstrip('K')) if size.endswith('K') else int(size)
        except ValueError:
            continue
        totals[name] = totals.get(name, 0) + kilobytes * 1024
    return [(name, human_bytes(value)) for name, value in sorted(totals.items())]


def meminfo():
    """/proc/meminfo as {key: bytes} — every value there is in kB."""
    values = {}
    for line in read_text('/proc/meminfo', '').splitlines():
        key, _, rest = line.partition(':')
        parts = rest.split()
        if parts and parts[0].isdigit():
            values[key] = int(parts[0]) * 1024
    return values


def memory_modules():
    """Physical DIMMs, seen through their on-module temperature sensors.

    DDR5 sticks carry an SPD hub the kernel binds as `spd5118`, so the count
    of those hwmon chips is the count of populated slots — readable without
    root, unlike dmidecode. Capacity per stick needs privilege; the total
    from /proc/meminfo is reported instead, which is the number that matters.
    """
    rows = []
    for chip_directory in sorted(glob.glob(os.path.join(HWMON_ROOT, 'hwmon*')), key=natural_key):
        chip = read_text(os.path.join(chip_directory, 'name'))
        if chip not in ('spd5118', 'jc42'):
            continue
        bus = read_link(os.path.join(chip_directory, 'device'), DASH)
        temperature = read_int(os.path.join(chip_directory, 'temp1_input'))
        rows.append({
            'slot': f'DIMM {len(rows) + 1}',
            'sensor': chip,
            'bus address': bus,
            'temperature': f'{temperature / 1000:.1f} °C' if temperature is not None else DASH,
        })
    return rows


def sessions():
    """Who is logged in, and where they came from.

    `loginctl` is the truth on a systemd box; `who` covers everything else.
    The remote column is the answer to "whose address is that" — a local
    seat says so plainly instead of leaving the column empty.
    """
    rows = []
    raw = run(['loginctl', 'list-sessions', '--no-legend'])
    for line in raw.splitlines():
        parts = line.split()
        if len(parts) < 3:
            continue
        session, _uid, user = parts[0], parts[1], parts[2]
        detail = run(['loginctl', 'show-session', session])
        fields = dict(item.partition('=')[::2] for item in detail.splitlines() if '=' in item)
        rows.append({
            'user': user,
            'session': session,
            'seat': fields.get('Seat') or fields.get('TTY') or DASH,
            'type': fields.get('Type', DASH),
            'from': fields.get('RemoteHost') or ('local' if fields.get('Remote') == 'no' else DASH),
            'state': fields.get('State', DASH),
            'since': (fields.get('Timestamp', DASH) or DASH)[:24],
        })
    if rows:
        return rows

    for line in run(['who']).splitlines():
        parts = line.split(None, 4)
        if len(parts) < 2:
            continue
        remote = re.search(r'\(([^)]*)\)', line)
        rows.append({
            'user': parts[0],
            'session': DASH,
            'seat': parts[1],
            'type': DASH,
            'from': remote.group(1) if remote else 'local',
            'state': DASH,
            'since': ' '.join(parts[2:4]) if len(parts) > 3 else DASH,
        })
    return rows


def default_browser():
    """The browser this desktop hands a link to, plus what is actually up."""
    handler = run(['xdg-settings', 'get', 'default-web-browser']).strip()
    if not handler:
        handler = run(['xdg-mime', 'query', 'default', 'x-scheme-handler/https']).strip()
    return handler or DASH


def running_browsers():
    """Browsers with a live process, so the tab says what is in use — not
    only what is configured. Helper processes are folded into their parent
    name rather than listed one per tab."""
    known = ('firefox', 'chrome', 'chromium', 'brave', 'vivaldi', 'opera',
             'msedge', 'epiphany', 'librewolf', 'waterfox', 'qutebrowser')
    counts = {}
    for line in run(['ps', '-eo', 'comm=']).splitlines():
        name = line.strip().lower()
        for candidate in known:
            if name.startswith(candidate):
                counts[candidate] = counts.get(candidate, 0) + 1
                break
    if not counts:
        return DASH
    return ', '.join(f'{name} ({count})' for name, count in sorted(counts.items()))


# --------------------------------------------------------------------------
# 0 · Here — where am I, before anything is enumerated
# --------------------------------------------------------------------------

# SMBIOS chassis type 3 is "desktop"; the codes the kernel hands out mean
# nothing on a screen, so the common ones are named.
CHASSIS_TYPES = {
    '1': 'other', '2': 'unknown', '3': 'desktop', '4': 'low profile desktop',
    '5': 'pizza box', '6': 'mini tower', '7': 'tower', '8': 'portable',
    '9': 'laptop', '10': 'notebook', '11': 'hand held', '12': 'docking station',
    '13': 'all in one', '14': 'sub notebook', '15': 'space saving',
    '16': 'lunch box', '17': 'main server chassis', '18': 'expansion chassis',
    '20': 'bus expansion chassis', '21': 'peripheral chassis',
    '22': 'RAID chassis', '23': 'rack mount chassis', '24': 'sealed case PC',
    '30': 'tablet', '31': 'convertible', '32': 'detachable',
}


def report_here():
    uname = os.uname()
    route_device, gateway = default_route()
    addrs = addresses_by_interface().get(route_device, [])
    v4 = next((a for a in addrs if a['family'] in ('inet', 'inet4')), None)
    v6 = next((a for a in addrs
               if a['family'] == 'inet6' and a.get('scope') == 'global'), None)

    os_release = {}
    for line in read_text('/etc/os-release', '').splitlines():
        if '=' in line:
            key, _, value = line.partition('=')
            os_release[key] = value.strip('"')

    dmi = lambda field: read_text(f'/sys/class/dmi/id/{field}')
    chassis_code = dmi('chassis_type')

    identity = format_pairs([
        ('hostname', socket.gethostname()),
        ('fqdn', socket.getfqdn()),
        ('machine id', read_text('/etc/machine-id')),
        ('product', dmi('product_name')),
        ('product version', dmi('product_version')),
        ('family', dmi('product_family')),
        ('sku', dmi('product_sku')),
        ('vendor', dmi('sys_vendor')),
        ('serial', dmi('product_serial')),
        ('board', dmi('board_name')),
        ('board vendor', dmi('board_vendor')),
        ('board version', dmi('board_version')),
        ('chassis', CHASSIS_TYPES.get(chassis_code, chassis_code)),
        ('chassis vendor', dmi('chassis_vendor')),
    ])

    firmware = format_pairs([
        ('bios vendor', dmi('bios_vendor')),
        ('bios version', dmi('bios_version')),
        ('bios date', dmi('bios_date')),
        ('bios release', dmi('bios_release')),
        ('boot mode', 'UEFI' if os.path.isdir('/sys/firmware/efi') else 'legacy BIOS'),
        ('secure boot', _secure_boot()),
        ('device tree', 'present' if os.path.isdir('/sys/firmware/devicetree') else DASH),
    ])

    zone = format_pairs([
        ('leaves by', route_device),
        ('mac', read_text(f'/sys/class/net/{route_device}/address')),
        ('address', f"{v4['address']}/{v4['prefix']}" if v4 else DASH),
        ('address v6', f"{v6['address']}/{v6['prefix']}" if v6 else DASH),
        ('gateway', gateway),
        ('nameservers', nameservers()),
        ('search domain', _search_domain()),
        ('mtu', read_text(f'/sys/class/net/{route_device}/mtu')),
        ('link speed', _link_speed(route_device)),
        ('time zone', time_zone()),
        ('time sync', _ntp_state()),
    ])

    physical_memory = meminfo()
    used = (physical_memory.get('MemTotal', 0) - physical_memory.get('MemAvailable', 0)) or None
    load = read_text('/proc/loadavg', '').split()

    system = format_pairs([
        ('os', os_release.get('PRETTY_NAME', DASH)),
        ('kernel', f'{uname.sysname} {uname.release}'),
        ('architecture', uname.machine),
        ('init', _pid_one()),
        ('virtualisation', run(['systemd-detect-virt']).strip() or DASH),
        ('desktop', os.environ.get('XDG_CURRENT_DESKTOP', DASH)),
        ('session', os.environ.get('XDG_SESSION_TYPE', DASH)),
        ('uptime', human_duration(read_text('/proc/uptime', '0').split()[0])),
        ('booted', run(['uptime', '-s']).strip() or DASH),
        ('load average', ' · '.join(load[:3]) if len(load) >= 3 else DASH),
        ('processes', load[3].split('/')[-1] if len(load) > 3 else DASH),
        ('clock source', read_text(
            '/sys/devices/system/clocksource/clocksource0/current_clocksource')),
        ('root filesystem', _filesystem_summary('/')),
        ('reported', time.strftime('%Y-%m-%d %H:%M:%S')),
    ])

    sockets, cores, threads = cpu_topology()
    processor = format_pairs([
        ('model', cpu_model()),
        ('vendor', cpu_field('vendor_id')),
        ('architecture', uname.machine),
        ('sockets', str(sockets)),
        ('cores', str(cores)),
        ('threads per core', str(threads)),
        ('logical cpus', str(os.cpu_count() or DASH)),
        ('clock now', cpu_megahertz()),
        ('clock max', _cpufreq_mhz('cpuinfo_max_freq')),
        ('clock min', _cpufreq_mhz('cpuinfo_min_freq')),
        ('governor', read_text('/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor')),
        ('driver', read_text('/sys/devices/system/cpu/cpu0/cpufreq/scaling_driver')),
    ] + cpu_caches() + [
        ('package temperature', _first_temperature(('k10temp', 'coretemp', 'zenpower', 'cpu_thermal'))),
    ])

    memory = format_pairs([
        ('total', human_bytes(physical_memory.get('MemTotal'))),
        ('used', human_bytes(used)),
        ('available', human_bytes(physical_memory.get('MemAvailable'))),
        ('free', human_bytes(physical_memory.get('MemFree'))),
        ('buffers', human_bytes(physical_memory.get('Buffers'))),
        ('cached', human_bytes(physical_memory.get('Cached'))),
        ('shared', human_bytes(physical_memory.get('Shmem'))),
        ('swap total', human_bytes(physical_memory.get('SwapTotal'))),
        ('swap used', human_bytes((physical_memory.get('SwapTotal', 0) - physical_memory.get('SwapFree', 0)) or None)),
        ('populated slots', str(len(memory_modules()) or DASH)),
    ])

    appearance = format_pairs([
        ('mode', _colour_mode()),
        ('theme', gsetting('org.gnome.desktop.interface', 'gtk-theme')),
        ('icons', gsetting('org.gnome.desktop.interface', 'icon-theme')),
        ('cursor', gsetting('org.gnome.desktop.interface', 'cursor-theme')),
        ('interface font', gsetting('org.gnome.desktop.interface', 'font-name')),
        ('monospace font', gsetting('org.gnome.desktop.interface', 'monospace-font-name')),
        ('background primary', gsetting('org.gnome.desktop.background', 'primary-color')),
        ('background secondary', gsetting('org.gnome.desktop.background', 'secondary-color')),
        ('wallpaper', _basename_of_uri(
            gsetting('org.gnome.desktop.background', 'picture-uri'))),
        ('wallpaper dark', _basename_of_uri(
            gsetting('org.gnome.desktop.background', 'picture-uri-dark'))),
        ('default browser', default_browser()),
        ('browsers running', running_browsers()),
    ])

    blocks = {
        'Identity': render_table('What this machine calls itself', 'Here/Identity', identity),
        'Firmware': render_table('What brought it up', 'Here/Firmware', firmware),
        'Zone': render_table('The network this machine sits in', 'Here/Zone', zone),
        'System': render_table('What it is running on', 'Here/System', system),
        'Processor': render_table('The silicon doing the work', 'Here/Processor', processor),
        'Memory': render_table('What it is holding', 'Here/Memory', memory),
        'Appearance': render_table('How this desktop is dressed', 'Here/Appearance', appearance),
    }

    modules = memory_modules()
    if modules:
        blocks['Memory Modules'] = render_table(
            'The sticks in the slots', 'Here/MemoryModules', modules)

    temperatures = hwmon_readings(('temp',))
    if temperatures:
        blocks['Thermal'] = render_table(
            'How hot it is running', 'Here/Thermal', temperatures)

    fans = fan_rows()
    if fans:
        blocks['Fans'] = render_table('The air moving through it', 'Here/Fans', fans)

    power = hwmon_readings(('power', 'in', 'curr'))
    if power:
        blocks['Power'] = render_table('What it is drawing', 'Here/Power', power)

    lights = led_rows()
    if lights:
        blocks['Lighting'] = render_table(
            'Every light on the machine, and its colour', 'Here/Lighting', lights)

    seats = sessions()
    if seats:
        blocks['Sessions'] = render_table(
            'Who is on it, and from where', 'Here/Sessions', seats)

    return render_frame('Here', 'The node this connection map starts from', blocks)


def _secure_boot():
    """The SecureBoot EFI variable, whose last byte is the flag. Absent on a
    legacy boot, unreadable without efivarfs — both mean "cannot say"."""
    for path in glob.glob('/sys/firmware/efi/efivars/SecureBoot-*'):
        try:
            with open(path, 'rb') as fh:
                data = fh.read()
            if data:
                return 'enabled' if data[-1] else 'disabled'
        except OSError:
            break
    return DASH


def _search_domain():
    for line in read_text('/etc/resolv.conf', '').splitlines():
        if line.startswith(('search', 'domain')):
            parts = line.split()
            if len(parts) > 1:
                return ' '.join(parts[1:])
    return DASH


def _link_speed(name):
    speed = read_text(f'/sys/class/net/{name}/speed', DASH)
    duplex = read_text(f'/sys/class/net/{name}/duplex', DASH)
    if speed == DASH:
        return DASH
    return f'{speed} Mb/s{"" if duplex == DASH else " " + duplex}'


def _ntp_state():
    fields = dict(item.partition('=')[::2]
                  for item in run(['timedatectl', 'show']).splitlines() if '=' in item)
    if not fields:
        return DASH
    if fields.get('NTP') != 'yes':
        return 'off'
    return 'synchronised' if fields.get('NTPSynchronized') == 'yes' else 'not synchronised'


def _ntp_peer():
    """The NTP server systemd-timesyncd is actually disciplined by, as it reports it.

    Read off `timedatectl show-timesync`, never assumed: no timesyncd (chrony, a
    container, no systemd) is no rows, so the Clock pane says "not reported" instead
    of drawing a server nobody asked. LOOSE-ntp-mount-ntp-clock."""
    fields = dict(item.partition('=')[::2]
                  for item in run(['timedatectl', 'show-timesync']).splitlines() if '=' in item)
    if not fields.get('ServerName') and not fields.get('ServerAddress'):
        return []
    message = dict(part.strip().partition('=')[::2]
                   for part in fields.get('NTPMessage', '').strip('{} ').split(',') if '=' in part)
    server = fields.get('ServerName') or fields.get('ServerAddress')
    if fields.get('ServerName') and fields.get('ServerAddress'):
        server = f"{fields['ServerName']} ({fields['ServerAddress']})"
    return [
        ('ntp server', server),
        ('ntp stratum', message.get('Stratum', DASH)),
        ('ntp jitter', message.get('Jitter', DASH)),
        ('ntp root delay', message.get('RootDelay', DASH)),
        ('ntp poll', fields.get('PollIntervalUSec', DASH)),
    ]


def _pid_one():
    return read_text('/proc/1/comm')


def _cpufreq_mhz(field):
    value = read_int(f'/sys/devices/system/cpu/cpu0/cpufreq/{field}')
    return f'{value / 1000:.0f} MHz' if value else DASH


def _first_temperature(chip_names):
    """The first temperature from whichever of these chips is present — the
    CPU package sensor is called something different on every platform."""
    for chip_directory in sorted(glob.glob(os.path.join(HWMON_ROOT, 'hwmon*')), key=natural_key):
        if read_text(os.path.join(chip_directory, 'name')) not in chip_names:
            continue
        value = read_int(os.path.join(chip_directory, 'temp1_input'))
        if value is not None:
            return f'{value / 1000:.1f} °C'
    return DASH


def _colour_mode():
    """Dark or light, however this desktop happens to say it. Newer GNOME
    answers with `color-scheme`; older ones only ever named the theme."""
    scheme = gsetting('org.gnome.desktop.interface', 'color-scheme')
    if scheme != DASH:
        if 'dark' in scheme:
            return 'dark'
        if 'light' in scheme:
            return 'light'
    theme = gsetting('org.gnome.desktop.interface', 'gtk-theme')
    if theme != DASH:
        return 'dark' if 'dark' in theme.lower() else 'light'
    return DASH


def _basename_of_uri(uri):
    if uri == DASH:
        return DASH
    return os.path.basename(uri.split('?')[0]) or uri


def _filesystem_summary(path):
    try:
        stat = os.statvfs(path)
    except OSError:
        return DASH
    total = stat.f_blocks * stat.f_frsize
    free = stat.f_bavail * stat.f_frsize
    if not total:
        return DASH
    return f'{human_bytes(total - free)} of {human_bytes(total)} used'


def _total_memory():
    for line in read_text('/proc/meminfo', '').splitlines():
        if line.startswith('MemTotal:'):
            parts = line.split()
            if len(parts) > 1:
                return int(parts[1]) * 1024
    return None

# --------------------------------------------------------------------------
# 1 · Network
# --------------------------------------------------------------------------

def report_network():
    addrs = addresses_by_interface()
    route_device, _gateway = default_route()
    rows = []

    for path in sorted(glob.glob('/sys/class/net/*')):
        name = os.path.basename(path)
        operstate = read_text(f'{path}/operstate')
        speed = read_text(f'{path}/speed')
        listed = addrs.get(name, [])

        if name == 'lo':
            kind = 'loopback'
        elif name.startswith(VIRTUAL_PREFIXES):
            kind = 'virtual'
        elif os.path.isdir(f'{path}/wireless') or os.path.isdir(f'{path}/phy80211'):
            kind = 'wireless'
        elif os.path.exists(f'{path}/device'):
            kind = 'ethernet'
        else:
            kind = 'software'

        rows.append({
            # The engine paints a row by `_row_state`; link state is the only
            # honest thing to colour a physical port by.
            '_row_state': 'online' if operstate == 'up' else 'offline',
            'interface': name,
            'kind': kind,
            'state': operstate,
            'carrier': {'1': 'yes', '0': 'no'}.get(read_text(f'{path}/carrier'), DASH),
            'speed': f'{speed} Mb/s' if speed.lstrip('-').isdigit() and int(speed) > 0 else DASH,
            'duplex': read_text(f'{path}/duplex'),
            'mac': read_text(f'{path}/address').upper(),
            'mtu': read_text(f'{path}/mtu'),
            'driver': read_link(f'{path}/device/driver'),
            'bus': read_link(f'{path}/device', DASH),
            'addresses': ', '.join(f"{a['address']}/{a['prefix']}" for a in listed) or DASH,
            'default route': 'yes' if name == route_device else DASH,
            'rx': human_bytes(read_text(f'{path}/statistics/rx_bytes', '0')),
            'tx': human_bytes(read_text(f'{path}/statistics/tx_bytes', '0')),
        })

    physical = [r for r in rows if r['kind'] in ('ethernet', 'wireless')]
    other = [r for r in rows if r['kind'] not in ('ethernet', 'wireless')]

    return render_frame('Network', 'Every network path off this machine', {
        'Physical': render_table('Ports a cable or radio actually terminates on',
                          'Network/Physical', physical),
        'Virtual': render_table('Bridges, loopback and container veth pairs',
                         'Network/Virtual', other),
    })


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


# --------------------------------------------------------------------------
# 3 · Audio
# --------------------------------------------------------------------------

CARD_RE = re.compile(r'^\s*(\d+)\s+\[(\S+)\s*\]:\s*(\S+)\s*-\s*(.*)$')

# Audio over IP is not a card. RAVENNA, AES67, SAP and Dante never appear in
# /proc/asound because nothing about them is a PCM device — the transport is a
# multicast group this machine has joined and a socket it has bound. So the
# audio tab reads them where they actually live: the kernel's membership table
# and the UDP listeners. Discovery of *other* devices stays in DISCOVERED; this
# is only ever the local end of the wire.

AOIP_PORTS = {
    319:  ('PTP',        'event — sync and delay_req, the media clock itself'),
    320:  ('PTP',        'general — announce, follow_up, management'),
    4440: ('Dante',      'audio flow'),
    4444: ('Dante',      'routing and flow setup'),
    4455: ('Dante',      'device control'),
    5004: ('RTP',        'AES67 / RAVENNA media, default port'),
    5005: ('RTCP',       'AES67 / RAVENNA media control'),
    5353: ('mDNS',       'Dante, NMOS and AES67 discovery'),
    8700: ('Dante',      'device monitoring'),
    8701: ('Dante',      'device monitoring'),
    8702: ('Dante',      'device monitoring'),
    8703: ('Dante',      'device monitoring'),
    8704: ('Dante',      'device monitoring'),
    8705: ('Dante',      'device monitoring'),
    8706: ('Dante',      'device monitoring'),
    8707: ('Dante',      'device monitoring'),
    8708: ('Dante',      'device monitoring'),
    8751: ('Dante',      'device status'),
    8752: ('Dante',      'device status'),
    9875: ('SAP / SDP',  'session announcements, RFC 2974'),
}


def _group_from_hex(word):
    """/proc/net/igmp writes the group as the raw 32-bit address in host order.

    On a little-endian box that prints back-to-front — 224.0.0.251 arrives as
    `FB0000E0` — so the bytes come out low-first rather than being reversed.
    """
    try:
        value = int(word, 16)
    except ValueError:
        return None
    octets = [(value >> shift) & 0xFF for shift in (0, 8, 16, 24)]
    return '.'.join(str(part) for part in octets)


def igmp_by_interface():
    """{ifname: {group, ...}} — every IPv4 multicast group each NIC has joined.

    /proc/net/igmp writes the group as the raw 32-bit address in host order, so
    on a little-endian box 224.0.0.251 arrives as `FB0000E0` and the octets come
    out low byte first rather than reversed.
    """
    table = {}
    interface = None
    for line in read_text('/proc/net/igmp', '').splitlines():
        if not line:
            continue
        if not line[0].isspace():
            parts = line.split(':', 1)[0].split()
            interface = parts[1] if len(parts) >= 2 and parts[0].isdigit() else None
            continue
        fields = line.split()
        if not interface or not fields:
            continue
        try:
            value = int(fields[0], 16)
        except ValueError:
            continue
        group = '.'.join(str((value >> shift) & 0xFF) for shift in (0, 8, 16, 24))
        table.setdefault(interface, set()).add(group)
    return table


# The groups that decide whether a wire is audible, and what goes deaf without
# each one. Dante is found on mDNS and nowhere else — Audinate publishes no
# unicast directory — so a NIC outside 224.0.0.251 cannot see a Dante device
# however much Dante traffic is physically arriving on it.
LISTEN_FOR = [
    ('Dante', '224.0.0.251', 'mDNS — _netaudio-arc/cmc/dbc/chan'),
    ('RAVENNA', '224.2.127.254', 'SAP/SDP session announcements'),
    ('AES67', '239.255.255.255', 'SAP/SDP, admin-scoped'),
    ('PTP', '224.0.1.129', 'IEEE 1588 media clock'),
]


def listening_posts():
    """One row per wire, answering the only question that matters: can this
    machine hear audio on it?

    Discovery is not a property of the box, it is a property of each interface.
    A NIC with a live carrier and no IP address never joins a multicast group,
    so no browser ever runs on it and every device on that wire is invisible —
    which reads identically to "there is nothing there" unless the report says
    the carrier is up and the packets are arriving.
    """
    joined = igmp_by_interface()
    addresses = addresses_by_interface()
    rows = []
    for path in sorted(glob.glob('/sys/class/net/*'), key=natural_key):
        name = os.path.basename(path)
        if name == 'lo' or name.startswith(VIRTUAL_PREFIXES):
            continue
        carrier = read_text(f'{path}/carrier', DASH) == '1'
        state = read_text(f'{path}/operstate', DASH)
        groups = joined.get(name, set())
        inet = [a['address'] for a in addresses.get(name, [])
                if a.get('family') == 'inet']
        multicast_rx = read_text(f'{path}/statistics/multicast', DASH)

        if not carrier:
            state_word, verdict = 'offline', 'no link — nothing is plugged in, or the far end is dark'
        elif not inet:
            state_word, verdict = 'unknown', 'DEAF — carrier is up but the NIC has no address, so it joins no discovery group'
        elif not groups & {group for _, group, _ in LISTEN_FOR}:
            state_word, verdict = 'unknown', 'addressed, but no audio listener has joined a group here'
        else:
            state_word, verdict = 'online', 'listening'

        row = {
            '_row_state': state_word,
            'interface': name,
            'link': f'{state}, carrier {"yes" if carrier else "no"}',
            'address': ', '.join(inet) or 'none',
            'multicast rx': multicast_rx,
            'hearing': verdict,
        }
        for label, group, _why in LISTEN_FOR:
            row[label] = 'listening' if group in groups else DASH
        rows.append(row)
    return rows


SOCKET_RE = re.compile(r'^\S+\s+\d+\s+\d+\s+(\S+):(\d+)\s')


def aoip_sockets():
    """UDP listeners sitting on a known audio transport port.

    `ss` names the process only for sockets this user owns, so the column
    degrades to a dash rather than the report needing root to exist at all.
    """
    rows = []
    seen = set()
    for line in run(['ss', '-lunpH']).splitlines():
        match = SOCKET_RE.match(line.strip())
        if not match:
            continue
        address, port = match.group(1), int(match.group(2))
        if port not in AOIP_PORTS:
            continue
        process = DASH
        users = re.search(r'users:\(\("([^"]+)",pid=(\d+)', line)
        if users:
            process = f'{users.group(1)} ({users.group(2)})'
        key = (address, port, process)
        if key in seen:
            continue
        seen.add(key)
        transport, role = AOIP_PORTS[port]
        rows.append({
            '_row_state': 'online',
            'transport': transport,
            'port': str(port),
            'bound to': address,
            'role': role,
            'process': process,
        })
    rows.sort(key=lambda row: (row['transport'], int(row['port']), row['bound to']))
    return rows



def report_audio():
    cards = []
    for line in read_text('/proc/asound/cards', '').splitlines():
        match = CARD_RE.match(line)
        if not match:
            continue
        index, card_id, driver, name = match.groups()
        cards.append({
            '_row_state': 'online',
            'card': index,
            'id': card_id,
            'driver': driver,
            'name': name.strip() or DASH,
            'longname': read_text(f'/proc/asound/card{index}/id', card_id),
        })

    streams = []
    for path in sorted(glob.glob('/proc/asound/card*/pcm*')):
        pcm = os.path.basename(path)
        card = os.path.basename(os.path.dirname(path)).replace('card', '')
        match = re.match(r'pcm(\d+)([pc])', pcm)
        if not match:
            continue
        number, direction = match.groups()
        info = read_text(f'{path}/info', '')
        fields = dict(
            (k.strip().lower(), v.strip())
            for k, _, v in (line.partition(':') for line in info.splitlines()) if _
        )
        streams.append({
            '_row_state': 'online',
            'device': f'hw:{card},{number}',
            'direction': 'playback' if direction == 'p' else 'capture',
            'card': card,
            'name': fields.get('name', DASH),
            'subdevices': fields.get('subdevices', DASH),
            'class': fields.get('class', DASH),
        })

    return render_frame('Audio', 'The audio endpoints this machine presents, on a card or on the wire', {
        'Cards': render_table('Sound cards the kernel has bound', 'Audio/Cards', cards),
        'Streams': render_table('PCM playback and capture devices', 'Audio/Streams', streams),
        'Listening': render_table('Which wires this machine can actually hear audio on',
                           'Audio/Listening', listening_posts(),
                           headers=['interface', 'link', 'address', 'Dante',
                                    'RAVENNA', 'AES67', 'PTP', 'multicast rx',
                                    'hearing']),
        'Ports': render_table('Sockets bound to an audio transport port',
                       'Audio/Ports', aoip_sockets(),
                       headers=['transport', 'port', 'bound to', 'role', 'process']),
    })


# --------------------------------------------------------------------------
# 4 · USB
# --------------------------------------------------------------------------

USB_CLASSES = {
    '00': 'per-interface', '01': 'audio', '02': 'communications', '03': 'HID',
    '05': 'physical', '06': 'image', '07': 'printer', '08': 'mass storage',
    '09': 'hub', '0a': 'CDC data', '0b': 'smart card', '0e': 'video',
    '10': 'audio/video', '11': 'billboard', 'dc': 'diagnostic',
    'e0': 'wireless', 'ef': 'miscellaneous', 'fe': 'application', 'ff': 'vendor',
}


def report_usb():
    rows = []
    for path in sorted(glob.glob('/sys/bus/usb/devices/*')):
        # An entry with no idVendor is an interface, not a device.
        vendor_id = read_text(f'{path}/idVendor', '')
        if not vendor_id:
            continue
        device_class = read_text(f'{path}/bDeviceClass', '').lower()
        rows.append({
            '_row_state': 'online',
            'port': os.path.basename(path),
            'bus': read_text(f'{path}/busnum'),
            'device': read_text(f'{path}/devnum'),
            'vid:pid': f"{vendor_id}:{read_text(f'{path}/idProduct', '')}",
            'manufacturer': read_text(f'{path}/manufacturer'),
            'product': read_text(f'{path}/product'),
            'serial': read_text(f'{path}/serial'),
            'class': USB_CLASSES.get(device_class, device_class or DASH),
            'speed': f"{read_text(f'{path}/speed')} Mb/s",
            'power': read_text(f'{path}/bMaxPower'),
            'driver': read_link(f'{path}/driver'),
        })
    return render_frame('USB', 'Every device on this machine\'s USB busses', {
        'Devices': render_table('Enumerated USB devices, hubs included', 'USB/Devices', rows),
    })


# --------------------------------------------------------------------------
# 5 · Serial
# --------------------------------------------------------------------------

# `type` on an 8250 port is the UART the kernel probed for. 0 is PORT_UNKNOWN —
# a slot the chipset declares and nothing is wired to.
UART_TYPES = {
    '0': 'unknown', '1': '8250', '2': '16450', '3': '16550', '4': '16550A',
    '5': 'Cirrus', '6': '16650', '7': '16650V2', '8': '16750', '9': 'Startech',
    '10': '16C950/954', '11': 'ST16654', '12': 'XR16850', '13': 'RSA',
    '14': 'NS16550A', '15': 'XSCALE', '16': 'RM9000', '17': 'OCTEON',
    '18': 'AR7', '19': 'U6_16550A',
}


def tty_driver(path):
    """The driver actually bound to a port.

    Modern kernels interpose a `serial-base` port device, so `device/driver`
    on an 8250 answers the useless name `port`. The real driver — serial8250,
    ftdi_sio, cdc_acm — is one level up.
    """
    driver = read_link(f'{path}/device/driver')
    if driver in ('port', DASH):
        parent = read_link(f'{path}/device/../driver')
        if parent not in (DASH, 'port'):
            return parent
        return read_link(f'{path}/device/../../driver', driver)
    return driver


def report_serial():
    by_id = {}
    for link in glob.glob('/dev/serial/by-id/*'):
        try:
            by_id[os.path.basename(os.path.realpath(link))] = os.path.basename(link)
        except OSError:
            continue

    rows = []
    for path in sorted(glob.glob('/sys/class/tty/tty*')):
        name = os.path.basename(path)
        # Only ttys with a real device behind them are ports; the rest are
        # virtual consoles, and a connection map has no use for those.
        if not os.path.exists(f'{path}/device'):
            continue
        port_type = read_text(f'{path}/type', '')
        if port_type == '0':
            continue  # A UART slot the kernel probed and found nothing behind.
        rows.append({
            '_row_state': 'online' if os.path.exists(f'/dev/{name}') else 'offline',
            'port': f'/dev/{name}',
            'driver': tty_driver(path),
            'uart': UART_TYPES.get(port_type, port_type or DASH),
            'by-id': by_id.get(name, DASH),
            'irq': read_text(f'{path}/irq'),
            'baud base': read_text(f'{path}/uartclk'),
        })
    return render_frame('Serial', 'Serial ports a control cable can land on', {
        'Ports': render_table('TTY devices with hardware behind them', 'Serial/Ports', rows),
    })


# --------------------------------------------------------------------------
# 6 · GPIO
# --------------------------------------------------------------------------

def report_gpio():
    """GPIO controllers, joined across the two sysfs views of the same chip.

    `/sys/class/gpio/gpiochipNNN` carries label, base and line count but is
    named by GPIO number; `/sys/bus/gpio/devices/gpiochipN` is named the way
    `/dev/gpiochipN` is but carries none of the attributes. Both hang off the
    same platform device, which is how a row gets both halves.
    """
    by_parent = {}
    for path in glob.glob('/sys/class/gpio/gpiochip*'):
        try:
            by_parent[os.path.realpath(f'{path}/device')] = path
        except OSError:
            continue

    rows = []
    for path in sorted(glob.glob('/sys/bus/gpio/devices/gpiochip*'), key=natural_key):
        name = os.path.basename(path)
        attributes = by_parent.get(os.path.dirname(os.path.realpath(path)), path)
        rows.append({
            '_row_state': 'online' if os.path.exists(f'/dev/{name}') else 'offline',
            'chip': name,
            'device': f'/dev/{name}',
            'label': read_text(f'{attributes}/label'),
            'lines': read_text(f'{attributes}/ngpio'),
            'base': read_text(f'{attributes}/base'),
            'char device': read_text(f'{path}/dev'),
            'firmware node': read_link(f'{path}/firmware_node'),
        })
    return render_frame('GPIO', 'Pin-level paths off this machine', {
        'Chips': render_table('GPIO controllers the kernel has bound', 'GPIO/Chips', rows),
    })


# --------------------------------------------------------------------------
# 7 · Vendors
# --------------------------------------------------------------------------

# The hardware ID databases every Linux box already carries. They are the only
# place a numeric vendor ID becomes a name, and reading them beats keeping a
# table here that would go stale the first time a new NIC arrived. Two paths
# per database because distributions moved them and both spellings are live.
ID_DATABASES = {
    'pci': ('/usr/share/hwdata/pci.ids', '/usr/share/misc/pci.ids'),
    'usb': ('/usr/share/hwdata/usb.ids', '/usr/share/misc/usb.ids'),
}

# A vendor line in those files is four hex digits at column zero. Class lines
# start at column zero too (`C 03  Display controller`) and are not vendors, so
# the shape is matched rather than the indent.
VENDOR_ID_RE = re.compile(r'^[0-9a-f]{4}$', re.IGNORECASE)

# Top byte of the PCI class code. The full three-byte code names a programming
# interface nobody reading a connection map wants; the class alone says what
# kind of path the device is, which is the question this tab asks.
PCI_CLASSES = {
    '00': 'unclassified', '01': 'storage', '02': 'network', '03': 'display',
    '04': 'multimedia', '05': 'memory', '06': 'bridge', '07': 'communication',
    '08': 'system peripheral', '09': 'input', '0a': 'docking',
    '0b': 'processor', '0c': 'serial bus', '0d': 'wireless',
    '0e': 'intelligent controller', '0f': 'satellite', '10': 'encryption',
    '11': 'signal processing', '12': 'accelerator', '13': 'instrumentation',
    'ff': 'unassigned',
}


def id_vendors(kind):
    """`{vendor id: name}` read out of pci.ids / usb.ids.

    Only the vendor level is taken. Everything indented under a vendor is a
    device or a subsystem, and this tab groups by who made the thing rather
    than by what the thing is — the per-device names are already on the USB
    tab, read from the devices themselves.

    A missing database is not an error. PCI vendors keep their number and USB
    vendors fall back to the manufacturer string the device declares over the
    wire, which is the same name typed by the same vendor.
    """
    names = {}
    for path in ID_DATABASES.get(kind, ()):
        try:
            with open(path, 'r', encoding='utf-8', errors='replace') as fh:
                for line in fh:
                    if not line[:1].isalnum():
                        continue
                    ident, _, name = line.partition('  ')
                    if VENDOR_ID_RE.match(ident) and name.strip():
                        names[ident.lower()] = name.strip()
        except OSError:
            continue
        if names:
            break
    return names


def joined(values, limit=6):
    """A short list in one cell, with the tail counted rather than dropped.

    A vendor with forty bridges behind it would otherwise put forty names in a
    column six characters wide. Counting the remainder keeps the cell readable
    without letting it imply the list ended.
    """
    unique = []
    for value in values:
        if value and value != DASH and value not in unique:
            unique.append(value)
    if not unique:
        return DASH
    if len(unique) <= limit:
        return ', '.join(unique)
    return f"{', '.join(unique[:limit])} +{len(unique) - limit} more"


def by_vendor(devices):
    grouped = {}
    for device in devices:
        grouped.setdefault(device['vendor'], []).append(device)
    return grouped


def pci_inventory():
    """One entry per PCI function, holding only what a vendor row needs."""
    devices = []
    for path in sorted(glob.glob('/sys/bus/pci/devices/*')):
        vendor = read_text(f'{path}/vendor', '').lower().replace('0x', '')
        if not vendor:
            continue
        code = read_text(f'{path}/class', '').lower().replace('0x', '')
        devices.append({
            'vendor': vendor,
            'kind': PCI_CLASSES.get(code[:2], code[:2] or DASH),
            'driver': read_link(f'{path}/driver'),
        })
    return devices


def usb_inventory():
    """One entry per USB device. Entries with no idVendor are interfaces."""
    devices = []
    for path in sorted(glob.glob('/sys/bus/usb/devices/*')):
        vendor = read_text(f'{path}/idVendor', '').lower()
        if not vendor:
            continue
        devices.append({
            'vendor': vendor,
            'manufacturer': read_text(f'{path}/manufacturer', ''),
            'product': read_text(f'{path}/product', ''),
            'driver': read_link(f'{path}/driver'),
        })
    return devices


def report_vendors():
    """Who made every path off this machine.

    A connection map that names only its own ports stops at the case wall. The
    name on the silicon is what a datasheet, a firmware download and a support
    call are all keyed on, so it belongs in the map beside the port — and it is
    read from the numeric IDs on the bus rather than from a list kept here,
    because the bus is the only copy that is never out of date.

    Grouped by vendor rather than listed per device on purpose: fifty PCI
    functions are a handful of vendors, and a handful of rows answers "whose
    hardware is this bench standing on" at a glance where fifty do not.

    The `bound` column is the one worth reading twice. A vendor whose devices
    are all enumerated and none of them driven is silicon this machine can see
    and cannot use, which reads identically to healthy hardware anywhere else
    in the map.
    """
    pci_names = id_vendors('pci')
    usb_names = id_vendors('usb')

    pci_rows = []
    for vendor, devices in by_vendor(pci_inventory()).items():
        bound = [d for d in devices if d['driver'] != DASH]
        pci_rows.append({
            '_row_state': 'online' if bound else 'unknown',
            'vendor id': vendor,
            'vendor': pci_names.get(vendor, DASH),
            'devices': str(len(devices)),
            'bound': f'{len(bound)} of {len(devices)}',
            'kinds': joined(sorted({d['kind'] for d in devices})),
            'drivers': joined(sorted(d['driver'] for d in bound)),
        })
    pci_rows.sort(key=lambda row: (-int(row['devices']), row['vendor id']))

    usb_rows = []
    for vendor, devices in by_vendor(usb_inventory()).items():
        bound = [d for d in devices if d['driver'] != DASH]
        declared = joined([d['manufacturer'] for d in devices], limit=1)
        usb_rows.append({
            '_row_state': 'online' if bound else 'unknown',
            'vendor id': vendor,
            'vendor': usb_names.get(vendor) or declared,
            'devices': str(len(devices)),
            'bound': f'{len(bound)} of {len(devices)}',
            'products': joined([d['product'] for d in devices], limit=4),
            'drivers': joined(sorted(d['driver'] for d in bound)),
        })
    usb_rows.sort(key=lambda row: (-int(row['devices']), row['vendor id']))

    # The one vendor that is not on a bus. DMI is what the board says about
    # itself before anything enumerates, and it is the name on the invoice.
    chassis = format_pairs([
        ('system', read_text('/sys/class/dmi/id/sys_vendor')),
        ('product', read_text('/sys/class/dmi/id/product_name')),
        ('board', read_text('/sys/class/dmi/id/board_vendor')),
        ('board model', read_text('/sys/class/dmi/id/board_name')),
        ('firmware', read_text('/sys/class/dmi/id/bios_vendor')),
        ('firmware version', read_text('/sys/class/dmi/id/bios_version')),
        ('chassis', read_text('/sys/class/dmi/id/chassis_vendor')),
    ])

    total = len(pci_rows) + len(usb_rows)
    named = sum(1 for row in pci_rows + usb_rows if row['vendor'] != DASH)
    return render_frame('Vendors',
        f'Who made every path off this machine — {total} vendors on the busses, '
        f'{named} of them named', {
            'Chassis': render_table('The vendor of the box itself, before any bus is walked',
                                    'Vendors/Chassis', chassis),
            'PCI': render_table('Vendors on the PCI busses, and whether their silicon is driven',
                                'Vendors/PCI', pci_rows),
            'USB': render_table('Vendors of everything plugged in',
                                'Vendors/USB', usb_rows),
        })


# --------------------------------------------------------------------------
# 8 · Drivers
# --------------------------------------------------------------------------

# Attribute links in a driver folder that are not a bound device. `module` is
# the one that matters — it is how a driver name becomes a module name — and
# the rest are the bind/unbind controls.
DRIVER_LINKS = ('module', 'subsystem')


def modinfo(name):
    """Everything `modinfo` will say about one module, as `{key: [values]}`.

    Keys repeat: a driver declares one `firmware:` line per blob it can load,
    and one `alias:` per device it claims. They are kept as a list so the row
    can count them — the question a driver row answers is whether firmware is
    involved at all, not which forty files it might reach for.
    """
    fields = {}
    for line in run(['modinfo', name]).splitlines():
        key, _, value = line.partition(':')
        key, value = key.strip(), value.strip()
        if key and value:
            fields.setdefault(key, []).append(value)
    return fields


def module_rows():
    """One row per loaded kernel module, out of /proc/modules.

    `origin` is the column this tab exists for. A driver the kernel shipped and
    a driver a vendor handed over on a USB stick are indistinguishable once
    loaded — both appear in the same list, both bind devices the same way — and
    the only thing that separates them is `intree`, which modinfo reads off the
    module itself. A bench running an out-of-tree driver is a bench whose next
    kernel update can silently remove a port from the connection map, and that
    is worth being able to see before it happens rather than after.
    """
    rows = []
    for line in read_text('/proc/modules', '').splitlines():
        parts = line.split()
        if len(parts) < 5:
            continue
        name, size, used, deps, state = parts[:5]
        info = modinfo(name)
        intree = (info.get('intree') or [DASH])[0]
        signer = (info.get('signer') or [''])[0]
        firmware = info.get('firmware') or []

        if state != 'Live':
            row_state = 'offline'
        elif used != '0':
            row_state = 'online'
        else:
            # Loaded and holding nothing. Not broken, not carrying anything —
            # the same reading a NIC with a carrier and no address gets.
            row_state = 'unknown'

        rows.append({
            '_row_state': row_state,
            'module': name,
            'origin': {'Y': 'in tree', 'N': 'out of tree'}.get(intree, DASH),
            'signed by': signer or 'unsigned',
            'state': state.lower(),
            'used by': deps if deps != '-' else (used if used != '0' else DASH),
            'size': human_bytes(size),
            'firmware': f'{len(firmware)} blobs' if firmware else DASH,
            'version': (info.get('version') or [DASH])[0],
            'licence': (info.get('license') or [DASH])[0],
        })
    rows.sort(key=lambda row: row['module'])
    return rows


def bound_driver_rows():
    """Every driver on every bus that has at least one device bound to it.

    A driver bound to nothing is registered, not connected, and a connection
    map has no row for it — but it is counted in Custom below, because 163
    drivers waiting for hardware is the reason a bus looks empty.
    """
    rows = []
    for path in sorted(glob.glob('/sys/bus/*/drivers/*')):
        if not os.path.isdir(path):
            continue
        bus = path.split('/sys/bus/', 1)[-1].split('/')[0]
        module, devices = DASH, []
        for entry in sorted(glob.glob(f'{path}/*'), key=natural_key):
            if not os.path.islink(entry):
                continue
            target = os.path.realpath(entry)
            if os.path.basename(entry) in DRIVER_LINKS:
                if os.path.basename(entry) == 'module':
                    module = os.path.basename(target)
                continue
            if '/devices/' in target:
                devices.append(os.path.basename(target))
        if not devices:
            continue
        rows.append({
            '_row_state': 'online',
            'driver': os.path.basename(path),
            'bus': bus,
            'module': module,
            'devices': str(len(devices)),
            'bound to': joined(devices, limit=4),
        })
    rows.sort(key=lambda row: (-int(row['devices']), row['bus'], row['driver']))
    return rows


def report_drivers():
    """Every driver standing between this machine and something outside it.

    A port on the previous tabs is a hole in the case. What actually crosses it
    is a driver, and the connection map is only true for as long as that driver
    is loaded, bound and from where it says it is from.

    Custom is the verdict rather than a list, and it is a verdict rather than a
    table of out-of-tree modules because on a healthy bench that table is empty
    — and an empty table says "nothing was checked" just as loudly as it says
    "nothing was found".
    """
    modules = module_rows()
    bound = bound_driver_rows()

    registered = sum(1 for path in glob.glob('/sys/bus/*/drivers/*')
                     if os.path.isdir(path))
    out_of_tree = [row['module'] for row in modules if row['origin'] == 'out of tree']
    unsigned = [row['module'] for row in modules if row['signed by'] == 'unsigned']
    with_firmware = [row['module'] for row in modules if row['firmware'] != DASH]

    custom = format_pairs([
        ('modules loaded', str(len(modules))),
        ('drivers registered', str(registered)),
        ('drivers bound to hardware', str(len(bound))),
        ('drivers waiting for hardware', str(registered - len(bound))),
        ('out of tree', f'{len(out_of_tree)} — {joined(out_of_tree)}'
                        if out_of_tree else 'none — every driver came with the kernel'),
        ('unsigned', f'{len(unsigned)} — {joined(unsigned)}'
                     if unsigned else 'none — every module is signed'),
        ('loading firmware', f'{len(with_firmware)} — {joined(with_firmware)}'
                             if with_firmware else 'none'),
        ('kernel taint', read_text('/proc/sys/kernel/tainted', DASH)),
    ])

    return render_frame('Drivers',
        f'Every driver standing between this machine and something outside it — '
        f'{len(bound)} bound, {len(modules)} modules loaded', {
            'Custom': render_table('Where these drivers came from, and how many are carrying anything',
                                   'Drivers/Custom', custom),
            'Bound': render_table('Drivers with hardware actually behind them',
                                  'Drivers/Bound', bound),
            'Modules': render_table('Every module the kernel is holding',
                                    'Drivers/Modules', modules),
        })


# --------------------------------------------------------------------------
# 9 · Exchangers
# --------------------------------------------------------------------------

# Ports whose number names a control protocol. AOIP_PORTS above already names
# the media side of the bench; this is the other half — the protocols the
# Protocols display draws as bridges. The two are merged at lookup rather than
# merged here, so neither table has to know the other exists.
#
# Only registered ports are listed. A number nobody registered is a guess, and
# a guess in this table would put a protocol name on a socket that does not
# speak it — so unregistered ports fall through to Unnamed below, which is the
# honest answer and the more useful one.
PROTOCOL_PORTS = {
    22:    ('SSH',        'shell and tunnels'),
    53:    ('DNS',        'name resolution'),
    67:    ('DHCP',       'server'),
    68:    ('DHCP',       'client'),
    80:    ('HTTP',       'web and REST'),
    111:   ('SunRPC',     'portmapper'),
    123:   ('NTP',        'wall clock'),
    161:   ('SNMP',       'agent — gets and sets'),
    162:   ('SNMP',       'trap sink'),
    443:   ('HTTPS',      'web and REST over TLS'),
    502:   ('Modbus',     'TCP'),
    631:   ('IPP',        'printing'),
    1883:  ('MQTT',       'broker, plain TCP'),
    5432:  ('PostgreSQL', 'database'),
    6379:  ('Redis',      'key/value store'),
    8080:  ('HTTP',       'alternate — proxies and REST'),
    8883:  ('MQTT/TLS',   'broker, MQTT wrapped in TLS'),
    9000:  ('Ember+',     'S101 control'),
    9001:  ('MQTT/ws',    'broker, MQTT tunnelled over WebSockets'),
    65000: ('AES70/OCA',  'OCP.1 control'),
}

PROCESS_RE = re.compile(r'users:\(\("([^"]+)",pid=(\d+)')


def socket_reach(address):
    """Who can get to a socket, read off the address it bound to.

    The distinction this draws is the same one the audio tab draws about a NIC
    with no address: a broker on 127.0.0.1 is running, healthy, and completely
    unreachable from the bench, and nothing about the process says so.
    """
    if address in ('0.0.0.0', '*', '[::]', '::'):
        return 'every interface'
    if address.startswith('127.') or address in ('[::1]', '::1') or '%lo' in address:
        return 'this machine only'
    return f'{address} only'


def protocol_at(port):
    """The protocol a port number names, media table first.

    AOIP_PORTS is asked before PROTOCOL_PORTS because where the two overlap
    this is a bench, not a datacentre: 5353 is mDNS to a network engineer and
    Dante and NMOS discovery to everyone standing here.
    """
    if port in AOIP_PORTS:
        return AOIP_PORTS[port]
    return PROTOCOL_PORTS.get(port)


def listening_sockets():
    """Every listening socket, TCP and UDP, as one list.

    The two families are asked for separately rather than with a single
    `ss -lntup`, because adding the second family puts a netid column in front
    of every row and changes the parse. Asking twice keeps one shape, and the
    transport is known from which question was asked rather than read back out
    of the answer.

    `ss` names the process only for sockets this user owns, so the column
    degrades to a dash rather than the report needing root to exist at all.
    """
    sockets = []
    for flag, transport in (('-ltnpH', 'tcp'), ('-lunpH', 'udp')):
        for line in run(['ss', flag]).splitlines():
            match = SOCKET_RE.match(line.strip())
            if not match:
                continue
            users = PROCESS_RE.search(line)
            sockets.append({
                'transport': transport,
                'address': match.group(1),
                'port': int(match.group(2)),
                'process': users.group(1) if users else DASH,
                'pid': users.group(2) if users else DASH,
            })
    return sockets


def report_exchangers():
    """Where one protocol becomes another on this machine.

    Nothing on a bus declares itself a bridge, so this does not ask. It looks
    at which sockets one process is holding: a broker answering on 1883 and on
    9001 is MQTT arriving as MQTT and leaving as WebSockets, and that is a
    protocol exchange whether or not anything is configured to call it one.

    A process whose sockets all speak one protocol is a server, not an
    exchanger, and stays in Posts below where it belongs. A process with no
    name is one this user does not own — it keeps its posts and cannot be
    grouped, because two root sockets on two protocols are not evidence of one
    process bridging them.
    """
    sockets = listening_sockets()

    posts, unnamed = [], []
    for socket_ in sockets:
        named = protocol_at(socket_['port'])
        row = {
            '_row_state': 'online',
            'transport': socket_['transport'],
            'port': str(socket_['port']),
            'bound to': socket_['address'],
            'reach': socket_reach(socket_['address']),
            'process': (f"{socket_['process']} ({socket_['pid']})"
                        if socket_['process'] != DASH else DASH),
        }
        if named:
            protocol, role = named
            posts.append(dict(row, protocol=protocol, role=role))
        else:
            unnamed.append(row)

    # Column order is written out because a post row is built from a dict that
    # already carries the shared keys, so derived headers would put protocol
    # sixth. Exchangers declares its columns for a different reason: a bench
    # with nothing bridging is the normal case, and a table that loses its
    # headings when it is empty reads as broken rather than as quiet.
    post_headers = ['protocol', 'transport', 'port', 'bound to', 'reach', 'role', 'process']
    exchanger_headers = ['process', 'exchanges', 'ports', 'reach', 'verdict']
    posts.sort(key=lambda row: (row['protocol'], int(row['port']), row['bound to']))
    unnamed.sort(key=lambda row: (int(row['port']), row['transport'], row['bound to']))

    held = {}
    for row in posts:
        if row['process'] == DASH:
            continue
        held.setdefault(row['process'], []).append(row)

    exchangers = []
    for process, rows in held.items():
        protocols = sorted({row['protocol'] for row in rows})
        if len(protocols) < 2:
            continue
        reachable = [row for row in rows if row['reach'] != 'this machine only']
        exchangers.append({
            '_row_state': 'online' if reachable else 'unknown',
            'process': process,
            'exchanges': ' ⇄ '.join(protocols),
            'ports': joined([f"{row['protocol']} {row['port']}/{row['transport']}"
                             for row in rows]),
            'reach': joined(sorted({row['reach'] for row in rows})),
            'verdict': ('crossing here is reachable from the bench' if reachable else
                        'DEAF — every side of this exchange is bound to loopback, '
                        'so nothing off this machine can cross it'),
        })
    exchangers.sort(key=lambda row: row['process'])

    return render_frame('Exchangers',
        f'Where one protocol becomes another on this machine — {len(exchangers)} '
        f'crossing, {len(posts)} named posts, {len(unnamed)} ports with no name', {
            'Exchangers': render_table('Processes holding more than one protocol at once',
                                       'Exchangers/Crossing', exchangers,
                                       headers=exchanger_headers),
            'Posts': render_table('Every listening socket whose port names a protocol',
                                  'Exchangers/Posts', posts, headers=post_headers),
            'Unnamed': render_table('Open ports this report cannot name — every one is a way '
                                    'in the connection map does not describe',
                                    'Exchangers/Unnamed', unnamed),
        })


# --------------------------------------------------------------------------
# Writing — one folder per tab, numbered so the frame tree orders them the way
# the server's natural_key sort already reads numeric prefixes.
# --------------------------------------------------------------------------

REPORTS = [
    ('0_Here', 'here', report_here),
    ('1_Network', 'network', report_network),
    ('2_Clock', 'clock', report_clock),
    ('3_Audio', 'audio', report_audio),
    ('4_USB', 'usb', report_usb),
    ('5_Serial', 'serial', report_serial),
    ('6_GPIO', 'gpio', report_gpio),
    ('7_Vendors', 'vendors', report_vendors),
    ('8_Drivers', 'drivers', report_drivers),
    ('9_Exchangers', 'exchangers', report_exchangers),
]


def node_name(report):
    """The folder this node's frames belong in, from the report's own Identity.

    Read back out of the built report rather than probed a second time, so the
    directory name and the `hostname` row inside it cannot disagree. Anything a
    path cannot hold is replaced, because a hostname is not required to be a
    legal filename.
    """
    for stem, body in report.values():
        for section in body.values():
            block = (section.get('blocks') or {}).get('Identity')
            for row in (block or {}).get('data') or []:
                if row.get('property') == 'hostname' and row.get('value'):
                    name = str(row['value']).strip()
                    name = re.sub(r'[^\w .()-]+', '_', name).strip(' .')
                    if name:
                        return name
    return 'unknown-node'


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--out', default=None,
                        help='display folder to write frames into '
                             '(default: APK:OS/Interfaces/<node>)')
    parser.add_argument('--node', default=None,
                        help='node folder name (default: hostname from Here/Identity)')
    parser.add_argument('--stdout', action='store_true',
                        help='print the whole report and write nothing')
    parser.add_argument('--ptp-seconds', type=int, default=PTP_CAPTURE_SECONDS,
                        help='seconds to listen for PTP on the wire (0 disables)')
    args = parser.parse_args()

    # The only probe with a knob, so it is threaded rather than made global.
    overrides = {'2_Clock': {'ptp_seconds': args.ptp_seconds}}

    report = {}
    for folder, stem, builder in REPORTS:
        try:
            report[folder] = (stem, builder(**overrides.get(folder, {})))
        except Exception as exc:                      # noqa: BLE001 — one broken
            report[folder] = (stem, render_frame(            # probe must not silence
                folder.split('_', 1)[-1],             # the other eight.
                f'This section could not be read: {exc}',
                {'Error': render_table('What went wrong', f'{folder}/Error',
                                format_pairs([('error', str(exc))]))},
            ))

    if args.stdout:
        json.dump({stem: body for stem, body in report.values()},
                  sys.stdout, indent=2, sort_keys=False)
        sys.stdout.write('\n')
        return 0

    # The node folder is decided AFTER the probes run, because its name comes
    # out of the report rather than from a separate call to the OS.
    node = args.node or node_name(report)
    out_directory = args.out or os.path.join(DISPLAY_DIRECTORY, node)
    print(f'node: {node}  ->  {os.path.relpath(out_directory, REPOSITORY_ROOT)}')

    for folder, (stem, body) in report.items():
        target = os.path.join(out_directory, folder)
        os.makedirs(target, exist_ok=True)
        path = os.path.join(target, f'{stem}.json')
        with open(path, 'w', encoding='utf-8') as fh:
            json.dump(body, fh, indent=2, sort_keys=False)
            fh.write('\n')
        counted = sum(len(block.get('data', []))
                      for section in body.values()
                      for block in section.get('blocks', {}).values())
        print(f'{os.path.relpath(path, REPOSITORY_ROOT)} — {counted} rows')
    return 0


if __name__ == '__main__':
    sys.exit(main())
