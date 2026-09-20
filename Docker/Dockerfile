# APK:PODS/APK:BareMetal — the terminal-node image.
#   docker compose -f 'APK:PODS/APK:BareMetal/Docker/docker-compose.yml' up -d
# ONE image, deployed to every terminal machine: the supervisor plus every
# bare-metal agent it can start. Which of them run on a given box is a roster
# decision (agents.json + APK_AGENT_* overrides), not a second image.
# ⚠️ The build context is the REPO ROOT (`context: ../..`), so every COPY below
#    is repo-root-relative.
# WHAT IS NOT HERE: the front end. This node job is the bus, not a UI. Only
# Gui_Frames is carried, because the orchestrator WRITES its discovered-device
# panels into that tree and a missing one is created silently in the wrong
# place.

# ---------- build ----------
FROM rust:1.94-bookworm AS build

# midir (MIDI) wants ALSA headers; smpte2138 wants protoc.
RUN apt-get update && apt-get install -y --no-install-recommends \
        libasound2-dev pkg-config protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src

# Not the default <workspace>/target: that lands under a path containing a
# colon, and cargo puts <target-dir>/*/deps on LD_LIBRARY_PATH before running
# anything it built — the colon is that variable separator, so the build dies
# with "failed to join paths from $LD_LIBRARY_PATH together" before compiling.
ENV CARGO_TARGET_DIR=/src/target

# ⚠️ SOURCE AND DESTINATION ARE THE SAME NAME, AND THAT IS THE WHOLE RULE. The
#    node lands at the path it has in a checkout, so every relative path a crate
#    writes resolves inside the image exactly as on disk.
# The destination therefore carries `APK:PODS/POD:APK/` and `SRC/` too: a crate
# that leaves the node and comes back counts levels from the repo root. It said
# `APK:DOCKERS/` until PLAN-3316.01, one level shallower than the checkout, and
# that is why `SRC/contracts` could not resolve in both: the link counted three
# levels for the image and a checkout needs four. It counts four now, and so
# does this destination.
# `apkaudio-data-migration` is the one that does — Core reaches it OUT with
# ../../../APK:Softapps/… and it reaches contracts BACK
# with ../../../../APK:BareMetal/SRC/contracts/rust. With the node at
# /src/APK:BareMetal the outbound walk went off the top of the tree and cargo
# reported "failed to read /APK:audio:WebPortal/SRC/…/Cargo.toml", minutes in.
# Shortening the destination to satisfy one leg breaks the other, and giving
# each its own copy of contracts makes cargo compile a second
# apkaudio-contracts — same crate name, different package, type mismatch.
# Changing a destination changes the depth every relative path counts on and
# breaks a path dependency or an include_str! at COMPILE time, inside an image.
# APK:plugins:Build and DATABUS:Broker:MQTT copy the same trees: one layout.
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
COPY ["APK:PODS/POD:APK_THICK/APK:BareMetal/SRC", "./APK:PODS/POD:APK_THICK/APK:BareMetal/SRC"]
# EVERY PLUGIN AND LIBRARY STACK, each its own repository at the pod root.
# Core depends on a dozen of them by path (`../../../APK:plugin:VISA/SRC`, …),
# and each of those inherits `edition.workspace` from APK:plugins:Build/SRC,
# which cargo cannot read without every member it names. So the whole plugin
# workspace lands at its checkout paths — the same list as
# APK:plugins:Build/Docker/Dockerfile; keep the two in step.
COPY ["APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:MAC_LOOKUP/SRC",    "./APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:MAC_LOOKUP/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:EMBER/SRC",         "./APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:EMBER/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:MQTT/SRC",          "./APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:MQTT/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:NCP/SRC",           "./APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:NCP/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:SMPTE2138/SRC",     "./APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:SMPTE2138/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:SNMP/SRC",          "./APK:PODS/POD:APK_THICK/APK:LIBRARY/APK:lib:SNMP/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:DATA/APK:data:INSTRUMENTS/SRC",  "./APK:PODS/POD:APK_THICK/APK:DATA/APK:data:INSTRUMENTS/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:DATA/APK:data:ESP32/SRC",        "./APK:PODS/POD:APK_THICK/APK:DATA/APK:data:ESP32/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:DATA/APK:data:NETWORK/SRC",      "./APK:PODS/POD:APK_THICK/APK:DATA/APK:data:NETWORK/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:AES70/SRC",      "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:AES70/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:DANTE/SRC",      "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:DANTE/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:MILAN/SRC",      "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:MILAN/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:SOUNDCARD_IN/SRC",  "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:SOUNDCARD_IN/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:SOUNDCARD_OUT/SRC", "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:SOUNDCARD_OUT/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:PTP/SRC",        "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:PTP/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:DNSSD/SRC",      "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:DNSSD/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:PRINTERS/SRC",   "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:PRINTERS/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:RAVENNA/SRC",    "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:RAVENNA/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:SAP/SRC",        "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:SAP/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:APPLETV/SRC",    "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:APPLETV/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:CHROMECAST/SRC", "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:CHROMECAST/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:PLAYSTATION/SRC", "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:PLAYSTATION/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:NETBOX/SRC",     "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:NETBOX/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:NETGEAR/SRC",    "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:NETGEAR/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:TRENDNET/SRC",   "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:TRENDNET/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:MIDI/SRC",       "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:MIDI/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:NMOS/SRC",       "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:NMOS/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:NMOS_CONTROL/SRC", "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:NMOS_CONTROL/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:OSC/SRC",        "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:OSC/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:SQL/SRC",        "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:SQL/SRC"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:VISA/SRC",       "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:VISA/SRC"]
# Last, because it is the one that names all the others: the workspace
# manifest, the lockfile and RUNNER (apk-plugin-runner).
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugins:Build/SRC",     "./APK:PODS/POD:APK_THICK/APK:plugin/APK:plugins:Build/SRC"]
COPY ["contracts", "./contracts"]

# contracts/tokens rides along in the COPY above and must: tokens.rs compiles
# the brand token in with include_str! rather than reading it at run time, so
# the contracts crate does not build without it.

# Protocol-visa embeds the device knowledge base at COMPILE time, so a binary
# running anywhere recognises an instrument with no on-disk copy. A tree without
# it does not fail at runtime — it fails to build.
# It lives in APK:data:INSTRUMENTS/SRC/_komand, copied with the members above,
# and apkaudio-visa's build.rs finds it there by walking up.

# THE ONE CRATE `Core` DEPENDS ON THAT IS NOT UNDER THE NODE. oaRustCore
# re-exports apkaudio-data-migration as data_migration, so the four report
# importers compile into the orchestrator even though they address no hardware
# and therefore live under APK:Softapps/. The destination mirrors the source, so
# both legs resolve only if this lands at its real relative position. 3.2 MB,
# most of it the test_data/ the four test_* runners read through
# CARGO_MANIFEST_DIR.
COPY ["APK:PODS/POD:APK_THIN/APK:Softapps", "./APK:PODS/POD:APK_THIN/APK:Softapps"]
COPY ["APK:PODS/POD:APK_THICK/APK:audio:komand", "./APK:PODS/POD:APK_THICK/APK:audio:komand"]

# Two binaries, two workspaces, one build stage. komand is its own workspace,
# so it needs its own invocation rather than a -p. apkaudio-heartbeat is NOT
# built here: it left Core for its own stack and container, APK:clock:Heartbeat.
# NO PLUGIN BINARY IS BUILT HERE ANY MORE. apkaudio-playstation was, for the
# roster entry that ran it; since PLAN-3316.01 every plugin binary comes out of
# APK:plugins:Build's image and runs as its own container
# (APK:PODS/POD:APK_THICK/APK:plugin:*), so building it here would be building it twice.
RUN cargo build --release \
      --manifest-path "APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/Core/Cargo.toml" \
      -p apkaudio-orchestrator \
 && cargo build --release \
      --manifest-path "APK:PODS/POD:APK_THICK/APK:audio:komand/Cargo.toml"

# The protocol config.ini files, and ONLY those, staged into the layout
# broker::backend_dir() looks for. The orchestrator reads them to publish
# protocol config and to resolve each agent endpoints; without them
# publish_protocol_configs publishes zero configs and /api/config answers 404
# for all 22 crates, silently. Copying the whole ComProtocols tree would carry
# ~20 MB of Rust source to say the same thing.
# FOUND, NOT GLOBBED, BECAUSE THE CRATES SIT AT FOUR DIFFERENT DEPTHS. Two fixed
# globs staged 12 of the 31 crates that carry a config.ini; everything under
# Protocol/, AUDIO/ and CLOCK/ fell through, which looks exactly like a crate
# with no config rather than one that was never copied.
# Flattening to the basename is correct rather than lossy: module_topic keys on
# the folder <Kind><sep><token> and the section that names it, so
# Discovery:PlayStation resolves to [playstation] at any depth. All 31 basenames
# are distinct; a collision would silently overwrite, so keep them so.
# `-exec sh -c`, not `find | while read`: /bin/sh is dash, whose read has no -d,
# and a while on the right of a pipe is a subshell set -e does not kill — the
# first attempt staged NOTHING and the stage still exited 0. Hence the count
# check: failing quietly is the whole failure mode this block prevents.
# EVERY STACK'S SRC/ SINCE THE POD-REPO SPLIT: the plugin and library crates
# left the node for their own repositories, and a find over the node alone now
# stages only Core's handful — the gate below is what says so, at build time,
# rather than a /api/config 404 at run time.
# A crate at a stack's root is folder `SRC`, which names nothing, so it is staged
# under the STACK's name (`APK:plugin:DANTE`) — the name broker::module_name
# gives a `<stack>/SRC` folder. A crate one level further down
# (`APK:plugin:NETBOX/SRC/apkaudio-netbox`) keeps its own folder name.
# The STAGED path keeps `APK:DOCKERS/`: that is the runtime layout
# broker::node_directory reads, not the build layout above.
RUN set -eu; \
    find "/src/APK:PODS/POD:APK_THICK" -path "*/target" -prune -o \
      -name config.ini -path "*/SRC/*" -exec sh -c \
      'crate=$(dirname "$1"); \
       [ -f "$crate/Cargo.toml" ] || exit 0; \
       name=$(basename "$crate"); \
       [ "$name" = SRC ] && name=$(basename "$(dirname "$crate")"); \
       staged="/staged/APK:DOCKERS/APK:BareMetal/$name"; \
       mkdir -p "$staged"; \
       cp "$1" "$staged/config.ini"' _ {} \; ; \
    staged_count=$(ls -1 "/staged/APK:DOCKERS/APK:BareMetal" | wc -l); \
    echo "staged $staged_count crate configs"; \
    [ "$staged_count" -ge 25 ] || { echo "too few — the layout moved again"; exit 1; }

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
# The file is shared by APK:plugins:Build and APK:BareMetal rather than copied
# into each, so the orchestrator cannot end up with a different pyvisa than the
# terminal node that talks to the same instruments.
COPY APK:PODS/requirements.txt /tmp/requirements.txt
# The version bounds are QUOTED: `>` in a RUN shell-form line is a redirection,
# and `pip3 install psutil>=5.9` writes a file called `=5.9` and installs the
# latest psutil instead of failing.
RUN pip3 install --no-cache-dir --break-system-packages -r /tmp/requirements.txt \
        'psutil>=5.9' 'pyserial>=3.5' \
    && rm /tmp/requirements.txt

WORKDIR /app

COPY --from=build /src/target/release/apkaudio-orchestrator /usr/local/bin/
COPY --from=build /src/target/release/apkaudio-komand       /usr/local/bin/
COPY --from=build /staged/ /app/

# NO FILE CAPABILITIES ON THE ORCHESTRATOR (PLAN-3316.01). It carried
# cap_net_raw,cap_net_admin,cap_net_bind_service because it ran the AVDECC and
# PTP agents in-process. Those are the containers APK:plugin:MILAN and
# APK:plugin:PTP now, and the setcap moved with them to the only two binaries
# that open raw sockets — see APK:PODS/POD:APK_THICK/APK:plugins:Build/Docker/Dockerfile.
# A process that serves an HTTP API holds no raw capability.

# The Python side of the node, at the shape node_paths.py resolves: the three
# tools and their modules land under /app/BareMetal, which APK_NODE_ROOT names
# as the node root — so every path is derived from one environment variable
# rather than counted off a file depth. That counting is what put
# interfaces_reporter.py one level too deep and made it write frames into the
# wrong tree.
# Both probes reach the shared broker list by inserting a directory on sys.path.
# It is `Baremetal:Manager/` now, and the probes were updated with this COPY —
# the import is what keeps every telemetry chain off a public unauthenticated
# broker, so it is not allowed to silently miss.
# Directory names containing a SPACE need the JSON exec form: the shell form
# reads "Monitor Probes" as two sources and fails with "Monitor: no such file
# or directory" rather than anything that names the real problem.
COPY ["APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/Baremetal:Manager", "./BareMetal/Baremetal:Manager"]
COPY ["APK:PODS/POD:databus/DATABUS:agent:MQTT", "./BareMetal/Storage:MQTT"]
# The two probes are their own stacks now; they land at the folder names the
# probes' NODE_ROOT arithmetic and agents.json still use.
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:DESKTOP_MONITOR/SRC", "./BareMetal/Monitor Probes/Linux Desktop Monitor"]
COPY ["APK:PODS/POD:APK_THICK/APK:plugin/APK:plugin:SPACENAVIGATOR/SRC", "./BareMetal/Monitor Probes/SpaceNavigator"]
COPY APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/Manager.py         ./BareMetal/Manager.py
COPY APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/test_rust.py       ./BareMetal/test_rust.py
COPY APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/build_container.py ./BareMetal/build_container.py

# The instrument panel template library and the KOMAND definition tree — one
# directory serves both. instruments.rs stamps one panel instance per
# discovered device from it; without it every instrument tab is silently empty.
# THE BENCH ONLY: the twelve protocol families that used to sit beside it are
# each in the crate that speaks their protocol now, reached through
# `template_roots` and the crate COPYs above. Its own stack now:
# APK:data:INSTRUMENTS, whose SRC/ is the library.
COPY ["APK:PODS/POD:APK_THICK/APK:DATA/APK:data:INSTRUMENTS/SRC", "./Instruments"]

# Gui_Frames only — see the note at the top of this file.
# WORLD-WRITABLE BECAUSE THE ORCHESTRATOR WRITES HERE AND IS NOT ROOT: compose
# runs this container as the invoking host user, a uid this image knows nothing
# about at build time, so there is no account to chown to. Without the chmod
# every panel write fails with "panel write failed: Permission denied (os error
# 13)" once per discovery pass — a warning in a log otherwise scrolling with
# successful discoveries, so the node looks healthy and never produces a panel.
# ⚠️ A volume mounted here is seeded from the image ONCE and keeps the ownership
#    it was seeded with, so fixing this chmod does not fix an existing volume.
#    `docker volume rm apkaudio-baremetal_gui-frames` is the other half, and it
#    costs nothing — every file under it is generated.
COPY ["APK:PODS/POD:APK_THIN/APK:web:Frontend-Assets/SRC/APK:FrontEnd/Gui_Frames", "./FrontEnd/Gui_Frames"]
RUN find /app/FrontEnd/Gui_Frames -type d -exec chmod 0777 {} + \
 && find /app/FrontEnd/Gui_Frames -type f -exec chmod 0666 {} +

# komand reads the config.ini of whatever directory it was launched from, so it
# gets a directory rather than a stray file at /app.
COPY ["APK:PODS/POD:APK_THICK/APK:audio:komand/config.ini", "./komand/config.ini"]

# The roster sits at the node root, where `node_paths.ROSTER_PATH` looks for it.
COPY APK:PODS/POD:APK_THICK/APK:BareMetal/SRC/agents.json ./BareMetal/agents.json
RUN chmod +x /app/BareMetal/Manager.py /app/BareMetal/test_rust.py \
             /app/BareMetal/build_container.py

# THE CENSUS MODULES ARE NO LONGER STAGED SEPARATELY. They used to be copied
# beside the supervisor in /usr/local/bin, which made `import protocol_census`
# depend on which directory the entrypoint binary lived in. Manager.py puts
# `Baremetal:Manager/` on sys.path explicitly instead.

# Where the agents keep state that must outlive a --force-recreate: the MQTT
# exchange database and the interface reports. Declared here so a run with no
# volume still starts; compose mounts over it.
RUN mkdir -p /var/lib/apkaudio/interfaces && chmod 0777 /var/lib/apkaudio /var/lib/apkaudio/interfaces

# The supervisor own status surface. Loopback by default — see APK_STATUS_BIND
# in Baremetal:Manager/agent_supervision.py for why widening it is a deliberate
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
# compose cannot express a bind whose source crosses APK:PODS, because the
# daemon splits source:target:mode on the colon (the long `type: bind` form
# passes `docker compose config` and dies at create). Everything arrives by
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
