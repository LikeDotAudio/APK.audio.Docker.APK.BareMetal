# 🐜 APK:BareMetal — ESP32

**The limb.** An ESP32 is cheap, deaf to complexity, and can be deployed forty at a time. It sits where the
physical world is: at the fader, on the rack door, across the power rail, inside the machine room. It does
one honest job — turn voltage into facts and facts into voltage — and it publishes everything it knows to
the PI host, which parents it.

This tree is a **capability taxonomy**, not a codebase. Each folder is a thing an ESP32 in this ecosystem
*could* do, with a README stating what it is, what bus it rides, and what topic it speaks. Implementation
lands in `../firmware/ESP32_Beskar2d2` — the first node built from this tree
(TCA9548A I²C mux, INA219, MPU6050, Hall, proximity, OLED, BLDC, L298).

## 🧭 Design rules

1. **Everything is a topic.** If the node knows it, it publishes it. No state hides on the device.
2. **Retained means current, non-retained means an event.** State survives a subscriber reconnect; events do not.
3. **The node never hardcodes credentials.** Identity and config arrive from the PI host at provisioning.
4. **Every node can be identified physically.** `identify` makes exactly one board blink.
5. **A dead node announces its own death.** Last Will is configured before the first publish.
6. **Role decides the build.** A tally driver does not compile the audio subtree.

## 📡 Topic namespace

```
APK.audio/System/BareMetal/ESP32/<node>/status         retained — current state
APK.audio/System/BareMetal/ESP32/<node>/config         retained — host-pushed configuration
APK.audio/System/BareMetal/ESP32/<node>/control        subscribe — inbound commands
APK.audio/System/BareMetal/ESP32/<node>/identify       subscribe — blink to identify
APK.audio/System/BareMetal/ESP32/<node>/<subtree>/...  telemetry, mirroring the folders below
```

Broker, QoS, and fallback brokers are defined in `../MQTT Data base/config.ini`.

## 🌲 Capability tree

```
ESP32/
├── AUDIO/
│   ├── I2S Codec In/
│   ├── I2S Codec Out/
│   ├── Level Metering/
│   ├── SPDIF/
│   ├── Silence Detect/
│   └── Tone Generator/
├── BUSES/
│   ├── ADC/
│   ├── CAN/
│   ├── DAC/
│   ├── I2C/
│   ├── I2S/
│   ├── MUX TCA9548A/
│   ├── ONE WIRE/
│   ├── PWM LEDC/
│   ├── RMT/
│   ├── SPI/
│   └── UART/
├── DIAGNOSTICS/
│   ├── Blink To Identify/
│   ├── Crash Dump/
│   ├── Heap and Task Monitor/
│   ├── Power On Self Test/
│   ├── Serial Console/
│   └── Watchdog/
├── DISPLAY/
│   ├── E-Ink/
│   ├── OLED SSD1306/
│   ├── Seven Segment/
│   ├── TFT Colour/
│   └── Web UI/
├── GPIO/
│   ├── INPUTS/
│   │   ├── Buttons/
│   │   ├── Capacitive Touch/
│   │   ├── DIP Switches/
│   │   ├── Keypad Matrix/
│   │   └── Rotary Encoders/
│   ├── LED/
│   │   ├── IR Emitter/
│   │   ├── NEOPIXELS/
│   │   ├── PWM Dimming/
│   │   └── Status Beacon/
│   ├── MOTORS/
│   │   ├── ACTUATORS/
│   │   ├── BLDC/
│   │   ├── MOTOR FADER/
│   │   ├── SERVO/
│   │   └── STEPPER/
│   ├── OUTPUTS/
│   │   ├── Buzzer/
│   │   ├── GPIO Expander/
│   │   ├── Opto Isolated/
│   │   ├── Relays/
│   │   └── Solenoids/
│   └── Sensors/
│       ├── Accelerometer/
│       ├── Air Quality/
│       ├── Door Contact/
│       ├── Hall/
│       ├── Light/
│       ├── Proximity/
│       ├── Sound Pressure/
│       ├── Temperature Humidity/
│       ├── Voltage Current/
│       └── Water Leak/
├── IDENTITY/
│   ├── Device Manifest/
│   ├── Discovery Beacon/
│   ├── Heartbeat/
│   ├── Location Tag/
│   └── Role Profile/
├── NETWORK/
│   ├── Ethernet W5500/
│   ├── Link Watchdog/
│   ├── Provisioning Portal/
│   ├── Static and DHCP/
│   ├── WiFi Access Point/
│   └── WiFi Station/
├── OTA/
│   ├── HTTP OTA/
│   ├── MQTT Triggered OTA/
│   ├── Rollback Safety/
│   └── Version Manifest/
├── POWER/
│   ├── Battery Monitor/
│   ├── Brownout Guard/
│   ├── Deep Sleep/
│   ├── PoE Splitter/
│   └── Wake Sources/
├── PROTOCOLS/
│   ├── Art-Net and sACN/
│   ├── CoAP/
│   ├── ESP-NOW Mesh/
│   ├── HTTP REST/
│   ├── MIDI over IP/
│   ├── MQTT SUBSCRIBE/
│   ├── MQTT TRANSMIT/
│   ├── Modbus TCP/
│   ├── NMOS Node Lite/
│   ├── OSC/
│   ├── SNMP Agent/
│   ├── Syslog/
│   ├── Web publish/
│   ├── WebSocket/
│   └── mDNS Discovery/
├── SECURITY/
│   ├── Credential Vault/
│   ├── Flash Encryption/
│   ├── Secure Boot/
│   └── TLS Certificates/
├── STORAGE/
│   ├── LittleFS/
│   ├── NVS Key Value/
│   ├── Ring Buffer Log/
│   └── SD Card/
└── TIME/
    ├── PTP Slave/
    ├── RTC DS3231/
    ├── SNTP Client/
    ├── Scheduler/
    └── Uptime/
```

## 🚦 Status

Every leaf carries `🌱 stub`. Promote a leaf by adding source next to its README and changing the status
line — the tree doubles as the roadmap.

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
