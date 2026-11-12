// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The three bench test stages, and the manager that steps them.
//!
//! Owns: the `TestOrchestrator` trait's lifecycle — one stage per measurement
//! discipline, each registered under the name it answers to from the GUI, each
//! stepped on the same pulse. Stage folders are numbered for the order they run
//! in: `1_Spectrum`, `2_Waveform`, `3_Audio`. (`4_Power` is retired, ROAD-3722:
//! it kept a fake master/link state no instrument stood behind; the Power page's
//! rows and controls are WEB.OsApi power_bench.py / bench_asker.py's.) That order is declared
//! twice — by the folder names and by the insertion order in
//! `TestOrchestratorManager::new()` below — and they must agree. Two folders
//! were numbered `4` until PLAN-131.02, so the numbering that implies an order
//! did not give one.
//!
//! A stage must not: block in `execute_step`. `step_all` runs every running
//! stage in turn on one thread, so a stage that waits stalls the others.
//! It must not own a broker connection either — it returns an
//! `OrchestratorStepResult` and the caller publishes.
//!
//! `#[path]` is how the numbered folders join the module tree: a Rust module
//! cannot be named `1_Spectrum`, so the folder keeps the order and the module
//! keeps the name. Renaming a folder means editing the attribute here.
//!
//! Topics are `APK.audio/System/Protocols/test-bench/Stage/<Stage>` (ROAD-3722):
//! under System/# because that is what a frame subscribes to — the old
//! `APK.audio/Tests/<Stage>` reached no page. Not under `test-bench/Device/`,
//! which is bench_asker's control filter and asks real units.

pub mod traits;

#[path = "../1_Spectrum/mod.rs"]
pub mod spectrum;

#[path = "../2_Waveform/mod.rs"]
pub mod waveform;

#[path = "../3_Audio/mod.rs"]
pub mod audio;

use std::collections::HashMap;
use serde_json::Value;

pub use traits::{GuiCommand, OrchestratorStepResult, TestOrchestrator};
pub use spectrum::SpectrumTestOrchestrator;
pub use waveform::WaveformTestOrchestrator;
pub use audio::AudioTestOrchestrator;

pub struct TestOrchestratorManager {
    pub orchestrators: HashMap<String, Box<dyn TestOrchestrator>>,
}

impl TestOrchestratorManager {
    pub fn new() -> Self {
        let mut map: HashMap<String, Box<dyn TestOrchestrator>> = HashMap::new();
        map.insert("Spectrum_Test".to_string(), Box::new(SpectrumTestOrchestrator::new()));
        map.insert("Waveform_Test".to_string(), Box::new(WaveformTestOrchestrator::new()));
        map.insert("Audio_Test".to_string(), Box::new(AudioTestOrchestrator::new()));

        Self { orchestrators: map }
    }

    pub fn initialize_all(&mut self) {
        for (name, orch) in self.orchestrators.iter_mut() {
            orch.initialize();
            println!("[TestOrchestratorManager] Initialized Rust Test Orchestrator: {}", name);
        }
    }

    pub fn dispatch_gui_command(&mut self, test_name: &str, topic: String, payload: Value) -> Option<Value> {
        if let Some(orch) = self.orchestrators.get_mut(test_name) {
            let cmd = GuiCommand { topic, payload };
            orch.handle_gui_command(cmd)
        } else {
            None
        }
    }

    pub fn step_all(&mut self) -> HashMap<String, OrchestratorStepResult> {
        let mut results = HashMap::new();
        for (name, orch) in self.orchestrators.iter_mut() {
            if orch.is_running() {
                results.insert(name.clone(), orch.execute_step());
            }
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The stages, in the order the folder numbers declare.
    fn stages() -> Vec<Box<dyn TestOrchestrator>> {
        vec![
            Box::new(SpectrumTestOrchestrator::new()),
            Box::new(WaveformTestOrchestrator::new()),
            Box::new(AudioTestOrchestrator::new()),
        ]
    }

    #[test]
    fn every_stage_registers_under_the_name_it_answers_to() {
        // The manager keys the map by a literal; the stage returns its own
        // name(). They were written twice and nothing compared them, so a typo
        // in either produced a stage that could never be addressed.
        let manager = TestOrchestratorManager::new();
        for stage in stages() {
            assert!(
                manager.orchestrators.contains_key(stage.name()),
                "stage {} is not registered under its own name",
                stage.name()
            );
        }
        assert_eq!(manager.orchestrators.len(), stages().len());
    }

    #[test]
    fn topic_prefixes_are_distinct_and_none_is_a_prefix_of_another() {
        // `handle_gui_command` dispatches on the topic. Two stages sharing a
        // root would both claim the same command.
        let prefixes: Vec<&str> = stages().iter().map(|s| s.topic_prefix()).collect();
        for (i, a) in prefixes.iter().enumerate() {
            for (j, b) in prefixes.iter().enumerate() {
                if i != j {
                    assert!(!b.starts_with(a), "{} is a prefix of {}", a, b);
                }
            }
        }
    }

    #[test]
    fn every_stage_publishes_under_the_declared_family() {
        // A frame hears Gui/# and System/# only (ROAD-3722), and test-bench/Device/
        // is bench_asker's control filter: a stage lives beside it, never in it.
        for stage in stages() {
            assert!(
                stage.topic_prefix().starts_with("APK.audio/System/Protocols/test-bench/Stage/"),
                "{} publishes on {}",
                stage.name(),
                stage.topic_prefix()
            );
        }
    }

    #[test]
    fn every_stage_initializes_and_starts_idle() {
        // initialize() returning false would leave the manager stepping a stage
        // that never configured itself; initialize_all() ignores the return.
        for mut stage in stages() {
            assert!(stage.initialize(), "{} failed to initialize", stage.name());
            assert!(
                !stage.is_running(),
                "{} is running before anything asked it to",
                stage.name()
            );
        }
    }

    #[test]
    fn step_all_skips_stages_that_are_not_running() {
        // Nothing has been started, so a step must produce no results at all.
        let mut manager = TestOrchestratorManager::new();
        manager.initialize_all();
        assert!(manager.step_all().is_empty());
    }

    #[test]
    fn a_command_for_an_unknown_stage_is_none_not_a_panic() {
        let mut manager = TestOrchestratorManager::new();
        manager.initialize_all();
        let result = manager.dispatch_gui_command(
            "No_Such_Test",
            "APK.audio/System/Protocols/test-bench/Stage/Nowhere/Thing".to_string(),
            serde_json::json!(1.0),
        );
        assert!(result.is_none());
    }
}
