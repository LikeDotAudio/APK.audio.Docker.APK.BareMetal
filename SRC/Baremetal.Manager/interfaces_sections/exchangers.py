# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""9_Exchangers: which protocol speaks on which listening socket.

Part of interfaces_report.py's census, split out by report family (ROAD-3756);
interfaces_report re-exports every name, and its REPORTS table is unchanged.
"""


import re

from .audio import AOIP_PORTS, SOCKET_RE
from .common import DASH, render_frame, render_table, run
from .vendors import joined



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
