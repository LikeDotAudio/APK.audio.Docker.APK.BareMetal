// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The one test helper the `broker` tests share: a fresh scratch directory.

use std::path::PathBuf;

pub(in crate::broker) fn scratch(name: &str) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("apk-broker-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory
}
