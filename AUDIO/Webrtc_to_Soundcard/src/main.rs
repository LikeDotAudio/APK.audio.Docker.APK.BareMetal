// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `webrtc-to-soundcard` -- answer a peer and play it out of a card.
use anyhow::{Context, Result};
use apkaudio_webrtc_to_soundcard::{devices, playback, session, signal};
use clap::Parser;

#[derive(Parser)]
#[command(about = "Receive Opus over WebRTC and play it out as a system sound card")]
struct Args {
    /// Print every output device this host exposes, then exit.
    #[arg(long)]
    list_devices: bool,

    /// Output device, by exact name or unambiguous substring. Default: the host default.
    ///
    /// Point this at a loopback or null sink to be a card the whole system can
    /// record from -- see the note in `devices`.
    #[arg(long)]
    device: Option<String>,

    #[arg(long, default_value = "127.0.0.1")]
    broker: String,

    #[arg(long, default_value_t = 1883)]
    broker_port: u16,

    /// Room name. The sender must be given the same one.
    #[arg(long, default_value = "default")]
    room: String,

    #[arg(long, default_value = "stun:stun.l.google.com:19302")]
    stun: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env().add_directive(tracing::Level::INFO.into()))
        .init();
    let args = Args::parse();

    if args.list_devices {
        for d in devices::list()? {
            println!("{}  ({} Hz, {} ch)", d.name, d.default_rate, d.default_channels);
        }
        return Ok(());
    }

    // A room name is ONE topic segment. Refuse a bad one HERE, before a card is
    // opened: `--room "a/b"` builds a topic two segments deep, the peer
    // subscribing to `{room}/{role}` never sees it, and the call would simply
    // not connect with nothing logged anywhere.
    signal::check_room(&args.room, session::ROLE)?;

    let device = devices::resolve(args.device.as_deref())?;
    // `stream` is not Send and must outlive the call: it stays on this thread
    // and stopping it is what stops the card.
    let (stream, sink) = playback::start(&device).context("could not start playback")?;
    tracing::info!(rate = stream.rate, channels = stream.channels, "playing out");

    // Opus runs on its own thread -- see the note on `decode_loop`.
    let (packet_tx, packet_rx) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || session::decode_loop(packet_rx, sink));

    let signalling = signal::connect(&args.broker, args.broker_port, &args.room, session::ROLE).await?;
    let pc = session::build(&args.stun, packet_tx).await?;
    session::run(pc, signalling).await
}
