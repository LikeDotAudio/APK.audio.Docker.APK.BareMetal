#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""The status pages for every protocol and discovery module on this node.

Owns: turning one `protocol_census.census()` document into HTML — an index at
`/protocols` and a page per module at `/protocols/<token>`.

Must not: measure anything, or reach the broker, or read the tree. Every value
on these pages arrives in the document; this file has no second source and so
cannot disagree with the JSON at the same address. A page that computed one
field of its own would be the third copy of a status in this ecosystem, and the
first two are what `protocol_census.py` exists to reconcile.

Must not: reduce a module to a colour. Each module carries a VERDICT, a
sentence saying which evidence produced it, and the disagreements it is party
to — and all three are rendered, because the sentence is the part an operator
needs. `status = online` was a green dot for sixteen crates that do not run;
another green dot without its reason would repeat exactly that.

Non-obvious constraints:
  · The palette is the ecosystem's, from `APK:audio:WebPortal/status.html`.
    Copied rather than linked: this server has no static route and reaching
    into another container for a stylesheet would make this page fail when
    that container is down, which is when it is most worth reading.
  · Every page is self-contained, offline, and JavaScript-free. It is read
    over a loopback port on a bench that may have no route to anywhere.
"""
from __future__ import annotations

import html

# One row of the vocabulary, one colour. Keyed by verdict so a new verdict in
# `protocol_census.VERDICTS` shows up as plain ink rather than silently taking
# the colour of whichever branch it was added beside.
VERDICT_COLOUR = {
    "live": "ok",
    "announced-only": "warn",
    "absent": "bad",
    "disabled": "dim",
    "unknown": "dim",
}

KIND_GLYPH = {"protocol": "🔌", "discovery": "🛰️", "clock": "⏱️", "other": "📦"}

STYLE = """
:root{--ink:#e6e9ef;--dim:#8b93a1;--ground:#11111d;--panel:#171726;
--edge:#2a2a40;--accent:#00e5ff;--ok:#00ff66;--warn:#ffb300;--bad:#ff5252}
*{box-sizing:border-box}
body{margin:0;padding:28px 20px 60px;background:var(--ground);color:var(--ink);
font:14px/1.55 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace}
main{max-width:1040px;margin:0 auto}
a{color:var(--accent);text-decoration:none}
a:hover{text-decoration:underline}
h1{font-size:20px;margin:0 0 4px;color:var(--accent);letter-spacing:.5px}
h2{font-size:14px;margin:0 0 12px;color:var(--accent);text-transform:uppercase;
letter-spacing:1px}
.sub{color:var(--dim);margin:0 0 22px}
section{background:var(--panel);border:1px solid var(--edge);border-radius:6px;
padding:16px 18px;margin-bottom:16px}
table{width:100%;border-collapse:collapse}
td,th{padding:6px 10px;text-align:left;vertical-align:top;
border-bottom:1px solid var(--edge);font-weight:400}
th{color:var(--dim);font-size:11px;text-transform:uppercase;letter-spacing:1px}
tr:last-child td{border-bottom:none}
.ok{color:var(--ok)}.warn{color:var(--warn)}.bad{color:var(--bad)}.dim{color:var(--dim)}
.tag{display:inline-block;padding:1px 7px;border:1px solid currentColor;
border-radius:10px;font-size:11px;letter-spacing:.5px}
.why{color:var(--dim);font-size:12px}
.kv td:first-child{color:var(--dim);width:210px}
.dis{border-left:3px solid var(--warn);padding:8px 0 8px 12px;margin-bottom:12px}
.dis .k{color:var(--warn)}
.dis dl{margin:4px 0 0;display:grid;grid-template-columns:130px 1fr;gap:2px 10px}
.dis dt{color:var(--dim);font-size:12px}
.dis dd{margin:0;font-size:12px}
code{color:var(--accent);word-break:break-all}
.empty{color:var(--dim);font-style:italic}
.bar{display:flex;gap:14px;flex-wrap:wrap;margin:0 0 18px;color:var(--dim);font-size:12px}
.dough{display:flex;gap:26px;flex-wrap:wrap;align-items:flex-end}
.dough div{min-width:96px}
.dough b{display:block;font-size:22px;color:var(--accent);font-weight:400;
line-height:1.15}
.dough span{color:var(--dim);font-size:11px;text-transform:uppercase;
letter-spacing:1px}
.rise{height:6px;border-radius:3px;background:var(--edge);margin:14px 0 0;
overflow:hidden}
.rise i{display:block;height:100%;background:var(--accent)}
.flip td:first-child{color:var(--dim);white-space:nowrap;width:190px}
.gone{color:var(--dim);font-size:12px}

/* TMOG LOG: Logarithmic scale history graph (Dave Plummer TaskMgr tribute) */
.tmog-block{position:relative;background:#141420;border:1px solid #2d2d48;border-radius:6px;padding:16px 18px;margin-bottom:16px}
.tmog-header{display:flex;justify-content:space-between;align-items:baseline;margin-bottom:12px}
.tmog-title{font-size:14px;color:var(--accent);text-transform:uppercase;letter-spacing:1px;font-weight:bold}
.tmog-credit{font-size:11px;color:var(--dim);letter-spacing:0.5px}
.tmog-credit b{color:#f4c24c;font-weight:normal}
.tmog-chart{display:flex;align-items:flex-end;gap:3px;height:110px;padding:8px 0 4px;border-bottom:1px solid #2d2d48;background:rgba(0,0,0,0.2);border-radius:4px}
.tmog-col{flex:1;display:flex;flex-direction:column;justify-content:flex-end;align-items:center;height:100%;position:relative;cursor:pointer}
.tmog-col:hover .tmog-bar{background:#00ffff;box-shadow:0 0 8px rgba(0,229,255,0.7)}
.tmog-bar{width:100%;border-radius:2px 2px 0 0;background:#00e5ff;min-height:2px;transition:height 0.2s ease}
.tmog-bar.zero{background:#2a2a40;min-height:2px}
.tmog-labels{display:flex;justify-content:space-between;gap:3px;margin-top:6px;color:var(--dim);font-size:10px}
.tmog-scale-hint{display:flex;justify-content:space-between;font-size:10px;color:var(--dim);margin-top:8px;padding-top:4px;border-top:1px dashed #242438}
"""


def esc(value) -> str:
    return html.escape("" if value is None else str(value), quote=True)


# How often the page re-asks, and THE PAGE ASKS FOREVER — this constant and the
# `http-equiv` below are the whole of what makes this plane watchable rather
# than sampled.
#
# A META TAG RATHER THAN A SCRIPT, which is what keeps the JavaScript-free rule
# in the contract above true. It costs one line, it works in a browser with
# scripting off, and it needs nothing installed on the bench. An EventSource or
# a websocket would buy a smoother number and cost exactly the property this
# page was built for.
#
# Matched to the supervisor's census beat: a page that polled faster would
# re-render an identical document, and one that polled slower would sit on a
# verdict the node had already changed its mind about.
REFRESH_SECONDS = 10


def page(title: str, body: str, refresh: int = REFRESH_SECONDS) -> str:
    return (
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">"
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
        "<meta http-equiv=\"refresh\" content=\"%d\">"
        "<title>%s</title><style>%s</style></head><body><main>%s</main></body></html>"
        % (refresh, esc(title), STYLE, body)
    )


def verdict_tag(module) -> str:
    verdict = module.get("verdict", "unknown")
    return '<span class="tag %s">%s</span>' % (
        VERDICT_COLOUR.get(verdict, "dim"), esc(verdict))


def source_bar(document) -> str:
    """The three sources, each with the reason it is or is not readable.

    Printed at the top of every page because a module's verdict is only worth
    as much as the source behind it: `announced-only` off an unreachable broker
    would mean nothing, and this line is where a reader sees that it was not.
    """
    tree = document["sources"]["tree"]
    bus = document["sources"]["bus"]
    host = document["sources"].get("host")
    items = []
    if tree.get("readable"):
        items.append('<span>🌳 tree <span class="ok">%d modules</span> · <code>%s</code></span>'
                     % (tree.get("modules", 0), esc(tree.get("path"))))
    else:
        items.append('<span>🌳 tree <span class="bad">%s</span></span>' % esc(tree.get("error")))
    if bus.get("reachable"):
        # STANDING vs SETTLE is worth a word here, because it changes what the
        # topic count means: standing is a subscription that has been open
        # since boot, settle is a three-second sample taken for this request.
        # `settled: false` is the third state and the only one that makes the
        # verdicts below provisional — the retained set is still arriving.
        held = "standing" if bus.get("mode") == "standing" else "sampled"
        arriving = bus.get("mode") == "standing" and not bus.get("settled")
        items.append('<span>📡 bus <span class="%s">%s</span> · %d retained topics'
                     ' · %s%s</span>'
                     % ("warn" if arriving else "ok", esc(bus.get("broker")),
                        bus.get("topics", 0), held,
                        ' <span class="warn">— still arriving, verdicts are'
                        ' provisional</span>' if arriving else ""))
    else:
        items.append('<span>📡 bus <span class="bad">%s</span> — %s</span>'
                     % (esc(bus.get("broker")), esc(bus.get("error", "unreachable"))))
    if host:
        running = host.get("running")
        items.append('<span>⚙️ host <span class="%s">%s</span> — %s</span>' % (
            "ok" if running else "bad", esc(host.get("id", "orchestrator")),
            "pid %s" % esc(host.get("pid")) if running else "not running"))
    else:
        items.append('<span>⚙️ host <span class="dim">not reported</span></span>')
    return '<div class="bar">%s</div>' % "".join(items)


def disagreement_block(entries) -> str:
    if not entries:
        return '<p class="empty">No source disagrees with another about this.</p>'
    out = []
    for entry in entries:
        out.append(
            '<div class="dis"><div class="k">%s — %s</div><dl>'
            '<dt>claim</dt><dd>%s</dd>'
            '<dt>made by</dt><dd>%s</dd>'
            '<dt>contradicted by</dt><dd>%s</dd>'
            '<dt>why it matters</dt><dd>%s</dd></dl></div>' % (
                esc(entry.get("kind")), esc(entry.get("module")),
                esc(entry.get("claim")), esc(entry.get("source")),
                esc(entry.get("contradictedBy")), esc(entry.get("detail"))))
    return "".join(out)


def number(value) -> str:
    """Thousands separated. These are counters that get long, and a six-figure
    message count read as one run of digits is a number nobody checks."""
    try:
        return "{:,}".format(int(value))
    except (TypeError, ValueError):
        return esc(value)


def dough_block(document) -> str:
    """WHAT HAS ACCUMULATED — the part of this page that only ever grows.

    Absent, with a sentence, when there is no standing watch. A zeroed panel on
    a node taking one-shot censuses would read as a quiet bus rather than as a
    plane that is not accumulating at all, and those are the two things this
    panel exists to tell apart.

    `thickness` is an integral, not a count: it rises at whatever the bus is
    running at, once a second, so its SLOPE is the message rate and its value
    is how much traffic this node has stood in since the ledger began. It is
    only ever read against its own earlier value, which is why the rate is
    printed beside it and the units are not printed at all.
    """
    dough = document.get("dough")
    if not dough:
        return ('<section><h2>Accumulated</h2><p class="empty">No standing'
                ' subscription on this node — the bus is sampled per request,'
                ' so nothing accumulates between them and a topic that goes'
                ' away leaves no trace.</p></section>')

    rate = dough.get("ratePerMinute", 0.0)
    peak = dough.get("peakRatePerMinute", 0.0) or 1.0
    # The bar is the rate against this node's OWN peak, not against a constant:
    # a bench doing 20 msg/min and one doing 20,000 are both worth a full bar
    # when they are as busy as they have ever been.
    fill = max(0.0, min(100.0, 100.0 * rate / peak))

    return (
        '<section><h2>Accumulated</h2>'
        '<p class="why">The subscription is standing and has been since %s.'
        ' Every one of these only goes up — thickness rises at the current'
        ' message rate, so it climbs faster the busier the bus gets and holds'
        ' its ground when the bus goes quiet.</p>'
        '<div class="dough">'
        '<div><b>%s</b><span>thickness</span></div>'
        '<div><b>%s</b><span>msg / min</span></div>'
        '<div><b>%s</b><span>grains ever seen</span></div>'
        '<div><b class="%s">%s</b><span>standing now</span></div>'
        '<div><b class="dim">%s</b><span>departed</span></div>'
        '<div><b>%s</b><span>messages in</span></div>'
        '<div><b>%s</b><span>published out</span></div>'
        '<div><b>%s</b><span>own topics heard</span></div>'
        '</div>'
        '<div class="rise" title="current rate against this node&#39;s own peak'
        ' of %s per minute"><i style="width:%.1f%%"></i></div>'
        '%s</section>' % (
            esc(dough.get("since")),
            number(dough.get("thickness")), esc(rate),
            number(dough.get("grains")),
            "ok" if dough.get("connected") else "bad", number(dough.get("live")),
            number(dough.get("departed")), number(dough.get("messages")),
            number(dough.get("sends")), number(dough.get("ownTopics")),
            esc(round(peak, 1)), fill,
            ledger_line(document)))


def tmog_block(document) -> str:
    """THE TMOG LOG — Logarithmic scale going backwards in time.
    Credit: David Plummer (Dave's Garage / Windows TaskMgr).
    Fine resolution on the right (Now / last 60 seconds),
    logarithmically compressed back to 30 days ago on the left.
    """
    cols = document.get("tmog_log") or []
    if not cols:
        return ""

    bars = []
    labels = []
    step = max(1, len(cols) // 6)
    for idx, col in enumerate(cols):
        pct = col.get("pct", 0.0)
        avg = col.get("avg_rate", 0.0)
        cnt = col.get("count", 0)
        lbl = col.get("label", "")
        title = f"{lbl} ago: {avg} msg/min ({cnt} samples, span ~{col.get('span_sec',0)}s)"
        bar_cls = "tmog-bar" if pct > 0 else "tmog-bar zero"
        height_style = f"height: {max(2.0, pct)}%;"
        bars.append(f'<div class="tmog-col" title="{esc(title)}"><div class="{bar_cls}" style="{height_style}"></div></div>')

        # Show selected labels across the bottom
        if idx == 0 or idx == len(cols) - 1 or idx % step == 0:
            labels.append(f'<span>{esc(lbl)}</span>')
        else:
            labels.append('<span></span>')

    return (
        '<section class="tmog-block">'
        '<div class="tmog-header">'
        '<div class="tmog-title">📊 TMOG LOG &nbsp;·&nbsp; Activity History (Log Scale)</div>'
        '<div class="tmog-credit">credit: <b>David Plummer</b> (Dave&#39;s Garage / TaskMgr)</div>'
        '</div>'
        f'<div class="tmog-chart">{"".join(bars)}</div>'
        f'<div class="tmog-labels">{"".join(labels)}</div>'
        '<div class="tmog-scale-hint">'
        '<span>&larr; Log-compressed history (30 days ago)</span>'
        '<span>Fine detail (Last minute &rarr; Now)</span>'
        '</div>'
        '</section>'
    )


def ledger_line(document) -> str:
    """Where the memory is written, and whether it is being written.

    On the page rather than in the JSON alone because the failure this reports
    is silent by construction: a read-only state volume costs the history and
    nothing else, so the plane keeps serving and the flips quietly stop
    accruing. The row count is the proof that it did not.
    """
    ledger = (document.get("sources") or {}).get("ledger")
    if not ledger:
        return '<p class="gone">No ledger — nothing is being remembered across restarts.</p>'
    if not ledger.get("ready"):
        return '<p class="gone"><span class="bad">Ledger unwritable</span> — %s</p>' \
            % esc(ledger.get("lastError"))
    errors = ('<span class="bad"> · %s write error(s)</span>' % number(ledger["errors"])
              if ledger.get("errors") else "")
    return ('<p class="gone">🗄️ <code>%s</code> — %s grains, %s flips, %s rate samples,'
            ' %s raw bus rows · %s KB%s</p>' % (
                esc(ledger.get("path")), number(ledger.get("census_grains")),
                number(ledger.get("census_flips")), number(ledger.get("census_rate")),
                number(ledger.get("mqtt_logs")) if ledger.get("mqtt_logs") is not None
                else "no",
                number(round((ledger.get("sizeBytes") or 0) / 1024)), errors))


def flips_block(document) -> str:
    """WHEN EACH MODULE CHANGED ITS MIND.

    The one question a snapshot cannot answer and the reason the ledger exists:
    `absent` on this page has always meant "no retained topic right now", and
    that reads identically for a module that has never published and one that
    published all morning and stopped. A flip row separates them by naming the
    moment.
    """
    flips = document.get("flips") or []
    if not flips:
        return ('<section><h2>Changes of mind</h2><p class="empty">Nothing has'
                ' changed verdict yet — either this ledger is new, or every'
                ' module has been what it is since it was first seen.</p>'
                '</section>')
    rows = []
    for flip in flips:
        was = flip.get("from")
        rows.append(
            '<tr><td>%s</td><td>%s</td><td><span class="%s">%s</span> &rarr;'
            ' <span class="%s">%s</span></td><td class="why">%s</td></tr>' % (
                esc(flip.get("at")), esc(flip.get("module")),
                VERDICT_COLOUR.get(was, "dim"), esc(was or "first seen"),
                VERDICT_COLOUR.get(flip.get("to"), "dim"), esc(flip.get("to")),
                esc(flip.get("because"))))
    return ('<section><h2>Changes of mind (%d)</h2>'
            '<p class="why">Read newest first. A verdict is only logged when it'
            ' differs from what the ledger already held, so a restart adds'
            ' nothing here — every row is a module that actually moved.</p>'
            '<table class="flip"><tr><th>at</th><th>module</th><th>verdict</th>'
            '<th>because</th></tr>%s</table></section>'
            % (len(flips), "".join(rows)))


def departed_block(document) -> str:
    """Topics that were on the bus and are not any more.

    A cleared retained topic is MQTT's only way of saying a thing is gone, and
    without a standing subscription it is unobservable: the clear arrives once,
    and a census that connects afterwards sees an absence identical to one that
    was always there. These rows are that event, kept.
    """
    departed = document.get("departed") or []
    if not departed:
        return ""
    rows = "".join(
        '<tr><td>%s</td><td><code>%s</code></td><td class="why">last said %s</td></tr>'
        % (esc(grain.get("departedAt")), esc(grain.get("topic")),
           esc(grain.get("lastSeen"))) for grain in departed)
    return ('<section><h2>Gone from the bus (%d)</h2>'
            '<p class="why">A retained topic whose payload was cleared. Only a'
            ' standing subscription can see this happen; a census that connects'
            ' afterwards cannot tell it from a topic that never existed.</p>'
            '<table class="flip"><tr><th>went</th><th>topic</th><th>before that</th>'
            '</tr>%s</table></section>' % (len(departed), rows))


def index(document, prefix: str = "/protocols") -> str:
    """One row per module, grouped by the kind its folder prefix declares."""
    counts = document.get("counts", {})
    summary = " · ".join(
        '<span class="%s">%d %s</span>' % (VERDICT_COLOUR.get(k, "dim"), v, esc(k))
        for k, v in sorted(counts.items(), key=lambda kv: -kv[1]))

    body = [
        "<h1>BareMetal — protocol and discovery modules</h1>",
        '<p class="sub">%s &nbsp;·&nbsp; measured %s</p>' % (summary, esc(document.get("at"))),
        source_bar(document),
    ]

    body.append(dough_block(document))
    body.append(tmog_block(document))

    disagreements = document.get("disagreements", [])
    body.append(
        '<section><h2>Disagreements (%d)</h2>'
        '<p class="why">Two sources describing the same module differently. None of'
        ' these is resolved here — a verdict picked quietly between them is how a'
        ' module comes to publish a status nothing measured.</p>%s</section>'
        % (len(disagreements), disagreement_block(disagreements)))

    by_kind = {}
    for module in document.get("modules", []):
        by_kind.setdefault(module.get("kind", "other"), []).append(module)

    for kind in sorted(by_kind):
        rows = []
        for module in sorted(by_kind[kind], key=lambda m: m["token"].lower()):
            observed = module.get("observed", {})
            discovery = module.get("discovery", {})
            evidence = []
            if observed.get("devices"):
                evidence.append("%d device%s" % (observed["devices"],
                                                 "" if observed["devices"] == 1 else "s"))
            if discovery.get("state"):
                evidence.append("agent %s" % discovery["state"])
            if observed.get("retainedStatus"):
                evidence.append("claims <code>%s</code>" % esc(observed["retainedStatus"]))
            flags = ""
            if module.get("disagreements"):
                flags = ' <span class="warn">⚠ %d</span>' % len(module["disagreements"])
            rows.append(
                "<tr><td><a href=\"%s/%s\">%s</a>%s</td><td>%s</td><td>%s</td>"
                "<td class=\"why\">%s</td></tr>" % (
                    esc(prefix), esc(module["token"]), esc(module["token"]), flags,
                    verdict_tag(module), " · ".join(evidence) or '<span class="dim">—</span>',
                    esc(module.get("because"))))
        body.append(
            '<section><h2>%s %s (%d)</h2><table>'
            "<tr><th>module</th><th>verdict</th><th>evidence</th><th>because</th></tr>"
            "%s</table></section>" % (
                KIND_GLYPH.get(kind, "📦"), esc(kind), len(by_kind[kind]), "".join(rows)))

    # After the modules, because they are the history and the table is the
    # present: a reader arrives asking what is running now and stays to ask
    # since when.
    body.append(flips_block(document))
    body.append(departed_block(document))

    body.append('<p class="why">Same document as JSON: '
                '<a href="%s.json">%s.json</a> &nbsp;·&nbsp; this page reloads'
                ' itself every %d seconds and the census behind it is taken on'
                ' the same beat whether or not anyone is reading.</p>'
                % (esc(prefix), esc(prefix), REFRESH_SECONDS))
    return page("BareMetal protocols — status", "".join(body))


def detail(document, module, prefix: str = "/protocols") -> str:
    """Everything all four sources said about one module, unreconciled."""
    observed = module.get("observed", {})
    declared = module.get("declared", {})
    discovery = module.get("discovery", {})

    body = [
        '<p class="why"><a href="%s">← every module</a></p>' % esc(prefix),
        "<h1>%s %s</h1>" % (KIND_GLYPH.get(module.get("kind"), "📦"), esc(module["token"])),
        '<p class="sub">%s</p>' % esc(module.get("title") or module.get("folder")),
        source_bar(document),
        '<section><h2>Verdict</h2><p>%s</p>'
        '<p class="why">%s</p></section>' % (
            verdict_tag(module), esc(module.get("because"))),
        # THIS MODULE'S history, filtered out of the node's, so the detail page
        # answers "since when" about the thing it is a page for. Filtered here
        # rather than queried per module: the ledger read is already done and
        # forty rows is not a table worth a second round trip.
        flips_block({"flips": [f for f in (document.get("flips") or [])
                               if f.get("module") == module["token"]]}),
    ]

    # DECLARED — what the tree says. Kept in its own section, above the
    # observations and never merged with them, because the whole finding of
    # this report is that these two halves do not always agree.
    keys = declared.get("keys", {})
    key_rows = "".join("<tr><td>%s</td><td><code>%s</code></td></tr>" % (esc(k), esc(v))
                       for k, v in sorted(keys.items()))
    body.append(
        '<section><h2>Declared — the crate folder</h2><table class="kv">'
        "<tr><td>folder</td><td><code>%s</code></td></tr>"
        "<tr><td>kind (from prefix)</td><td>%s</td></tr>"
        "<tr><td>config.ini</td><td><code>%s</code></td></tr>"
        "<tr><td>sections in file</td><td><code>%s</code></td></tr>"
        "<tr><td>section for this module</td><td><code>[%s]</code>%s</td></tr>"
        "<tr><td>enabled</td><td>%s</td></tr>"
        "<tr><td>topic the publisher used</td><td><code>%s</code> %s</td></tr>"
        "%s</table></section>" % (
            esc(module.get("folder")), esc(module.get("kind")),
            esc(declared.get("configPath") or "none"),
            esc(", ".join(module.get("sections") or [])) or "—",
            esc(module.get("sectionToken") or "none"),
            "" if declared.get("sectionFound") else
            ' <span class="warn">— mqtt.rs looked for [%s] and did not find it, so'
            ' nothing in this file was read</span>' % esc(module["token"]),
            "true" if declared.get("enabled") else
            ("false" if declared.get("enabled") is False else '<span class="dim">not set</span>'),
            esc(declared.get("topic")),
            '<span class="dim">(declared)</span>' if declared.get("topicDeclared")
            else '<span class="dim">(default — no topic key was read)</span>',
            key_rows or '<tr><td colspan="2" class="empty">no keys read</td></tr>'))

    # OBSERVED — what the bus says.
    spellings = observed.get("spellings") or []
    own = observed.get("ownTopicNames") or []
    devices = observed.get("deviceNames") or []
    body.append(
        '<section><h2>Observed — the retained bus</h2><table class="kv">'
        "<tr><td>spellings seen</td><td><code>%s</code></td></tr>"
        "<tr><td>retained /status</td><td>%s</td></tr>"
        "<tr><td>retained /host</td><td>%s</td></tr>"
        "<tr><td>devices</td><td>%s</td></tr>"
        "<tr><td>topics from the module</td><td>%s</td></tr>"
        "</table><p class=\"why\">`/config`, `/status` and `/host` are excluded from"
        " the count above: the orchestrator writes those three about every folder it"
        " can read, whether or not one line of the crate ever runs.</p></section>" % (
            esc(", ".join(spellings)) or "—",
            esc(observed.get("retainedStatus")) or '<span class="dim">none</span>',
            esc(observed.get("retainedHost")) or '<span class="dim">none</span>',
            ("%d — <code>%s</code>" % (observed.get("devices", 0), esc(", ".join(devices)))
             if devices else '<span class="dim">none</span>'),
            ("%d — <code>%s</code>" % (observed.get("ownTopics", 0), esc(", ".join(own)))
             if own else ('%d' % observed.get("ownTopics", 0) if observed.get("ownTopics")
                          else '<span class="dim">none</span>'))))

    # DISCOVERY — the mechanism, as the module reports it about itself.
    if discovery.get("reported"):
        mechanism = (
            "<tr><td>state</td><td class=\"ok\">%s</td></tr>"
            "<tr><td>detail</td><td>%s</td></tr>"
            "<tr><td>interfaces</td><td><code>%s</code></td></tr>" % (
                esc(discovery.get("state") or "—"), esc(discovery.get("detail") or "—"),
                esc(", ".join(discovery.get("interfaces") or [])) or "—"))
    else:
        mechanism = (
            '<tr><td colspan="2" class="empty">This module publishes no'
            " <code>Agent/</code> topic, so it does not report what its discovery"
            " mechanism is doing. That is a fact about the module, not a gap in this"
            " page — three of the running agents report it and the rest do not.</td></tr>")
    # Only where a mechanism was reported. For a point-to-point module like
    # RS232 these keys are the serial line, not a discovery parameter, and the
    # Declared section above already carries them; printing them twice under a
    # heading that calls them discovery is a small false statement of the same
    # family as the ones this page exists to show.
    declared_parameters = (discovery.get("declaredParameters") or {}) \
        if discovery.get("reported") else {}
    parameter_rows = "".join(
        "<tr><td>declared %s</td><td><code>%s</code></td></tr>" % (esc(k), esc(v))
        for k, v in sorted(declared_parameters.items()))
    body.append(
        '<section><h2>Discovery mechanism</h2><table class="kv">%s%s</table></section>'
        % (mechanism, parameter_rows))

    body.append('<section><h2>Disagreements (%d)</h2>%s</section>' % (
        len(module.get("disagreements") or []),
        disagreement_block(module.get("disagreements") or [])))

    body.append('<p class="why">Same module as JSON: '
                '<a href="%s/%s.json">%s/%s.json</a></p>' % (
                    esc(prefix), esc(module["token"]), esc(prefix), esc(module["token"])))
    return page("%s — module status" % module["token"], "".join(body))


def not_found(token: str, document, prefix: str = "/protocols") -> str:
    known = ", ".join(m["token"] for m in document.get("modules", []))
    return page("no such module", (
        "<h1>No module <code>%s</code></h1>"
        '<p class="sub">This node has: %s</p>'
        '<p class="why"><a href="%s">← every module</a></p>'
        % (esc(token), esc(known), esc(prefix))))
