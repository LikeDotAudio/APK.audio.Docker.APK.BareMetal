// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
// `oaRustCore` — the pyo3 extension module every Python caller in `backend/`
// imports. It owns the module tree and the name each Rust engine answers to
// from Python; the engines themselves own their behaviour.
//
// Must not: add a `pub mod` without the matching `add_submodule!` below. A
// module in the tree but not in the table compiles, exports nothing, and is
// invisible from Python — and a module in neither is not compiled at all, which
// is how six `XXXoa_*` directories sat here holding 689 lines the compiler never
// parsed while three Python importers still named two of them.
//
// `add_submodule!` registers SIX aliases per module in `sys.modules`, and the
// Python name is WRITTEN OUT in the table rather than taken from the Rust
// module. It used to be `stringify!`d off the module identifier, which welded
// the two together: the directory could not be renamed without breaking every
// `from oaRustCore.<name> import ...` in the repository, silently, because the
// ImportError is caught at the call sites and degrades to a status string.
// `Tests/test_registry_names.py` is what makes that fail out loud now — it
// reads this table and every Python import of `oaRustCore` and asserts they
// still name the same modules.
//
// The nine modules that come from the protocol crates under `Protocol/` — a DIFFERENT Cargo
// workspace, on a different `check.sh` lane — carry a protocol-qualified Python
// name (`osc_socket`, `ptp_parser`) where their Rust name is short. `sys.modules`
// is process-wide and the bare alias lands in it: registering `socket` here
// would replace the standard library's for the whole interpreter.
//
// The blanket allow is narrowed to `non_snake_case` on purpose. These names are
// not Rust's to choose — `oaCSVParser_rs` and friends are the identifiers Python
// imports by, so renaming them to satisfy the lint would break the callers. The
// other four lints the allow used to carry (`unused_variables`, `dead_code`,
// `unused_imports`, `unused_assignments`) were hiding 49 real warnings, among
// them nine `#[pymodule]` functions with an `Ok(())` body that Python could
// import and that contained nothing. They are declared stubs now; keep the lints
// on so the next one is caught here rather than in an audit.
#![allow(non_snake_case)]

use pyo3::prelude::*;

// --- AUDIO DOMAIN ---
#[path = "AUDIO/audio_mixer/mod.rs"]
pub mod audio_mixer;
#[path = "AUDIO/metering_engine.rs"]
pub mod metering_engine;
#[path = "AUDIO/needle_engine.rs"]
pub mod needle_engine;
#[path = "AUDIO/needle_geometry.rs"]
pub mod needle_geometry;
#[path = "AUDIO/rotary_core.rs"]
pub mod rotary_core;
#[path = "AUDIO/procedural_art.rs"]
pub mod procedural_art;
#[path = "AUDIO/cmdp_math.rs"]
pub mod cmdp_math;
#[path = "AUDIO/hitbox_math.rs"]
pub mod hitbox_math;
#[path = "AUDIO/geometry_math.rs"]
pub mod geometry_math;

// --- SYSTEM DOMAIN ---
#[path = "SYSTEM/core_router.rs"]
pub mod core_router;
#[path = "SYSTEM/async_sink.rs"]
pub mod async_sink;
#[path = "SYSTEM/task_pool.rs"]
pub mod task_pool;
#[path = "SYSTEM/safety_core.rs"]
pub mod safety_core;
#[path = "SYSTEM/heartbeat_core.rs"]
pub mod heartbeat_core;
#[path = "SYSTEM/clock_sync.rs"]
pub mod clock_sync;
#[path = "SYSTEM/config_engine.rs"]
pub mod config_engine;
#[path = "SYSTEM/logging_gate.rs"]
pub mod logging_gate;
#[path = "SYSTEM/fast_api.rs"]
pub mod fast_api;

// --- PARSER DOMAIN ---
#[path = "PARSER/csv_parser.rs"]
pub mod csv_parser;
#[path = "PARSER/csv_writer.rs"]
pub mod csv_writer;
#[path = "PARSER/pdf_parser.rs"]
pub mod pdf_parser;
#[path = "PARSER/html_scraper.rs"]
pub mod html_scraper;
#[path = "PARSER/css_parser.rs"]
pub mod css_parser;
#[path = "PARSER/blueprint_parser.rs"]
pub mod blueprint_parser;
#[path = "PARSER/markdown_compiler.rs"]
pub mod markdown_compiler;
#[path = "PARSER/showfile_unpacker.rs"]
pub mod showfile_unpacker;

// --- GRAPHICS DOMAIN ---
#[path = "GRAPHICS/editor_state.rs"]
pub mod editor_state;
#[path = "GRAPHICS/layout_engine.rs"]
pub mod layout_engine;
#[path = "GRAPHICS/pattern_engine.rs"]
pub mod pattern_engine;
#[path = "GRAPHICS/image_scaler.rs"]
pub mod image_scaler;

// --- DIAGNOSTICS DOMAIN ---
#[path = "DIAGNOSTICS/log_processor.rs"]
pub mod log_processor;
#[path = "DIAGNOSTICS/log_aligner/mod.rs"]
pub mod log_aligner;
#[path = "DIAGNOSTICS/debug_toggler.rs"]
pub mod debug_toggler;
#[path = "DIAGNOSTICS/manifest_gen.rs"]
pub mod manifest_gen;

// --- DATA DOMAIN ---
#[path = "DATA/time_series_database.rs"]
pub mod time_series_database;
#[path = "DATA/disk_flusher.rs"]
pub mod disk_flusher;
#[path = "DATA/trie.rs"]
pub mod trie;
#[path = "DATA/fast_directory.rs"]
pub mod fast_directory;
#[path = "DATA/fast_scanner.rs"]
pub mod fast_scanner;
#[path = "DATA/state_differ.rs"]
pub mod state_differ;
#[path = "DATA/translator_core.rs"]
pub mod translator_core;

use apkaudio_aes70::ocp1;
use apkaudio_ember::tree;
use apkaudio_midi::mapper;
use apkaudio_midi::engine;
use apkaudio_mqtt::router;
use apkaudio_osc::socket;
use apkaudio_smpte2138::codec;
use apkaudio_snmp::mib_cache;
use apkaudio_snmp::agent;
use apkaudio_ptp::clock;
use apkaudio_ptp::parser;

// The importers were extracted to APK:Softapps/DataMigration/ (PLAN-603.01):
// they parse somebody else's report format and touch no hardware. Re-exported
// under the name they were compiled in as, so callers did not have to move.
pub use apkaudio_data_migration as data_migration;

#[pymodule]
// Inline comment: Logic for oaRustCore
fn oaRustCore(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let sys_modules = m.py().import_bound("sys")?.getattr("modules")?;

    // (rust module, its #[pymodule] fn, the Python name, the legacy camel name).
    //
    // The Python name is a string and not the Rust identifier: the two are
    // separate namespaces with separate constraints, and welding them meant a
    // Rust rename was a silent break of Python callers. The legacy camel column
    // is the pre-2021 oneAudio name and is kept because callers outside this
    // repository may still hold it.
    macro_rules! add_submodule {
        ($module:ident, $init:ident, $python_name:expr, $legacy_name:expr) => {
            let sub = PyModule::new_bound(m.py(), $python_name)?;
            $module::$init(&sub)?;
            m.add_submodule(&sub)?;

            // Six names for one module. The three bare forms land in the
            // PROCESS-WIDE `sys.modules`, so each has to be distinctive.
            let aliases = [
                format!("oaRustCore.{}", $python_name),
                format!("oaRustCore.{}", $legacy_name),
                format!("oaRustCore.{}", $legacy_name.to_lowercase()),
                $python_name.to_string(),
                $legacy_name.to_string(),
                $legacy_name.to_lowercase(),
            ];

            for alias in aliases {
                sys_modules.set_item(alias, &sub)?;
            }
        };
    }

    add_submodule!(audio_mixer, oaaudiomixer_rs, "audio_mixer", "oaAudioMixer_rs");
    add_submodule!(config_engine, oaconfigengine_rs, "config_engine", "oaConfigEngine_rs");
    add_submodule!(async_sink, oaasyncsink_rs, "async_sink", "oaAsyncSink_rs");
    add_submodule!(logging_gate, oalogginggate_rs, "logging_gate", "oaLoggingGate_rs");
    add_submodule!(safety_core, oasafetycore_rs, "safety_core", "oaSafetyCore_rs");
    add_submodule!(heartbeat_core, oaHeartbeatCore_rs, "heartbeat_core", "oaHeartbeatCore_rs");
    add_submodule!(clock_sync, oaclocksync_rs, "clock_sync", "oaClockSync_rs");
    add_submodule!(core_router, oacorerouter_rs, "core_router", "oaCoreRouter_rs");
    add_submodule!(ocp1, oaaes70core_rs, "aes70_ocp1", "oaAES70Core_rs");
    add_submodule!(tree, oaembertree_rs, "ember_tree", "oaEmberTree_rs");
    add_submodule!(mapper, oamidimapper_rs, "midi_mapper", "oaMidiMapper_rs");
    add_submodule!(engine, oamidiengine_rs, "midi_engine", "oaMidiEngine_rs");
    add_submodule!(router, oamqttmanager_rs, "mqtt_router", "oaMQTTManager_rs");
    add_submodule!(socket, oaosccore_rs, "osc_socket", "oaOSCCore_rs");
    add_submodule!(fast_api, oafastapi_rs, "fast_api", "oaFastAPI_rs");
    add_submodule!(codec, oast2138codec_rs, "smpte2138_codec", "oaST2138Codec_rs");
    add_submodule!(mib_cache, oaMIBCache_rs, "snmp_mib_cache", "oaMIBCache_rs");
    add_submodule!(agent, oasnmpagent_rs, "snmp_agent", "oaSNMPAgent_rs");
    add_submodule!(clock, oaptpclock_rs, "ptp_clock", "oaPTPClock_rs");
    add_submodule!(parser, oaptpparser_rs, "ptp_parser", "oaPtpParser_rs");
    add_submodule!(fast_directory, oaFastDir_rs, "fast_directory", "oaFastDir_rs");
    add_submodule!(layout_engine, oaLayoutEngine_rs, "layout_engine", "oaLayoutEngine_rs");
    add_submodule!(pattern_engine, apkaudio_patternengine_rs, "pattern_engine", "oaPatternEngine_rs");
    add_submodule!(geometry_math, oageometrymath_rs, "geometry_math", "oaGeometryMath_rs");
    add_submodule!(editor_state, apkaudio_editorstate_rs, "editor_state", "oaEditorState_rs");
    add_submodule!(hitbox_math, oaHitboxMath_rs, "hitbox_math", "oaHitboxMath_rs");
    add_submodule!(metering_engine, apkaudio_meteringengine_rs, "metering_engine", "oaMeteringEngine_rs");
    add_submodule!(cmdp_math, apkaudio_cmdpmath_rs, "cmdp_math", "oaCMDPMath_rs");
    add_submodule!(needle_engine, apkaudio_needleengine_rs, "needle_engine", "oaNeedleEngine_rs");
    add_submodule!(needle_geometry, apkaudio_needlegeometry_rs, "needle_geometry", "oaNeedleGeometry_rs");
    add_submodule!(procedural_art, apkaudio_proceduralart_rs, "procedural_art", "oaProceduralArt_rs");
    add_submodule!(rotary_core, apkaudio_rotarycore_rs, "rotary_core", "oaRotaryCore_rs");
    add_submodule!(fast_scanner, oafastscanner_rs, "fast_scanner", "oaFastScanner_rs");
    add_submodule!(blueprint_parser, oablueprintparser_rs, "blueprint_parser", "oaBlueprintParser_rs");
    add_submodule!(image_scaler, oaImageScaler_rs, "image_scaler", "oaImageScaler_rs");
    add_submodule!(time_series_database, oaTimeSeriesDatabase_rs, "time_series_database", "oaTimeSeriesDatabase_rs");
    add_submodule!(css_parser, oaCSSParser_rs, "css_parser", "oaStyle_rs");
    add_submodule!(csv_writer, oacsvwriter_rs, "csv_writer", "oaFileExportCSV_rs");
    add_submodule!(csv_parser, apkaudio_csvparser_rs, "csv_parser", "oaFileImportCSV_rs");
    add_submodule!(html_scraper, oahtmlscraper_rs, "html_scraper", "oaFileImportHTML_rs");
    add_submodule!(pdf_parser, oapdfparser_rs, "pdf_parser", "oaFileImportPDF_rs");
    add_submodule!(showfile_unpacker, oashowfileunpacker_rs, "showfile_unpacker", "oaFileImportShow_rs");
    add_submodule!(disk_flusher, oadiskflusher_rs, "disk_flusher", "oaDiskFlusher_rs");
    add_submodule!(task_pool, oataskpool_rs, "task_pool", "oaTaskPool_rs");
    add_submodule!(translator_core, oatranslatorcore_rs, "translator_core", "oaTranslatorCore_rs");
    add_submodule!(trie, oatrie_rs, "trie", "oaTrie_rs");
    add_submodule!(state_differ, oaStateDiffer_rs, "state_differ", "oaStateDiffer_rs");
    add_submodule!(markdown_compiler, oaMarkdownCompiler_rs, "markdown_compiler", "oaMarkdownCompiler_rs");
    add_submodule!(log_aligner, oalogaligner_rs, "log_aligner", "oaLogAligner_rs");
    add_submodule!(debug_toggler, oadebugtoggler_rs, "debug_toggler", "oaDebugToggler_rs");
    add_submodule!(log_processor, oalogprocessor_rs, "log_processor", "oaLogProcessor_rs");
    add_submodule!(manifest_gen, oamanifestgen_rs, "manifest_gen", "oaManifestGen_rs");

    Ok(())
}
