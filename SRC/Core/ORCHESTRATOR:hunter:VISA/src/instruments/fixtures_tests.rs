// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Shared test fixtures for `instruments/`: devices, the shipped library, a staged node root.

use std::path::{Path, PathBuf};
use crate::instruments::identity::Device;
use crate::instruments::library::MAX_TEMPLATE_DEPTH;

pub(in crate::instruments) fn device(model: &str, resource: &str) -> Device {
    Device {
        serial: String::new(),
        dtype: "Power".into(),
        model: model.into(),
        resource: resource.into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Power/66104A/Dev0/Write".into(),
    }
}

pub(in crate::instruments) fn cast_device() -> Device {
    Device {
        serial: String::new(),
        dtype: "chromecast".into(),
        model: "Chromecast".into(),
        resource: "44.44.44.50".into(),
        write_topic:
            "APK.audio/System/Protocols/chromecast/Device/Video_Cast/Living_Room/Write".into(),
    }
}

pub(in crate::instruments) fn generator(resource: &str, serial: &str) -> Device {
    Device {
        dtype: "Generator".into(), model: "33210A".into(),
        resource: resource.into(), serial: serial.into(),
        write_topic: "APK.audio/System/Protocols/visa/Device/Generator/33210A/Dev0/Write".into(),
    }
}

/// The repository's own instrument library, for tests that need real
/// authored templates rather than a fixture that can drift from them.
///
/// The crate's own resolver, not a count of `..`. Four parents up was the
/// repository until `APK:DOCKERS/` was introduced, after which it named
/// `APK:DOCKERS/APK:BareMetal` — which holds no instrument library, so
/// `build` returned early and these tests reported `left: 0, right: 1`
/// (PLAN-302.01). A symlink to a library that is not there is indistinguishable
/// from a broken binder, which is why they must resolve it the way the binary
/// does rather than restate it.
pub(in crate::instruments) fn repository_root() -> PathBuf {
    crate::compiled_repository_root()
        .expect("these tests read the repository this crate was compiled out of")
}

/// The instrument library that ships, resolved the way the binary resolves it.
///
/// Not a restated `<root>/…/Instruments:VISA`: the tree is a stack across the
/// `APK:PODS/` split from the root, and a symlink built by restating the
/// path pointed at nothing — which reads here as a device that produced no
/// console, not as a link that could not be followed.
pub(in crate::instruments) fn shipped_library() -> PathBuf {
    crate::library_root(&repository_root())
}

/// Stage every shipped control surface under a temporary root, and return it.
///
/// Every surface, not just the VISA bench: a family's panel lives in the crate
/// that speaks its protocol, so a fixture holding only `Instruments:VISA` sees
/// thirteen families where the binary sees twenty-five, and every console test
/// passes by having nothing to build.
///
/// The `gui/` DIRECTORIES ALONE, not the crates around them, and this is the
/// point of the function rather than an optimisation. Linking whole crates puts
/// a `config.ini` in the staged tree, `broker::node_directory` then recognises
/// it as the node, and `merge_roster` reads the bench's real 55 devices into a
/// fixture that asserts on a count of one. A test that builds the shipped
/// templates must not also inherit the shipped ROSTER.
///
/// Symlinked rather than copied so the test reads the templates that ship.
pub(in crate::instruments) fn stage_baremetal(temporary: &Path) -> PathBuf {
    let source = crate::baremetal_root(&repository_root());
    let staged = temporary.join("APK:PODS").join("APK:BareMetal").join("SRC");
    std::fs::create_dir_all(&staged).unwrap();
    std::os::unix::fs::symlink(shipped_library(), staged.join("Instruments:VISA")).unwrap();

    let mut link = |relative: &Path| {
        let target = staged.join(relative);
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(source.join(relative), target).unwrap();
    };
    // THE SAME WALK `template_roots` DOES, and it has to be: this stages the
    // tree that function will then be pointed at, so a crate it stages and a
    // crate the walk finds must be the same set. It was a one-level scan plus
    // `Vendors/`, which is what the walk itself was until 2026-09-07 -- and
    // when the walk learned about group folders, this fixture went on staging
    // seven crates while the manifest read from the real tree declared
    // thirteen. `build` then found no template for six families and the test
    // failed naming the manifest, which was the one thing that was right.
    fn stage_crates(directory: &Path, relative: &Path, depth: usize,
                    link: &mut impl FnMut(&Path)) {
        let Ok(entries) = std::fs::read_dir(directory) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() { continue }
            let here = relative.join(entry.file_name());
            if path.join("gui").is_dir() {
                link(&here.join("gui"));
                continue;
            }
            if depth + 1 < MAX_TEMPLATE_DEPTH {
                stage_crates(&path, &here, depth + 1, link);
            }
        }
    }
    stage_crates(&source, Path::new(""), 0, &mut link);
    staged
}
