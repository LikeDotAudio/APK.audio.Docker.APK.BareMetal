# PODS/POD.THICK/NODE.BareMetal — the terminal-node image.
#   docker compose -f 'PODS/POD.THICK/NODE.BareMetal/Docker/docker-compose.yml' up -d
# ONE image, deployed to every terminal machine: the supervisor plus every
# bare-metal agent it can start. Which of them run on a given box is a roster
# decision (agents.json + APK_AGENT_* overrides), not a second image.
# ⚠️ The build context is the REPO ROOT (`context: ../..`), so every COPY below
#    is repo-root-relative.
# WHAT IS NOT HERE: the front end. This node job is the bus, not a UI — not
# even Gui_Frames any more (PLAN-3427.01): the orchestrator presents every panel
# it generates retained at Gui/Panels/<key>, and the static frames are
# WEB.Frontend-Assets' own image's.

# ---------- build ----------
FROM rust:1.94-bookworm AS build

# midir (MIDI) wants ALSA headers; smpte2138 wants protoc. python3-dev and
# maturin build the oaRustCore wheel below: pyo3 reads the interpreter's config
# at compile time, and bookworm's python3 here is the SAME 3.11 the runtime
# stage installs, so the wheel's ABI tag matches the interpreter that loads it.
RUN apt-get update && apt-get install -y --no-install-recommends \
        libasound2-dev pkg-config protobuf-compiler python3-dev python3-pip \
    && rm -rf /var/lib/apt/lists/* \
    && pip3 install --no-cache-dir --break-system-packages 'maturin>=1.0,<2.0'

WORKDIR /src

# Not the default <workspace>/target: that lands under a path containing a
# colon, and cargo puts <target-dir>/*/deps on LD_LIBRARY_PATH before running
# anything it built — the colon is that variable separator, so the build dies
# with "failed to join paths from $LD_LIBRARY_PATH together" before compiling.
ENV CARGO_TARGET_DIR=/src/target

# ⚠️ SOURCE AND DESTINATION ARE THE SAME NAME, AND THAT IS THE WHOLE RULE. The
#    node lands at the path it has in a checkout, so every relative path a crate
#    writes resolves inside the image exactly as on disk.
# The destination therefore carries `PODS/POD.THICK/` and `SRC/` too: a crate
# that leaves the node and comes back counts levels from the repo root. It said
# `APK:DOCKERS/` until PLAN-3316.01, one level shallower than the checkout, and
# that is why `SRC/contracts` could not resolve in both: the link counted three
# levels for the image and a checkout needs four. It counts four now, and so
# does this destination.
# `apkaudio-data-migration` is the one that does — Core's [patch] reaches it
# OUT with ../../../../POD.THIN/Softapps/MANAGEMENT_AND_UTILITIES/MANAGEMENT.DataMigration.
# (It used to reach contracts BACK through this node's SRC/contracts, a cycle
# across two pods; its manifest has no contracts dependency any more.) With the
# node at a shallower destination the walk went off the top of the tree and
# cargo reported "failed to read /APK:audio:WebPortal/SRC/…/Cargo.toml", minutes
# in. Giving a crate its own copy of contracts makes cargo compile a second
# apkaudio-contracts — same crate name, different package, type mismatch.
# Changing a destination changes the depth every relative path counts on and
# breaks a path dependency or an include_str! at COMPILE time, inside an image.
# DISCOVERY.Engine and DATABUS.Broker.MQTT copy the same trees: one layout.
COPY rust-toolchain.toml ./
# THE WHOLE NODE, AT ITS OWN SHAPE. Five separate COPYs naming subdirectories
# stood here and all five went stale in one commit when `backend/` dissolved —
# the build then failed on the first, minutes into the stage. Copying the
# directory whole is what survives the NEXT rename, and there has been one every
# few hours.
# The cost is bounded by .dockerignore at the context root: **/node_modules and
# **/target are excluded, which is 281 MB of contracts/node_modules alone. What
# crosses the wire is ~18 MB.
# JSON-array form because the tree contains directories with spaces; the shell
# form splits on whitespace and reads those as several sources.
COPY ["PODS/POD.THICK/NODE.BareMetal/SRC", "./PODS/POD.THICK/NODE.BareMetal/SRC"]
# EVERY DISCOVERY.Engine WORKSPACE MEMBER, each its own repository at the pod
# root, at its checkout path — the same members DISCOVERY.Engine/SRC/Cargo.toml
# names; keep the two in step (`.apk.scripts/check_baremetal_copies.py` at the
# monorepo root checks it in a second, with no Docker).
# KEPT BY DESIGN, AND FOR ONE READER NOW — the config.ini staging RUN below. The
# orchestrator publishes every module's config retained at
# APK.audio/System/Protocols/<module>/config and answers /api/config from the
# staged files; it stages every member's config.ini by finding it under
# /src/PODS/POD.THICK, so a member left out here has its config silently missing
# from /api/config. That is why the list is the member list.
# CARGO NO LONGER NEEDS THEM (2026-10-30 audit). Core links no plugin crate:
# the five `python`-feature protocol crates and the AES70 dev-dependency are
# gone, and what is left (RUNNER, BENCH, contracts, DataMigration) is named by
# repository and version in Core's manifests and patched back to these paths.
# The plugin images (apk-plugins:local) do not carry the config files at their
# source shape, and depending on that image here would make this build fail
# whenever the engine's had not run first — so the sources stay the artefact.
# PLUGIN.SQL is NOT copied: it left the DISCOVERY.Engine workspace
# (PLAN-3406.01) and Core names it nowhere, so `cargo metadata` on Core
# resolves without it (checked 2026-10-30 against a tree built from this
# file's COPY list).
COPY ["PODS/POD.THICK/LIBRARY/LIB.MAC_LOOKUP/SRC",    "./PODS/POD.THICK/LIBRARY/LIB.MAC_LOOKUP/SRC"]
COPY ["PODS/POD.THICK/LIBRARY/LIB.EMBER/SRC",         "./PODS/POD.THICK/LIBRARY/LIB.EMBER/SRC"]
COPY ["PODS/POD.THICK/LIBRARY/LIB.MQTT/SRC",          "./PODS/POD.THICK/LIBRARY/LIB.MQTT/SRC"]
COPY ["PODS/POD.THICK/LIBRARY/LIB.SNMP/SRC",          "./PODS/POD.THICK/LIBRARY/LIB.SNMP/SRC"]
COPY ["PODS/POD.THICK/LIBRARY/LIB.BENCH/SRC",         "./PODS/POD.THICK/LIBRARY/LIB.BENCH/SRC"]
COPY ["PODS/POD.THICK/INSTRUMENTS",                     "./PODS/POD.THICK/INSTRUMENTS"]
COPY ["PODS/POD.THICK/DATA/DATA.ESP32/SRC",        "./PODS/POD.THICK/DATA/DATA.ESP32/SRC"]
COPY ["PODS/POD.THICK/DATA/DATA.NETWORK/SRC",      "./PODS/POD.THICK/DATA/DATA.NETWORK/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.AES67/SRC",      "./PODS/POD.THICK/PLUGINS/PLUGIN.AES67/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.AES70/SRC",      "./PODS/POD.THICK/PLUGINS/PLUGIN.AES70/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.DANTE/SRC",      "./PODS/POD.THICK/PLUGINS/PLUGIN.DANTE/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.MILAN/SRC",      "./PODS/POD.THICK/PLUGINS/PLUGIN.MILAN/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.PING/SRC",       "./PODS/POD.THICK/PLUGINS/PLUGIN.PING/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.SOUNDCARD_IN/SRC",  "./PODS/POD.THICK/PLUGINS/PLUGIN.SOUNDCARD_IN/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.SOUNDCARD_OUT/SRC", "./PODS/POD.THICK/PLUGINS/PLUGIN.SOUNDCARD_OUT/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.PTP/SRC",        "./PODS/POD.THICK/PLUGINS/PLUGIN.PTP/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.DNSSD/SRC",      "./PODS/POD.THICK/PLUGINS/PLUGIN.DNSSD/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.PRINTERS/SRC",   "./PODS/POD.THICK/PLUGINS/PLUGIN.PRINTERS/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.RAVENNA/SRC",    "./PODS/POD.THICK/PLUGINS/PLUGIN.RAVENNA/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.SAP/SRC",        "./PODS/POD.THICK/PLUGINS/PLUGIN.SAP/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.APPLETV/SRC",    "./PODS/POD.THICK/PLUGINS/PLUGIN.APPLETV/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.CHROMECAST/SRC", "./PODS/POD.THICK/PLUGINS/PLUGIN.CHROMECAST/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.PLAYSTATION/SRC", "./PODS/POD.THICK/PLUGINS/PLUGIN.PLAYSTATION/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.NETBOX/SRC",     "./PODS/POD.THICK/PLUGINS/PLUGIN.NETBOX/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.NETGEAR/SRC",    "./PODS/POD.THICK/PLUGINS/PLUGIN.NETGEAR/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.TRENDNET/SRC",   "./PODS/POD.THICK/PLUGINS/PLUGIN.TRENDNET/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.MIDI/SRC",       "./PODS/POD.THICK/PLUGINS/PLUGIN.MIDI/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.NMOS/SRC",       "./PODS/POD.THICK/PLUGINS/PLUGIN.NMOS/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL/SRC", "./PODS/POD.THICK/PLUGINS/PLUGIN.NMOS_CONTROL/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.OSC/SRC",        "./PODS/POD.THICK/PLUGINS/PLUGIN.OSC/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.VISA/SRC",       "./PODS/POD.THICK/PLUGINS/PLUGIN.VISA/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.NDI/SRC",        "./PODS/POD.THICK/PLUGINS/PLUGIN.NDI/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.DESKTOP_MONITOR/SRC", "./PODS/POD.THICK/PLUGINS/PLUGIN.DESKTOP_MONITOR/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.SERIAL_COM/SRC", "./PODS/POD.THICK/PLUGINS/PLUGIN.SERIAL_COM/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.WIFI/SRC",       "./PODS/POD.THICK/PLUGINS/PLUGIN.WIFI/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.NIC/SRC",        "./PODS/POD.THICK/PLUGINS/PLUGIN.NIC/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.BLUETOOTH/SRC",  "./PODS/POD.THICK/PLUGINS/PLUGIN.BLUETOOTH/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.TRUNK_CASTER/SRC", "./PODS/POD.THICK/PLUGINS/PLUGIN.TRUNK_CASTER/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.TRUNK_SIM/SRC",    "./PODS/POD.THICK/PLUGINS/PLUGIN.TRUNK_SIM/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.SPACENAVIGATOR/SRC", "./PODS/POD.THICK/PLUGINS/PLUGIN.SPACENAVIGATOR/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.MACHINE/SRC",    "./PODS/POD.THICK/PLUGINS/PLUGIN.MACHINE/SRC"]
COPY ["PODS/POD.THICK/PLUGINS/PLUGIN.SNMP/SRC",       "./PODS/POD.THICK/PLUGINS/PLUGIN.SNMP/SRC"]
# Last, because it is the one that names all the others: the workspace
# manifest, the lockfile and RUNNER (apk-plugin-runner).
COPY ["PODS/POD.THICK/DISCOVERY.Engine/SRC",                    "./PODS/POD.THICK/DISCOVERY.Engine/SRC"]
COPY ["contracts", "./contracts"]

# contracts/tokens rides along in the COPY above and must: tokens.rs compiles
# the brand token in with include_str! rather than reading it at run time, so
# the contracts crate does not build without it.

# Protocol-visa embeds the device knowledge base at COMPILE time, so a binary
# running anywhere recognises an instrument with no on-disk copy. A tree without
# it does not fail at runtime — it fails to build.
# It lives in PODS/POD.THICK/INSTRUMENTS/_komand, copied with the members above,
# and apkaudio-visa's build.rs finds it there by walking up.

# THE ONE CRATE `Core` DEPENDS ON THAT IS NOT UNDER POD.THICK. oaRustCore
# re-exports apkaudio-data-migration as data_migration (the CSV door reads its
# importer). Its manifest names its four importers and their test_* runners
# under the sibling DATATYPE.wireless.* softapps by relative path, so those
# four folders come too — and nothing else of POD.THIN/Softapps. (The whole
# Softapps tree was copied here until the 2026-10-30 audit.) The destination
# mirrors the source, so the relative paths resolve only at their real position.
COPY ["PODS/POD.THIN/Softapps/MANAGEMENT_AND_UTILITIES/MANAGEMENT.DataMigration", "./PODS/POD.THIN/Softapps/MANAGEMENT_AND_UTILITIES/MANAGEMENT.DataMigration"]
COPY ["PODS/POD.THIN/Softapps/DATATYPE/DATATYPE.wireless.IAS",                    "./PODS/POD.THIN/Softapps/DATATYPE/DATATYPE.wireless.IAS"]
COPY ["PODS/POD.THIN/Softapps/DATATYPE/DATATYPE.wireless.SOUNDbase",              "./PODS/POD.THIN/Softapps/DATATYPE/DATATYPE.wireless.SOUNDbase"]
COPY ["PODS/POD.THIN/Softapps/DATATYPE/DATATYPE.wireless.SHUREwirelessWorkbench", "./PODS/POD.THIN/Softapps/DATATYPE/DATATYPE.wireless.SHUREwirelessWorkbench"]
COPY ["PODS/POD.THIN/Softapps/DATATYPE/DATATYPE.wireless.CSV",                    "./PODS/POD.THIN/Softapps/DATATYPE/DATATYPE.wireless.CSV"]
# KEPT BY DESIGN: komand is a roster agent of THIS image (agents.json `komand`),
# so its source is built here — one image per terminal node, no second one.
COPY ["PODS/POD.THICK/AUDIO.komand", "./PODS/POD.THICK/AUDIO.komand"]

# Two binaries, two workspaces, one build stage. komand is its own workspace,
# so it needs its own invocation rather than a -p. apkaudio-heartbeat is NOT
# built here: it left Core for its own stack and container, CLOCK.Heartbeat.
# NO PLUGIN BINARY IS BUILT HERE ANY MORE. apkaudio-playstation was, for the
# roster entry that ran it; since PLAN-3316.01 every plugin binary comes out of
# DISCOVERY.Engine's image (apk-plugins:local) and runs as its own container
# (PODS/POD.THICK/PLUGINS/PLUGIN.*), so building it here would be building it twice.
RUN cargo build --release \
      --manifest-path "PODS/POD.THICK/NODE.BareMetal/SRC/Core/Cargo.toml" \
      -p apkaudio-orchestrator \
 && cargo build --release \
      --manifest-path "PODS/POD.THICK/AUDIO.komand/Cargo.toml"

# THE PYTHON EXTENSION, oaRustCore (LOOSE-node-baremetal-no-image-builds): the
# node's own pyo3 modules (audio math, parsers, the data-migration CSV door),
# which until this RUN no image built — each was a by-hand maturin build on
# whatever machine wanted it. The protocol crates' doors (aes70_ocp1,
# midi_engine, osc_socket, ptp_*) are no longer in it: those plugins are
# containers, reached over the bus (2026-10-30 audit). Same workspace, same target dir as the
# orchestrator above, so the shared crates are not compiled twice.
# --compatibility linux: the wheel is installed into the runtime stage below
# and nowhere else, so manylinux auditing (which wants patchelf) buys nothing.
RUN maturin build --release --compatibility linux --interpreter python3 \
      --manifest-path "PODS/POD.THICK/NODE.BareMetal/SRC/Core/Cargo.toml" \
      --out /wheels \
 && ls /wheels/oarustcore-*.whl

# The protocol config.ini files, and ONLY those, staged into the layout
# broker::backend_dir() looks for. The orchestrator reads them to publish
# protocol config and to resolve each agent endpoints; without them
# publish_protocol_configs publishes zero configs and /api/config answers 404
# for every crate, silently. Copying the whole tree would carry ~20 MB of Rust
# source to say the same thing.
# FOUND, NOT GLOBBED, BECAUSE THE CRATES SIT AT FOUR DIFFERENT DEPTHS. Two fixed
# globs once staged a third of the crates that carry a config.ini; the rest fell
# through, which looks exactly like a crate with no config rather than one that
# was never copied.
# Flattening to the basename is correct rather than lossy: module_topic keys on
# the folder <Kind><sep><token> and the section that names it, so
# Discovery:PlayStation resolves to [playstation] at any depth.
# `-exec sh -c`, not `find | while read`: /bin/sh is dash, whose read has no -d,
# and a while on the right of a pipe is a subshell set -e does not kill — the
# first attempt staged NOTHING and the stage still exited 0.
# EVERY STACK'S SRC/ SINCE THE POD-REPO SPLIT: the plugin and library crates
# left the node for their own repositories, and a find over the node alone now
# stages only Core's handful.
# A crate at a stack's root is folder `SRC`, which names nothing, so it is staged
# under the STACK's name (PLUGINS/PLUGIN.DANTE/SRC stages as `PLUGIN.DANTE`) —
# the name broker::module_name gives a `<stack>/SRC` folder. A crate one level
# further down (PLUGINS/PLUGIN.NETBOX/SRC/apkaudio-netbox) keeps its own folder
# name, `apkaudio-netbox`.
# The STAGED path keeps `APK:DOCKERS/`: that is the runtime layout
# broker::node_directory reads, not the build layout above.
# THE GATE NAMES NO NUMBER. A floor (`-ge 25`) went stale with every member
# added and never saw one go missing. It checks three things instead, each
# derived from the tree, so failing quietly — the whole failure mode this block
# prevents — fails the build:
#   1. every DISCOVERY.Engine workspace member is in /src: a member dropped
#      from the COPY list above (or never added to it) stops the build here,
#      not as a missing /api/config entry;
#   2. every member that carries a config.ini has it staged, byte for byte —
#      named from the member's REAL path: `members/PLUGIN.APPLETV` is a link
#      to PLUGINS/PLUGIN.APPLETV/SRC/Discovery.AppleTV, which the find above
#      stages as `Discovery.AppleTV`, not as the link's name;
#   3. staged == found: two crates flattening to one basename overwrite each
#      other silently, and this is the line that says so.
RUN set -eu; \
    pod=/src/PODS/POD.THICK; \
    out="/staged/APK:DOCKERS/APK:BareMetal"; \
    stage_name() { n=$(basename "$1"); [ "$n" = SRC ] && n=$(basename "$(dirname "$1")"); echo "$n"; }; \
    mkdir -p "$out"; \
    find "$pod" -path "*/target" -prune -o \
      -name config.ini -path "*/SRC/*" -exec sh -c \
      'crate=$(dirname "$1"); \
       [ -f "$crate/Cargo.toml" ] || exit 0; \
       name=$(basename "$crate"); \
       [ "$name" = SRC ] && name=$(basename "$(dirname "$crate")"); \
       staged="$2/$name"; \
       mkdir -p "$staged"; \
       cp "$1" "$staged/config.ini"' _ {} "$out" \; ; \
    found=$(find "$pod" -path "*/target" -prune -o -name config.ini -path "*/SRC/*" \
      -exec sh -c '[ ! -f "$(dirname "$1")/Cargo.toml" ] || echo x' _ {} \; | wc -l); \
    staged_count=$(ls -1 "$out" | wc -l); \
    echo "staged $staged_count of $found crate configs"; \
    [ "$staged_count" -eq "$found" ] || { echo "two crates flatten to one basename — one config overwrote the other"; exit 1; }; \
    ws="$pod/DISCOVERY.Engine/SRC"; members=0; \
    for m in $(sed -n '/^members *= *\[/,/^\]/s/^ *"\([^"]*\)".*/\1/p' "$ws/Cargo.toml"); do \
      members=$((members + 1)); \
      [ -f "$ws/$m/Cargo.toml" ] || { echo "workspace member $m is not in the image — add its COPY above"; exit 1; }; \
      [ -f "$ws/$m/config.ini" ] || continue; \
      real=$(readlink -f "$ws/$m"); \
      cmp -s "$ws/$m/config.ini" "$out/$(stage_name "$real")/config.ini" \
        || { echo "member $m carries a config.ini that was not staged"; exit 1; }; \
    done; \
    [ "$members" -gt 0 ] || { echo "read no members from $ws/Cargo.toml — the manifest moved"; exit 1; }; \
    echo "all $members workspace members present"

# THE DATA.ESP32 MANIFESTS, JSON ONLY. The orchestrator presents each online
# ESP32 board's panel at Gui/Panels/ESP32-<node> from them
# (instruments/esp32.rs) — the firmware publishes telemetry, DATA.ESP32
# describes it. Copied above for the config staging; staged here without the
# crate's Rust so the runtime carries ~0.2 MB of descriptions, not its source.
RUN cd /src/PODS/POD.THICK/DATA/DATA.ESP32/SRC \
 && mkdir -p /staged-esp32 \
 && find . -path ./target -prune -o -name '*.json' -print0 | xargs -0 cp --parents -t /staged-esp32 \
 && test -f /staged-esp32/ESP32.json

# ---------- runtime ----------
FROM debian:bookworm-slim AS runtime

# python3 is not optional here: the orchestrator shells out to it to probe
# instruments (*IDN?) and run SCPI writes, and four agents in agents.json ARE
# Python. mosquitto-clients is the documented debug path and the compose
# healthcheck; iproute2 is what the interfaces reporter reads.
RUN apt-get update && apt-get install -y --no-install-recommends \
        python3 python3-pip libasound2 ca-certificates \
        mosquitto-clients iproute2 \
    && rm -rf /var/lib/apt/lists/*

# psutil and pyserial are optional in requirements.txt because the orchestrator
# does not need them. This image does: linux_desktop_monitor.py hard-exits
# without psutil (deliberately — a telemetry probe that starts and reports
# nothing is worse than one that refuses to start), and the serial transport is
# how an RS232 instrument is reached from a terminal node.
# The file is shared by DISCOVERY.Engine and NODE.BareMetal rather than copied
# into each, so the orchestrator cannot end up with a different pyvisa than the
# terminal node that talks to the same instruments.
COPY PODS/POD.THICK/NODE.BareMetal/SRC/requirements.txt /tmp/requirements.txt
# The version bounds are QUOTED: `>` in a RUN shell-form line is a redirection,
# and `pip3 install psutil>=5.9` writes a file called `=5.9` and installs the
# latest psutil instead of failing.
RUN pip3 install --no-cache-dir --break-system-packages -r /tmp/requirements.txt \
        'psutil>=5.9' 'pyserial>=3.5' \
    && rm /tmp/requirements.txt

# oaRustCore, built above. Installed system-wide so any python3 in this image
# imports it with no PYTHONPATH. The import line is the gate: a wheel that
# built for the wrong interpreter, or a submodule that stopped registering,
# fails the BUILD here rather than the first script that reaches for it. numpy
# is its one Python dependency (pyproject.toml).
COPY --from=build /wheels/ /tmp/wheels/
RUN pip3 install --no-cache-dir --break-system-packages /tmp/wheels/oarustcore-*.whl \
    && rm -rf /tmp/wheels \
    && python3 -c "import oaRustCore; from oaRustCore import csv_parser, config_engine, metering_engine; print('oaRustCore ok')"

WORKDIR /app

COPY --from=build /src/target/release/apkaudio-orchestrator /usr/local/bin/
COPY --from=build /src/target/release/apkaudio-komand       /usr/local/bin/
COPY --from=build /staged/ /app/

# NO FILE CAPABILITIES ON THE ORCHESTRATOR (PLAN-3316.01). It carried
# cap_net_raw,cap_net_admin,cap_net_bind_service because it ran the AVDECC and
# PTP agents in-process. Those are the containers Plugin-MILAN and
# Plugin-PTP now, and the setcap moved with them to the only two binaries
# that open raw sockets — see PODS/POD.THICK/DISCOVERY.Engine/Docker/Dockerfile.
# A process that serves an HTTP API holds no raw capability.

# The Python side of the node, at the shape node_paths.py resolves: the three
# tools and their modules land under /app/BareMetal, which APK_NODE_ROOT names
# as the node root — so every path is derived from one environment variable
# rather than counted off a file depth. That counting is what put
# interfaces_reporter.py one level too deep and made it write frames into the
# wrong tree.
# Both probes reach the shared broker list by inserting a directory on sys.path.
# It is `Baremetal.Manager/` now, and the probes were updated with this COPY —
# the import is what keeps every telemetry chain off a public unauthenticated
# broker, so it is not allowed to silently miss.
# Directory names containing a SPACE need the JSON exec form: the shell form
# reads "Monitor Probes" as two sources and fails with "Monitor: no such file
# or directory" rather than anything that names the real problem.
COPY ["PODS/POD.THICK/NODE.BareMetal/SRC/Baremetal.Manager", "./BareMetal/Baremetal.Manager"]
# KEPT BY DESIGN: mqtt-exchange and mqtt-store are roster agents of THIS image
# (agents.json), so the program they run is staged here.
COPY ["PODS/POD.databus/DATABUS.agent.MQTT", "./BareMetal/Storage:MQTT"]
# THE PYTHON CONTRACT, apkaudio_contracts, at the node root's `contracts/python`
# — where node_paths.CONTRACTS_DIRECTORY resolves in a checkout (SRC/contracts
# is the link to the monorepo's contracts/) and now in the image. bus_client.py
# takes the broker credentials and the topic roots from it, so it is not
# optional: the import gate below fails the build if the supervisor's bus
# modules cannot load it. (It was not in the runtime image before the
# 2026-10-30 audit, which is why the Python agents spelled topics themselves.)
COPY ["contracts/python/apkaudio_contracts", "./BareMetal/contracts/python/apkaudio_contracts"]
# NO PROBES (2026-10-30 audit). PLUGIN.DESKTOP_MONITOR and PLUGIN.SPACENAVIGATOR
# left the roster for containers of their own (agents.json `$comment`); their
# sources were still copied here as `Monitor Probes/`, run by nothing.
COPY PODS/POD.THICK/NODE.BareMetal/SRC/Manager.py         ./BareMetal/Manager.py
COPY PODS/POD.THICK/NODE.BareMetal/SRC/test_rust.py       ./BareMetal/test_rust.py
COPY PODS/POD.THICK/NODE.BareMetal/SRC/build_container.py ./BareMetal/build_container.py

# The instrument panel template library and the KOMAND definition tree — one
# directory serves both. instruments.rs stamps one panel instance per
# discovered device from it; without it every instrument tab is silently empty.
# THE BENCH ONLY: the twelve protocol families that used to sit beside it are
# each in the crate that speaks their protocol now, reached through
# `template_roots` and the crate COPYs above. Its own stack now:
# PODS/POD.THICK/INSTRUMENTS, which IS the library — it lost its DATA parent
# and its SRC/ level in the same rename.
# The DATA.ESP32 manifests, at instruments::esp32's IMAGE_MANIFESTS.
COPY --from=build /staged-esp32/ ./Data/DATA.ESP32/

# KEPT BY DESIGN (house rule: INSTRUMENTS is baked into the images that read it).
COPY ["PODS/POD.THICK/INSTRUMENTS", "./Instruments"]

# NO Gui_Frames COPY AND NO gui-frames VOLUME (PLAN-3427.01). The orchestrator
# still WRITES its generated panels (the Discovered tabs, the device consoles,
# their stamps) under /app/FrontEnd/Gui_Frames, but that is its own scratch
# working copy: every panel reaches a browser retained on the bus
# (APK.audio/System/Gui/Panels/<key>), and no other container reads the files.
# The seed from WEB.Frontend-Assets and the shared volume were state two
# repositories wrote and read; the presented-panels ledger, the one file that
# must outlive a recreate, is in APK_STATE_DIRECTORY (baremetal-state).
# WORLD-WRITABLE BECAUSE THE ORCHESTRATOR WRITES HERE AND IS NOT ROOT: compose
# runs this container as the invoking host user, a uid this image knows nothing
# about at build time, so there is no account to chown to. Without the chmod
# every panel write fails with "panel write failed: Permission denied (os error
# 13)" once per discovery pass, and the node never presents a panel.
RUN mkdir -p /app/FrontEnd/Gui_Frames && chmod 0777 /app/FrontEnd /app/FrontEnd/Gui_Frames

# komand reads the config.ini of whatever directory it was launched from, so it
# gets a directory rather than a stray file at /app.
COPY ["PODS/POD.THICK/AUDIO.komand/config.ini", "./komand/config.ini"]

# The roster sits at the node root, where `node_paths.ROSTER_PATH` looks for it.
COPY PODS/POD.THICK/NODE.BareMetal/SRC/agents.json ./BareMetal/agents.json
RUN chmod +x /app/BareMetal/Manager.py /app/BareMetal/test_rust.py \
             /app/BareMetal/build_container.py \
 && APK_NODE_ROOT=/app/BareMetal python3 -c "import sys; sys.path.insert(0, '/app/BareMetal/Baremetal.Manager'); import bus_client; from apkaudio_contracts import broker_auth, topics; print('bus_client ok:', bus_client.PROTOCOL_ROOT)"

# THE CENSUS MODULES ARE NO LONGER STAGED SEPARATELY. They used to be copied
# beside the supervisor in /usr/local/bin, which made `import protocol_census`
# depend on which directory the entrypoint binary lived in. Manager.py puts
# `Baremetal.Manager/` on sys.path explicitly instead.

# Where the agents keep state that must outlive a --force-recreate: the MQTT
# exchange database and the interface reports. Declared here so a run with no
# volume still starts; compose mounts over it.
RUN mkdir -p /var/lib/apkaudio/interfaces && chmod 0777 /var/lib/apkaudio /var/lib/apkaudio/interfaces

# The supervisor own status surface. Loopback by default — see APK_STATUS_BIND
# in Baremetal.Manager/agent_supervision.py for why widening it is a deliberate
# act.
EXPOSE 8100

# APK_NODE_ROOT is the one line that tells every Python tool where this node is.
# Without it node_paths counts two directories up from its own file, which is
# right in a checkout and wrong in the image, where only a subset is staged.
# APK_MQTT_DB moves the exchange database OFF the source directory, and it has
# to move: that directory is /app/BareMetal/Storage:MQTT, and compose cannot
# mount a volume on a target containing a colon — it re-serialises the long
# form back to source:target:mode and the daemon splits, so `up` fails with
# "invalid volume specification". In a checkout the variable is unset and
# mqtt_db_manager.py keeps the database beside itself.
ENV APK_NODE_ROOT=/app/BareMetal \
    APK_ROSTER=/app/BareMetal/agents.json \
    APK_STATE_DIRECTORY=/var/lib/apkaudio \
    APK_MQTT_DB=/var/lib/apkaudio/mqtt_exchange.db \
    MQTT_HOST=127.0.0.1 \
    MQTT_PORT=1883

# WHICH SOURCE THIS IMAGE WAS BUILT FROM. Nothing here is bind-mounted —
# originally because compose could not bind a source under a colon-named folder
# (`Baremetal:Manager`, `ORCHESTRATOR:hunter:VISA` before the 2026-10-31
# rename to dots); the rule stands by choice. Everything arrives by
# COPY, so THE IMAGE IS THE DEPLOYMENT and a fix in the checkout reaches the
# bench only when somebody rebuilds.
# That is defensible for a terminal machine with no checkout, but it was
# UNMEASURABLE: this container went on presenting an old client id for hours
# after the fix landed, and the only way to find out was to read this file. So
# the build stamps itself and the agents publish the stamp.
# ⚠️ THESE TWO LINES ARE LAST ON PURPOSE: an ARG changes the layer it is
#    declared in and every layer after it, so a stamp near the top would rebuild
#    the whole runtime stage on every commit.
ARG APK_IMAGE_REV=unstamped
ARG APK_IMAGE_BUILT=unknown
ENV APK_IMAGE_REV=${APK_IMAGE_REV} \
    APK_IMAGE_BUILT=${APK_IMAGE_BUILT}

# `Manager.py serve` is PID 1 on purpose: it reaps the orphans a restarting
# agent leaves behind and forwards SIGTERM, which is what makes `docker stop` a
# clean stop rather than a ten-second wait and a kill. Every other subcommand of
# the same file is a hand tool.
ENTRYPOINT ["python3", "/app/BareMetal/Manager.py", "serve"]
