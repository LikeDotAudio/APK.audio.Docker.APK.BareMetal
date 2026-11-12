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
from interfaces_sections.common import (  # noqa: F401 — re-exported: interfaces_report.<name>
    DASH,
    DISPLAY_DIRECTORY,
    REPORT_STAMP,
    REPOSITORY_ROOT,
    TOPIC_ROOT,
    VIRTUAL_PREFIXES,
    addresses_by_interface,
    default_route,
    format_pairs,
    human_bytes,
    human_duration,
    nameservers,
    natural_key,
    read_link,
    read_text,
    render_frame,
    render_table,
    run,
    time_zone,
)
from interfaces_sections.host_readers import (  # noqa: F401 — re-exported: interfaces_report.<name>
    CHASSIS_TYPES,
    HWMON_ROOT,
    HWMON_UNITS,
    LED_ROOT,
    _active_trigger,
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
from interfaces_sections.here import (  # noqa: F401 — re-exported: interfaces_report.<name>
    _basename_of_uri,
    _colour_mode,
    _cpufreq_mhz,
    _filesystem_summary,
    _first_temperature,
    _link_speed,
    _ntp_peer,
    _ntp_state,
    _pid_one,
    _search_domain,
    _secure_boot,
    _total_memory,
    report_here,
)
from interfaces_sections.network import (  # noqa: F401 — re-exported: interfaces_report.<name>
    report_network,
)
from interfaces_sections.clock import (  # noqa: F401 — re-exported: interfaces_report.<name>
    PTP_CAPTURE_SECONDS,
    PTP_WIRE_HEADERS,
    ptp_monitor_binary,
    ptp_wire_capture,
    ptp_wire_rows,
    ptp_wire_summary,
    report_clock,
)
from interfaces_sections.audio import (  # noqa: F401 — re-exported: interfaces_report.<name>
    AOIP_PORTS,
    CARD_RE,
    LISTEN_FOR,
    SOCKET_RE,
    _group_from_hex,
    aoip_sockets,
    igmp_by_interface,
    listening_posts,
    report_audio,
)
from interfaces_sections.devices import (  # noqa: F401 — re-exported: interfaces_report.<name>
    UART_TYPES,
    USB_CLASSES,
    report_gpio,
    report_serial,
    report_usb,
    tty_driver,
)
from interfaces_sections.vendors import (  # noqa: F401 — re-exported: interfaces_report.<name>
    ID_DATABASES,
    PCI_CLASSES,
    VENDOR_ID_RE,
    by_vendor,
    id_vendors,
    joined,
    pci_inventory,
    report_vendors,
    usb_inventory,
)
from interfaces_sections.drivers import (  # noqa: F401 — re-exported: interfaces_report.<name>
    DRIVER_LINKS,
    bound_driver_rows,
    modinfo,
    module_rows,
    report_drivers,
)
from interfaces_sections.exchangers import (  # noqa: F401 — re-exported: interfaces_report.<name>
    PROCESS_RE,
    PROTOCOL_PORTS,
    listening_sockets,
    protocol_at,
    report_exchangers,
    socket_reach,
)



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
