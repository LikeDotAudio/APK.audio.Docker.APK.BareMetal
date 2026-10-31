// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Unit families, and the ratio between two units of one quantity.
//!
//! Carved out of `panel_template.rs` under PLAN-3383.01 — a pure move.

/// How many `to` there are in one `from`, within a single quantity.
///
/// Conversion is defined only inside a family: Hz→MHz is arithmetic, Hz→dBm is
/// not, and `None` means "leave the number alone" rather than guess.
pub(crate) fn unit_ratio(from: &str, to: &str) -> Option<f64> {
    const FAMILIES: [&[(&str, f64)]; 4] = [
        &[("hz", 1.0), ("khz", 1e3), ("mhz", 1e6), ("ghz", 1e9)],
        &[("uv", 1e-6), ("mv", 1e-3), ("v", 1.0), ("kv", 1e3)],
        &[("ns", 1e-9), ("us", 1e-6), ("ms", 1e-3), ("s", 1.0)],
        &[("ua", 1e-6), ("ma", 1e-3), ("a", 1.0)],
    ];
    let f = from.trim().to_lowercase();
    let t = to.trim().to_lowercase();
    if f == t {
        return Some(1.0);
    }
    for fam in FAMILIES {
        let fv = fam.iter().find(|(u, _)| *u == f).map(|(_, v)| *v);
        let tv = fam.iter().find(|(u, _)| *u == t).map(|(_, v)| *v);
        if let (Some(a), Some(b)) = (fv, tv) {
            return Some(a / b);
        }
    }
    None
}
