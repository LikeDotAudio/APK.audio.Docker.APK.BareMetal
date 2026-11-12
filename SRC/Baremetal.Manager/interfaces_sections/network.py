# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""1_Network: every interface, its addresses and its link.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import glob
import os

from .common import (
    DASH,
    VIRTUAL_PREFIXES,
    addresses_by_interface,
    default_route,
    human_bytes,
    read_link,
    read_text,
    render_frame,
    render_table,
)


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
