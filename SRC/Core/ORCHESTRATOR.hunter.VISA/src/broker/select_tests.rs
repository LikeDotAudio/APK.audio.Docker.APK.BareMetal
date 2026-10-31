// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Tests for `select`: the ini reader and the mqtt crate it reads.

use super::*;
use crate::broker::fixtures::scratch;

fn write_ini(dir: &Path, body: &str) {
    let path = dir.join("APK:BareMetal/Protocol-mqtt");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("config.ini"), body).unwrap();
}

/// The repository this crate is compiled out of — now the program's own
/// answer rather than a second copy of it. `cargo test` runs with `cwd` set
/// to the crate directory, which is exactly the launch these tests are
/// about, so reading it through `crate::repository_root` is also the proof.
use crate::repository_root;

#[test]
fn a_declared_public_broker_is_read() {
    let directory = scratch("declared");
    write_ini(&directory, "[mqtt]\nhost = 127.0.0.1\ntcp_port = 1883\npublic_host = test.mosquitto.org\npublic_tcp_port = 1883\n");
    let (local, public) = endpoints_from_ini(&directory);
    assert_eq!(local, Endpoint::new("127.0.0.1", 1883));
    assert_eq!(public, Some(Endpoint::new("test.mosquitto.org", 1883)));
    let _ = std::fs::remove_dir_all(&directory);
}

/// The PLAN-35.03 defect, tested where it now lives: `host` naming a public
/// broker is a mistake, not a declaration, and must not be adopted.
#[test]
fn a_public_host_under_the_local_key_is_refused() {
    let directory = scratch("misplaced");
    write_ini(&directory, "[mqtt]\nhost = test.mosquitto.org\ntcp_port = 1883\n");
    let (local, public) = endpoints_from_ini(&directory);
    assert_eq!(local.host, MQTT_LOOPBACK_HOST);
    assert_eq!(public, None);
    let _ = std::fs::remove_dir_all(&directory);
}

/// The mqtt crate specifically, because `endpoints_from_ini` is the one
/// reader that names a single crate rather than sweeping the folder.
#[test]
fn the_mqtt_crate_resolves_and_carries_the_ini_the_broker_reads() {
    let ini = protocol_crate_dir(&repository_root(), "mqtt")
        .expect("no mqtt module crate at the node root")
        .join("config.ini");
    assert!(ini.is_file(), "{} is missing", ini.display());
}
