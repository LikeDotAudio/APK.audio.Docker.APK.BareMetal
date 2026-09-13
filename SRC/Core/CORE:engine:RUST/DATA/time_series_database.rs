// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! # ⚠️ STUB — not implemented
//!
//! Would store and range-query telemetry samples. Registers no function and no class, so
//! `import oaRustCore.time_series_database` succeeds and gives you an empty module.
//!
//! It is declared here rather than left silent because `add_submodule!` in
//! `src/lib.rs` puts this name into `sys.modules` under six aliases: Python can
//! import it, and an empty module and a working one are indistinguishable at
//! the import line. The `Ok(())` body that used to be the whole file read as
//! "someone started this", which is a stronger claim than the truth.
//!
//! When you implement it: add the functions, change STATUS to "live", and
//! update `Tests/test_rust_submodule_status.py` in the same commit.

use pyo3::prelude::*;

pub const STATUS: &str = "stub";

#[pymodule]
// Inline comment: Logic for oaTimeSeriesDatabase_rs
pub fn oaTimeSeriesDatabase_rs(_m: &Bound<'_, PyModule>) -> PyResult<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn module_is_declared_a_stub() {
        // Guards against this module quietly appearing implemented.
        assert_eq!(super::STATUS, "stub");
    }
}
