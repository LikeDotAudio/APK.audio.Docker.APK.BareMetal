# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""7_Vendors: who made what — PCI and USB ids joined to their vendor names.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import glob
import re

from .common import DASH, format_pairs, read_link, read_text, render_frame, render_table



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
