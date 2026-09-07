#!/usr/bin/env bash
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
# Grant the network capabilities PTP and AVB cannot work without.
#
# ---------------------------------------------------------------------------
# Why this file exists at all
#
# `apkaudio-orchestrator` runs the AVB/AVDECC and PTP agents in-process, and
# `ptp-monitor` is the standalone scanner the Clock window reads. Both need:
#
#   CAP_NET_RAW           AVDECC is Layer 2 (ethertype 0x88F7) and gPTP is too;
#                         neither is reachable through an IP socket. PTP also
#                         needs AF_PACKET capture to see frames the kernel would
#                         otherwise hand to nobody.
#   CAP_NET_BIND_SERVICE  PTPv1 and PTPv2 are UDP 319/320, and this host has
#                         net.ipv4.ip_unprivileged_port_start = 1024, which puts
#                         both out of reach of an ordinary process.
#
# Without them the symptoms are two sentences that do not mention capabilities:
# `raw packet capture denied` from AVB, and `no transport could be opened —
# agent not running` from PTP. Measured on this bench 2026-08-28: zero
# transports, `"udp_ports": 0`, `"l2": false`, `"clocks": []` — with at least
# three PTP clocks on the network, and `enp5s0f0`/`enp5s0f1` joined only to
# 224.0.0.1, never to 224.0.1.129 or the L2 gPTP group 01:1b:19:00:00:00.
#
# THE CAPS LIVE ON THE INODE, AND `cargo build` WRITES A NEW INODE.
#
# That is the whole difficulty. A grant made by hand is correct until the next
# build, which makes it a per-build ritual — and a ritual is forgotten precisely
# when the measurement matters. `cargo_workspace.py` already tries `sudo -n
# setcap` after every build for exactly this reason; on a bench with no
# passwordless sudo that attempt fails instantly and silently, which is how this
# came to look like a missing feature rather than a missing sudoers line.
#
# So there are two ways to use this script, and only the second one ends the
# ritual:
#
#   sudo ./grant-net-caps.sh              grant once, until the next build
#   sudo ./grant-net-caps.sh --install    write the sudoers snippet, after which
#                                         cargo_workspace.py grants them itself,
#                                         every build
# ---------------------------------------------------------------------------

set -euo pipefail

CAPS="cap_net_raw,cap_net_admin,cap_net_bind_service+eip"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$HERE/.." && pwd)"
SUDOERS_FILE="/etc/sudoers.d/apkaudio-setcap"

# Where cargo actually writes. The repo's .cargo/config.toml redirects every
# build to <repo>/target — the colon in "APK:BareMetal/backend" breaks the
# LD_LIBRARY_PATH cargo builds from a per-workspace target dir — so guessing
# <crate>/target finds nothing. Same reasoning as cargo_workspace.py's
# cargo_target_dir().
TARGET="${CARGO_TARGET_DIR:-$REPO/target}"

BINARIES=()
for mode in release debug; do
    for name in apkaudio-orchestrator ptp-monitor; do
        [ -x "$TARGET/$mode/$name" ] && BINARIES+=("$TARGET/$mode/$name")
    done
done

if [ ${#BINARIES[@]} -eq 0 ]; then
    echo "🛑 Nothing built yet under $TARGET. Run a build first:"
    echo "     python3 $HERE/cargo_workspace.py --build"
    exit 1
fi

install_sudoers() {
    # Narrow on purpose: setcap, one capability set, two named paths, and
    # nothing else. A blanket NOPASSWD on setcap is a local root escalation —
    # setcap can grant cap_setuid to any binary the invoker can write to — so
    # the paths are spelled out and the capability string is pinned.
    #
    # Written through visudo -c on a temp file. A syntactically invalid file in
    # /etc/sudoers.d locks the account out of sudo entirely, and recovering from
    # that needs a root shell this bench may not have.
    local tmp
    tmp="$(mktemp)"
    {
        echo "# APK.audio — PTP (UDP 319/320) and AVB/AVDECC (Layer 2) capabilities."
        echo "# Written by APK:BareMetal/grant-net-caps.sh --install."
        echo "#"
        echo "# Narrow by design. setcap can grant cap_setuid to any binary the"
        echo "# invoker can write to, so this permits ONE capability set on TWO"
        echo "# named paths and nothing else. Those paths are inside a repository"
        echo "# the invoking user already controls, so this grants no privilege"
        echo "# they could not otherwise obtain by editing the source and"
        echo "# rebuilding — which is the bar this has to clear, and does."
        echo "#"
        echo "# Remove with:  sudo rm $SUDOERS_FILE"
        # The commas MUST be escaped. sudoers treats `,` as the separator
        # between commands in a Cmnd_Spec_List, so an unescaped capability set
        # is parsed as three commands -- and `cap_net_admin` is not a
        # fully-qualified path, which is the error visudo reports. sudoers(5)
        # requires `, : = \` and whitespace in a command ARGUMENT to be
        # backslash-escaped; only the comma occurs here, and `+eip` is fine.
        local caps_escaped="${CAPS//,/\\,}"
        for mode in release debug; do
            for name in apkaudio-orchestrator ptp-monitor; do
                echo "$SUDO_TARGET_USER ALL=(root) NOPASSWD: /usr/sbin/setcap $caps_escaped $TARGET/$mode/$name"
            done
        done
    } > "$tmp"

    if ! visudo -c -f "$tmp" >/dev/null; then
        echo "🛑 The generated sudoers snippet does not parse. Not installing it."
        rm -f "$tmp"
        exit 1
    fi
    install -m 0440 -o root -g root "$tmp" "$SUDOERS_FILE"
    rm -f "$tmp"
    echo "✅ Installed $SUDOERS_FILE"
    echo "   cargo_workspace.py's 'sudo -n setcap' now succeeds on every build."
    echo "   The per-build ritual is over."
}

SUDO_TARGET_USER="${SUDO_USER:-$(id -un)}"

if [ "$(id -u)" -ne 0 ]; then
    echo "🛑 Needs root — setcap writes an extended attribute on the inode."
    echo "     sudo $0 ${*:-}"
    exit 1
fi

if [ "${1:-}" = "--install" ]; then
    install_sudoers
fi

echo "Granting $CAPS"
for binary in "${BINARIES[@]}"; do
    setcap "$CAPS" "$binary"
    printf '  ✅ %s\n     %s\n' "$binary" "$(getcap "$binary")"
done

cat <<'NOTE'

Now prove it reached the NIC, which is the check most likely to be skipped.
A granted binary that never joins the groups still hears nothing, because the
frames are dropped by the multicast filter before any socket sees them:

    ip maddr show dev enp5s0f0 | grep -E '01:00:5e:00:01:81|01:1b:19:00:00:00'

224.0.1.129 is PTP over UDP; 01:1b:19:00:00:00 is L2 gPTP. Both should appear
while ptp-monitor is running. Then take a real capture:

    ptp-monitor --json --seconds 6
NOTE
