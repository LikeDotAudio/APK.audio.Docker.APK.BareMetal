// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! # ⚠️ STUB — not implemented
//!
//! Would walk a directory tree and return a file-system inventory, for the project
//! auditing and realignment tasks that currently do it in Python. Registers no function and no class, so
//! `import oaRustCore.fast_directory` succeeds and gives you an empty module.
//!
//! The prose that used to head this file described the finished engine in the
//! present tense over an `Ok(())` body. That is the failure the philosophy's §5
//! names: an unimplemented module that compiles is a module that will be
//! believed. `add_submodule!` in `src/lib.rs` registers this name under six
//! aliases in `sys.modules`, so Python imports it happily either way.
//!
//! When you implement it: add the functions, change STATUS to "live", and
//! update `Tests/test_rust_submodule_status.py` in the same commit.

use pyo3::prelude::*;

pub const STATUS: &str = "stub";

#[pymodule]
// Inline comment: Logic for oaFastDir_rs
pub fn oaFastDir_rs(_m: &Bound<'_, PyModule>) -> PyResult<()> {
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
