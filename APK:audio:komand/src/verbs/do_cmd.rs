// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! DO — execute: the verb with no argument.
//!
//! No widget value and no converter. The template goes out with its instance
//! constants substituted and nothing else, because `INST:NSEL <chan>;OUTP ON`
//! still has to know which slot it is turning on.
//!
//! The only verb that narrates its own failure to the browser as an error: a DO
//! produces no reading, so a command missing from the table is otherwise
//! indistinguishable from one that worked. It fires no readback either — there
//! is nothing to read back.

use rumqttc::AsyncClient;
use crate::config::Config;
use crate::models::IncomingMessage;
use crate::repository::KomandRepository;

/// Handles the DO (Execution) construct
pub async fn handle(client: &AsyncClient, config: &Config, msg: &IncomingMessage, repo: &KomandRepository) {
    let komand = msg.komand_handler.as_ref().unwrap();
    let _raw_val = msg.extra.get("value").or_else(|| msg.extra.get(&komand.input_name));
    eprintln!("   ⚙️ [KOMAND DO] Handling DO command: {}", komand.command);
    
    // The instance's own model wins — see verbs::target_model.
    let target_model = super::target_model(msg, komand);
    let target_model = target_model.as_str();
    let template = match repo.get_scpi_form(target_model, &komand.command, config.prefer_short_scpi) {
        Some(t) => t,
        None => {
            eprintln!("   ❌ [KOMAND DO] Command '{}' not found in KOMAND repository for model '{}'!", komand.command, target_model);
            // Said out loud in the browser too: a button that silently does
            // nothing is indistinguishable from one that worked.
            super::narrate(client, config, "error",
                format!("DO {} is not in {}'s command table — nothing sent", komand.command, target_model)).await;
            return;
        }
    };
    
    // No widget value on DO, but the instance constants still apply — an
    // `INST:NSEL <chan>;OUTP ON` must know which slot it is turning on.
    let scpi_string = super::apply_params(&template, komand);
    eprintln!("   📡 [KOMAND MQTT] ⮞ TX SCPI (Model: {}): {}", target_model, scpi_string);
    
    let payload = if let Some(cid) = msg.extra.get("full_id").and_then(|v| v.as_str()) {
        serde_json::json!({
            "correlation_id": cid,
            "command": scpi_string
        }).to_string()
    } else {
        scpi_string.clone()
    };

    super::dispatch(client, config, komand, &scpi_string, &payload, "DO").await;
}
