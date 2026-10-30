# 📡 Linux Desktop Monitor Probe

**Author:** Anthony P. Kuzub (i @ Like . audio)  
**Location:** `APK_BareMetal/Monitor Probes/Linux Desktop Monitor`

The **Linux Desktop Monitor Probe** is a bare-metal system reporting tool for Linux Desktops. It gathers comprehensive system metrics and telemetry and publishes them over MQTT to the APK.audio System Bus.

---

## 📊 Reported Telemetry

The probe collects and reports:

- **System & OS Info**: Hostname, OS Kernel, Architecture, Python version, Uptime.
- **CPU Metrics**: Overall utilization %, per-core utilization %, load average (1m, 5m, 15m), CPU frequency (current/min/max), CPU thermal sensors.
- **Memory Metrics**: Total RAM, Available, Used, Usage %, Swap memory usage.
- **Storage Metrics**: Usage % and space for mounted filesystems (`/`, `/home`, etc.), Disk I/O read/write rates (Bytes/sec).
- **Network Metrics**: Active interfaces, IPv4 addresses, Rx/Tx network throughput (Bytes/sec).
- **Process Metrics**: Active process count.

---

## 📡 MQTT Topics

Assuming hostname is `APK-Shop` and base topic is `APK.audio/System/BareMetal`:

| Topic | Direction | Purpose |
| :--- | :--- | :--- |
| `APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/<hostname>/status` | Published (Retained) | Probe status (`online` / `offline` via Last Will & Testament) |
| `APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/<hostname>/telemetry` | Published | Structured JSON telemetry payload |
| `APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/<hostname>/control` | Subscribed | Remote control (`ping`, `refresh`, `set_interval`) |

---

## 🚀 Quick Start

### 1. Test Single Run (Once)
```bash
python3 linux_desktop_monitor.py --once
```

### 2. Run Interactively (Continuous)
```bash
python3 linux_desktop_monitor.py --interval 5
```

### 3. Specify Custom MQTT Broker
```bash
python3 linux_desktop_monitor.py --broker 192.168.1.100 --port 1883 --interval 2
```
