// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use clap::{CommandFactory, FromArgMatches, Parser};
use clap::parser::ValueSource;
use apkaudio_contracts::topics::{MQTT_DEFAULT_PORT, MQTT_LOOPBACK_HOST};

#[derive(Parser, Debug)]
#[command(author, version, about = "Launch the APK.audio stack (Rust core + frontend).", long_about = None)]
pub struct Args {
    #[arg(long, default_value_t = 8000, help = "Frontend server port (default 8000).")]
    pub port: u16,

    #[arg(long, default_value_t = 8001, help = "Rust orchestrator port (default 8001).")]
    pub core_port: u16,

    /// SECURITY: loopback by default.
    ///
    /// The HTTP server exposes `POST /api/frames/save`, which writes files, and there is
    /// no authentication in front of it. Binding all interfaces therefore hands
    /// every host on the network a write primitive. Widening this is a deliberate
    /// act with a prerequisite: put authentication on the mutating routes first.
    /// Same opt-in discipline as `broker/mosquitto.conf`.
    ///
    /// MORE THAN ONE ADDRESS, AND THE SECOND ONE IS NOT THE LAN (PLAN-3314.01).
    /// On the host-networked BareMetal node the web gateway (Caddy, on a docker
    /// bridge) reaches this server as `host.docker.internal`, which is the
    /// docker bridge gateway — `172.17.0.1` on a default daemon — and a loopback
    /// listener never answers there, so every `/api/frames/*` was a 502. The node
    /// therefore binds loopback AND the bridge gateway (`APK_FRAMES_BIND` in its
    /// compose file): reachable by containers on this host, still not by the LAN.
    /// The FIRST address must bind; each further one that cannot (no docker0 on
    /// this host, say) is reported and skipped, so a node without docker still
    /// serves its operator.
    #[arg(
        long,
        env = "APK_FRAMES_BIND",
        value_delimiter = ',',
        default_value = "127.0.0.1",
        help = "Address(es) to bind the frontend server to, comma-separated (default 127.0.0.1, \
                loopback only; env APK_FRAMES_BIND). Use 0.0.0.0 to expose on the network — only \
                with auth in front of /api/frames/save."
    )]
    pub bind: Vec<std::net::IpAddr>,

    // NO `--osc-bind` SINCE PLAN-3316.01. The OSC agent is not in this process
    // any more; its bind is `APK_OSC_BIND` on the APK:plugin:OSC container,
    // loopback when unset, for the reason this flag defaulted to loopback.

    /// Broker hostname. Was hard-coded to "127.0.0.1" in six places, which meant
    /// the orchestrator could only ever run on the same host as the broker —
    /// including inside a container, where `broker` is a different host.
    ///
    /// THE DEFAULT IS THE LOOPBACK, DELIBERATELY (2026-08-29, PLAN-35.03).
    ///
    /// It was `test.mosquitto.org`: a public, unauthenticated broker, chosen by
    /// nobody and reached by everybody who ran this without an argument. That
    /// default put this bench's agent heartbeat and 21 protocol configs on a
    /// public server, retained — and 27 discovered-device tables carrying
    /// hostnames, MAC addresses and 44.44.44.x addresses went with them
    /// (PLAN-35.04). Retained means they persist with no process keeping them
    /// alive, readable by anyone, indefinitely.
    ///
    /// The public broker is not a deployment target. A default that leaks is
    /// worse than a default that fails: an unreachable loopback broker is an
    /// error message, and a reachable public one is a disclosure nobody sees.
    /// Point this somewhere else explicitly if you mean to.
    #[arg(
        long,
        env = "MQTT_HOST",
        default_value = MQTT_LOOPBACK_HOST,
        help = "MQTT broker hostname (env: MQTT_HOST). Defaults to the loopback; a public broker is not a target."
    )]
    pub mqtt_host: String,

    #[arg(long, env = "MQTT_PORT", default_value_t = MQTT_DEFAULT_PORT, help = "MQTT broker port (env: MQTT_PORT).")]
    pub mqtt_port: u16,

    /// The public broker to try FIRST, overriding what the bench declares as
    /// `public_host` in ComProtocols/Protocol-mqtt/config.ini.
    ///
    /// The ini is where a bench says this once, permanently; this flag is for
    /// saying it for one run. Either way it is a DECLARATION, not a guess: no
    /// public broker is compiled in as a default, and a bench that declares
    /// none never opens a socket to one. See broker.rs for the order and
    /// PLAN-35.03 for why the order is written down rather than assumed.
    #[arg(
        long,
        env = "APK_PUBLIC_MQTT_HOST",
        help = "Public MQTT broker to prefer over the local one (env: APK_PUBLIC_MQTT_HOST). \
                Defaults to `public_host` in Protocol-mqtt/config.ini."
    )]
    pub public_host: Option<String>,

    #[arg(
        long,
        env = "APK_PUBLIC_MQTT_PORT",
        default_value_t = MQTT_DEFAULT_PORT,
        help = "Port for --public-host (env: APK_PUBLIC_MQTT_PORT)."
    )]
    pub public_port: u16,

    /// Publish nothing off the bench: skip the public probe entirely.
    ///
    /// Not merely "prefer local" — the public broker is not contacted at all,
    /// which is the difference between a run that chose the loopback and a run
    /// that told a public server it exists before choosing the loopback.
    #[arg(
        long,
        help = "Never contact the public broker; publish only to the local one."
    )]
    pub local_only: bool,

    /// Allow host telemetry — this machine's hostname, CPU, RAM, load and
    /// uptime — onto a broker the bench does not own.
    ///
    /// Off by default and separate from everything else here on purpose.
    /// Presence (an agent heartbeat) says a process is running; telemetry is a
    /// rolling profile of the operator's own machine, and going public with the
    /// first should not quietly take the second with it.
    #[arg(
        long,
        help = "Publish host telemetry even when the broker is not one this bench owns."
    )]
    pub public_telemetry: bool,

    #[arg(long, help = "Skip cargo builds.")]
    pub no_build: bool,

    #[arg(long, help = "Build Rust in release mode.")]
    pub release: bool,

    #[arg(long, help = "Do not launch the Rust orchestrator binary.")]
    pub no_orchestrator: bool,

    #[arg(long, help = "Skip all Rust (core import + orchestrator).")]
    pub no_rust: bool,

    #[arg(
        long,
        help = "Accepted and IGNORED since PLAN-3316.01: the VISA scan is the \
                PLUGIN:VISA container's. Set APK_VISA_NO_SCAN=1 there instead."
    )]
    pub no_scan: bool,

    #[arg(long, help = "Open the frontend dashboard in the default browser on startup.")]
    pub open_browser: bool,

    #[arg(long, help = "Do not publish protocol config.ini files to MQTT on startup.")]
    pub no_mqtt: bool,

    /// Regenerate `FrontEnd/api/tree.json` and `FrontEnd/api/grabbag`, then exit.
    ///
    /// These are the static fallbacks `index.html` uses when the orchestrator is
    /// not answering. They are committed files (tree.json is ~2.5 MB), so they
    /// are refreshed on request rather than on every scan — regenerating them
    /// automatically would leave the working tree permanently dirty.
    #[arg(long, help = "Rewrite the static FrontEnd/api snapshots and exit.")]
    pub write_api_snapshot: bool,

    /// Rebuild `FrontEnd/Gui_Frames/7_Device_Consoles/` from the stamps already
    /// on disk, then exit. NO BROKER, NO MIRROR, NO SCAN.
    ///
    /// The console tree is tracked generated data whose only writer used to be
    /// `Discovered::build()`, off a settled retained-MQTT mirror — so a one-line
    /// edit to a console template was unlandable with the rig down, because the
    /// ~110-file generated diff it implies could not be produced. It never
    /// needed the bus: `instruments::build` is a pure function of a `&[Device]`,
    /// and every generated folder carries a `.generated-by-apkaudio` stamp
    /// holding exactly the four `Device` fields. This flag reads them back.
    ///
    /// It REFUSES to run when the walk finds no stamps. `build` prunes stamped
    /// folders it did not produce, so a rebuild from an empty list deletes the
    /// tree instead of leaving it alone — which is the accident this exists to
    /// avoid, not one to reproduce more conveniently. PLAN-566.01.
    ///
    /// This is NOT `--write-api-snapshot`: that one writes `FrontEnd/api/tree.json`
    /// and `api/grabbag` and never touches a console.
    #[arg(
        long,
        help = "Rebuild Gui_Frames/7_Device_Consoles from the on-disk device stamps and exit — no broker."
    )]
    pub rebuild_consoles: bool,

    /// Rebuild as above, but WRITE INTO THIS DIRECTORY instead of the checkout
    /// this binary was compiled out of. Implies `--rebuild-consoles`.
    ///
    /// The stamps, the templates and the roster are still read from the real
    /// tree; only the frame trees written — and the folders `prune` DELETES —
    /// move. Until this existed the rebuild had exactly one possible output, so
    /// the command every console plan names under "how it is known to be done"
    /// could only be run by somebody willing to bet the tracked tree on the
    /// answer, and the tree it would have written was the evidence for whether
    /// to write it. Point this at a scratch copy and diff. PLAN-788.01.
    ///
    /// It is not a dry run of the READS: a rebuild still merges the bench
    /// roster and still says which stamped devices did not survive.
    #[arg(
        long,
        value_name = "DIR",
        help = "Rebuild the console tree into DIR instead of the checkout, so the result can be diffed — implies --rebuild-consoles."
    )]
    pub rebuild_consoles_into: Option<std::path::PathBuf>,
}

/// Parse, and remember WHETHER THE OPERATOR SAID so.
///
/// `--mqtt-host` has a default, so the parsed value alone cannot tell "the
/// operator named the loopback" from "nobody said anything and the default
/// applied". Those two are different instructions: the first outranks the
/// public-first policy in broker.rs, the second is what the policy is for.
/// clap knows the difference — `ValueSource` — and this is the only place that
/// has to ask.
pub fn parse_with_origin() -> (Args, bool) {
    let matches = Args::command().get_matches();
    let named_by_operator = matches!(
        matches.value_source("mqtt_host"),
        Some(ValueSource::CommandLine) | Some(ValueSource::EnvVariable)
    );
    let args = Args::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());
    (args, named_by_operator)
}

#[cfg(test)]
mod mqtt_host_default_tests {
    use super::*;
    use clap::Parser;

    /// The default must not be a broker anyone can subscribe to. This is the
    /// regression test for PLAN-35.03: `test.mosquitto.org` was the default,
    /// and every run without an argument published there, retained.
    #[test]
    fn the_default_broker_is_the_loopback() {
        let args = Args::parse_from(["apkaudio-orchestrator"]);
        assert_eq!(args.mqtt_host, MQTT_LOOPBACK_HOST);
    }

    /// An explicit flag is the operator saying where the data goes. It was
    /// being ignored by publish_protocol_configs; nothing asserted it here.
    #[test]
    fn an_explicit_host_wins_over_the_default() {
        let args = Args::parse_from(["apkaudio-orchestrator", "--mqtt-host", "10.0.0.9"]);
        assert_eq!(args.mqtt_host, "10.0.0.9");
    }

    #[test]
    fn no_public_broker_is_named_as_a_default() {
        let args = Args::parse_from(["apkaudio-orchestrator"]);
        for public in ["test.mosquitto.org", "broker.hivemq.com", "broker.emqx.io"] {
            assert_ne!(args.mqtt_host, public,
                       "{public} must never be the default broker");
        }
    }
}

#[cfg(test)]
mod public_first_flag_tests {
    use super::*;
    use clap::Parser;

    /// No public broker is compiled in. A bench that declares none in its ini
    /// and passes no flag has nothing to prefer, and opens no socket.
    #[test]
    fn there_is_no_built_in_public_broker() {
        let args = Args::parse_from(["apkaudio-orchestrator"]);
        assert_eq!(args.public_host, None);
        assert!(!args.local_only);
        assert!(!args.public_telemetry);
    }

    #[test]
    fn a_public_broker_can_be_named_for_one_run() {
        let args = Args::parse_from([
            "apkaudio-orchestrator", "--public-host", "test.mosquitto.org", "--public-port", "1884",
        ]);
        assert_eq!(args.public_host.as_deref(), Some("test.mosquitto.org"));
        assert_eq!(args.public_port, 1884);
    }

    /// The two exit-early generators are DIFFERENT generators. `--write-api-snapshot`
    /// writes `FrontEnd/api/`; `--rebuild-consoles` writes the console tree. Reading
    /// one as the other is how PLAN-386.01 stayed blocked with a flag on the shelf.
    #[test]
    fn rebuilding_the_consoles_is_not_writing_the_api_snapshot() {
        let plain = Args::parse_from(["apkaudio-orchestrator"]);
        assert!(!plain.rebuild_consoles);
        assert!(!plain.write_api_snapshot);

        let rebuild = Args::parse_from(["apkaudio-orchestrator", "--rebuild-consoles"]);
        assert!(rebuild.rebuild_consoles);
        assert!(!rebuild.write_api_snapshot, "--rebuild-consoles must not imply the api snapshot");

        let snapshot = Args::parse_from(["apkaudio-orchestrator", "--write-api-snapshot"]);
        assert!(!snapshot.rebuild_consoles, "--write-api-snapshot must not rebuild consoles");
    }

    /// And the rebuild can be pointed somewhere that is not the checkout.
    ///
    /// The flag carries a directory rather than being a bare `--dry-run`,
    /// because the answer wanted is a TREE to diff and not a count: whether the
    /// 55 folders recovered by the pre-repair generator round-trip under the
    /// repaired template walk is a question only a written tree answers.
    /// PLAN-788.01.
    #[test]
    fn the_console_rebuild_can_be_pointed_at_a_directory_that_is_not_the_checkout() {
        let plain = Args::parse_from(["apkaudio-orchestrator"]);
        assert!(plain.rebuild_consoles_into.is_none(), "a plain run writes no console tree anywhere");

        let scratch = Args::parse_from([
            "apkaudio-orchestrator", "--rebuild-consoles-into", "/tmp/apkaudio-console-scratch",
        ]);
        assert_eq!(
            scratch.rebuild_consoles_into.as_deref(),
            Some(std::path::Path::new("/tmp/apkaudio-console-scratch")),
        );
        assert!(
            !scratch.write_api_snapshot,
            "naming an output directory must not turn on the other generator",
        );
    }
}
