# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""What the box itself is: sensors, fans, LEDs, CPU, memory, sessions, browsers.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import glob
import os
import re

from .common import DASH, human_bytes, natural_key, read_link, read_text, run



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
