# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""0_Here: the machine this runs on, and the small readers its tables use.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import glob
import os
import socket
import time

from .common import (
    DASH,
    addresses_by_interface,
    default_route,
    format_pairs,
    human_bytes,
    human_duration,
    nameservers,
    natural_key,
    read_text,
    render_frame,
    render_table,
    run,
    time_zone,
)
from .host_readers import (
    CHASSIS_TYPES,
    HWMON_ROOT,
    cpu_caches,
    cpu_field,
    cpu_megahertz,
    cpu_model,
    cpu_topology,
    default_browser,
    fan_rows,
    gsetting,
    hwmon_readings,
    led_rows,
    meminfo,
    memory_modules,
    read_int,
    running_browsers,
    sessions,
)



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
