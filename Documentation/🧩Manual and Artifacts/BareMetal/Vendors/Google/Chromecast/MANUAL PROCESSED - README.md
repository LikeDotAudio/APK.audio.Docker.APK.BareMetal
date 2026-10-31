# apkaudio-google-cast

> **Retired 2026-10-30.** `cast-agent` and the `APK.audio/System/Vendors/Google/Chromecast/…` tree this page describes left with `PLUGIN.CHROMECAST/SRC/Chromecast` (restorable from `ce90ef8` in that repository). Cast control today is `apk-chromecast`, on `APK.audio/System/Protocols/chromecast/Device/<cat>/<dev>/Control/<Verb>`. The page is kept as a record.

Google Cast V2 **status and control** for APK.audio — volume, mute, standby,
which app is loaded, and what is playing — for every Cast device on the network.

Built on [`rust_cast`](https://crates.io/crates/rust_cast)
([azasypkin/rust-cast](https://github.com/azasypkin/rust-cast)), the established
open-source Rust implementation of the Cast V2 protocol. The TLS socket to
port 8009, the protobuf framing, the virtual channels and the heartbeat are all
upstream's; this crate is a thin shell around them plus two front doors.

The sibling crate `backend/ComProtocols/apkaudio-ChromeCast` does **discovery**
and says so in its own module docs — *"the `rust-cast` crate exists for it"*.
This crate is that other half, and it takes the advice rather than
reimplementing the wire format.

## Two front doors

### `cast-menu` — interactive terminal menu

```bash
cargo run --bin cast-menu                 # browse mDNS, then pick a device
cargo run --bin cast-menu -- --from-mqtt  # take the list from the discovery agent
cargo run --bin cast-menu -- --host 10.0.0.21
```

```
🔊 Google Cast — 11 device(s)

   #  DEVICE                   MODEL                ADDRESS           NOW
   1  Garage speaker           Google Nest Mini     10.0.0.154:8009   67% · idle
   2  Tannoys                  Chromecast Audio     10.0.0.164:8009   96% · idle
   8  Basement speaker         Google Home Mini     10.0.0.165:8009   67% · PAUSED · Parked Car
  11  Family Room speaker      Google Home          10.0.0.155:8009   64% · PAUSED · golden hour

[1-11] open · [r] rediscover · [q] quit >
```

Opening a device gives volume, power, app, player state, title/artist/album and
playhead, plus `v N` (volume), `m` (mute), `p` / `s` / `x` (play/pause/stop).

### `cast-agent` — bare-metal MQTT agent

```bash
cargo run --bin cast-agent -- --mqtt-host 127.0.0.1 --interval 5
cargo run --bin cast-agent -- --source mqtt      # reuse the discovery agent's list
```

Publishes retained state and accepts commands:

```
APK.audio/System/Vendors/Google/Chromecast/<Device>/<field>
APK.audio/System/Vendors/Google/Chromecast/<Device>/cmd/<verb>
APK.audio/System/Vendors/Google/Chromecast/_agent/online     ← last-will dead-man switch
```

| field | example |
|---|---|
| `online` `friendly_name` `host` `port` | `true` `Basement speaker` `10.0.0.165` `8009` |
| `volume_level` `volume_percent` `muted` | `0.670` `67` `false` |
| `standby` `active_input` | `false` `false` |
| `app_id` `app` `app_status` | `2DB7CC49` `YouTube Music` `YouTube Music` |
| `player_state` `idle_reason` | `PAUSED` |
| `title` `artist` `album` `subtitle` | `golden hour` `JVKE` `this is what ____ feels like` |
| `content_type` `duration_secs` `position_secs` | `x-youtube/video` `199.000` `166.804` |
| `last_poll` | unix seconds |

Commands:

```bash
BASE=APK.audio/System/Vendors/Google/Chromecast/Garage_speaker
mosquitto_pub -t $BASE/cmd/volume -m 45      # 45, 0.45 and 45% all mean the same
mosquitto_pub -t $BASE/cmd/volume -m +5%     # relative, resolved against the live level
mosquitto_pub -t $BASE/cmd/mute   -m toggle  # or true/false/on/off; empty payload = toggle
mosquitto_pub -t $BASE/cmd/play                # also pause, stop
```

An unparseable payload is logged and ignored — it never reaches a device.

## Design notes worth knowing before you change it

**The Cast connection is short-lived, on purpose.** Cast V2 keeps a session alive
with a heartbeat, and `rust_cast` cannot drain pending messages without
blocking, so an idle sender cannot both answer `PING` and stay responsive to its
own caller. A status poll finishes well inside one heartbeat interval, so each
operation opens a session, asks, and closes. The cost is a TLS handshake per
poll; the benefit is no heartbeat bookkeeping and nothing to reconnect after a
device reboots.

**One thread per device.** `rust_cast` builds its own `TcpStream` and never
exposes it, so no read timeout can be set. A device that completes a handshake
and then answers nothing blocks its caller forever. Mitigated by a real connect
timeout pre-probe, by asking for media status only from an app that advertises
the media namespace, and by giving each device its own thread so one wedged box
costs one stale device rather than the whole agent.

**The client id carries the pid.** MQTT client ids are exclusive: two agents
sharing one id take turns evicting each other in a reconnect loop that publishes
nothing. Observed live — 26 disconnects in three seconds. This agent keeps no
broker-side session, so a stable id would buy nothing and cost that.

**Subscription is renewed on every CONNACK,** not once at startup. rumqttc
reconnects on its own and a clean session starts with no subscriptions, so a
startup-only subscribe silently stops receiving commands the first time the link
drops — state keeps publishing, commands just quietly stop working.

**Absent is published as absent.** Optional fields publish an empty retained
payload when they have no value; otherwise the title of one track stays on the
bus forever, attached to a track that is not playing.

**This topic tree is separate from the discovery agent's** on purpose. That
agent owns `System/Protocols/chromecast/Device/…` and deletes keys it no longer
believes in; a second writer in there would have the two clearing each other's
state.

## There is no audio metering in Cast

Cast V2 has no peak, RMS, loudness or spectrum message — the protocol simply
does not carry one. The only "level" a Cast device reports is its volume
setting, 0.0 – 1.0. Anything in APK.audio that wants a real meter from a Cast
endpoint has to get the audio itself.

## Verify

```bash
cargo test      # 16 unit tests + doctest
cargo clippy --all-targets
```

Verified live against 11 Cast devices (Nest Mini, Nest/Home Mini, Google Home,
Chromecast, Chromecast Audio and four Cast groups): discovery via both sources,
status and now-playing reads, absolute and relative volume commands round-tripped
through the broker, malformed payloads rejected, and the last-will firing on kill.
