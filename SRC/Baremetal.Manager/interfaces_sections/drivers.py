# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""8_Drivers: kernel modules and the devices bound to them.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import glob
import os

from .common import (
    DASH,
    format_pairs,
    human_bytes,
    natural_key,
    read_text,
    render_frame,
    render_table,
    run,
)
from .vendors import joined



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
