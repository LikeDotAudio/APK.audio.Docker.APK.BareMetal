// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! What is following the clock, and how it survives this process ending.
//!
//! OWNS the live map of armed controls, the intents restored off the bus at
//! connect, and the rule that decides whether a restored intent is still what
//! the operator wants. It holds no MQTT client and sends no SCPI: `mqtt.rs`
//! subscribes, publishes and fires; `time_of_day.rs` owns the vocabulary and
//! the clock; this decides who is due and who may come back.
//!
//! WHY A RESTORE NEEDS A VETO. The ledger is the AGENT's record. The tick
//! boxes are the OPERATOR's, retained on `<topic>/Tick/<tier>` — their own
//! topics, bound to no `komand_handler`, which is why KOMAND may read them
//! without the retained-command question arising at all. The two can disagree
//! exactly once: the operator unticks while the agent is down, the arming word
//! goes out non-retained and is lost, and the ledger comes back saying armed.
//! Restoring on the ledger alone would put an instrument back on the clock
//! after somebody took it off, which is the reported defect with its sign
//! flipped. So the boxes veto, and ABSENCE OF BOXES IS NOT A VETO — the
//! nineteenth frequency preset arms with a bare `tod` and has no tick boxes at
//! all, so a veto needs positive evidence of unticking rather than an absence
//! of evidence of ticking.

use crate::models::IncomingMessage;
use crate::time_of_day::{read_arm, Arm, Tier};
use apkaudio_contracts::komand_clock::{ArmedLedger, ClockArm};
use std::collections::HashMap;

/// How long to let the broker's retained replay land before deciding whether a
/// restored arm is still wanted.
///
/// THE VETO NEEDS A COMPLETE VIEW OR IT IS A COIN TOSS. A control has four tick
/// boxes, each retained on its own topic, and they arrive from the broker in no
/// order at all beside the ledger itself. Asking *is any box ticked* halfway
/// through that burst can see one `false` and none of the `true`s — and would
/// then drop an arm the operator never touched, which is the reported defect
/// wearing the opposite sign. So the intents are taken at connect and SETTLED
/// once, after the flood.
///
/// Three seconds: long enough for a retained `APK.audio/Gui/#` replay of a few
/// thousand messages on a broker beside the agent, short enough that a
/// generator is not visibly stale before it comes back. It is a settle window
/// and not a poll — nothing repeats on it.
pub const RESTORE_SETTLE: std::time::Duration = std::time::Duration::from_secs(3);

/// The leaf a `ClockSync` tick box publishes its retained boolean under —
/// `<control topic>/Tick/<tier id>`.
///
/// THE ONE STRING THIS MODULE SHARES WITH THE WIDGET, and it is deliberately
/// the only one: the tier ids below it (`second`, `minute`, `quarter`, `hour`)
/// and the rule that the finest ticked tier wins are the widget's, and a copy
/// of them here would be a fifth statement of a vocabulary that already has
/// four and a lane holding them together. This asks one question — *is ANY box
/// under this control still ticked* — which needs the prefix and nothing else.
/// `check.sh clocksync` holds it to `ClockSync.jsx`.
pub const TICK_LEAF: &str = "Tick";

/// One armed control: which tier it speaks on, the interval it last spoke in,
/// and the message that armed it — replayed with a fresh value on every fire.
pub struct ArmedControl {
    tier: Tier,
    slot: i64,
    msg: IncomingMessage,
}

/// What to do with an arm read back off the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restore {
    /// Re-arm it and put the clock back on the instrument.
    Rearm(Tier),
    /// The operator took this control off the clock while the agent was down.
    /// Drop the intent, send nothing, and let the next ledger publish clear it.
    Unticked,
    /// A word this agent does not accept. The vocabulary moved under a ledger
    /// an older build wrote; refusing is what `read_arm` already does to a
    /// widget publishing a word the agent never learned.
    UnknownWord,
}

/// Is any tick box under this control still ticked?
///
/// `None` when the control has no tick boxes on the bus at all — no opinion,
/// which is not the same as unticked and must not be read as one.
///
/// The truthiness test is `is_truthy_trigger`'s, the agent's one reader of a
/// two-state payload, and not a second list beside it: a broker really does
/// retain a bare `on`, and the widget's own `oaClockTicked` reads exactly those
/// words (PLAN-11.04, PLAN-727.01).
pub fn any_box_ticked<'a, I>(topic: &str, gui_values: I) -> Option<bool>
where
    I: IntoIterator<Item = (&'a String, &'a serde_json::Value)>,
{
    ticked_leaves(topic, gui_values).map(|on| !on.is_empty())
}

/// WHICH TIER THE BOXES ARE ASKING FOR — the finest one that is ticked.
///
/// `None` when the control has no tick boxes on the bus, when every box is
/// clear, and when the only ticked leaves are not tiers this build knows. The
/// last of those is the same refusal `read_arm` makes of a word it never
/// learned, taken one layer earlier: guessing a tier from a leaf spelled by a
/// newer widget would arm an instrument on a boundary nobody asked for.
///
/// THE RANKING IS `Tier::ALL`'s ORDER and not a number here, so there is one
/// place to get it wrong rather than two. `armFor` in `ClockSync.jsx` is the
/// same reduction over the same set; `check.sh clocksync` holds the two to each
/// other.
pub fn finest_ticked_tier<'a, I>(topic: &str, gui_values: I) -> Option<Tier>
where
    I: IntoIterator<Item = (&'a String, &'a serde_json::Value)>,
{
    let on = ticked_leaves(topic, gui_values)?;
    Tier::ALL.into_iter().find(|tier| on.iter().any(|leaf| *leaf == tier.id()))
}

/// The leaves of this control's ticked boxes, or `None` when it has no boxes.
///
/// The empty vector and `None` are DIFFERENT ANSWERS and both callers depend on
/// it: every box clear is a veto, and no boxes at all is no opinion — the
/// nineteenth frequency preset arms with a bare `tod` and publishes none.
fn ticked_leaves<'a, I>(topic: &str, gui_values: I) -> Option<Vec<&'a str>>
where
    I: IntoIterator<Item = (&'a String, &'a serde_json::Value)>,
{
    let prefix = format!("{topic}/{TICK_LEAF}/");
    let mut seen = false;
    let mut on = Vec::new();
    for (t, v) in gui_values {
        let Some(leaf) = t.strip_prefix(&prefix) else { continue };
        if leaf.is_empty() || leaf.contains('/') {
            continue;
        }
        seen = true;
        if crate::mqtt::is_truthy_trigger(v) {
            on.push(leaf);
        }
    }
    if seen {
        Some(on)
    } else {
        None
    }
}

/// The whole restore decision, as one pure function so it can be tested
/// without a broker, a browser or an instrument.
pub fn verdict(word: &str, boxes_ticked: Option<bool>) -> Restore {
    match read_arm(word) {
        Some(Arm::On(tier)) => match boxes_ticked {
            // Boxes exist and every one of them is clear: the operator
            // unticked while this agent was not listening.
            Some(false) => Restore::Unticked,
            // Ticked, or no boxes at all — nothing contradicts the ledger.
            _ => Restore::Rearm(tier),
        },
        // `tod:off` in a ledger is a document that disagrees with itself: the
        // agent only ever writes armed controls into it. Treated as unticked
        // rather than as an error, which is the same outcome and no panic.
        Some(Arm::Off) => Restore::Unticked,
        None => Restore::UnknownWord,
    }
}

/// The agent's live arming state plus whatever it read back off the bus and
/// has not been able to act on yet.
#[derive(Default)]
pub struct ClockLedger {
    /// Armed and ticking, keyed by the GUI topic that armed it.
    armed: HashMap<String, ArmedControl>,
    /// Read off the retained ledger and not yet restorable — the handler for
    /// the topic has not arrived and the entry carried no snapshot of it.
    /// Kept rather than dropped: a browser opening the panel later publishes
    /// the config, and the arm comes back then.
    pending: HashMap<String, ClockArm>,
}

impl ClockLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Is there anything to tick for? An idle agent has no business waking
    /// once a second.
    pub fn is_idle(&self) -> bool {
        self.armed.is_empty()
    }

    pub fn armed_count(&self) -> usize {
        self.armed.len()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// Arm a control, or move one that is already armed onto a new tier.
    pub fn arm(&mut self, topic: &str, tier: Tier, now_micro_hz: i64, msg: IncomingMessage) {
        self.pending.remove(topic);
        self.armed.insert(
            topic.to_string(),
            ArmedControl { tier, slot: tier.slot(now_micro_hz), msg },
        );
    }

    /// Stop a control following the clock. True when it actually was.
    pub fn disarm(&mut self, topic: &str) -> bool {
        let was_pending = self.pending.remove(topic).is_some();
        self.armed.remove(topic).is_some() || was_pending
    }

    /// Every armed control whose tier has turned over since it last spoke.
    ///
    /// The slot is advanced here rather than by the caller, so a control cannot
    /// be handed back twice for one boundary. A tier fires on a CHANGE of slot
    /// and not on a boundary instant: the agent's 1 Hz interval is free-running
    /// rather than phase-locked, and testing for the instant would miss a
    /// 15-minute boundary the first time the two drifted past each other.
    pub fn due(&mut self, now_micro_hz: i64) -> Vec<IncomingMessage> {
        let mut out = Vec::new();
        for entry in self.armed.values_mut() {
            let slot = entry.tier.slot(now_micro_hz);
            if slot == entry.slot {
                continue;
            }
            entry.slot = slot;
            out.push(entry.msg.clone());
        }
        out
    }

    /// The retained document to publish for whatever is armed now. Empty
    /// clears the topic; the contract owns both that and the retain flag.
    pub fn publication(&self) -> (String, Vec<u8>, bool) {
        ArmedLedger::of(self.armed.iter().map(|(topic, entry)| {
            ClockArm::carrying(
                topic,
                entry.tier.word(),
                serde_json::to_value(&entry.msg).unwrap_or(serde_json::Value::Null),
            )
        }))
        .publication()
    }

    /// Take a ledger read off the bus. Entries for controls this agent has
    /// already armed are dropped: a reconnect replays the retained document,
    /// and re-arming what is already ticking would re-fire at the instrument
    /// every time the broker hiccuped.
    pub fn adopt(&mut self, arms: Vec<ClockArm>) -> usize {
        let mut taken = 0;
        for arm in arms {
            if self.armed.contains_key(&arm.topic) {
                continue;
            }
            self.pending.insert(arm.topic.clone(), arm);
            taken += 1;
        }
        taken
    }

    /// Take the intents the LEDGER cannot carry: a box ticked while this agent
    /// was not running.
    ///
    /// THE SYMMETRIC HALF OF PLAN-736.01, and the one nobody had said out loud.
    /// The arming word is published NON-retained — it has to be, because KOMAND
    /// refuses a retained value on a bound topic as state rather than a command
    /// — so a tick made while this process was down was shouted at nobody. The
    /// box is retained and comes back ticked; the ledger has no entry for that
    /// control, because the agent that would have written one was not there.
    /// The result is the exact face of the reported defect reached by the other
    /// road: a ticked box over a generator that is not following the clock, and
    /// an instrument emitting a perfectly valid frequency that has stopped
    /// changing.
    ///
    /// A CONFIG IS REQUIRED AND A LEDGER ENTRY IS DISQUALIFYING. Without a
    /// config this agent does not know which instrument the box is about, and a
    /// pending intent it can never resolve is a leak; with a ledger entry the
    /// restore path already owns the decision, and `verdict` is where the
    /// operator's boxes get their VETO rather than a second vote.
    ///
    /// IT READS THE BOXES AND NEVER THE CONTROL'S OWN RETAINED VALUE. The
    /// boxes are bound to no `komand_handler`, which is why they may be read at
    /// all; the control's own topic carries commands, and reading a retained
    /// one — even only to disagree with it — is the rule this whole agent is
    /// built around.
    ///
    /// Called ONCE per connect, after the retained flood has settled, for the
    /// reason `RESTORE_SETTLE` gives: half the boxes is a coin toss.
    pub fn adopt_ticked_boxes(
        &mut self,
        topic_configs: &HashMap<String, crate::models::KomandHandler>,
        topic_values: &HashMap<String, serde_json::Value>,
    ) -> usize {
        let marker = format!("/{TICK_LEAF}/");
        // The controls that have boxes at all, derived from the retained values
        // rather than from a list: a panel this agent has never seen still
        // publishes its boxes, and a list would have to be kept in step with
        // every frame in the tree.
        let mut controls: Vec<&str> = Vec::new();
        for topic in topic_values.keys() {
            let Some(cut) = topic.rfind(&marker) else { continue };
            let leaf = &topic[cut + marker.len()..];
            if leaf.is_empty() || leaf.contains('/') || cut == 0 {
                continue;
            }
            let base = &topic[..cut];
            if !controls.contains(&base) {
                controls.push(base);
            }
        }
        let mut taken = 0;
        for base in controls {
            if self.armed.contains_key(base) || self.pending.contains_key(base) {
                continue;
            }
            if !topic_configs.contains_key(base) {
                continue;
            }
            let Some(tier) = finest_ticked_tier(base, topic_values.iter()) else { continue };
            self.pending.insert(base.to_string(), ClockArm::new(base, tier.word()));
            taken += 1;
        }
        taken
    }

    /// The intents still waiting, as owned clones — the caller needs the map
    /// mutable while it resolves them.
    pub fn awaiting(&self) -> Vec<ClockArm> {
        self.pending.values().cloned().collect()
    }

    /// Give up on an intent: vetoed by the tick boxes, or carrying a word this
    /// agent does not accept.
    pub fn abandon(&mut self, topic: &str) -> bool {
        self.pending.remove(topic).is_some()
    }
}

/// Write down what is armed, retained, so this process ending does not undo it.
///
/// Called on EVERY change and never on a timer: the document is small, the
/// broker keeps the last one, and a ledger republished on a schedule would be
/// a second thing that can be stale. The topic and the retain flag are the
/// contract's — an empty ledger clears the topic rather than leaving a
/// document standing that describes a generator nobody put on the clock.
pub async fn publish_armed_ledger(client: &rumqttc::AsyncClient, clocks: &ClockLedger) {
    let (topic, bytes, retain) = clocks.publication();
    let n = clocks.armed_count();
    // QoS 1, not 0: this is the record that survives the process, and losing
    // the write that clears it leaves the bus asserting an arm nobody holds.
    if client.publish(&topic, rumqttc::QoS::AtLeastOnce, retain, bytes).await.is_err() {
        eprintln!("   ⚠️  [KOMAND TIME] could not write the armed ledger to {topic} — \
                   the broker is down or reconnecting; the next change rewrites it");
        return;
    }
    if n == 0 {
        eprintln!("   🕰️  [KOMAND TIME] nothing is following the clock — {topic} cleared");
    } else {
        eprintln!("   🕰️  [KOMAND TIME] {n} control(s) following the clock, written to {topic}");
    }
}

/// Put every restorable intent back on the instrument it came from.
///
/// Returns true when the ledger changed and must be rewritten. Cheap and
/// idempotent: on a bench where nothing was armed there is nothing pending and
/// this returns on the first line.
///
/// THE ORDER THINGS ARRIVE IN IS NOT KNOWN, which is why this is called from
/// three places rather than once at connect. The retained ledger, the retained
/// tick boxes and a panel's `/config` all land in whatever order the broker
/// sends them, and a panel that is not open publishes no config at all — so an
/// intent that cannot be resolved yet WAITS rather than being dropped, and a
/// browser opening the panel an hour later completes it.
pub async fn restore_armed_clocks(
    client: &rumqttc::AsyncClient,
    config: &crate::config::Config,
    repo: &crate::repository::KomandRepository,
    clock: &crate::time_of_day::Clock,
    clocks: &mut ClockLedger,
    topic_configs: &HashMap<String, crate::models::KomandHandler>,
    topic_values: &HashMap<String, serde_json::Value>,
) -> bool {
    if clocks.pending_count() == 0 {
        return false;
    }
    let mut changed = false;
    for arm in clocks.awaiting() {
        let ticked = any_box_ticked(&arm.topic, topic_values.iter());
        let tier = match verdict(&arm.word, ticked) {
            Restore::Rearm(tier) => tier,
            // THE OPERATOR'S BOXES OUTRANK THE AGENT'S LEDGER. Unticking while
            // this agent was down published an arming word non-retained, which
            // is gone; the retained boxes are what the operator can still see.
            Restore::Unticked => {
                eprintln!("   🕰️  [KOMAND TIME] {} was armed '{}' before the restart and its \
                           tick boxes are all clear now — not re-arming",
                          arm.topic, arm.word);
                changed |= clocks.abandon(&arm.topic);
                continue;
            }
            Restore::UnknownWord => {
                eprintln!("   🕰️  [KOMAND TIME] {} was armed '{}', which this build does not \
                           accept — not re-arming",
                          arm.topic, arm.word);
                changed |= clocks.abandon(&arm.topic);
                continue;
            }
        };

        // A LIVE CONFIG BEATS THE SNAPSHOT. The ledger's copy was written
        // before the restart; a `/config` cached since is what the panel says
        // about the control today, target and model included.
        let mut msg: crate::models::IncomingMessage =
            match serde_json::from_value(arm.message.clone()) {
                Ok(m) => m,
                // No snapshot, or one this build cannot read. A live config can
                // still supply everything except the arming envelope, so an
                // empty one is built around it below.
                Err(_) => crate::models::IncomingMessage {
                    handler: String::new(),
                    komand_handler: None,
                    model: None,
                    device: None,
                    extra: serde_json::json!({ "value": arm.word.clone() }),
                },
            };
        if let Some(live) = topic_configs.get(&arm.topic) {
            msg.model = live.model.clone();
            msg.device = live.model.clone();
            msg.komand_handler = Some(live.clone());
        }
        let Some(handler) = msg.komand_handler.clone() else {
            // Nothing on this bench knows what instrument this control drives
            // yet. Left pending on purpose — see the header.
            continue;
        };

        // THE SAME REFUSAL THE ARMING WRITE MAKES, made again on the way back.
        // `tod` on an amplitude control has no answer, and a ledger is not a
        // way round a rule the operator could not get round.
        if clock.value_for_input(&handler.input_name).is_none() {
            eprintln!("   🕰️  [KOMAND TIME] {} was armed on input '{}' — the clock has \
                       nothing to say to that input; refused",
                      arm.topic, handler.input_name);
            changed |= clocks.abandon(&arm.topic);
            continue;
        }

        // WITH ITS READBACK, like the arming write and for the same reason: the
        // panel gets one honest answer about what actually stuck. And it FIRES
        // rather than waiting for the next boundary — an hour-tier control that
        // came back silent would be a ticked box over a stale tone, which is
        // the defect this whole path exists to end.
        // IT DOES NOT NAME A SOURCE, because it now has two. An intent reaches
        // here off the retained ledger OR off a tick box made while this agent
        // was down and named in no ledger at all (PLAN-810.01); the line that
        // adopted it already said which, and a restore line asserting "from the
        // ledger" was wrong for half of them.
        eprintln!("   🕰️  [KOMAND TIME] {} is following the clock again every {} on '{}' — \
                   restored at connect, without anybody touching the box",
                  arm.topic, tier.word(), handler.input_name);
        crate::mqtt::send_time_of_day(client, config, repo, clock, &msg, true).await;
        clocks.arm(&arm.topic, tier, clock.micro_hz(), msg);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(word: &str) -> IncomingMessage {
        IncomingMessage {
            handler: String::new(),
            komand_handler: None,
            model: None,
            device: None,
            extra: serde_json::json!({ "value": word }),
        }
    }

    /// The whole point: what was armed is on the bus, retained, and reads back.
    #[test]
    fn what_is_armed_survives_being_written_down_and_read_again() {
        let mut ledger = ClockLedger::new();
        ledger.arm("APK.audio/Gui/Bench/Gen1/Freq", Tier::Hour, 0, msg("tod:1h"));
        let (topic, bytes, retain) = ledger.publication();
        assert_eq!(topic, "APK.audio/Komand/Clock/Armed");
        assert!(retain);

        let mut restarted = ClockLedger::new();
        assert_eq!(restarted.adopt(ArmedLedger::read(&bytes)), 1);
        assert_eq!(restarted.pending_count(), 1);
        assert_eq!(restarted.awaiting()[0].word, "tod:1h");
    }

    /// THE LOAD-BEARING ROUND TRIP: the write that armed the control has to come
    /// back as the same write, or a restore sends an instrument something other
    /// than what the operator armed. `extra` is flattened on the wire and the
    /// folded sibling `Input/*` arguments live in it, so this is where a
    /// serialisation change would show as a generator answering with no
    /// amplitude.
    #[test]
    fn the_arming_write_comes_back_the_same_write() {
        let mut ledger = ClockLedger::new();
        let armed = IncomingMessage {
            handler: String::new(),
            komand_handler: Some(crate::models::KomandHandler {
                enable: true,
                komand_type: "set".to_string(),
                sub_path: String::new(),
                command: "Set_Frequency".to_string(),
                input_name: "freq".to_string(),
                converter: "khz_to_hz".to_string(),
                readback: "Get_Frequency".to_string(),
                target: Some("APK.audio/System/Protocols/visa/Device/GEN/33500B/Dev1/Write".to_string()),
                model: Some("33500B".to_string()),
                params: Default::default(),
            }),
            model: Some("33500B".to_string()),
            device: Some("33500B".to_string()),
            extra: serde_json::json!({ "value": "tod:1h", "amp": 2, "offset": 0 }),
        };
        ledger.arm("APK.audio/Gui/Bench/Gen1/Freq", Tier::Hour, 0, armed.clone());

        let arms = ArmedLedger::read(&ledger.publication().1);
        let back: IncomingMessage = serde_json::from_value(arms[0].message.clone())
            .expect("the snapshot must deserialise back into the write that armed the control");
        let handler = back.komand_handler.expect("the handler survives the ledger");
        assert_eq!(handler.command, "Set_Frequency");
        assert_eq!(handler.input_name, "freq");
        assert_eq!(handler.target.as_deref(), Some(
            "APK.audio/System/Protocols/visa/Device/GEN/33500B/Dev1/Write"));
        assert_eq!(handler.readback, "Get_Frequency");
        // The folded sibling arguments come back too, or the restored write
        // fills fewer placeholders than the one that armed it.
        assert_eq!(back.extra["amp"], 2);
        assert_eq!(back.extra["offset"], 0);
    }

    /// Nothing armed CLEARS the topic rather than leaving a document standing
    /// that describes a generator nobody put on the clock.
    #[test]
    fn disarming_the_last_control_clears_the_ledger() {
        let mut ledger = ClockLedger::new();
        ledger.arm("APK.audio/Gui/a", Tier::Second, 0, msg("tod:1s"));
        assert!(!ledger.publication().1.is_empty());
        assert!(ledger.disarm("APK.audio/Gui/a"));
        assert!(ledger.publication().1.is_empty(), "an empty ledger must clear the topic");
    }

    /// A reconnect replays the retained ledger. Re-adopting what is already
    /// ticking would re-fire at the instrument on every broker hiccup.
    #[test]
    fn a_replayed_ledger_does_not_re_arm_what_is_already_armed() {
        let mut ledger = ClockLedger::new();
        ledger.arm("APK.audio/Gui/a", Tier::Second, 0, msg("tod:1s"));
        let arms = ArmedLedger::read(&ledger.publication().1);
        assert_eq!(ledger.adopt(arms), 0);
        assert_eq!(ledger.pending_count(), 0);
    }

    /// The defect, as a test: a tier that has turned over speaks, one that has
    /// not stays quiet, and neither speaks twice for one boundary.
    #[test]
    fn a_tier_fires_on_a_change_of_slot_and_never_twice_for_one() {
        let mut ledger = ClockLedger::new();
        // 13:49:33.500 as the encoded quantity the clock hands out.
        let at = 13_049_033_500i64;
        ledger.arm("APK.audio/Gui/a", Tier::Minute, at, msg("tod:1m"));
        assert!(ledger.due(at).is_empty(), "the arming write already spoke for this slot");
        assert!(ledger.due(at + 1_000).is_empty(), "one second later is the same minute");
        assert_eq!(ledger.due(13_050_000_000).len(), 1, "13:50:00 is a new minute");
        assert!(ledger.due(13_050_001_000).is_empty(), "and it does not speak again for it");
    }

    /// The veto. The operator unticked while the agent was down; the arming
    /// word went out non-retained and was lost; the ledger still says armed.
    #[test]
    fn every_box_clear_vetoes_the_restore() {
        assert_eq!(verdict("tod:1s", Some(false)), Restore::Unticked);
    }

    #[test]
    fn a_box_still_ticked_restores_the_arm() {
        assert_eq!(verdict("tod:15m", Some(true)), Restore::Rearm(Tier::Quarter));
    }

    /// ABSENCE OF BOXES IS NOT A VETO. The nineteenth frequency preset arms
    /// with a bare `tod` and publishes no tick box at all; reading that silence
    /// as unticked would make the ledger useless to every panel but one.
    #[test]
    fn a_control_with_no_tick_boxes_is_restored_not_vetoed() {
        assert_eq!(verdict("tod", None), Restore::Rearm(Tier::Second));
    }

    /// A word this build does not accept must be refused rather than guessed
    /// at — the same answer `read_arm` gives a widget that publishes one.
    #[test]
    fn a_word_outside_the_vocabulary_is_refused() {
        assert_eq!(verdict("tod:5m", Some(true)), Restore::UnknownWord);
        assert_eq!(verdict("1000", Some(true)), Restore::UnknownWord);
    }

    /// `tod:off` in a ledger is a document disagreeing with itself — the agent
    /// only ever writes armed controls into one. Not a panic, and not an arm.
    #[test]
    fn a_disarming_word_in_the_ledger_restores_nothing() {
        assert_eq!(verdict("tod:off", None), Restore::Unticked);
    }

    /// The boxes are read by prefix, one level deep, and a neighbouring control
    /// whose topic merely starts the same way is not this control's evidence.
    #[test]
    fn the_boxes_are_this_controls_own_and_one_level_deep() {
        let t = |s: &str| s.to_string();
        let on = serde_json::json!(true);
        let off = serde_json::json!(false);

        let values = [
            (t("APK.audio/Gui/Gen1/Freq/Tick/second"), off.clone()),
            (t("APK.audio/Gui/Gen1/Freq/Tick/hour"), on.clone()),
        ];
        let borrowed: Vec<(&String, &serde_json::Value)> = values.iter().map(|(k, v)| (k, v)).collect();
        assert_eq!(any_box_ticked("APK.audio/Gui/Gen1/Freq", borrowed.clone()), Some(true));

        // A sibling's boxes are not this control's.
        assert_eq!(any_box_ticked("APK.audio/Gui/Gen1/Amp", borrowed.clone()), None);

        // Anything deeper than one leaf is not a tick box.
        let deep = [(t("APK.audio/Gui/Gen1/Freq/Tick/second/extra"), on.clone())];
        let deep: Vec<(&String, &serde_json::Value)> = deep.iter().map(|(k, v)| (k, v)).collect();
        assert_eq!(any_box_ticked("APK.audio/Gui/Gen1/Freq", deep), None);
    }

    fn handler() -> crate::models::KomandHandler {
        crate::models::KomandHandler {
            enable: true,
            komand_type: "set".to_string(),
            sub_path: String::new(),
            command: "Set_Frequency".to_string(),
            input_name: "freq".to_string(),
            converter: "khz_to_hz".to_string(),
            readback: "Get_Frequency".to_string(),
            target: None,
            model: None,
            params: Default::default(),
        }
    }

    fn values(pairs: &[(&str, serde_json::Value)]) -> HashMap<String, serde_json::Value> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    /// THE FINEST TICKED TIER WINS, which is `armFor`'s rule stated on this
    /// side. A control meant to move every second is not also standing still
    /// for an hour.
    #[test]
    fn the_finest_ticked_box_is_the_tier_that_wins() {
        let v = values(&[
            ("APK.audio/Gui/a/Tick/hour", serde_json::json!(true)),
            ("APK.audio/Gui/a/Tick/quarter", serde_json::json!(true)),
            ("APK.audio/Gui/a/Tick/second", serde_json::json!(false)),
        ]);
        assert_eq!(finest_ticked_tier("APK.audio/Gui/a", v.iter()), Some(Tier::Quarter));
    }

    /// Every box clear is not a tier, and neither is no boxes at all — the two
    /// differ for `any_box_ticked`'s veto and agree here.
    #[test]
    fn no_ticked_box_asks_for_no_tier() {
        let clear = values(&[("APK.audio/Gui/a/Tick/hour", serde_json::json!(false))]);
        assert_eq!(finest_ticked_tier("APK.audio/Gui/a", clear.iter()), None);
        assert_eq!(finest_ticked_tier("APK.audio/Gui/a", HashMap::new().iter()), None);
    }

    /// A leaf this build does not know is refused rather than guessed at — the
    /// same answer `read_arm` gives a word it never learned.
    #[test]
    fn a_box_under_a_tier_this_build_never_learned_arms_nothing() {
        let v = values(&[("APK.audio/Gui/a/Tick/fortnight", serde_json::json!(true))]);
        assert_eq!(finest_ticked_tier("APK.audio/Gui/a", v.iter()), None);
    }

    /// THE WHOLE PLAN, AS A TEST. The operator ticked a box while the agent was
    /// down: the arming word went out non-retained and was lost, the retained
    /// box came back ticked, and the ledger has no entry at all for the control
    /// because the agent that would have written one was not there.
    #[test]
    fn a_box_ticked_while_the_agent_was_down_becomes_a_pending_arm() {
        let mut ledger = ClockLedger::new();
        let configs: HashMap<String, crate::models::KomandHandler> =
            [("APK.audio/Gui/Gen1/Freq".to_string(), handler())].into_iter().collect();
        let v = values(&[
            ("APK.audio/Gui/Gen1/Freq/Tick/minute", serde_json::json!(true)),
            ("APK.audio/Gui/Gen1/Freq/Tick/second", serde_json::json!(false)),
        ]);

        assert_eq!(ledger.adopt_ticked_boxes(&configs, &v), 1);
        assert_eq!(ledger.awaiting()[0].word, "tod:1m");
        // And the intent it produced survives the veto it is about to be asked
        // for: the boxes that made it are the boxes that judge it.
        assert_eq!(verdict("tod:1m", any_box_ticked("APK.audio/Gui/Gen1/Freq", v.iter())),
                   Restore::Rearm(Tier::Minute));
    }

    /// NO CONFIG, NO INTENT. Without one this agent does not know which
    /// instrument the box is about, and a pending entry it can never resolve is
    /// a leak rather than a restore.
    #[test]
    fn a_ticked_box_with_no_config_is_not_adopted() {
        let mut ledger = ClockLedger::new();
        let v = values(&[("APK.audio/Gui/Gen1/Freq/Tick/hour", serde_json::json!(true))]);
        assert_eq!(ledger.adopt_ticked_boxes(&HashMap::new(), &v), 0);
        assert_eq!(ledger.pending_count(), 0);
    }

    /// THE LEDGER OUTRANKS THE BOXES WHERE IT HAS AN OPINION. An entry already
    /// pending owns the restore decision — `verdict` is where the boxes get a
    /// VETO, and adopting the same control twice would give them a second vote
    /// that cannot be vetoed at all.
    #[test]
    fn a_control_the_ledger_already_names_is_not_adopted_again() {
        let configs: HashMap<String, crate::models::KomandHandler> =
            [("APK.audio/Gui/a".to_string(), handler())].into_iter().collect();
        let v = values(&[("APK.audio/Gui/a/Tick/second", serde_json::json!(true))]);

        let mut pending = ClockLedger::new();
        pending.adopt(vec![ClockArm::new("APK.audio/Gui/a", "tod:1h")]);
        assert_eq!(pending.adopt_ticked_boxes(&configs, &v), 0);
        assert_eq!(pending.awaiting()[0].word, "tod:1h", "the ledger's word, not the box's");

        // And one that is already ticking is not re-armed either: that would
        // re-fire at the instrument on every reconnect.
        let mut live = ClockLedger::new();
        live.arm("APK.audio/Gui/a", Tier::Hour, 0, msg("tod:1h"));
        assert_eq!(live.adopt_ticked_boxes(&configs, &v), 0);
    }

    /// The boxes are found by the same one-level rule `any_box_ticked` reads
    /// them by, so a topic that merely contains the leaf is not a control.
    #[test]
    fn adoption_finds_controls_by_the_same_one_level_rule() {
        let mut ledger = ClockLedger::new();
        let configs: HashMap<String, crate::models::KomandHandler> =
            [("APK.audio/Gui/a".to_string(), handler()),
             ("APK.audio/Gui/a/Tick".to_string(), handler())].into_iter().collect();
        let v = values(&[
            ("APK.audio/Gui/a/Tick/second/extra", serde_json::json!(true)),
            ("APK.audio/Gui/a/Tick/hour", serde_json::json!(true)),
        ]);
        assert_eq!(ledger.adopt_ticked_boxes(&configs, &v), 1);
        assert_eq!(ledger.awaiting()[0].topic, "APK.audio/Gui/a");
    }

    /// A broker really does retain a bare `on`, and reading it as untrue is the
    /// mirror bug — the reason this asks `is_truthy_trigger` rather than a list
    /// of its own. PLAN-727.01 is the same defect on the widget's side.
    #[test]
    fn a_retained_bare_on_is_a_ticked_box() {
        let values = [("APK.audio/Gui/a/Tick/second".to_string(), serde_json::json!("on"))];
        let borrowed: Vec<(&String, &serde_json::Value)> = values.iter().map(|(k, v)| (k, v)).collect();
        assert_eq!(any_box_ticked("APK.audio/Gui/a", borrowed), Some(true));
    }
}
