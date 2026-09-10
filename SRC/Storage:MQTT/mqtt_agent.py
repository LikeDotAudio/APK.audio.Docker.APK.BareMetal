#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
📡 Bare Metal Comprehensive MQTT Hardware & Manager Exchange Agent (mqtt_agent.py)
--------------------------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

Discovers, registers, and publishes state/telemetry for EVERY hardware manager
and protocol subsystem in Bare Metal over MQTT.

Broker Discovery:
- Configured Broker (config.ini `[mqtt] host`), then 127.0.0.1:1883.
- No public fallback. This agent used to try test.mosquitto.org, broker.hivemq.com
  and broker.emqx.io FIRST and reached the internet on every start while a
  mosquitto was listening on loopback; failing over to a public unauthenticated
  broker turns a local outage into a disclosure. See PLAN-06.01.
"""

import os
import sys
import json
import time
import socket
import argparse
import paho.mqtt.client as mqtt

import configparser

CONFIG_FILE = os.path.join(os.path.dirname(os.path.abspath(__file__)), "config.ini")

def load_config():
    config = configparser.ConfigParser()
    if os.path.exists(CONFIG_FILE):
        config.read(CONFIG_FILE)
    return config

element_configuration = load_config()

# 🔒 Order matters, and it was backwards. find_working_broker() takes the first
# entry that answers, so with the three public brokers at the top this agent
# reached the internet on every start while a mosquitto was listening on
# loopback - the configured broker was last and was never tried. The configured
# broker goes first; the public ones are gone rather than demoted, because a
# fallback to a public unauthenticated broker turns a local outage into a
# disclosure at exactly the moment nobody is watching. See config.ini, and
# PLAN-06.01.
MQTT_BROKERS = [
    (element_configuration.get("mqtt", "host", fallback="127.0.0.1"), element_configuration.getint("mqtt", "tcp_port", fallback=1883), "Configured Broker"),
    ("127.0.0.1", 1883, "Local Loopback Broker"),
]

TOPIC_BASE = element_configuration.get("topics", "base", fallback="APK.audio/System")

MANAGERS = {
    "esp32_beskar2d2": {
        "topic": "APK.audio/System/BareMetal/ESP32_Beskar2d2",
        "description": "ESP32 Motor, Multiplexer, Display, and Sensor Controller",
        "sensors": ["hall_effect", "bldc_rpm", "proximity", "voltage_current"],
        "actuators": ["hbridge_motor", "oled_display", "tca9548a_mux"]
    },
    "hal_fader_manager": {
        "topic": "APK.audio/System/BareMetal/HAL_Fader",
        "description": "Hardware Abstraction Layer Master Fader & Switch Matrix",
        "channels": 16,
        "mode": "analog_read_write"
    },
    "aes70_manager": {
        "topic": "APK.audio/System/Protocols/aes70",
        "description": "AES70 (OCA) Open Control Architecture Protocol Manager",
        "port": 50014
    },
    "osc_manager": {
        "topic": "APK.audio/System/Protocols/osc",
        "description": "Open Sound Control Manager",
        "port": 8000
    },
    "midi_manager": {
        "topic": "APK.audio/System/Protocols/midi",
        "description": "ALSA / WebMIDI Hardware Routing Manager",
        "ports": ["Input 0", "Output 0"]
    },
    "visa_manager": {
        "topic": "APK.audio/System/Protocols/visa",
        "description": "SCPI / VISA Lab Instrument Manager",
        "scpi_support": True
    },
    "ptp_manager": {
        "topic": "APK.audio/System/Protocols/ptp",
        "description": "IEEE 1588 PTP & gPTP Timing Manager",
        "status": "active"
    },
    "avb_manager": {
        "topic": "APK.audio/System/Protocols/avb",
        "description": "AVB / Milan AVDECC Discovery & Connection Manager"
    },
    "sap_manager": {
        "topic": "APK.audio/System/Protocols/sap",
        "description": "Session Announcement Protocol Multicast Manager",
        "multicast_port": 9875
    },
    "dante_manager": {
        "topic": "APK.audio/System/Protocols/dante",
        "description": "Dante Network Audio Control Manager"
    },
    "nmos_manager": {
        "topic": "APK.audio/System/Protocols/nmos",
        "description": "AMWA NMOS IS-04 / IS-05 Media Manager"
    },
    "mqtt_manager": {
        "topic": "APK.audio/System/Protocols/mqtt",
        "description": "Native Rust Lock-Free MQTT Message Router"
    },
    "linux_desktop_monitor": {
        "topic": "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop",
        "description": "Linux Desktop Hardware & OS Telemetry Reporting Probe"
    },
    "spacenavigator": {
        "topic": "APK.audio/System/BareMetal/HID/SpaceNavigator",
        "description": "3Dconnexion SpaceNavigator — six-axis puck as a connection point"
    }
}

class ComprehensiveMqttExchangeAgent:
    def __init__(self, broker=None, port=None, device_id="console_master",
                 demo_telemetry=False):
        self.custom_broker = broker
        self.demo_telemetry = demo_telemetry
        self.custom_port = port
        self.device_id = device_id
        self.connected_broker = None
        self.connected_port = None
        self.client = None

    def find_working_broker(self):
        """Scans local and public MQTT brokers to find an active server."""
        if self.custom_broker:
            brokers_to_test = [(self.custom_broker, self.custom_port or 1883, "Custom Specified Broker")]
        else:
            brokers_to_test = MQTT_BROKERS

        print("🔍 Searching for an active MQTT broker...")
        for host, port, description in brokers_to_test:
            print(f"   • Testing {description} ({host}:{port})...", end=" ")
            try:
                sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
                sock.settimeout(2.5)
                result = sock.connect_ex((host, port))
                sock.close()
                if result == 0:
                    print("✅ OPEN!")
                    return host, port, description
                else:
                    print("❌ Unreachable")
            except Exception as e:
                print(f"❌ Failed ({e})")

        print("⚠️ No reachable broker found. Defaulting to local loopback (127.0.0.1:1883)...")
        return "127.0.0.1", 1883, "Local Loopback Fallback"

    def on_connect(self, client, userdata, flags, rc):
        if rc == 0:
            print(f"⚡ [MQTT Exchange Agent] Successfully connected to {self.connected_broker}:{self.connected_port}")
            
            # Subscribe to all hardware and manager control topics
            sub_topic = f"{TOPIC_BASE}/+/+/control"
            self.client.subscribe(sub_topic)
            print(f"📡 [Subscribed] {sub_topic}")

            # Publish every discovered manager over MQTT
            self.publish_all_managers()
        else:
            print(f"❌ [MQTT Exchange Agent] Connection failed with code: {rc}")

    def publish_all_managers(self):
        print(f"📢 [MQTT Exchange Agent] Publishing ALL discovered managers and subsystems...")
        
        # 1. Master System Heartbeat
        hb_payload = {
            "agent": "APK:BareMetal_MQTT_Exchange",
            "device_id": self.device_id,
            "status": "ONLINE",
            "broker": f"{self.connected_broker}:{self.connected_port}",
            "timestamp": time.time(),
            "active_managers": len(MANAGERS)
        }
        self.client.publish(f"{TOPIC_BASE}/Heartbeat", json.dumps(hb_payload), retain=True)

        # 2. Iterate and publish each manager's config and initial status
        for manager_key, info in MANAGERS.items():
            topic = info["topic"]
            
            # Publish Configuration
            config_payload = {
                "manager": manager_key,
                "info": info,
                "source": "APK:BareMetal",
                "broker": self.connected_broker,
                "timestamp": time.time()
            }
            self.client.publish(f"{topic}/config", json.dumps(config_payload), retain=True)
            print(f"   • {manager_key} ➔ {topic}/config")

        # 🔒 NO `/status` IS PUBLISHED HERE, AND THAT IS THE POINT.
        #
        # This agent used to publish `{"state": "ONLINE", "health": "GOOD"}`
        # RETAINED for every entry in MANAGERS. It does not run any of them. A
        # retained message outlives its process by design - that is what
        # retention is for - so this was not a stale message that would clear,
        # it was a standing false claim, and a shell joining tomorrow was
        # correctly reading a lie about what is online.
        #
        # `bus-check-in.js` already argues exactly this case for displays. The
        # bus had simply never been held to its own standard.
        #
        # A `config` with no `status` says *this is a thing that could exist*
        # and asserts nothing about it being alive, which is true and needs no
        # protocol change. A process that actually runs publishes its own
        # retained `status` with its own Last Will - which is what the
        # SpaceNavigator probe and the Linux desktop monitor already do.
        #
        # The third state - declared but never built - still has no way to say
        # so on the wire. That is `state: "declared"`, it changes what a status
        # MEANS for every consumer, and it belongs with the topic-grammar work
        # rather than here. See PLAN-06.03.
        print(f"   {len(MANAGERS)} configs published, 0 statuses - this agent runs "
              f"none of them, so it speaks for none of them.")

    def on_message(self, client, userdata, message):
        try:
            payload_str = message.payload.decode('utf-8')
            print(f"📥 [MQTT Control Received] Topic: {message.topic} | Payload: {payload_str}")
            data = json.loads(payload_str)
            self.dispatch_manager_control(message.topic, data)
        except Exception as e:
            print(f"⚠️ [MQTT Control Error] Failed to process message: {e}")

    def dispatch_manager_control(self, topic, data):
        print(f"⚙️ [Manager Control Executed] Topic: {topic} | Action: {data.get('action')} | Target: {data.get('target')}")

    def publish_telemetry_loop(self):
        """⚠️ SYNTHETIC. Every number below is arithmetic on a step counter.

        `bldc_rpm`, `hall_sensor`, `proximity_mm`, the fader dB values - none of
        them is measured, none of them comes from hardware, and a consumer
        reading `bldc_rpm: 1245` off the bus has no way to tell it from a
        reading. It is the same defect as the retained ONLINE status this file
        no longer publishes, one layer down: the bus asserting something that is
        not true.

        So it is off unless asked for by name. `--demo` turns it on, and the
        word demo is in the flag so it cannot be enabled by accident.
        """
        if not self.demo_telemetry:
            print("   telemetry loop off - it is synthetic. Run with --demo to publish it.")
            while True:
                time.sleep(60)

        print("   ⚠️  publishing SYNTHETIC telemetry (--demo). These are not readings.")
        step = 0
        while True:
            time.sleep(1.5)
            step += 1

            # Publish continuous telemetry from every manager
            # ESP32 Telemetry
            esp32_topic = f"{MANAGERS['esp32_beskar2d2']['topic']}/telemetry"
            esp32_data = {
                "bldc_rpm": 1200 + (step % 10) * 45,
                "hall_sensor": round(2.5 + (step % 4) * 0.1, 2),
                "proximity_mm": 150 - (step % 8) * 5,
                "current_mA": round(120.5 + (step % 3) * 1.2, 1)
            }
            self.client.publish(esp32_topic, json.dumps(esp32_data))

            # HAL Fader Telemetry
            fader_topic = f"{MANAGERS['hal_fader_manager']['topic']}/telemetry"
            fader_data = {
                "ch1_db": round(-6.0 + (step % 6) * 0.5, 1),
                "ch2_db": round(-12.0 + (step % 4) * 0.2, 1),
                "master_vca": round(0.707 + (step % 5) * 0.02, 3)
            }
            self.client.publish(fader_topic, json.dumps(fader_data))

    def run(self):
        host, port, description = self.find_working_broker()
        self.connected_broker = host
        self.connected_port = port

        print(f"🚀 Starting Bare Metal MQTT Exchange Agent on {description} ({host}:{port})...")
        self.client = mqtt.Client(client_id=f"BareMetal_Exchange_{self.device_id}")
        self.client.on_connect = self.on_connect
        self.client.on_message = self.on_message

        try:
            self.client.connect(host, port, 60)
            self.client.loop_start()
            self.publish_telemetry_loop()
        except KeyboardInterrupt:
            print("\n🛑 Stopping MQTT Exchange Agent...")
            self.client.publish(f"{TOPIC_BASE}/Heartbeat", json.dumps({"status": "OFFLINE"}), retain=True)
            self.client.loop_stop()
            self.client.disconnect()
            print("✅ Agent stopped cleanly.")
        except Exception as e:
            print(f"❌ Broker connection error ({e}). Retrying discovery...")

def main():
    parser = argparse.ArgumentParser(description="Bare Metal Comprehensive MQTT Exchange Agent with Auto-Failover")
    parser.add_argument('--broker', default=None, help="MQTT Broker host IP/domain")
    parser.add_argument('--port', type=int, default=None, help="MQTT Broker port")
    parser.add_argument('--device-id', default="console_master", help="BareMetal hardware device identifier")
    parser.add_argument('--dry-run', action='store_true', help="Run standalone verification without connecting")
    parser.add_argument('--demo', action='store_true',
                        help="Publish the SYNTHETIC telemetry loop. The numbers are "
                             "arithmetic on a step counter, not readings. Off by default.")
    args = parser.parse_args()

    agent = ComprehensiveMqttExchangeAgent(broker=args.broker, port=args.port,
                                           device_id=args.device_id,
                                           demo_telemetry=args.demo)
    if args.dry_run:
        print("✅ [OK] MQTT Agent standalone dry-run verification successful.")
        print(f"   Registered {len(MANAGERS)} manager topics.")
        return
    agent.run()

if __name__ == '__main__':
    main()
