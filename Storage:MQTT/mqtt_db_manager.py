#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""
💾 Bare Metal MQTT Database Manager & Store (mqtt_db_manager.py)
---------------------------------------------------------------------
Author: Anthony P. Kuzub (i @ Like . audio)

Stores, indexes, and queries all MQTT messages, telemetry history, manager configs,
and liveness heartbeats into a local SQLite database under `Storage:MQTT/`.

Database File: `Storage:MQTT/mqtt_exchange.db`, or $APK_MQTT_DB when set.
"""

import os
import sys
import json
import sqlite3
import time
import argparse
import paho.mqtt.client as mqtt

# This file already LIVES in the exchange directory. Joining that name on again
# resolved to "MQTT Data base/MQTT Data base/mqtt_exchange.db" — a second,
# empty database one directory below the real one, created silently on first
# run. A mirror that writes somewhere nobody reads is worse than no mirror.
DATABASE_DIRECTORY = os.path.dirname(os.path.abspath(__file__))

# APK_MQTT_DB IS HOW THE DATABASE LEAVES THE SOURCE DIRECTORY, AND IT EXISTS
# BECAUSE OF A COLON. In a checkout the database belongs beside this file and
# the default below puts it there. In the container it cannot: this directory
# is `Storage:MQTT`, and compose re-serialises even the long `type: volume`
# form into `source:target:mode` before handing it to the daemon, which splits
# on every colon — so `docker compose up` fails outright with
#
#     invalid volume specification: '<vol>:/app/BareMetal/Storage:MQTT:rw'
#
# and the whole node never starts. A volume over this directory would also
# shadow the agent sources copied in beside the database, so a rebuilt image
# would keep running the volume's older mqtt_agent.py. Both problems go away by
# persisting the ONE file that is state: the Dockerfile points this variable at
# /var/lib/apkaudio, which is the state volume compose already pins.
DATABASE_FILE = os.environ.get("APK_MQTT_DB") or os.path.join(
    DATABASE_DIRECTORY, "mqtt_exchange.db")

class MqttDatabaseManager:
    def __init__(self, database_path=DATABASE_FILE):
        self.database_path = database_path
        os.makedirs(os.path.dirname(database_path), exist_ok=True)
        self.init_database()

    def get_connection(self):
        return sqlite3.connect(self.database_path)

    def init_database(self):
        print(f"🗄️ Initializing SQLite database at {self.database_path}...")
        with self.get_connection() as connection:
            cursor = connection.cursor()
            
            # 1. Raw Message Log Table
            cursor.execute("""
                CREATE TABLE IF NOT EXISTS mqtt_logs (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    topic TEXT NOT NULL,
                    payload TEXT,
                    qos INTEGER,
                    retain INTEGER,
                    received_at REAL
                )
            """)

            # 2. Manager Configurations Table
            cursor.execute("""
                CREATE TABLE IF NOT EXISTS manager_configs (
                    manager_id TEXT PRIMARY KEY,
                    topic TEXT NOT NULL,
                    config_json TEXT NOT NULL,
                    updated_at REAL
                )
            """)

            # 3. Hardware Telemetry History Table
            cursor.execute("""
                CREATE TABLE IF NOT EXISTS telemetry_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    device_id TEXT NOT NULL,
                    sensor_name TEXT NOT NULL,
                    value REAL,
                    unit TEXT,
                    timestamp REAL
                )
            """)

            # Indexing for high-speed lookup
            cursor.execute("CREATE INDEX IF NOT EXISTS idx_topic ON mqtt_logs (topic);")
            cursor.execute("CREATE INDEX IF NOT EXISTS idx_telemetry_sensor ON telemetry_history (device_id, sensor_name);")
            connection.commit()
            print("✅ Database schema initialized successfully.")

    def log_message(self, topic, payload_str, qos=0, retain=0):
        with self.get_connection() as connection:
            cursor = connection.cursor()
            now = time.time()
            cursor.execute(
                "INSERT INTO mqtt_logs (topic, payload, qos, retain, received_at) VALUES (?, ?, ?, ?, ?)",
                (topic, payload_str, qos, retain, now)
            )

            # Try parsing JSON to extract structured telemetry/config
            try:
                data = json.loads(payload_str)
                if topic.endswith("/config") and isinstance(data, dict):
                    manager = data.get("manager") or topic.split("/")[-2]
                    cursor.execute(
                        "INSERT OR REPLACE INTO manager_configs (manager_id, topic, config_json, updated_at) VALUES (?, ?, ?, ?)",
                        (manager, topic, payload_str, now)
                    )
                elif topic.endswith("/telemetry") and isinstance(data, dict):
                    device_id = data.get("device_id", "unknown")
                    for k, v in data.items():
                        if isinstance(v, (int, float)):
                            cursor.execute(
                                "INSERT INTO telemetry_history (device_id, sensor_name, value, unit, timestamp) VALUES (?, ?, ?, ?, ?)",
                                (device_id, k, float(v), "raw", now)
                            )
            except Exception:
                pass
            connection.commit()

    def query_recent_logs(self, limit=20):
        with self.get_connection() as connection:
            cursor = connection.cursor()
            cursor.execute("SELECT topic, payload, received_at FROM mqtt_logs ORDER BY id DESC LIMIT ?", (limit,))
            return cursor.fetchall()

class MqttDatabaseSubscriber:
    def __init__(self, database, broker="127.0.0.1", port=1883):
        self.db = database
        self.broker = broker
        self.port = port
        self.client = mqtt.Client(client_id="BareMetal_DB_Logger")
        self.client.on_connect = self.on_connect
        self.client.on_message = self.on_message

    def on_connect(self, client, userdata, flags, rc):
        if rc == 0:
            print(f"⚡ [DB Logger Agent] Connected to broker {self.broker}:{self.port}")
            self.client.subscribe("#")  # Subscribe to all topics for persistence logging
            print("📡 [DB Logger Agent] Subscribed to '#' (All MQTT Exchange Topics)")
        else:
            print(f"❌ [DB Logger Agent] Connection failed: {rc}")

    def on_message(self, client, userdata, message):
        try:
            payload_str = message.payload.decode('utf-8')
            self.db.log_message(message.topic, payload_str, message.qos, message.retain)
        except Exception as e:
            print(f"⚠️ [DB Logging Error] {e}")

    def run(self):
        try:
            self.client.connect(self.broker, self.port, 60)
            self.client.loop_forever()
        except KeyboardInterrupt:
            print("\n🛑 DB Logger stopped.")

def main():
    parser = argparse.ArgumentParser(description="Bare Metal MQTT Database Manager")
    parser.add_argument('--init', action='store_true', help="Initialize/Verify database schema")
    parser.add_argument('--listen', action='store_true', help="Listen to MQTT broker and log to DB")
    parser.add_argument('--query', action='store_true', help="Query recent logs from DB")
    parser.add_argument('--broker', default="127.0.0.1", help="MQTT Broker host")
    parser.add_argument('--port', type=int, default=1883, help="MQTT Broker port")
    args = parser.parse_args()

    database = MqttDatabaseManager()

    if args.query:
        print("📊 Recent Database Logs:")
        for topic, payload, t in database.query_recent_logs():
            print(f"[{time.strftime('%H:%M:%S', time.localtime(t))}] {topic} ➔ {payload[:80]}")
    elif args.listen:
        sub = MqttDatabaseSubscriber(database, broker=args.broker, port=args.port)
        sub.run()
    else:
        print(f"✅ SQLite Database ready at: {database.database_path}")

if __name__ == '__main__':
    main()
