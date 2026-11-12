# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The verdict for each module (assess) and where the sources disagree
(find_disagreements).

Split out of protocol_census.py (ROAD-3756), which re-exports every name
here, so `protocol_census.<name>` answers as before.
"""
from __future__ import annotations


from census_layout import PROTOCOL_ROOT



# -- the join ------------------------------------------------------------------

# The vocabulary of a verdict. Closed, and every member is a statement about
# EVIDENCE rather than about health, because "healthy" is the word that let
# `status = online` be published for a crate that does not run.
VERDICTS = {
    "live": "the module itself published under its own topic",
    "announced-only": "only the three topics the config publisher writes exist",
    "absent": "nothing retained under this module's topic at all",
    "disabled": "config.ini turns this module off",
    "unknown": "the broker did not answer, so runtime cannot be read",
}


def merge_spellings(entry):
    """One module's bus presence, however many spellings carry it.

    Kept as a merge rather than a choice: the status lives under one spelling
    and the devices under another, and a reader that picked either would be
    reporting half a module as if it were the whole.
    """
    merged = {"publisherTopics": {}, "agent": {}, "devices": {},
              "otherTopics": {}, "deviceTopicCount": 0}
    for record in entry["spellings"].values():
        merged["publisherTopics"].update(record["publisherTopics"])
        merged["agent"].update(record["agent"])
        merged["devices"].update(record["devices"])
        merged["otherTopics"].update(record["otherTopics"])
        merged["deviceTopicCount"] += record["deviceTopicCount"]
    return merged


def bus_keys(module):
    """The case-folded bus spellings this module could be publishing under.

    TWO, not one, and they are not interchangeable. The folder token is where
    the config publisher put `/status`; the section token is what the crate
    calls itself and therefore where a running agent puts its devices. Looking
    up only one is how a reader ends up believing `AVB-Milan` is a silent
    module and `avb` is an unexplained stranger on the bus, when they are one
    module seen through two names.
    """
    keys = [module["token"].lower()]
    section = (module.get("sectionToken") or "").lower()
    # A section name that is ANOTHER MODULE'S folder token is not this module's
    # second name — it is a copy-pasted header, and following it would make this
    # module absorb that module's devices. `Protocol-RS232` opens with `[mqtt]`;
    # without this guard RS232 reports Protocol-mqtt's bus presence as its own,
    # which is the exact class of falsehood the file exists to catch. Flagged in
    # `census()` and reported separately.
    if section and section not in keys and not module.get("sectionCollides"):
        keys.append(section)
    return keys


def assess(module, grouped, bus_reachable, host_process):
    """Fill in a module's `observed`, `discovery`, `verdict` and `because`.

    The order of the branches is the argument: what is DECLARED off needs no
    runtime evidence, what cannot be read is unknown rather than absent, and
    positive evidence is only ever the module's OWN traffic.
    """
    entries = [(key, grouped[key]) for key in bus_keys(module) if key in grouped]
    spellings = sorted({s for _, e in entries for s in e["spellings"]})
    merged = None
    if entries:
        merged = {"publisherTopics": {}, "agent": {}, "devices": {},
                  "otherTopics": {}, "deviceTopicCount": 0}
        for _, entry in entries:
            part = merge_spellings(entry)
            merged["publisherTopics"].update(part["publisherTopics"])
            merged["agent"].update(part["agent"])
            merged["devices"].update(part["devices"])
            merged["otherTopics"].update(part["otherTopics"])
            merged["deviceTopicCount"] += part["deviceTopicCount"]

    own_topics = 0
    observed = {
        "spellings": spellings,
        "retainedStatus": None, "retainedHost": None,
        "agent": {}, "devices": 0, "deviceTopics": 0,
        "ownTopics": 0, "ownTopicNames": [], "deviceNames": [],
    }
    if merged is not None:
        observed["retainedStatus"] = merged["publisherTopics"].get("status")
        observed["retainedHost"] = merged["publisherTopics"].get("host")
        observed["agent"] = merged["agent"]
        observed["devices"] = len(merged["devices"])
        observed["deviceTopics"] = merged["deviceTopicCount"]
        observed["deviceNames"] = sorted(merged["devices"])[:12]
        own_topics = merged["deviceTopicCount"] + len(merged["agent"]) + len(merged["otherTopics"])
        observed["ownTopics"] = own_topics
        observed["ownTopicNames"] = sorted(
            ["Agent/%s" % k for k in merged["agent"]] + list(merged["otherTopics"])
        )[:12]
    module["observed"] = observed

    # The discovery mechanism, as the module itself reports it. `Agent/detail`
    # is a free-text sentence the crate writes about what it is doing right now
    # -- "browsing _services._dns-sd._udp.local.", "2 UDP port(s), L2 yes" --
    # and it is the only measured account of a mechanism anywhere in the tree.
    # Three of the running agents publish it; the rest get `reported: false`,
    # which is a fact about those agents and not a gap in this report.
    agent = observed["agent"]
    module["discovery"] = {
        "reported": bool(agent),
        "state": agent.get("state"),
        "detail": agent.get("detail"),
        "interfaces": [i for i in (agent.get("interface") or "").split(",") if i],
        # What the config FILE says the mechanism looks for, which is a
        # declaration and not an observation -- kept apart from the three
        # fields above for that reason.
        "declaredParameters": {k: v for k, v in module["declared"]["keys"].items()
                               if k not in ("enabled", "topic")},
    }

    if module["declared"].get("enabled") is False:
        module["verdict"] = "disabled"
        module["because"] = "%s sets enabled = false" % module["declared"]["configPath"]
    elif not bus_reachable:
        module["verdict"] = "unknown"
        module["because"] = "the broker did not answer; nothing about runtime was measured"
    elif own_topics > 0:
        module["verdict"] = "live"
        parts = []
        if observed["devices"]:
            parts.append("%d device%s" % (observed["devices"], "" if observed["devices"] == 1 else "s"))
        if agent.get("state"):
            parts.append("Agent/state = %s" % agent["state"])
        if not parts:
            parts.append("%d topic%s" % (own_topics, "" if own_topics == 1 else "s"))
        module["because"] = "the module published %s under %s" % (
            " and ".join(parts), "/".join(spellings) or module["declared"]["topic"])
    elif merged is not None:
        module["verdict"] = "announced-only"
        claim = observed["retainedStatus"]
        module["because"] = (
            "the config publisher wrote %s about this module and the module wrote"
            " nothing; %s" % (
                ", ".join("/" + t for t in sorted(merged["publisherTopics"])) or "nothing",
                "its retained status says %r, which mqtt.rs assigns from a list rather"
                " than measuring" % claim if claim else "there is no retained status",
            )
        )
    else:
        module["verdict"] = "absent"
        if module["declared"].get("published", True):
            module["because"] = "no retained topic under %s" % module["declared"]["topic"]
        else:
            # ABSENT FOR A DIFFERENT REASON, AND THE REASON IS THE FINDING. The
            # module is not quiet -- it was never published about. Reporting it
            # as "nothing under <topic>" would send a reader to look at a bus
            # that was never asked to carry it.
            path = module["declared"]["configPath"]
            module["because"] = (
                "the config publisher skips this folder: %s, so nothing describes it"
                " and nothing is retained under %s either"
                % ("%s names no section for it" % path if path else "it has no config.ini",
                   module["declared"]["topic"]))

    # `hosted` is deliberately separate from the verdict. Every protocol crate
    # runs as a THREAD inside the orchestrator, so a stopped orchestrator makes
    # every module's live evidence stale at once -- but retained topics survive
    # the process that wrote them, so a module can read `live` off a bus that is
    # remembering a dead agent. Naming the host lets a reader see that.
    module["hosted"] = host_process
    return module


def find_disagreements(modules, grouped, tree_readable=True):
    """Where two sources say different things about the same module.

    This is the output the report exists for. Each entry names the claim, the
    source that made it, and the observation that contradicts it. NONE of them
    is resolved here: resolving a disagreement by choosing a winner, without
    saying a choice was made, is precisely how `status = online` came to be
    published for crates that do not run.
    """
    found = []
    for module in modules:
        token, observed = module["token"], module.get("observed", {})
        claim = observed.get("retainedStatus")
        section = module.get("sectionToken")
        entries = {key: grouped[key] for key in bus_keys(module) if key in grouped}

        # 1. The module answers to two names. MQTT TOPICS ARE CASE-SENSITIVE,
        #    so `AppleTV/status` and `appletv/Device/…` are two unrelated
        #    topics to every subscriber on the bus even though the two words
        #    differ only in shift. The trigger is therefore the EXACT strings —
        #    an earlier version of this check compared them case-folded, agreed
        #    with itself, and reported one split where there were four.
        if section and section != token and module.get("sectionCollides"):
            found.append({
                "module": token, "kind": "section-names-another-module",
                "claim": "the [%s] section in this file configures %s" % (section, token),
                "source": module["declared"]["configPath"],
                "contradictedBy": "[%s] is the folder token of a different module"
                                  " in the same tree" % section,
                "detail": "mqtt.rs looks the section up by folder name, so nothing in"
                          " this file is read: no enabled flag, no topic, no parameters."
                          " The folder is skipped rather than published from defaults --"
                          " it published `status = online` under a name nothing else used"
                          " until 2026-09-05 -- so this module has no bus presence at all"
                          " and every key in the file is dead. Which of the two folders"
                          " survives is a naming decision plus a deletion; see PLAN-340.01.",
            })
        elif not module["declared"].get("published", True) and module["declared"].get("configPath"):
            found.append({
                "module": token, "kind": "folder-named-by-no-section",
                "claim": "this folder's config.ini configures %s" % token,
                "source": module["declared"]["configPath"],
                "contradictedBy": "it holds [%s] and no [%s]"
                                  % ("] [".join(module["sections"]) or "nothing", token),
                "detail": "mqtt.rs looks the section up by folder name, so nothing in this"
                          " file is read: no enabled flag, no topic, no parameters. The"
                          " folder is skipped rather than published from defaults, so it"
                          " has no bus presence at all and nothing said so until now.",
            })
        elif module["declared"].get("published"):
            # THE SPLIT, MEASURED RATHER THAN MODELLED.
            #
            # This used to ask whether the folder token and the section token
            # were the same STRING, because the publisher spelled the topic like
            # the folder and the agent spelled it like the section -- so a
            # difference of one shift key put the status at one address and the
            # devices at another. mqtt.rs takes the spelling from the section as
            # of 2026-09-05, so the two agree by construction and asking that
            # question again would report four splits that no longer exist.
            #
            # What the fix cannot rule out is a crate that hardcodes a topic
            # matching neither its folder nor its section, and that is what is
            # asked instead: is the module's OWN traffic landing anywhere other
            # than where the publisher writes about it. Measured on the bus, so
            # it stays true whatever the derivation becomes next.
            published_spelling = module["declared"]["topic"].rsplit("/", 1)[-1]
            stray = set()
            for entry in entries.values():
                for spelling, record in entry["spellings"].items():
                    if (record["deviceTopicCount"] or record["agent"]) and spelling != published_spelling:
                        stray.add(spelling)
            if stray:
                found.append({
                    "module": token,
                    "kind": "token-split",
                    "claim": "one module publishes under one topic",
                    "source": "%s: the publisher writes about %s"
                              % (module["declared"]["configPath"], module["declared"]["topic"]),
                    "contradictedBy": "the module itself publishes under %s"
                                      % ", ".join(sorted(stray)),
                    "detail": "MQTT topics are case-sensitive, so these are unrelated"
                              " addresses. The publisher's `/config` and `/status` describe a"
                              " topic no device is under, and a reader keyed on either sees"
                              " half the module.",
                })

        if claim == "online" and module["verdict"] == "announced-only":
            found.append({
                "module": token, "kind": "status-claims-more-than-it-can-show",
                "claim": "%s/status = online" % module["declared"]["topic"],
                "source": "ORCHESTRATOR.hunter.VISA/src/mqtt.rs — a literal assigned to every folder"
                          " not on its four-name STUB_PROTOCOLS list",
                "contradictedBy": "zero topics published by the module itself",
                "detail": "the config publisher wrote this while walking the folder;"
                          " it is not a report from anything that runs",
            })

        if claim == "stub" and module["verdict"] == "live":
            found.append({
                "module": token, "kind": "status-claims-less-than-it-can-show",
                "claim": "%s/status = stub" % module["declared"]["topic"],
                "source": "ORCHESTRATOR.hunter.VISA/src/mqtt.rs STUB_PROTOCOLS",
                "contradictedBy": "%d device(s) and %d topic(s) from the module itself"
                                  % (observed.get("devices", 0), observed.get("ownTopics", 0)),
                "detail": "the crate outgrew the list and the list was not moved with it",
            })

        if module["declared"].get("enabled") is False and observed.get("ownTopics"):
            found.append({
                "module": token, "kind": "disabled-but-talking",
                "claim": "config.ini sets enabled = false",
                "source": module["declared"]["configPath"],
                "contradictedBy": "%d topic(s) published by the module" % observed["ownTopics"],
                "detail": "either the flag is not read or something else publishes here",
            })

    # A spelling on the bus that no module accounts for under EITHER of its two
    # names. Left until last because it is the one finding about the tree being
    # incomplete rather than a module being misdescribed -- and after the dual
    # lookup above, a token-split twin is no longer mistaken for one of these.
    if not tree_readable:
        # WITHOUT A TREE EVERY TOKEN ON THE BUS IS AN ORPHAN, and printing
        # twenty-four of them would bury the one fact that matters: the tree
        # was not read. A finding that fires for a reason unrelated to the
        # thing it names is a false positive however true its wording.
        found.append({
            "module": "-", "kind": "tree-unreadable",
            "claim": "this node has a crate tree to compare the bus against",
            "source": "protocol_census.TREE_PATHS",
            "contradictedBy": "no candidate path held any `<Kind><sep><token>/config.ini`"
                              " module",
            "detail": "every module verdict below is bus-only; nothing was checked"
                      " against what this node actually carries on disk",
        })
        return found

    known = set()
    for module in modules:
        known.update(bus_keys(module))
    for folded, entry in sorted(grouped.items()):
        if folded in known:
            continue
        merged = merge_spellings(entry)
        if not (merged["deviceTopicCount"] or merged["agent"] or merged["publisherTopics"]):
            continue
        found.append({
            "module": sorted(entry["spellings"])[0], "kind": "on-the-bus-not-in-the-tree",
            "claim": "every module on this bus is a folder this node carries",
            "source": "this node's module tree, at both depths",
            "contradictedBy": "%d retained topic(s) under %s/%s with no folder behind it"
                              % (merged["deviceTopicCount"] + len(merged["agent"])
                                 + len(merged["otherTopics"]) + len(merged["publisherTopics"]),
                                 PROTOCOL_ROOT, sorted(entry["spellings"])[0]),
            "detail": "either a module was removed while its retained topics stayed,"
                      " or something outside this node publishes here",
        })
    return found
