#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
🧹 Clear the retained `/status` messages this agent should never have published.

`mqtt_agent.py` published `{"state": "ONLINE", "health": "GOOD"}` **retained**
for every entry in `MANAGERS` -- fourteen topics -- while running none of them.
It no longer does. That fixes tomorrow and does nothing about today, because a
retained message is held by the BROKER, not by the publisher: stopping the
publisher leaves every one of them sitting there, and a shell joining fresh is
still told fourteen managers are online.

Clearing a retained topic means publishing a **zero-length payload** to it with
the retain flag set. There is no other way, and it is the step that is easy to
forget -- which is why it is a file rather than a sentence in a plan.

    python3 clear-retained-status.py --list         # what is retained, right now
    python3 clear-retained-status.py                # dry run: what would be cleared
    python3 clear-retained-status.py --clear        # actually clear them

Only `<manager topic>/status` topics from this file's own `MANAGERS` table are
touched. Nothing else on the bus is written, and `--clear` has to be typed.

See PLAN-06.03.
"""

import argparse
import sys
import time

try:
    import paho.mqtt.client as mqtt
except ImportError:
    sys.exit("❌ paho-mqtt is required:  pip install paho-mqtt")

from mqtt_agent import MANAGERS, MQTT_BROKERS


def _client(client_id):
    """paho 2.x requires the callback API version; paho 1.x does not accept it.

    Both are in the wild on this bench, and a probe that dies on an import
    detail is a probe nobody runs.
    """
    try:
        return mqtt.Client(mqtt.CallbackAPIVersion.VERSION1, client_id=client_id)
    except (AttributeError, TypeError):
        return mqtt.Client(client_id=client_id)


def targets():
    """The `/status` topics this agent is responsible for having published."""
    return sorted(f"{info['topic']}/status" for info in MANAGERS.values())


def collect(host, port, seconds=3.0):
    """Subscribe to each target and note which ones the broker replays.

    A retained message arrives immediately on subscribe, so anything that turns
    up inside the window is retained by definition -- there is no live publisher
    for these topics any more.
    """
    seen = {}
    client = _client("apk_retained_status_sweep")
    client.on_message = lambda c, u, m: seen.setdefault(m.topic, m.payload)
    client.connect(host, port, 30)
    client.loop_start()
    for topic in targets():
        client.subscribe(topic)
    time.sleep(seconds)
    client.loop_stop()
    client.disconnect()
    return seen


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[1])
    parser.add_argument("--host", default=MQTT_BROKERS[0][0])
    parser.add_argument("--port", type=int, default=MQTT_BROKERS[0][1])
    parser.add_argument("--list", action="store_true", help="show what is retained and stop")
    parser.add_argument("--clear", action="store_true",
                        help="publish an empty retained payload to each, removing it")
    args = parser.parse_args()

    print(f"🔎 {args.host}:{args.port} - checking {len(targets())} status topics")
    retained = collect(args.host, args.port)

    if not retained:
        print("✅ nothing retained on any of them. Nothing to clear.")
        return 0

    for topic in sorted(retained):
        print(f"    retained  {topic}  {retained[topic][:60]!r}")

    if args.list or not args.clear:
        print(f"\n{len(retained)} retained status message(s). "
              f"Re-run with --clear to remove them.")
        return 0

    client = _client("apk_retained_status_clear")
    client.connect(args.host, args.port, 30)
    client.loop_start()
    for topic in sorted(retained):
        client.publish(topic, payload=b"", qos=1, retain=True).wait_for_publish()
        print(f"    cleared   {topic}")
    time.sleep(1.0)
    client.loop_stop()
    client.disconnect()

    left = collect(args.host, args.port)
    if left:
        print(f"\n❌ {len(left)} still retained: {sorted(left)}")
        return 1
    print(f"\n✅ {len(retained)} cleared, and a re-subscribe now replays none of them.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
