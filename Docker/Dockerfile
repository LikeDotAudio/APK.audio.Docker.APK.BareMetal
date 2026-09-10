# APK:DOCKERS/APK:BareMetal — the terminal-node image.
#
# ONE image, deployed to every terminal machine. It carries the supervisor and
# every bare-metal agent the supervisor can start; which of them actually run on
# a given box is a roster decision (agents.json + APK_AGENT_* overrides), not a
# second image. A reinstall therefore ships this and nothing else to the bench.
#
#   docker compose -f 'APK:DOCKERS/APK:BareMetal/Docker/docker-compose.yml' up -d
#
# NOTE: the build context is the REPO ROOT (`context: ../..`), not this
# directory, so every COPY below is repo-root-relative. Same arrangement, and
# same reason, as APK:DOCKERS/APK:audio:WebPortal/Dockerfile.
#
# WHAT IS NOT HERE, AND WHY: the front end. This node's job is the bus, not a
# UI — 1.5 GB of APK:DOCKERS/APK:audio:WebPortal/SRC/APK:FrontEnd on every terminal machine buys a page nobody
# opens there. Only `Gui_Frames` is carried, because the orchestrator WRITES its
# discovered-device panels into that tree and a missing one is created silently
# in the wrong place (main.rs::frontend_root says so in its own words).

# ---------- build ----------
FROM rust:1.94-bookworm AS build

# midir (MIDI) wants ALSA headers; smpte2138 wants protoc.
RUN apt-get update && apt-get install -y --no-install-recommends \
        libasound2-dev pkg-config protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /src

# Not the default `<workspace>/target`: that lands under a path containing a
# colon, and cargo puts <target-dir>/*/deps on LD_LIBRARY_PATH before running
# anything it built — the colon is that variable's separator, so the build dies
# with "failed to join paths from $LD_LIBRARY_PATH together" before compiling a
# crate. Same reason as .cargo/config.toml at the repo root.
ENV CARGO_TARGET_DIR=/src/target

# SOURCE AND DESTINATION ARE THE SAME NAME, AND THAT IS THE WHOLE RULE. The
# node lands at the path it has in a checkout, so every relative path a crate
# writes resolves inside the image exactly as it resolves on disk, and a crate
# that moves needs no edit here.
#
# THE DESTINATION WAS THE PRE-RENAME SPELLING OF THIS TREE UNTIL 2026-09-07,
# kept because nothing had yet noticed. A path that stays INSIDE the node cannot
# tell: `Core/Cargo.toml` reaches contracts as `../contracts/rust` whatever the
# tree above it is called, so the divergence was invisible for as long as no
# dependency left the node and came back.
#
# `apkaudio-data-migration` is the first one that does. It was extracted from
# `oaRustCore` on 2026-09-06 (0d21d9b58), and the source/Docker split later that
# day put both trees under `APK:DOCKERS/` with a `SRC/` level of their own. So
# `Core` reaches it OUT with `../../../APK:audio:WebPortal/SRC/APK:Softapps/…`
# and it reaches contracts BACK with `../../../../APK:BareMetal/SRC/contracts/
# rust` — four levels, counted from the repo root, not from here.
#
# THE DESTINATION THEREFORE CARRIES `APK:DOCKERS/` AND `SRC/` TOO. It did not
# until 2026-09-10: the node landed at `/src/APK:BareMetal`, one level under
# WORKDIR, so the outbound `../../../` walked off the top of the tree and cargo
# reported `failed to read /APK:audio:WebPortal/SRC/…/Cargo.toml`, minutes in.
# Shortening the destination to satisfy one leg breaks the other, and giving
# each its own copy of contracts means cargo compiles a second
# `apkaudio-contracts` — the same crate name, a different package, and a type
# mismatch wherever the two meet.
#
# Changing a destination changes the depth every relative path counts on and
# breaks a path dependency or an `include_str!` at COMPILE time, inside an
# image, a long way from here. `APK:audio:WebPortal/Dockerfile` and
# `Server:Broker:MQTT/Dockerfile` copy the same tree and were moved with this
# one; the three are one layout and must stay one.
COPY rust-toolchain.toml ./
# THE WHOLE NODE, AT ITS OWN SHAPE. Five separate COPYs stood here naming
# `contracts/rust`, `contracts/tokens`, `backend/Core`, `backend/ComProtocols`
# and `backend/apkaudio-komand`. On 2026-09-04 `backend/` dissolved and its
# contents rose to the node root, and all five went stale in one commit — the
# build then failed on the first of them, minutes into the stage.
#
# Copying the directory whole is what survives the NEXT rename, and there has
# been one every few hours: `Discovery-dnssd` -> `Discovery:dnssd`,
# `MQTT Data base` -> `Storage:MQTT`. The destination mirrors the source
# exactly, so a crate's `../contracts/rust` resolves inside the image the same
# way it resolves in a checkout, and a folder that moves needs no edit here.
#
# The cost is bounded by `.dockerignore` at the context root: `**/node_modules`
# and `**/target` are excluded, which is 281 MB of `contracts/node_modules`
# alone. What crosses the wire is ~18 MB.
#
# JSON-array form because the tree contains directories with spaces
# (`Monitor Probes`, and `MQTT Data base` until today). Docker's shell form
# splits on whitespace and would read those as several sources.
COPY ["APK:DOCKERS/APK:BareMetal/SRC", "./APK:DOCKERS/APK:BareMetal/SRC"]

# `contracts/tokens` rides along in the COPY above, and it must: `tokens.rs`
# compiles the brand token in with `include_str!` rather than reading it at run
# time, so the contracts crate does not build without it. It is a sibling of
# `rust/`, not a file inside it — copying the crate alone was never enough.

# Protocol-visa embeds the device knowledge base at COMPILE time, so that a
# binary running anywhere still recognises an instrument with no on-disk copy.
# A tree without it does not fail at runtime — it fails to build.
COPY APK:DOCKERS/APK:BareMetal/SRC/Instruments:VISA/_komand/knownDevices.json ./Instruments:VISA/_komand/knownDevices.json

# THE ONE CRATE `Core` DEPENDS ON THAT IS NOT UNDER THE NODE. `oaRustCore`
# re-exports `apkaudio-data-migration` as `data_migration`, so the four report
# importers compile into the orchestrator even though they address no hardware
# and therefore live under `APK:Softapps/` (that crate's own header says why).
# The destination mirrors the source, like everything else here: `Core` reaches
# it as `../../APK:audio:WebPortal/APK:Softapps/DataMigration` and it reaches
# back for contracts as `../../../APK:BareMetal/contracts/rust`, so both legs
# resolve only if this lands at its real relative position. 3.2 MB, most of it
# the `test_data/` the four `test_*` runners read through CARGO_MANIFEST_DIR.
COPY ["APK:DOCKERS/APK:audio:WebPortal/SRC/APK:Softapps/DataMigration", "./APK:DOCKERS/APK:audio:WebPortal/SRC/APK:Softapps/DataMigration"]

# Four binaries, three workspaces, one build stage. komand is its own workspace
# (its Cargo.toml says why), so it needs its own invocation rather than a -p;
# apkaudio-playstation lives in the protocol workspace and needs a third, which
# it did not while the orchestrator still spawned it in-process as a library.
# It is a roster entry now — see agents.json and the crate's src/main.rs.
RUN cargo build --release \
      --manifest-path "APK:DOCKERS/APK:BareMetal/SRC/Core/Cargo.toml" \
      -p apkaudio-orchestrator \
      -p apkaudio-heartbeat \
 && cargo build --release \
      --manifest-path "APK:DOCKERS/APK:BareMetal/SRC/APK:audio:komand/Cargo.toml" \
 && cargo build --release \
      --manifest-path "APK:DOCKERS/APK:BareMetal/SRC/Cargo.toml" \
      -p apkaudio-playstation

# The protocol config.ini files, and ONLY those, staged into the layout
# `broker::backend_dir()` looks for. The orchestrator reads them to publish
# protocol config and to resolve each agent's endpoints; without them
# `publish_protocol_configs` publishes zero configs and `/api/config` answers
# 404 for all 22 crates, silently. Copying the whole ComProtocols tree into the
# runtime image would carry ~20 MB of Rust source to say the same thing.
# FOUND, NOT GLOBBED, BECAUSE THE CRATES SIT AT FOUR DIFFERENT DEPTHS. Two
# fixed globs stood here — the node root and `Vendors/`*/*/ — and they staged 12
# of the 31 crates that carry a config.ini. Everything under `Protocol/`,
# `AUDIO/` and `CLOCK/` fell through: `/api/config` answered 404 for ember,
# midi, osc, snmp, sql, visa, websocket, ptp, dante, milan and the rest, which
# looks exactly like a crate that has no config rather than one that was never
# copied. The globs were written when those crates were at the node root and
# went stale when `backend/` dissolved on 2026-09-04.
#
# Flattening to the basename is correct rather than lossy: `module_topic` keys
# on the folder's `<Kind><sep><token>` and the section that names it, so
# `Discovery:PlayStation` resolves to `[playstation]` at any depth. All 31
# basenames are distinct; a collision would silently overwrite, so keep them so.
# `-exec sh -c`, not `find | while read`: /bin/sh here is dash, whose `read` has
# no `-d`, and a `while` on the right of a pipe is a subshell that `set -e`
# does not kill — the first attempt at this staged NOTHING and the stage still
# exited 0. Hence also the count check: this block failing quietly is the whole
# failure mode it exists to prevent.
RUN set -eu; \
    find "/src/APK:DOCKERS/APK:BareMetal/SRC" -name config.ini -exec sh -c \
      'crate=$(dirname "$1"); \
       [ -f "$crate/Cargo.toml" ] || exit 0; \
       staged="/staged/APK:DOCKERS/APK:BareMetal/$(basename "$crate")"; \
       mkdir -p "$staged"; \
       cp "$1" "$staged/config.ini"' _ {} \; ; \
    staged_count=$(ls -1 "/staged/APK:DOCKERS/APK:BareMetal" | wc -l); \
    echo "staged $staged_count crate configs"; \
    [ "$staged_count" -ge 25 ] || { echo "too few — the layout moved again"; exit 1; }

# ---------- runtime ----------
FROM debian:bookworm-slim AS runtime

# python3 is not optional here. The orchestrator shells out to it to probe
# instruments (*IDN?) and to run SCPI writes, and four of the agents in
# agents.json ARE Python. mosquitto-clients is the documented debug path and the
# compose healthcheck; iproute2 is what the interfaces reporter reads.
RUN apt-get update && apt-get install -y --no-install-recommends \
        python3 python3-pip libasound2 ca-certificates \
        mosquitto-clients iproute2 \
    && rm -rf /var/lib/apt/lists/*

# psutil and pyserial are marked optional in requirements.txt because the
# orchestrator does not need them. This image does: linux_desktop_monitor.py
# hard-exits without psutil (deliberately — a telemetry probe that starts and
# reports nothing is worse than one that refuses to start), and the serial
# transport is how an RS232 instrument is reached from a terminal node.
# The Python both images install. It sits in APK:DOCKERS/ and not beside a
# launcher because nothing outside these two Dockerfiles reads it any more: CI
# runs stdlib-only scripts, and the tree it used to live in is being retired.
# Shared by APK:audio:WebPortal and APK:BareMetal rather than copied into
# each, so the orchestrator cannot end up with a different pyvisa than the
# terminal node that talks to the same instruments.
COPY APK:DOCKERS/requirements.txt /tmp/requirements.txt
# The version bounds are QUOTED: `>` in a RUN shell-form line is a redirection,
# and `pip3 install psutil>=5.9` writes a file called `=5.9` and installs the
# latest psutil instead of failing.
RUN pip3 install --no-cache-dir --break-system-packages -r /tmp/requirements.txt \
        'psutil>=5.9' 'pyserial>=3.5' \
    && rm /tmp/requirements.txt

WORKDIR /app

COPY --from=build /src/target/release/apkaudio-orchestrator /usr/local/bin/
COPY --from=build /src/target/release/apkaudio-heartbeat    /usr/local/bin/
COPY --from=build /src/target/release/apkaudio-komand       /usr/local/bin/
COPY --from=build /src/target/release/apkaudio-playstation  /usr/local/bin/
COPY --from=build /staged/ /app/

# AVDECC (AVB/Milan) is Layer 2: it needs raw packet capture. The container runs
# as the host user (see `user:` in docker-compose.yml) so it is NOT root and
# cannot inherit the capability from the container's bounding set alone — FILE
# capabilities are what carry it to a non-root process. `+eip` puts it in the
# effective, inheritable and permitted sets so the binary has it at exec.
#
# compose must ALSO grant NET_RAW/NET_ADMIN via `cap_add`, or the bounding set
# clamps this away. Both halves are required; either alone fails silently and
# the AVB agent reports "raw packet capture denied".
#
# cap_net_bind_service is for PTP, not AVDECC: PTPv1/v2 arrive on UDP 319/320,
# below 1024 and therefore privileged. Without it the PTP agent reports
# "partial" — it still hears gPTP over raw Ethernet, but every UDP-carried clock
# is invisible, which looks exactly like a network with no PTPv1/v2 on it.
RUN apt-get update && apt-get install -y --no-install-recommends libcap2-bin \
    && setcap cap_net_raw,cap_net_admin,cap_net_bind_service+eip /usr/local/bin/apkaudio-orchestrator \
    && apt-get purge -y libcap2-bin && apt-get autoremove -y \
    && rm -rf /var/lib/apt/lists/*

# The Python side of the node, at the shape `node_paths.py` resolves. The three
# tools and the modules behind them land under /app/BareMetal, which APK_NODE_ROOT
# below names as the node root — so every path any of them wants is derived from
# one environment variable rather than counted off a file's depth. That counting
# is what put `interfaces_reporter.py` one level too deep under
# `backend/Reporters/` and made it write its frames into the wrong tree.
#
# Both probes reach the shared broker list by inserting a directory on sys.path.
# It is `Baremetal:Manager/` now, not the node root, and the probes were updated
# with this COPY — the import is what keeps every telemetry chain off a public
# unauthenticated broker, so it is not allowed to silently miss.
#
# Directory names containing a SPACE need the JSON exec form: Docker's shell
# form splits arguments on whitespace, so a `COPY` naming "Monitor Probes" is
# read as two sources and fails with "Monitor: no such file or directory"
# rather than with anything that names the real problem.
COPY ["APK:DOCKERS/APK:BareMetal/SRC/Baremetal:Manager", "./BareMetal/Baremetal:Manager"]
COPY ["APK:DOCKERS/APK:BareMetal/SRC/Storage:MQTT", "./BareMetal/Storage:MQTT"]
COPY ["APK:DOCKERS/APK:BareMetal/SRC/Monitor Probes", "./BareMetal/Monitor Probes"]
COPY APK:DOCKERS/APK:BareMetal/SRC/Manager.py         ./BareMetal/Manager.py
COPY APK:DOCKERS/APK:BareMetal/SRC/test_rust.py       ./BareMetal/test_rust.py
COPY APK:DOCKERS/APK:BareMetal/SRC/build_container.py ./BareMetal/build_container.py

# The instrument panel template library, and the KOMAND definition tree — the
# same directory serves both. instruments.rs stamps one panel instance per
# discovered device from it; without it every instrument tab is silently empty.
#
# The BENCH ONLY. The twelve protocol families that used to sit beside it are
# each in the crate that speaks their protocol now, and `template_roots` reaches
# them through the crate COPYs above — so a `gui/` folder arriving here is not
# optional decoration, it is half the console set.
COPY APK:DOCKERS/APK:BareMetal/SRC/Instruments:VISA ./Instruments

# Gui_Frames only — see the note at the top of this file.
#
# WORLD-WRITABLE BECAUSE THE ORCHESTRATOR WRITES HERE AND IS NOT ROOT. compose
# runs this container as the invoking host user (`user: ${APKAUDIO_UID:-1000}`),
# a uid this image knows nothing about at build time, so there is no account to
# chown to. Without the chmod every panel write fails with
#
#     [DISCOVERED-GUI] panel write failed: Permission denied (os error 13)
#
# once per discovery pass — a warning in a log that is otherwise scrolling with
# successful discoveries, so the node looks healthy and simply never produces a
# panel. Same reason, and same remedy, as /var/lib/apkaudio below.
#
# A volume mounted here is seeded from the image ONCE, at first mount, and keeps
# whatever ownership it was seeded with: fixing this chmod does not fix a volume
# that already exists. `docker volume rm apkaudio-baremetal_gui-frames` is the
# other half, and it costs nothing — every file under it is generated.
COPY APK:DOCKERS/APK:audio:WebPortal/SRC/APK:FrontEnd/Gui_Frames ./FrontEnd/Gui_Frames
RUN find /app/FrontEnd/Gui_Frames -type d -exec chmod 0777 {} + \
 && find /app/FrontEnd/Gui_Frames -type f -exec chmod 0666 {} +

# komand reads the config.ini of whatever directory it was launched from, so it
# gets a directory rather than a stray file at /app.
COPY ["APK:DOCKERS/APK:BareMetal/SRC/APK:audio:komand/config.ini", "./komand/config.ini"]

# The roster sits at the node root, where `node_paths.ROSTER_PATH` looks for it.
COPY APK:DOCKERS/APK:BareMetal/SRC/agents.json ./BareMetal/agents.json
RUN chmod +x /app/BareMetal/Manager.py /app/BareMetal/test_rust.py \
             /app/BareMetal/build_container.py

# THE CENSUS MODULES ARE NO LONGER STAGED SEPARATELY. They used to be copied
# beside the supervisor in /usr/local/bin, because the supervisor was executed
# by path and `sys.path[0]` was therefore /usr/local/bin -- a coupling that made
# `import protocol_census` depend on which directory the entrypoint binary lived
# in. `Manager.py` puts `Baremetal:Manager/` on sys.path explicitly, so the
# modules live in exactly one place and moving the entrypoint cannot silently
# lose the protocol plane.

# Where the agents keep the state that must outlive a `docker compose up
# --force-recreate`: the MQTT exchange database and the interface reports.
# Declared here so a run with no volume still starts; compose mounts over it.
RUN mkdir -p /var/lib/apkaudio/interfaces && chmod 0777 /var/lib/apkaudio /var/lib/apkaudio/interfaces

# The supervisor's own status surface. Loopback by default — see APK_STATUS_BIND
# in Baremetal:Manager/agent_supervision.py, which carries the argument for why widening it is a
# deliberate act and not a default.
EXPOSE 8100

# APK_NODE_ROOT is the one line that tells every Python tool where this node is.
# Without it `node_paths` counts two directories up from its own file, which is
# correct in a checkout and wrong in the image, where only a subset is staged.
# APK_MQTT_DB moves the exchange database OFF the source directory. It has to
# move: that directory is `/app/BareMetal/Storage:MQTT`, and compose cannot
# mount a volume on a target containing a colon — it re-serialises the long
# `type: volume` form back to `source:target:mode` and the daemon splits, so
# `up` fails with "invalid volume specification" and the node never starts.
# /var/lib/apkaudio is the state volume, which compose does mount. In a
# checkout the variable is unset and mqtt_db_manager.py keeps the database
# beside itself, as its header describes.
ENV APK_NODE_ROOT=/app/BareMetal \
    APK_ROSTER=/app/BareMetal/agents.json \
    APK_STATE_DIRECTORY=/var/lib/apkaudio \
    APK_MQTT_DB=/var/lib/apkaudio/mqtt_exchange.db \
    MQTT_HOST=127.0.0.1 \
    MQTT_PORT=1883

# WHICH SOURCE THIS IMAGE WAS BUILT FROM. Nothing in this tree is bind-mounted
# into this image — compose cannot express a bind whose source crosses
# `APK:DOCKERS`, because the daemon splits `source:target:mode` on the colon and
# refuses to create the container (the long `type: bind` form passes
# `docker compose config` and dies at create with `invalid volume
# specification`). Everything arrives by COPY, so THE IMAGE IS THE DEPLOYMENT
# and a fix in the checkout reaches the bench only when somebody rebuilds.
#
# That is defensible — a terminal machine has no checkout to mount — but it was
# UNMEASURABLE. On 2026-09-07 this container went on presenting the pre-PLAN-781
# client id hours after that fix landed, and the only way to find out was to read
# this file. So the build stamps itself, and the agents publish the stamp:
# `spacenavigator_probe.py` carries it on its retained `status` as `build`.
#
# THESE TWO LINES ARE LAST ON PURPOSE. An ARG changes the layer it is declared in
# and every layer after it, so a stamp near the top would rebuild the whole
# runtime stage on every commit. Here a new rev rebuilds one metadata layer.
# `build_container.py` fills them from `git rev-parse --short HEAD`; a bare
# `docker build` gets the defaults, which say plainly that nobody stamped it.
ARG APK_IMAGE_REV=unstamped
ARG APK_IMAGE_BUILT=unknown
ENV APK_IMAGE_REV=${APK_IMAGE_REV} \
    APK_IMAGE_BUILT=${APK_IMAGE_BUILT}

# `Manager.py serve` is PID 1 on purpose: it reaps the orphans a restarting agent
# leaves behind and forwards SIGTERM, which is what makes `docker stop` a clean
# stop rather than a ten-second wait and a kill. Every other subcommand of this
# same file is a hand tool -- `docker exec <node> python3 /app/BareMetal/Manager.py
# protocols` answers what the modules are doing, from inside, with no extra image.
ENTRYPOINT ["python3", "/app/BareMetal/Manager.py", "serve"]
