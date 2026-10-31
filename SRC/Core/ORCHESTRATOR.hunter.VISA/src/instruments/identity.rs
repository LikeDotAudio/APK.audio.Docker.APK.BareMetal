// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! What a device IS and what it is called: `Device`, its slot, chassis and
//! host, the group key, and the folder slug a console is filed under.
//!
//! Carved out of `instruments/mod.rs` under PLAN-3345.01 — a pure move.

use regex::Regex;

use super::roster;

/// The topic root every VISA instrument's Write topic starts with.
///
/// It is the test for "is this device a bench instrument?", and it is the
/// honest one: the bench roster keys on a VISA resource string and rebuilds a
/// VISA write topic from it, so what belongs in the roster is exactly what
/// speaks VISA. A Cast speaker has no resource and no Dev index, and putting
/// one in the roster would invent both.
///
/// Built from the contract (`topics::protocols`, BM-06): `APK.audio/System/Protocols/visa/`.
pub(super) static VISA_TOPIC_ROOT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!("{}/", apkaudio_contracts::topics::protocols("visa", &[]).expect("`visa` is a segment"))
});

/// One VISA instrument's write leaf, from `topics::visa_write`. A family or
/// model the segment rule refuses (a `.` in a bench.json model, say) is joined
/// under the same contract root rather than dropped: the bench roster has to
/// keep addressing an instrument it already knows.
pub(crate) fn visa_write_topic(family: &str, model: &str, device: &str) -> String {
    apkaudio_contracts::topics::visa_write(family, model, device).unwrap_or_else(|_| {
        format!("{}Device/{family}/{model}/{device}/{}", *VISA_TOPIC_ROOT,
                apkaudio_contracts::topics::DEVICE_WRITE_LEAF)
    })
}

/// One discovered instrument, as the builder needs it.
#[derive(Clone, Debug)]
pub struct Device {
    pub dtype: String,
    pub model: String,
    pub resource: String,
    pub write_topic: String,
    /// The box's own serial, `""` when it gave a placeholder — `roster::real_serial`
    /// owns that rule. Two devices agreeing here are ONE instrument at two
    /// addresses, and the roster gives them one `Dev<n>` between them.
    pub serial: String,
}

fn slot_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)gpib\d+,(\d+),(\d+)").unwrap())
}

fn chassis_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(gpib\d+,\d+),\d+").unwrap())
}

/// Mainframe slot from a VISA resource, or None if the device isn't in one.
///
/// `TCPIP::44.44.44.111::gpib7,30,4::INSTR` — board 7, primary 30, SECONDARY 4.
/// The secondary address is the 66000A slot, and the only thing distinguishing
/// the eight modules that all answer at primary 30.
///
/// Three comma-parts is the test, and it has to be: the scope at `gpib7,6::INSTR`
/// has two, where the `6` is its own primary address. Reading that as a slot
/// would stamp `INST:NSEL 6` onto an instrument that has no slots.
pub(super) fn slot_of(resource: &str) -> Option<u32> {
    slot_re()
        .captures(resource)
        .and_then(|c| c.get(2))
        .and_then(|m| m.as_str().parse().ok())
}

/// Key identifying the mainframe a device is plugged into.
///
/// The resource with the secondary address removed, so all eight modules at
/// `44.44.44.111::gpib7,30,*` share one key and group together, while a
/// standalone supply is its own chassis of one.
pub(super) fn chassis_of(resource: &str) -> String {
    chassis_re().replace_all(resource, "$1").into_owned()
}

/// The instrument's host, for grouping things that share a bench but not a box.
///
/// The eight 34401As are eight separate meters at eight GPIB primary addresses
/// behind one gateway — no mainframe to group them by, yet a bank of eight is
/// exactly the view that bench wants. `by: "host"` in the manifest selects this
/// axis; `by: "chassis"` (the default) is for modules that really do plug into
/// the same frame.
pub(super) fn host_of(resource: &str) -> String {
    resource
        .split("::")
        .nth(1)
        .unwrap_or(resource)
        .to_string()
}

/// Which devices a group view gathers, by the manifest's `by` axis.
///
/// `chassis` and `host` both ask where an instrument is PLUGGED IN, and answer
/// with a group of one for anything standing on its own. Two signal generators
/// at two addresses are exactly that — and "link both generators" is exactly
/// the view they need, so `type` gathers every instrument of the type wherever
/// it sits. The bench is the axis, not the box.
pub(super) fn group_key(axis: &str, itype: &str, resource: &str) -> String {
    match axis {
        "host" => host_of(resource),
        "type" | "all" => itype.to_string(),
        _ => chassis_of(resource),
    }
}

/// Folder name for one device — this becomes its tab label.
///
/// Model alone is not identity: this bench has eight 34401As reporting serial
/// "0", so `34401A` would name all eight. The VISA resource is what actually
/// distinguishes them (host + GPIB address), so the address tail rides along:
/// `34401A_44-44-44-111_gpib7-4`. Ugly, and correct; a friendly name belongs in
/// a user-editable alias map, not in the identity that panels are keyed on.
///
/// Correct for a bench instrument, and WRONG for anything holding a DHCP lease.
/// A cast device's `resource` is its address, so a lease move mints a second
/// slug and the console tree ends up with a live tab and a dead twin. Measured
/// 2026-09-10 (PLAN-859.01): thirteen cast consoles, ten `write_topic`s, three
/// pairs —
///
/// * `Video_Cast/Garage_TV` at `Chromecast_44-44-44-152` and `…-160`
/// * `Speaker/Basement_speaker` at `Google_Home_Mini_44-44-44-160` and `…-165`
/// * `Speaker_Group/WHOLE_SHABANG` at `Google_Cast_Group_44-44-44-164` and `…-165`
///
/// `44.44.44.160` is claimed by a television AND a loudspeaker, so at least one
/// of those two consoles points at the wrong box. Probing that night: `.152` did
/// not answer at all; `.160` (`20:df:b9:9e:cd:4b`) and `.164`
/// (`54:60:09:d1:52:ee`) answered with 8008/8009/8443 open; `.165`
/// (`30:c9:ab:9e:b6:e5`) answered ARP with every cast port shut.
///
/// The stable key exists and is already carried: `Discovery.ChromeCast` puts the
/// mDNS `id` into `serial` (`sighting.serial(&cast_id)`), and
/// `Chromecast/src/discovery.rs` already dedupes endpoints on it. It is not used
/// here because `serial` is NOT universally an identity — this bench has eight
/// 34401As all reporting `"0"` — so keying on it needs a per-family rule, not a
/// swap. Whoever writes that rule must also retire the dead twins: this function
/// only names a folder, and nothing prunes a slug that stopped being minted.
pub(super) fn device_slug(model: &str, resource: &str) -> String {
    let tail = resource.replace("TCPIP::", "").replace("::INSTR", "");
    let tail = Regex::new(r"[^A-Za-z0-9]+")
        .unwrap()
        .replace_all(&tail, "-")
        .trim_matches('-')
        .to_string();
    let slug = if tail.is_empty() {
        model.to_string()
    } else {
        format!("{model}_{tail}")
    };
    Regex::new(r"[^A-Za-z0-9_.-]+")
        .unwrap()
        .replace_all(&slug, "_")
        .into_owned()
}

/// Folder name for one device, by IDENTITY rather than by address.
///
/// A VISA instrument with a real serial is named for the serial:
/// `33210A_MY48000299`. The address changes under it — DHCP moved this
/// generator .155 -> .152 — and a folder named for the address both minted a
/// twin on every move and went on showing an address the box no longer had
/// (`N9340B_TCPIP0-192-168-1-188` for an analyser not on the network at all).
/// Everything with no serial (eight 34401As answer `0`) and every non-VISA
/// device keeps [`device_slug`]'s model + address, which is its identity.
pub(super) fn device_folder_slug(device: &Device) -> String {
    if device.write_topic.starts_with(VISA_TOPIC_ROOT.as_str()) {
        let serial = roster::real_serial(&device.serial);
        if !serial.is_empty() {
            return device_slug(&device.model, &serial);
        }
    }
    device_slug(&device.model, &device.resource)
}

#[cfg(test)]
#[path = "identity_tests.rs"]
mod identity_tests;
