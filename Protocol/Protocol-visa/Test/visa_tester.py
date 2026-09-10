#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Real VISA tester: list instruments, or open a resource and query *IDN?.
    V="APK:DOCKERS/APK:BareMetal/Protocol/Protocol-visa/Test"
    python3 "$V/visa_tester.py" list
    python3 "$V/visa_tester.py" idn [--resource RSRC]
"""
import pathlib, sys
import os

# Locate the shared protocol-test helpers relative to this file rather than an
# absolute path. This file is APK:DOCKERS/APK:BareMetal/Protocol/Protocol-visa/Test/,
# so the repository root is FIVE parents up, and a wrong count does not raise --
# it builds a path that is simply not there, the import below falls through to
# the stub, and every ini value is silently defaulted.
#
# The helpers live in `APK:Documentation/230_Standards and Protocols/Protocols/`.
# Reaching them is necessary and not sufficient: `_proto_util.py`'s `COMPROTOCOLS`
# constant points at an `apkaudio-<proto>/config.ini` beneath a crate tree spelled
# with an underscore, under a `backend` level that dissolved, resolved relative to
# the documentation hub -- three things that are not there -- so `config("visa")`
# returns an empty mapping however it is imported, and a successful import is
# indistinguishable from the stub below. PLAN-910.02 holds that;
# APK:DOCKERS/Server:Discovery:NMOS/nmos_tester.py is the one tester that has
# already stopped depending on it.
_REPOSITORY_ROOT = pathlib.Path(__file__).resolve().parents[5]
sys.path.insert(
    0,
    str(_REPOSITORY_ROOT / "APK:Documentation" / "230_Standards and Protocols" / "Protocols"),
)
import argparse
try:
    from _proto_util import config  # noqa: E402
except ImportError:
    def config(name):
        return ({}, {})
import pyvisa  # noqa: E402

if __name__ == "__main__":
    configuration, _ = config("visa")
    ap = argparse.ArgumentParser(prog="visa_tester")
    ap.add_argument("action", nargs="?", default="list", choices=["list", "idn", "publish"])
    ap.add_argument("--resource", default=configuration.get("resource", ""))
    ap.add_argument("--timeout", type=int, default=int(configuration.get("timeout_ms", 5000)))
    a = ap.parse_args()
    # The backend is chosen ONCE here and its name is bound to `backend_name`, so
    # that nothing further down can announce a backend this run did not load. It
    # could before: the MQTT banner further down printed "Using Rust backend
    # (apkaudio_visa)" as an unconditional literal, and on a bench with no Rust
    # module the same run printed both that and "Using PyVISA (@py) backend",
    # 33 lines apart. The louder line was the wrong one. PLAN-1011.01.
    try:
        import apkaudio_visa
        rm = apkaudio_visa.ResourceManager()
        backend_name = "Rust backend (apkaudio_visa)"
    except ImportError:
        try:
            import pyvisa
            rm = pyvisa.ResourceManager("@py")
            backend_name = "PyVISA (@py) backend"
        except Exception:
            import pyvisa
            rm = pyvisa.ResourceManager()
            backend_name = "PyVISA backend"
    print(f"🔧 [VISA] Using {backend_name}")
    resources = list(rm.list_resources())
    print(f"\n🔎 [VISA] Found {len(resources)} resource(s). Probing each for *IDN? ...\n")
    print("=" * 130)
    print(f"{'RESOURCE':<35} | {'RAW *IDN? RESPONSE':<50} | {'KNOWN DEVICE TYPE':<35}")
    print("-" * 130)
    
    if a.action == "publish":
        print(f"🚀 [VISA-MQTT] Starting native Rust MQTT publisher agent to 127.0.0.1:1883...")
        if hasattr(rm, "scan_and_publish_mqtt"):
            try:
                rm.scan_and_publish_mqtt("127.0.0.1", 1883)
                print("✅ [VISA-MQTT] Scan and Publish complete!")
            except Exception as e:
                print(f"❌ [VISA-MQTT] Failed: {e}")
        else:
            print("❌ [VISA-MQTT] Rust backend required for MQTT publishing.")
        sys.exit(0)
    
    if a.action == "list":
        device_infos = []
        for target in resources:
            if hasattr(rm, "identify_device"):
                try:
                    info = rm.identify_device(target)
                    device_infos.append(info)
                    raw_idn = info.get("raw_idn", "")
                    dtype = info.get("device_type", "Unknown")
                    result_trunc = (target[:32] + '...') if len(target) > 32 else target
                    raw_idn_trunc = (raw_idn[:47] + '...') if len(raw_idn) > 47 else raw_idn
                    dtype_trunc = (dtype[:29] + '...') if len(dtype) > 29 else dtype
                    
                    if raw_idn.strip():
                        print(f"✅ {result_trunc:<33} | {raw_idn_trunc:<50} | 🏷️  {dtype_trunc:<32}")
                    else:
                        print(f"❌ {result_trunc:<33} | {'<No Response / Timeout>':<50} | ⚠️  {dtype_trunc:<32}")
                    sys.stdout.flush()
                except Exception as e:
                    result_trunc = (target[:32] + '...') if len(target) > 32 else target
                    print(f"❌ {result_trunc:<33} | {'<Connection Failed>':<50} | ⚠️  Error")
                    sys.stdout.flush()
            else:
                try:
                    inst = rm.open_resource(target)
                    inst.timeout = 1000
                    idn = inst.query("*IDN?").strip()
                    result_trunc = (target[:32] + '...') if len(target) > 32 else target
                    idn_trunc = (idn[:47] + '...') if len(idn) > 47 else idn
                    print(f"✅ {result_trunc:<33} | {idn_trunc:<50} | ")
                    sys.stdout.flush()
                    inst.close()
                except Exception:
                    print(f"❌ {target:<33} | {'<No Response>':<50} | ")
                    sys.stdout.flush()
                    
        print("=" * 130)

        # ---------------------------------------------------------------------
        # WHAT FOLLOWS IS NOT A LISTING, AND `list` IS THE DEFAULT ACTION -- a
        # bare `python3 visa_tester.py` reaches it. On a bench where the Rust
        # backend loaded (so `publish_devices_mqtt` exists) this tail:
        #   1. retained-publishes every device found to 127.0.0.1:1883,
        #   2. starts the MQTT Write/Read daemon,
        #   3. sends `*RST` to EVERY online instrument it just found, and
        #   4. blocks on `signal.pause()` and never returns.
        # None of that is in the USAGE lines at the top of this file, and there
        # is a separate `publish` action above whose whole job is (1).
        # Whether `list` should do any of this is an owner's ruling, not an
        # agent's: a bench workflow may depend on the current behaviour. The
        # ruling is held by PLAN-1011.01, which is BLOCKED on exactly it.
        # Until it is settled, this comment is the warning the USAGE lines do
        # not carry -- do not delete it without closing that plan.
        # ---------------------------------------------------------------------
        print(f"\n🚀 PUBLISHING CONNECTION TO DETAILS TO MQTT:   [VISA] Using {backend_name}")
        if hasattr(rm, "publish_devices_mqtt"):
            try:
                import configparser
                import os
                local_configuration = configparser.ConfigParser()
                ini_path = os.path.join(os.path.dirname(__file__), "..", "config.ini")
                local_configuration.read(ini_path)
                try:
                    base_topic = local_configuration.get("visa", "topic_device")
                except (configparser.NoSectionError, configparser.NoOptionError):
                    base_topic = configuration.get("topic_device", "APK.audio/System/Protocols/visa/Device")
                
                rm.publish_devices_mqtt("127.0.0.1", 1883, device_infos, base_topic)
                print("✅ [VISA-MQTT] Publish complete!")
                sys.stdout.flush()
                
                # --- Start MQTT Daemon FIRST ---
                import time
                print("\n🚀 Starting MQTT Write/Read daemon...")
                print(f"   📡 Subscribing to: {base_topic}/+/+/+/Write")
                apkaudio_visa.start_mqtt_daemon("127.0.0.1", 1883, base_topic)
                print("✅ [VISA-MQTT] Daemon running!")
                sys.stdout.flush()
                time.sleep(1)  # Let daemon subscribe
                
                # --- Set up MQTT test client to send commands ---
                import paho.mqtt.client as mqtt
                
                read_results = {}
                
                def on_message(client, userdata, message):
                    read_results[message.topic] = message.payload.decode().strip()
                
                mqttc = mqtt.Client(client_id="apkaudio-visa-tester", protocol=mqtt.MQTTv311)
                mqttc.on_message = on_message
                mqttc.connect("127.0.0.1", 1883, 60)
                mqttc.subscribe(f"{base_topic}/+/+/+/Read")
                mqttc.loop_start()
                
                # Build device -> topic mapping for online devices
                counts = {}
                device_topics = []
                for info in device_infos:
                    raw_idn = info.get("raw_idn", "")
                    if raw_idn.strip():
                        cat = info.get("device_type", "Unknown").replace(" ", "_")
                        model = info.get("model", "Unknown").replace(" ", "_")
                        resource = info.get("resource", "")
                        key = (cat, model)
                        count = counts.get(key, 0)
                        counts[key] = count + 1
                        topic_prefix = f"{base_topic.rstrip('/')}/{cat}/{model}/Dev{count}"
                        device_topics.append((resource, topic_prefix))
                
                # --- Reset all online devices via MQTT Write ---
                print("\n🔄 Resetting all online devices via MQTT...")
                for resource, topic_prefix in device_topics:
                    write_topic = f"{topic_prefix}/Write"
                    print(f"   📡 [MQTT] -> *RST to {write_topic}")
                    mqttc.publish(write_topic, "*RST", qos=1)
                sys.stdout.flush()
                
                print("\n⏳ Waiting 5 seconds after reset...")
                time.sleep(5)
                
                # --- Check status via MQTT Write (queries end with ?) ---
                print("\n📊 Checking device status via MQTT Write/Read...")
                for resource, topic_prefix in device_topics:
                    write_topic = f"{topic_prefix}/Write"
                    read_topic = f"{topic_prefix}/Read"
                    
                    # Send *STB? query
                    print(f"   📡 [MQTT] -> *STB? to {write_topic}")
                    read_results.pop(read_topic, None)
                    mqttc.publish(write_topic, "*STB?", qos=1)
                    time.sleep(2)
                    
                    stb = read_results.get(read_topic, "<No Response>")
                    print(f"      STB: {stb}")
                    
                    # Send :SYST:ERR? query
                    print(f"   📡 [MQTT] -> :SYST:ERR? to {write_topic}")
                    read_results.pop(read_topic, None)
                    mqttc.publish(write_topic, ":SYST:ERR?", qos=1)
                    time.sleep(2)
                    
                    error = read_results.get(read_topic, "<No Response>")
                    print(f"      ERR: {error}")
                sys.stdout.flush()
                
                # --- Switch to live monitoring mode ---
                # Re-subscribe to both Write and Read for all devices
                mqttc.subscribe(f"{base_topic}/+/+/+/Write")
                mqttc.subscribe(f"{base_topic}/+/+/+/Read")
                
                def on_live_message(client, userdata, message):
                    topic = message.topic
                    payload = message.payload.decode().strip()
                    if not payload:
                        return
                    if topic.endswith("/Write"):
                        print(f"   📥 [WRITE IN]  {topic}  ←  \"{payload}\"")
                    elif topic.endswith("/Read"):
                        print(f"   📤 [READ OUT]  {topic}  →  \"{payload}\"")
                    sys.stdout.flush()
                
                mqttc.on_message = on_live_message
                
                print("\n✅ All commands sent via MQTT Write/Read pipeline!")
                print("   💡 Publish a SCPI command to .../DevN/Write to send it to the device.")
                print("   💡 If the command ends with '?', the response appears in .../DevN/Read.")
                print("\n👁️  Live monitoring Write/Read activity. Press Ctrl+C to stop.\n")
                sys.stdout.flush()
                try:
                    import signal
                    signal.pause()
                except KeyboardInterrupt:
                    print("\n🛑 Daemon stopped by user.")
                    mqttc.loop_stop()
                    mqttc.disconnect()
                # -----------------------------------------------------------
                
            except Exception as e:
                print(f"❌ [VISA-MQTT] Failed: {e}")
                sys.stdout.flush()
        else:
            print("❌ [VISA-MQTT] Rust backend required for MQTT publishing.")
            sys.stdout.flush()
            
        sys.stdout.flush()
        os._exit(0 if resources else 2)
    target = a.resource or (resources[0] if resources else None)
    if not target:
        print("❌ [VISA] no resource to query (specify --resource)."); sys.stdout.flush(); os._exit(1)
    print(f"🔌 [VISA] opening {target} …")
    try:
        inst = rm.open_resource(target); inst.timeout = a.timeout
        print(f"  ⮜ *IDN? -> {inst.query('*IDN?').strip()}")
        inst.close()
    except Exception as e:
        print(f"❌ [VISA] query failed: {e}"); sys.stdout.flush(); os._exit(2)
    sys.stdout.flush()
    os._exit(0)
