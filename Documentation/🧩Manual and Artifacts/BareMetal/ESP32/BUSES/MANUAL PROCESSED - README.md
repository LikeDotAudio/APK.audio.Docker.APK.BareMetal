# 🚌 BUSES

`ESP32 › BUSES`

The silicon-level transports every peripheral above rides on. Own the bus, own the node.

## Contains

- **🔗 I2C** — Two wires, dozens of devices.
- **🏎️ SPI** — High speed full-duplex for displays, SD cards, and ADCs that cannot wait for I²C.
- **📜 UART** — Plain serial to legacy gear, GPS heads, and the console itself.
- **🧵 ONE WIRE** — Single-wire parasitically powered sensor chains — long runs, cheap probes.
- **🎵 I2S** — Real digital audio in and out of the MCU.
- **🚗 CAN** — Differential, noise-immune, long-run control bus for industrial and vehicle installs.
- **📊 ADC** — Analog capture: faders, pots, thermistors, and level sense — with calibration to fight the ESP32's nonlinear ADC.
- **〰️ DAC** — True analog out for control voltage and simple tone.
- **🌊 PWM LEDC** — The general-purpose pulse engine behind dimming, servos, and motor speed.
- **⏱️ RMT** — Cycle-accurate pulse trains — NeoPixels, IR, and any protocol the silicon does not natively speak.
- **🔱 MUX TCA9548A** — Eight I²C branches behind one address, so eight identical sensors can share a bus without a fistfight.

## Wiring

- **Interface:** On-chip peripherals
- **MQTT:** `APK.audio/System/BareMetal/ESP32/{node}/buses`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
