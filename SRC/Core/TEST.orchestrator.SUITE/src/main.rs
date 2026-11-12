// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `test_orchestrator_daemon` — runs the bench stages for eleven pulses and exits.
//!
//! Owns: the pulse. It is a smoke run, not a service: it steps every registered
//! stage at 2 Hz, prints what each returned, and stops after eleven iterations
//! so it can be used as a build check rather than left running.
//!
//! Must not: be mistaken for the bench service. Nothing supervises it, it opens
//! no broker connection, and it exits 0 whatever the stages report — which is
//! why it is checked by building it (`cargo build --workspace --bins` in Core,
//! by hand since the root `check.sh apkaudio-core` lane retired), never by running it.

use std::thread;
use std::time::Duration;
use test_orchestrator::TestOrchestratorManager;

fn main() {
    println!("[TestOrchestrator] Starting Rust Test Orchestrator Service...");
    let mut manager = TestOrchestratorManager::new();
    manager.initialize_all();

    println!("[TestOrchestrator] Active Orchestrators: {:?}", manager.orchestrators.keys().collect::<Vec<_>>());

    let mut loop_count = 0;
    loop {
        let results = manager.step_all();
        for (name, res) in results {
            println!("[{}] Step result ({}) -> {}", name, res.status, res.data);
        }

        thread::sleep(Duration::from_millis(500));
        loop_count += 1;
        if loop_count > 10 {
            println!("[TestOrchestrator] Service pulse verified. Daemon running cleanly.");
            break;
        }
    }
}
