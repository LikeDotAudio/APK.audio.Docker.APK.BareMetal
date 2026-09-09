#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""🗺️ ARP and Ping Sweep — Layer-2 truth for network discovery.

Discovers local network hosts using standard tools (`ping`, `/proc/net/arp`, `ip neigh`)
and formats telemetry records for the topic:
  APK.audio/System/BareMetal/PI/{host}/discovery/arp_and_ping_sweep
"""
import os
import re
import subprocess
import sys

TOPIC_TEMPLATE = "APK.audio/System/BareMetal/PI/{host}/discovery/arp_and_ping_sweep"


def get_arp_table() -> list[dict]:
    """Parse ARP entries from /proc/net/arp or `ip neigh`."""
    entries = []
    if os.path.exists("/proc/net/arp"):
        try:
            with open("/proc/net/arp", encoding="utf-8") as fh:
                lines = fh.readlines()[1:]
            for line in lines:
                parts = line.split()
                if len(parts) >= 6 and parts[3] != "00:00:00:00:00:00":
                    entries.append({
                        "ip": parts[0],
                        "hw_type": parts[1],
                        "mac": parts[3],
                        "device": parts[5]
                    })
        except OSError:
            pass

    if not entries:
        try:
            res = subprocess.run(["ip", "neigh"], capture_output=True, text=True, check=False)
            for line in res.stdout.splitlines():
                parts = line.split()
                if len(parts) >= 5 and "lladdr" in parts:
                    idx = parts.index("lladdr")
                    entries.append({
                        "ip": parts[0],
                        "mac": parts[idx + 1],
                        "device": parts[2] if len(parts) > 2 else "eth0"
                    })
        except Exception:
            pass

    return entries


def main():
    entries = get_arp_table()
    print(f"Discovered {len(entries)} ARP entries:")
    for entry in entries:
        print(f"  {entry['ip']} -> {entry['mac']} ({entry.get('device', 'unknown')})")


if __name__ == "__main__":
    main()
