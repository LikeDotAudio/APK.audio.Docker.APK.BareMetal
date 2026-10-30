# 🎚️ AUDIO

`PI › AUDIO`

The Pi is a real audio host: it can receive, measure, record, and originate.

## Contains

- **📥 AES67 Receiver** — Join multicast audio streams and turn them into local PCM for measurement or monitoring.
- **📤 AES67 Sender** — Originate a compliant stream — a test-tone source that lives permanently in the plant.
- **🎙️ ALSA Capture** — Local capture from USB or HAT interfaces, the raw material for every measurement below.
- **🔌 USB Interface** — Class-compliant interfaces as inputs, with device-name-stable udev binding.
- **📊 Loudness EBU R128** — Integrated, short-term, and momentary loudness with true-peak — compliance logging, not vibes.
- **🤫 Silence Detect** — Dead-air detection with hold and hysteresis, per channel, alarmed onto MQTT.
- **🎼 Tone Generator** — Sine, sweep, and noise generation for line-up and for proving a path end to end.
- **🌈 Spectrum and RTA** — FFT analysis and real-time spectrum, published as data for the APK.audio frontend to draw.
- **🔄 Phase and Correlation** — Stereo correlation and phase, the cheapest way to catch a swapped or lifted leg.
- **🎞️ Recording Archive** — Continuous rolling capture with a retrievable window — the logger you wish you had after the fact.
- **🧬 Fingerprint and Match** — Identify what is playing, or prove two paths carry the same content with a delay offset.

## Hosting

- **Stack:** ALSA / AES67
- **MQTT:** `APK.audio/System/BareMetal/PI/{host}/audio`
- **Status:** 🌱 stub — taxonomy only, no implementation yet

---

*Part of **APK:BareMetal** — © 2026 APK.audio — Written by Anthony P. Kuzub (`i @ Like . audio`). MIT Licence.*
