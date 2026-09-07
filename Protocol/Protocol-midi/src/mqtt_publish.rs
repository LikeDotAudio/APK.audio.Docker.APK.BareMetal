// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use apkaudio_contracts::device_publish::{Register, Sighting};
use apkaudio_contracts::device_record::{
    DeviceRecordExtra, DeviceRecordExtraMidi, DeviceRecordExtraMidiDirection, DeviceRecordStatus,
};
use rumqttc::{Client, MqttOptions, QoS};
use std::time::Duration;

/// Publish the ports twice: as the retained attribute topics the Discovered
/// table draws, and as one DeviceRecord each for the registry.
///
/// A MIDI PORT IS A DEVICE HERE, AND THE CONTRACT SAYS SO. `DeviceRecord`
/// carries `extra.midi = {direction, portIndex}` — the schema was written with
/// this protocol in mind, and it is the only `extra` besides VISA's. One
/// interface presenting an in and an out is two ports, and they are addressed
/// separately, controlled separately and fail separately, so they are two rows
/// rather than one device with a hidden pair inside it.
///
/// IDENTITY IS THE PORT NAME, NOT `Dev{n}`. The index is enumeration order and
/// it moves the moment a class-compliant interface is unplugged — every port
/// after it would be renamed, and the registry would show the whole rack
/// changing because one cable came out. The name is what ALSA reports and what
/// a person recognises.
pub fn publish_devices_mqtt(broker_ip: &str, port: u16, base_topic: &str, inputs: Vec<String>, outputs: Vec<String>) -> Result<(), String> {
    let mut mqttoptions = MqttOptions::new("apkaudio-midi-scanner", broker_ip, port);
    mqttoptions.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        mqttoptions.set_credentials(username, password);
    }
    
    let (client, mut connection) = Client::new(mqttoptions, 10);
    
    std::thread::spawn(move || {
        apkaudio_contracts::broker_backoff::drain(
            "midi",
            connection.iter(),
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            |_| {},
        );
    });

    let mut count = 0;
    // This function is called once per scan from a fresh task, so the register
    // starts empty and every port it finds is news. It is here for the topic
    // derivation and the document shape, not to suppress anything.
    let mut discovered = Register::new();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    
    // Publish Inputs
    for (i, name) in inputs.iter().enumerate() {
        println!("     ✅ Identified & Published Input: {}", name);
        let topic_prefix = format!("{}/Input/Dev{}", base_topic.trim_end_matches('/'), i);
        let _ = client.publish(format!("{}/name", topic_prefix), QoS::AtLeastOnce, true, name.as_bytes());
        let _ = client.publish(format!("{}/type", topic_prefix), QoS::AtLeastOnce, true, "input".as_bytes());
        let _ = client.publish(format!("{}/Read", topic_prefix), QoS::AtLeastOnce, true, "");
        count += 3;
        publish_record(&client, &mut discovered, name, i, DeviceRecordExtraMidiDirection::Input, now_ms);
    }

    // Publish Outputs
    for (i, name) in outputs.iter().enumerate() {
        println!("     ✅ Identified & Published Output: {}", name);
        let topic_prefix = format!("{}/Output/Dev{}", base_topic.trim_end_matches('/'), i);
        let _ = client.publish(format!("{}/name", topic_prefix), QoS::AtLeastOnce, true, name.as_bytes());
        let _ = client.publish(format!("{}/type", topic_prefix), QoS::AtLeastOnce, true, "output".as_bytes());
        let _ = client.publish(format!("{}/Write", topic_prefix), QoS::AtLeastOnce, true, "");
        count += 3;
        publish_record(&client, &mut discovered, name, i, DeviceRecordExtraMidiDirection::Output, now_ms);
    }

    println!("   📡 [MIDI AGENT] Published {} attributes to {}", count, base_topic);
    
    // allow a brief moment for flush before dropping client
    std::thread::sleep(Duration::from_millis(500));
    Ok(())
}

/// One MIDI port, as the document the NMOS bridge reads.
///
/// The class carries the direction word on purpose: `element.rs::KEYWORDS`
/// infers which way a discovered thing faces from the class string, and a MIDI
/// input is a thing this bench RECEIVES from — so it earns a Sender on the
/// bridge side, and an output earns a Receiver. Saying just "MIDI Port" would
/// leave the one fact the protocol is certain about on the floor.
fn publish_record(
    client: &Client,
    discovered: &mut Register,
    name: &str,
    port_index: usize,
    direction: DeviceRecordExtraMidiDirection,
    now_ms: i64,
) {
    let is_input = matches!(direction, DeviceRecordExtraMidiDirection::Input);
    let sighting = Sighting::new("midi", name)
        .class(if is_input { "MIDI Source" } else { "MIDI Destination" })
        .made_by("-", name)
        .notes(if is_input { "MIDI input port" } else { "MIDI output port" })
        .status(DeviceRecordStatus::Identified)
        .extra(DeviceRecordExtra {
            midi: Some(DeviceRecordExtraMidi {
                direction,
                port_index: port_index as i64,
            }),
            visa: None,
        });
    match discovered.observe(&sighting, now_ms) {
        Ok(Some(publication)) => {
            let _ = client.publish(
                publication.topic,
                QoS::AtLeastOnce,
                true,
                publication.payload.into_bytes(),
            );
        }
        Ok(None) => {}
        Err(e) => eprintln!("   ⚠️  [MIDI] {name} not published as a DeviceRecord: {e}"),
    }
}
