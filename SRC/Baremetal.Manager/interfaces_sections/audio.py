# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""3_Audio: sound cards, AoIP ports, IGMP groups and the sockets listening for audio.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import glob
import os
import re

from .common import (
    DASH,
    VIRTUAL_PREFIXES,
    addresses_by_interface,
    natural_key,
    read_text,
    render_frame,
    render_table,
    run,
)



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
