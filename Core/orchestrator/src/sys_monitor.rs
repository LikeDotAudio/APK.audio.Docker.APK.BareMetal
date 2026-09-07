// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
/**
 * Header: sys_monitor.rs
 * Purpose: Linux System Telemetry Monitor for APK.audio Rust Orchestrator.
 * Description: Reads Linux system stats (/proc/stat, /proc/meminfo, /proc/loadavg, /proc/uptime)
 *              and periodically publishes JSON system metrics to MQTT.
 * Author: Anthony P. Kuzub (i @ Like . audio)
 */

use std::fs;
use std::time::Duration;
use rumqttc::{Client, LastWill, MqttOptions, QoS};
use serde_json::json;

pub fn spawn_sys_monitor(mqtt_host: String, mqtt_port: u16) {
    tokio::spawn(async move {
        println!("🚀 [RUST SYS MONITOR] Launching Native Linux System Stats Reporter...");

        let hostname = fs::read_to_string("/proc/sys/kernel/hostname")
            .unwrap_or_else(|_| "Linux-Desktop".to_string())
            .trim()
            .to_string();

        let status_topic = format!(
            "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/{}/status",
            hostname
        );
        let telemetry_topic = format!(
            "APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/{}/telemetry",
            hostname
        );

        let mut mqttoptions = MqttOptions::new(
            format!("apkaudio-sys-monitor-{}", hostname),
            &mqtt_host,
            mqtt_port,
        );
        mqttoptions.set_keep_alive(Duration::from_secs(30));
        if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
            mqttoptions.set_credentials(username, password);
        }

        // Dead-man switch, on the same topic and in the same shape as the
        // `online` message below.
        //
        // Without it the retained `status` is a claim with no expiry: the
        // orchestrator is killed, the telemetry stops, and the bus goes on
        // saying this probe is online for as long as the broker keeps the
        // message — which is to say, until somebody notices by hand. Absence
        // has to be visible, not merely silent. `reason` distinguishes a probe
        // that was shut down cleanly from one whose connection was cut; the
        // broker publishes this for either, so it says only what it knows.
        mqttoptions.set_last_will(LastWill::new(
            status_topic.clone(),
            json!({
                "status": "offline",
                "hostname": hostname,
                "agent": "Rust APK.audio Orchestrator System Monitor",
                "reason": "connection lost — published by the broker, not the probe"
            })
            .to_string(),
            QoS::AtLeastOnce,
            true,
        ));

        let (client, mut connection) = Client::new(mqttoptions, 10);
        std::thread::spawn(move || {
            apkaudio_contracts::broker_backoff::drain(
                "sys-monitor",
                connection.iter(),
                |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
                |_| {},
            );
        });

        let online_status = json!({
            "status": "online",
            "hostname": hostname,
            "agent": "Rust APK.audio Orchestrator System Monitor",
            "connected_at": chrono::Utc::now().to_rfc3339()
        });

        let _ = client.publish(
            &status_topic,
            QoS::AtLeastOnce,
            true,
            online_status.to_string().into_bytes(),
        );

        let mut prev_cpu_idle: u64 = 0;
        let mut prev_cpu_total: u64 = 0;

        let mut interval = tokio::time::interval(Duration::from_secs(5));
        loop {
            interval.tick().await;

            let (cpu_percent, new_idle, new_total) = get_cpu_usage(prev_cpu_idle, prev_cpu_total);
            prev_cpu_idle = new_idle;
            prev_cpu_total = new_total;

            let (mem_total_mb, mem_avail_mb, mem_percent) = get_mem_stats();
            let load_avg = get_loadavg();
            let uptime_sec = get_uptime();

            let telemetry = json!({
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "hostname": hostname,
                "collector": "Rust APK.audio Orchestrator",
                "os": {
                    "system": "Linux",
                    "uptime_sec": uptime_sec
                },
                "cpu": {
                    "overall_percent": cpu_percent,
                    "load_avg": {
                        "1m": load_avg.0,
                        "5m": load_avg.1,
                        "15m": load_avg.2
                    }
                },
                "memory": {
                    "total_mb": mem_total_mb,
                    "available_mb": mem_avail_mb,
                    "percent": mem_percent
                }
            });

            println!(
                "📊 [RUST SYS MONITOR] Published system stats to {} (CPU: {:.1}%, RAM: {:.1}%)",
                telemetry_topic, cpu_percent, mem_percent
            );

            let _ = client.publish(
                &telemetry_topic,
                QoS::AtLeastOnce,
                false,
                telemetry.to_string().into_bytes(),
            );
        }
    });
}

fn get_uptime() -> f64 {
    if let Ok(content) = fs::read_to_string("/proc/uptime") {
        if let Some(first) = content.split_whitespace().next() {
            return first.parse::<f64>().unwrap_or(0.0);
        }
    }
    0.0
}

fn get_loadavg() -> (f64, f64, f64) {
    if let Ok(content) = fs::read_to_string("/proc/loadavg") {
        let parts: Vec<&str> = content.split_whitespace().collect();
        if parts.len() >= 3 {
            let l1 = parts[0].parse::<f64>().unwrap_or(0.0);
            let l5 = parts[1].parse::<f64>().unwrap_or(0.0);
            let l15 = parts[2].parse::<f64>().unwrap_or(0.0);
            return (l1, l5, l15);
        }
    }
    (0.0, 0.0, 0.0)
}

fn get_mem_stats() -> (f64, f64, f64) {
    let mut total_kb: f64 = 0.0;
    let mut avail_kb: f64 = 0.0;
    if let Ok(content) = fs::read_to_string("/proc/meminfo") {
        for line in content.lines() {
            if line.starts_with("MemTotal:") {
                if let Some(val) = line.split_whitespace().nth(1) {
                    total_kb = val.parse::<f64>().unwrap_or(0.0);
                }
            } else if line.starts_with("MemAvailable:") {
                if let Some(val) = line.split_whitespace().nth(1) {
                    avail_kb = val.parse::<f64>().unwrap_or(0.0);
                }
            }
        }
    }
    let total_mb = (total_kb / 1024.0 * 100.0).round() / 100.0;
    let avail_mb = (avail_kb / 1024.0 * 100.0).round() / 100.0;
    let used_mb = total_mb - avail_mb;
    let percent = if total_mb > 0.0 {
        ((used_mb / total_mb) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    (total_mb, avail_mb, percent)
}

fn get_cpu_usage(prev_idle: u64, prev_total: u64) -> (f64, u64, u64) {
    if let Ok(content) = fs::read_to_string("/proc/stat") {
        if let Some(line) = content.lines().next() {
            if line.starts_with("cpu ") {
                let parts: Vec<u64> = line
                    .split_whitespace()
                    .skip(1)
                    .filter_map(|s| s.parse::<u64>().ok())
                    .collect();
                if parts.len() >= 4 {
                    let idle = parts[3] + parts.get(4).copied().unwrap_or(0);
                    let total: u64 = parts.iter().sum();

                    if prev_total == 0 {
                        return (0.0, idle, total);
                    }

                    let total_delta = total.saturating_sub(prev_total);
                    let idle_delta = idle.saturating_sub(prev_idle);

                    if total_delta > 0 {
                        let usage = ((total_delta - idle_delta) as f64 / total_delta as f64) * 100.0;
                        return ((usage * 10.0).round() / 10.0, idle, total);
                    }
                    return (0.0, idle, total);
                }
            }
        }
    }
    (0.0, prev_idle, prev_total)
}
