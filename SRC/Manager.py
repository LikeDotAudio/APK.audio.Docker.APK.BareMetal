#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The bare-metal node: what it is running, what its modules are doing, and
what hardware it is sitting on.

Owns: the one operator surface for a terminal node, and PID 1 of its container.
Every answer comes from a module in `Baremetal:Manager/`; this file chooses
which one is asked and prints what comes back.

    Manager.py serve                supervise the roster, serve :8100  (PID 1)
    Manager.py agents               the roster and what is running now
    Manager.py protocols            every module, and what it is ACTUALLY doing
    Manager.py protocols --json     the document the HTML is rendered from
    Manager.py instruments          discovered instruments & dynamic docker containers
    Manager.py discover             run discovery & launch containers in the pod
    Manager.py config               every crate's config.ini, and its claims
    Manager.py config --show NAME   one crate's config.ini in full
    Manager.py interfaces           walk /sys /proc /dev, write the frames
    Manager.py where                every path this node resolves, and if it is there

Must not: measure anything itself. There is no literal in this file that
becomes a module's status, a crate's configuration or an interface's state.
That rule is why `protocol_census.py` exists at all — `status = online` was
published for sixteen crates that do not run, because the publisher was
describing modules rather than asking them — and a dispatcher that computed one
field of its own would be the next copy of that mistake.

Must not: interpret an agent. `serve` supervises processes; what an agent MEANS
belongs in the agent. A MODULE is not an agent — sixteen protocol crates are
threads inside one process — which is why "is the orchestrator up" and "is
AES70 doing anything" are asked of two different modules here.

Non-obvious constraints:

  · `Baremetal:Manager/` IS A DIRECTORY, NOT A PACKAGE. The colon is legal in a
    path and illegal in an identifier, so `import Baremetal:Manager.x` can
    never work. The directory goes on `sys.path` and the modules are imported
    by their own names; that is the whole trick, and it is why no `__init__.py`
    is here to suggest otherwise.

  · `serve` IS THE CONTAINER ENTRYPOINT and everything else is a hand tool. The
    subcommands are safe to run on a live node — the census opens a short
    subscription, the reporter reads /sys — but only `serve` starts anything.

  · THE STATUS SERVER CAN STOP AGENTS AND HAS NO AUTHENTICATION IN FRONT OF IT.
    It binds the loopback (`APK_STATUS_BIND`); widening that hands every host on
    the network the ability to silence this node's telemetry.
"""
from __future__ import annotations

import argparse
import inspect
import json
import os
import sys
import time

MODULES_DIRECTORY = os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                 "Baremetal:Manager")
if MODULES_DIRECTORY not in sys.path:
    sys.path.insert(0, MODULES_DIRECTORY)

import node_paths


def _census(args):
    import protocol_census
    return protocol_census.census(args.host, args.port, observe=args.observe)


def run_serve(args) -> int:
    """PID 1: read the roster, start the agents, answer at :8100."""
    import agent_supervision
    return agent_supervision.main()


def run_agents(args) -> int:
    roster_path = node_paths.ROSTER_PATH
    if not os.path.exists(roster_path):
        print(f"no roster at {roster_path}", file=sys.stderr)
        return 2
    with open(roster_path, encoding="utf-8") as handle:
        roster = json.load(handle)
    rows = roster.get("agents", [])
    if args.json:
        print(json.dumps(rows, indent=2))
        return 0
    print(f"{len(rows)} agent(s) in {roster_path}\n")
    for entry in rows:
        # `enabled` is the DEFAULT; APK_AGENT_<ID> overrides it per box, so the
        # roster alone does not say what this node runs. Both are shown.
        identifier = entry.get("id", "?")
        override = os.environ.get("APK_AGENT_" + identifier.upper().replace("-", "_"))
        state = "on" if entry.get("enabled") else "off"
        if override:
            state = f"{override} (override; roster says {state})"
        period = entry.get("every_seconds")
        shape = f"every {period}s" if period else entry.get("restart", "?")
        print(f"  {identifier:18} {state:28} {shape}")
        print(f"    {entry.get('title','')}")
    return 0


def run_protocols(args) -> int:
    document = _census(args)
    if args.json:
        print(json.dumps(document, indent=2))
        return 0
    modules = document.get("modules", [])
    source = document.get("sources", {}).get("tree", {})
    print(f"{len(modules)} module(s) from {source.get('path')}")
    print(f"bus {document.get('sources',{}).get('bus',{}).get('host','?')} "
          f"reachable={document.get('sources',{}).get('bus',{}).get('reachable')}\n")
    for module in modules:
        print(f"  {module.get('verdict','?'):16} {module.get('folder','?'):24} "
              f"{module.get('why','')}")
    disagreements = document.get("disagreements", [])
    if disagreements:
        # Reported, never resolved here. Picking a winner between the sources is
        # exactly the defect the census was written to expose.
        print(f"\n{len(disagreements)} disagreement(s):")
        for row in disagreements:
            print(f"  {row.get('module','?'):24} {row.get('detail', row)}")
    return 0


def run_instruments(args) -> int:
    """Discovered instruments and their dedicated docker containers in POD:APK_THICK."""
    import instrument_launcher
    mgr = instrument_launcher.get_pod_manager(broker_host=args.host, broker_port=args.port)
    report = mgr.report()
    if args.json:
        print(json.dumps(report, indent=2))
        return 0

    instruments = report.get("instruments", [])
    print(f"{len(instruments)} discovered instrument(s) in POD:APK_THICK "
          f"({report.get('running', 0)} container(s) running)\n"
          f"docker daemon reachable={report.get('dockerConnected', False)}  "
          f"image={report.get('defaultImage')}\n"
          f"mounted instruments={report.get('instrumentsDirectory')}\n"
          f"mounted plugins={report.get('pluginsDirectory')}\n")
    if not instruments:
        print("  (no instruments discovered yet; run `Manager.py discover` to scan)")
        return 0

    for inst in instruments:
        cid = inst.get("container_id") or "-"
        c_status = inst.get("container_status", "unlaunched").upper()
        c_name = inst.get("container_name", "")
        family = inst.get("family", "?")
        model = inst.get("model", "?")
        res = inst.get("resource", "no-resource")
        print(f"  {c_status:12} {c_name:32} {cid:12} {family}/{model} at {res}")
        if inst.get("mounts"):
            print(f"    Mounts: {len(inst['mounts'])} bind mount(s) attached (/instruments, /plugins, /instrument)")
        if inst.get("write_topic"):
            print(f"    Write: {inst['write_topic']}")
        if inst.get("last_error"):
            print(f"    Error: {inst['last_error']}")
    return 0


def run_discover(args) -> int:
    """Run/trigger device discovery and launch a Docker container in the pod for each discovered instrument."""
    import paho.mqtt.client as mqtt
    import instrument_launcher
    from discovered import Discovered

    mgr = instrument_launcher.get_pod_manager(broker_host=args.host, broker_port=args.port)
    print(f"🔍 Initiating discovery on broker {args.host}:{args.port}...")

    discovered_now = []
    # A PRESENCE DOCUMENT CARRIES NO IDENTITY (PLAN-3318.01): it is only
    # lastOnline / lastOffline / lastDiscovered. What a device IS comes from
    # the Protocols subtree through its presence_topic link, so every message
    # is folded into the join and the Discovery topics are acted on only
    # after the observation window, once both halves have arrived.
    joined = Discovered()

    def on_msg(_c, _u, msg):
        topic = msg.topic
        payload = msg.payload.decode("utf-8", "replace")
        try:
            joined.ingest(topic, payload)
            if topic.startswith("APK.audio/System/Protocols/") and "/Device/" in topic:
                parts = topic.split("/")
                # VISA device object — see agent_supervision.py.
                visa = instrument_launcher.visa_device_object(parts, payload)
                if visa is not None:
                    info, allow_create = visa
                    inst = mgr.on_device_discovered(info, allow_create=allow_create)
                    if inst is not None:
                        discovered_now.append(inst)
                    return
                if len(parts) >= 9:
                    proto, family, model, dev_id, leaf = parts[3], parts[5], parts[6], parts[7], parts[8]
                elif len(parts) == 8:
                    proto, family, model, dev_id, leaf = parts[3], parts[3], "", parts[6], parts[7]
                elif len(parts) == 7:
                    proto, family, model, dev_id, leaf = parts[3], parts[3], "", parts[5], parts[6]
                else:
                    return

                if family.lower() in ("all_discovered", "alldiscovered", "all-discovered", "connectionmap"):
                    return
                if dev_id.lower() in {"event", "status", "lifecycle", "channels", "n-a", "state", "device", ""} or dev_id.isdigit():
                    return
                if instrument_launcher.is_ignored_device(dev_id, proto):
                    return

                lookup_id = f"{model.lower()}-{dev_id.lower()}" if (dev_id.lower().startswith("dev") and model) else dev_id
                info = {"id": lookup_id, "family": family, "model": model, "protocol": proto, "raw_dev": dev_id}
                if leaf in ("resource", "addresses", "address", "ip"):
                    info["resource"] = payload.strip()
                    info["ip"] = payload.strip()
                elif leaf == "manufacturer":
                    info["make"] = payload.strip()
                elif leaf == "model":
                    info["model"] = payload.strip()
                elif leaf == "serial":
                    info["serial"] = payload.strip()
                elif leaf == "uuid":
                    info["uuid"] = payload.strip()
                elif leaf == "hostname":
                    info["hostname"] = payload.strip()
                elif leaf == "mac":
                    info["mac"] = payload.strip()
                elif leaf == "presence_topic":
                    info["presence_topic"] = payload.strip()
                elif leaf == "connected":
                    info["status"] = "online" if payload.strip() == "1" else "offline"

                inst = mgr.on_device_discovered(
                    info,
                    allow_create=leaf in instrument_launcher.DEVICE_ANNOUNCING_LEAVES,
                )
                if inst is not None:
                    discovered_now.append(inst)
        except Exception:
            pass

    client = mqtt.Client(mqtt.CallbackAPIVersion.VERSION2) if hasattr(mqtt, "CallbackAPIVersion") else mqtt.Client()
    client.on_message = on_msg
    try:
        client.connect(args.host, args.port, keepalive=10)
        client.subscribe("APK.audio/Discovery/#", qos=0)
        client.subscribe("APK.audio/System/Protocols/+/Device/#", qos=0)
        client.loop_start()

        if getattr(args, "rescan", False):
            print("  Triggering VISA rescan sweep...")
            client.publish("APK.audio/System/Protocols/visa/Device/Rescan", "1", qos=1)

        time.sleep(args.observe)
        client.loop_stop()
        client.disconnect()
    except Exception as exc:
        print(f"  Note: Broker connection ({args.host}:{args.port}): {exc}", file=sys.stderr)

    # IDENTITY FROM THE LINK, LIVENESS FROM PRESENCE. A device whose join says
    # nothing about what it is (a link and nothing beside it, or no link) is
    # not created: that is the identity-less "chromecast/" record this replaces.
    for presence_topic in joined.presence_topics():
        seen = joined.sighting(presence_topic)
        if seen is None or not seen["registerable"]:
            continue
        proto, dev_id = seen["protocol"], seen["device_id"]
        if proto.startswith("_") or instrument_launcher.is_ignored_device(dev_id, proto):
            continue
        who = seen["identity"]
        info = {
            # The name the protocol layer already filed this device under, if
            # it did (a VISA object), so the two roads land on one record.
            "id": mgr.presence_aliases.get(presence_topic, dev_id),
            "protocol": proto,
            "presence_topic": presence_topic,
            "make": who["make"],
            "model": who["model"],
            "class": who["class"],
            "name": who["name"],
            "serial": who["serial"],
            "resource": who["address"],
            "status": "online" if seen["online"] else "offline",
        }
        inst = mgr.on_device_discovered({k: v for k, v in info.items() if v})
        if inst is not None:
            discovered_now.append(inst)

    report = mgr.report()
    if args.json:
        print(json.dumps(report, indent=2))
        return 0

    instruments = report.get("instruments", [])
    print(f"\nDiscovery complete: {len(instruments)} instrument(s) tracked, "
          f"{report.get('running', 0)} Docker container(s) running in POD:APK_THICK.")
    for inst in instruments:
        cid = inst.get("container_id") or "-"
        c_status = inst.get("container_status", "unlaunched").upper()
        c_name = inst.get("container_name", "")
        family = inst.get("family", "?")
        model = inst.get("model", "?")
        res = inst.get("resource", "no-resource")
        print(f"  {c_status:12} {c_name:32} {cid:12} {family}/{model} at {res}")
    return 0


def run_config(args) -> int:
    """Every crate's `config.ini`, which is also every crate's PUBLIC claim.

    `orchestrator/src/mqtt.rs` serialises each of these files onto the bus
    retained, so a key added here becomes something this node asserts about
    itself whether or not one line of that crate runs.
    """
    import configparser
    pairs = node_paths.config_files()
    if not pairs:
        print(f"no crate config.ini under {node_paths.NODE_ROOT} or the pod {node_paths.POD_DIRECTORY}", file=sys.stderr)
        return 1
    if args.show:
        folder = node_paths.crate_named(args.show)
        if folder is None:
            print(f"no crate named {args.show!r}; try `Manager.py config`", file=sys.stderr)
            return 2
        path = os.path.join(folder, "config.ini")
        print(f"# {path}\n")
        with open(path, encoding="utf-8") as handle:
            sys.stdout.write(handle.read())
        return 0
    print(f"{len(pairs)} crate config.ini file(s) under {node_paths.NODE_ROOT} and the pod {node_paths.POD_DIRECTORY}\n")
    for folder, path in pairs:
        parser = configparser.ConfigParser()
        try:
            parser.read(path, encoding="utf-8")
        except Exception as failure:
            print(f"  {node_paths.crate_name(folder):24} UNPARSEABLE -- {failure}")
            continue
        sections = parser.sections()
        topic = ""
        for section in sections:
            if parser.has_option(section, "topic"):
                topic = parser.get(section, "topic")
                break
        keys = sum(len(parser.options(section)) for section in sections)
        print(f"  {node_paths.crate_name(folder):24} {len(sections):2} section(s) "
              f"{keys:3} key(s)  {topic}")
    return 0


def run_interfaces(args) -> int:
    import interfaces_report
    argv = []
    if args.stdout:
        argv.append("--stdout")
    if args.out:
        argv += ["--out", args.out]
    return (interfaces_report.main(argv) if _takes_argv(interfaces_report)
            else _report_fallback(interfaces_report, argv))


def _takes_argv(module) -> bool:
    """Does this module's `main` ACCEPT an argument list, or read `sys.argv`?

    THE QUESTION IS ARITY, NOT EXISTENCE. `hasattr(module, "main")` is true of
    both shapes, so a guard written that way always takes the argv-passing arm —
    and `interfaces_report.main()` accepts none. Measured 2026-09-05: the agent
    exited 1 on `TypeError: main() takes 0 positional arguments but 1 was given`
    within a second of every start, on a `every 3600s` policy, for the whole life
    of the container. It had never once produced a report. The fallback that
    handles exactly this shape sits directly below and was unreachable.

    A callable with no introspectable signature — a builtin, a C extension — is
    reported as NOT taking argv, so the fallback runs and sets `sys.argv`, which
    is the safe direction: the wrong guess there calls `main()` with no arguments
    rather than raising the TypeError this exists to end.
    """
    main = getattr(module, "main", None)
    if main is None:
        return False
    try:
        parameters = inspect.signature(main).parameters.values()
    except (TypeError, ValueError):
        return False
    positional = (inspect.Parameter.POSITIONAL_ONLY,
                  inspect.Parameter.POSITIONAL_OR_KEYWORD,
                  inspect.Parameter.VAR_POSITIONAL)
    return any(parameter.kind in positional for parameter in parameters)


def _report_fallback(module, argv):
    """`interfaces_report` drives itself from `sys.argv`. Rather than duplicate
    its argument table here, hand it the arguments it expects.

    TWO THINGS THIS RETURNS THAT IT USED TO SWALLOW. A module with no `main` at
    all was `else None` and then a hard `return 0` — a report that never ran,
    reported as having run, which is the same defect as the guard above one level
    quieter. And `main()`'s own return value was discarded, so `interfaces_report`
    exiting non-zero reached the supervisor as a success.
    """
    main = getattr(module, "main", None)
    if main is None:
        print(f"{module.__name__} has no main() to call", file=sys.stderr)
        return 1
    saved = sys.argv
    try:
        sys.argv = [module.__name__] + argv
        outcome = main()
        return 0 if outcome is None else int(outcome)
    finally:
        sys.argv = saved


def run_where(args) -> int:
    """Every path this node resolves, and whether it is actually there.

    The answer to "it says it cannot find X" is the layout, not one name — the
    2026-09-04 flattening moved 6,505 files and what broke reported nothing.
    """
    problems = 0
    for label, path, present in node_paths.describe():
        print(("  OK   " if present else "  MISS ") + f"{label:20} {path}")
        problems += 0 if present else 1
    crates = node_paths.crate_directories()
    print(f"\n  {len(crates)} crate(s) with both config.ini and Cargo.toml")
    if not crates:
        print("  a walk that finds nothing is not a pass")
        problems += 1
    return 1 if problems else 0


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(
        prog="Manager.py", description=__doc__.split("\n")[0],
        formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command")

    def bus(target):
        target.add_argument("--host", default=os.environ.get("MQTT_HOST", "127.0.0.1"))
        target.add_argument("--port", type=int,
                            default=int(os.environ.get("MQTT_PORT", "1883")))
        target.add_argument("--observe", type=float, default=3.0,
                            help="settle time for retained messages, seconds")

    sub.add_parser("serve", help="supervise the roster and serve :8100 (PID 1)")
    agents = sub.add_parser("agents", help="the roster, and the per-box overrides")
    agents.add_argument("--json", action="store_true")

    protocols = sub.add_parser("protocols", help="what every module is actually doing")
    protocols.add_argument("--json", action="store_true")
    bus(protocols)

    instruments = sub.add_parser("instruments", help="discovered instruments and their docker containers in the pod")
    instruments.add_argument("--json", action="store_true")
    bus(instruments)

    discover = sub.add_parser("discover", help="run discovery and launch containers in the pod")
    discover.add_argument("--rescan", action="store_true", help="trigger active VISA bus rescan")
    discover.add_argument("--json", action="store_true")
    bus(discover)

    config = sub.add_parser("config", help="every crate's config.ini")
    config.add_argument("--show", metavar="CRATE", help="print one crate's file in full")

    interfaces = sub.add_parser("interfaces", help="walk the hardware, write the frames")
    interfaces.add_argument("--stdout", action="store_true", help="print, write nothing")
    interfaces.add_argument("--out", default=None, help="write the frames elsewhere")

    sub.add_parser("where", help="every path this node resolves, and if it is there")

    args = parser.parse_args(argv)
    if args.command is None:
        parser.print_help()
        return 0
    return {
        "serve": run_serve, "agents": run_agents, "protocols": run_protocols,
        "instruments": run_instruments, "discover": run_discover,
        "config": run_config, "interfaces": run_interfaces, "where": run_where,
    }[args.command](args)


if __name__ == "__main__":
    sys.exit(main())
