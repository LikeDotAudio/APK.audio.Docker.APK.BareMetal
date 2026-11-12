// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The contract every bench test stage implements.
//!
//! Owns: the four types the manager and the GUI both speak — the trait, the
//! command coming in, the step result going out. Nothing here knows about a
//! broker, a topic wildcard or a display.
//!
//! A `GuiCommand` carries the full topic, not a suffix: a stage that rebuilt
//! the topic from its own `topic_prefix()` would answer commands addressed to
//! another stage the moment two prefixes shared a root.
//!
//! `OrchestratorStepResult.status` is a free string on purpose — the stages
//! disagree about what their statuses are, and narrowing it to an enum is a
//! change to every stage at once.
//!
//! Must not: grow a method that returns a `Result` the manager ignores.
//! `step_all` has no error channel; a stage reports failure in its own status.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuiCommand {
    pub topic: String,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrchestratorStepResult {
    pub status: String,
    pub data: serde_json::Value,
}

pub trait TestOrchestrator: Send + Sync {
    fn name(&self) -> &'static str;
    fn topic_prefix(&self) -> &'static str;
    fn initialize(&mut self) -> bool;
    fn handle_gui_command(&mut self, cmd: GuiCommand) -> Option<serde_json::Value>;
    fn execute_step(&mut self) -> OrchestratorStepResult;
    fn is_running(&self) -> bool;
}
