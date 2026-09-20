// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Process entry point for the orchestrator: what starts, in what order, and
//! what is deliberately not ordered at all.
//!
//! Owns three things and nothing else. It resolves the two on-disk roots the
//! process reads and writes (`frontend_root`, `library_root`, both name-tolerant
//! across the `FrontEnd/` -> `APK:FrontEnd/` rename); it serves the axum router
//! and its `ServeDir`; and it spawns every discovery as an independent thread.
//!
//! It must NOT sequence those discoveries. mDNS, AVDECC, SAP, PTP and VXI-11
//! share no socket, no budget and no failure mode, so ordering them is a queue,
//! not a dependency -- see the `VisaGate` note below, which is the whole reason
//! the gate is gone. The bus is the join.
//!
//! Anything with a BODY lives under `services::`, not here, and that is the
//! line: a spawn whose closure is a call belongs to the spine, a spawn whose
//! closure is a program does not. `services::visa` owns the heartbeat, the
//! write daemon, scan state and the retained-device harvest;
//! `services::visa_scan` owns the scan loop and the Discovered mirror it
//! rebuilds; `services::bridges` starts the SPOG translator — the OSC, MIDI and
//! AES70 pumps it owned are containers since PLAN-3316.01. Each
//! boundary was derived from the compiler rather than drawn by eye
//! (PLAN-45.02, PLAN-19.05).

mod api;
mod beat;
mod broker;
mod cli;
mod discovered;
mod instruments;
mod mqtt;
/// The bus side of every module's self test — the two inputs, the withdrawal
/// the first performs and the roster of all twenty-eight. PLAN-459.01.
mod self_test;
#[path = "visa_constants.rs"]
mod visa_constants;

// The same line `services::` draws for a task, drawn for the ROUTER: the front
// end is this file's fallback `ServeDir` and stays here; the three repository
// trees mounted beside it -- with the colon rewrite that lets their real names
// survive a URL -- do not (PLAN-343.01).
mod served_trees;
mod services;

use axum::{
    routing::get,
    Router,
};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use tower_http::services::ServeDir;
use tower_http::cors::CorsLayer;
use axum::http::Method;

/* THERE IS NO GATE ANY MORE, AND THE ABSENCE IS THE DESIGN.
   ────────────────────────────────────────────────────────────────────────────
   A `VisaGate` used to stand here: a condvar every network browser blocked on
   until the VISA instrument sweep had finished its first pass. Chromecast,
   RAVENNA, Dante, Printers, AppleTV, NMOS and DNS-SD all waited on it before
   sending their first packet, with a 180-second cap behind them.

   The stated reason was noise — fifty mDNS services arriving at once bury an
   instrument probe in the log and in the Discovered tab. That is true, and it
   is a DISPLAY problem. What the gate actually bought with it was this: a
   single-threaded sweep of 254 addresses holding the entire discovery estate
   of the bench hostage to the slowest dead IP on the subnet. A rack with no
   instruments plugged in still paid the full sweep before the network was
   looked at at all, and a sweep that wedged took every browser down with it
   for three minutes.

   These are unrelated questions asked of unrelated transports. mDNS on 5353,
   AVDECC on raw Ethernet, SAP on multicast 9875, PTP on 319/320, VXI-11 on
   TCP 111 — nothing any one of them learns changes what another should ask,
   and none of them shares a socket, a budget or a failure mode with the rest.
   Ordering them was never a dependency; it was a queue.

   So: every discovery is its own thread on its own clock, VISA among them and
   not above them, and each one publishes what it finds to MQTT the moment it
   knows. The bus is the join. Nothing here waits for anything here. */

/// The directory `APK:DOCKERS/` puts between the root and every tree filed under
/// a stack IN THE IMAGE: the build stage copies the node to
/// `/src/APK:DOCKERS/APK:BareMetal/SRC` and stages `config.ini`s under
/// `/app/APK:DOCKERS/APK:BareMetal` (see `Docker/Dockerfile`).
pub(crate) const CONTAINER_SPLIT: &str = "APK:DOCKERS";

/// The same split on a source checkout: every stack is reached through
/// `<root>/APK:PODS/`.
pub(crate) const CHECKOUT_SPLIT: &str = "APK:PODS";

/// Both splits, checkout first.
pub(crate) const SPLITS: [&str; 2] = [CHECKOUT_SPLIT, CONTAINER_SPLIT];

/// And the half of a stack that holds its sources. Every stack was cut into
/// `SRC/` and `Docker/` on 2026-09-10; this is the half every tree below lives
/// in. PLAN-788.01.
pub(crate) const STACK_SOURCE: &str = "SRC";

/// The tree that says a candidate is the repository: the front end this process
/// serves, not a folder this crate happens to sit inside.
const REPOSITORY_MARKER: &str = "APK:FrontEnd/Gui_Frames";

/// `<root>/<tree>` if it is there, otherwise `<root>/<split>/<tree>` where
/// the tree is itself a stack, otherwise the same tree one stack across —
/// `<root>/<split>/<stack>/<tree>` — for each of `SPLITS` (`APK:PODS` on a
/// checkout, `APK:DOCKERS` in the image).
///
/// THE REORG PUT A DIRECTORY BETWEEN THE ROOT AND EVERY TREE THIS PROCESS READS.
/// `APK:FrontEnd`, `APK:Libraries`, `APK:OS` and `APK:Softapps` were filed under
/// `APK:DOCKERS/APK:audio:WebPortal/` and this crate under
/// `APK:DOCKERS/APK:BareMetal/`, so no single `root.join(name)` reaches
/// both halves any more — and no count of parents lands on a root that holds
/// them, because there is no longer one.
///
/// The image is the other layout and is tried first: `/app` carries `FrontEnd`
/// and `Instruments` directly, with no `APK:DOCKERS` to cross.
///
/// Stacks are sorted before they are tried. `read_dir` order is a fact about the
/// filesystem rather than about this repository, and two stacks may hold the
/// same tree name — an unsorted answer would differ between two machines
/// serving the same commit.
pub(crate) fn tree_in_root(root: &Path, tree: &str) -> Option<PathBuf> {
    let joined = |base: &Path| tree.split('/').fold(base.to_path_buf(), |p, s| p.join(s));
    let direct = joined(root);
    if direct.is_dir() {
        return Some(direct);
    }
    let mut stacks: Vec<PathBuf> = Vec::new();
    let mut pod_stacks: Vec<PathBuf> = Vec::new();
    for split in SPLITS {
        let Ok(entries) = std::fs::read_dir(root.join(split)) else { continue };
        let mut found: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        found.sort();
        // AND ONE POD DOWN. Every stack became its own repository under a pod
        // folder — `APK:PODS/POD:APK_THIN/APK:web:Frontend-Assets/SRC/APK:FrontEnd` — so the
        // stack is two directories below the split, not one. Collected apart and
        // tried after every first-level stack, so a layout that still files a
        // stack directly under the split answers exactly as it did.
        for pod in found.iter().filter(|path| {
            path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("POD:"))
        }) {
            let Ok(children) = std::fs::read_dir(pod) else { continue };
            let mut inside: Vec<PathBuf> = children.flatten().map(|entry| entry.path()).collect();
            inside.sort();
            pod_stacks.extend(inside);
        }
        // A TREE MAY BE A STACK ITSELF -- `APK:BareMetal` is not filed inside a
        // stack, it IS one -- so `/BareMetal` mounted a path no checkout has.
        stacks.push(root.join(split));
        stacks.extend(found);
    }
    stacks.extend(pod_stacks);
    if stacks.is_empty() {
        return None;
    }
    // AND THEN THE SPLIT INSIDE THE STACK. On 2026-09-10 every stack was cut
    // into `<stack>/SRC/` and `<stack>/Docker/`, so the front end this walk is
    // looking for moved from `APK:DOCKERS/APK:audio:WebPortal/APK:FrontEnd` to
    // `APK:DOCKERS/APK:audio:WebPortal/SRC/APK:FrontEnd` and every candidate
    // below stopped being a directory. `compiled_repository_root` then answered
    // `None` for a checkout that is plainly here, which is a silent fall back
    // onto the working directory in the binary and an outright refusal in the
    // seven tests that read the real tree. Tried AFTER the stack itself so the
    // image layout and a pre-split checkout still answer first.
    stacks = stacks
        .into_iter()
        .flat_map(|stack| {
            let src = stack.join(STACK_SOURCE);
            [stack, src]
        })
        .collect();
    stacks.iter().map(|stack| joined(stack)).find(|candidate| candidate.is_dir())
}

/// The repository this binary was compiled out of, if that tree is still on
/// this disk — the nearest ancestor of `CARGO_MANIFEST_DIR` that holds the
/// front end, reached directly or one stack across.
///
/// SEARCHED, NOT COUNTED. This was four `parent()` calls, qualified by
/// `backend_dir` — a marker that sits in the SAME stack as this crate, so it
/// kept passing after `APK:DOCKERS/` was introduced while naming a directory
/// that holds none of the trees the callers below came for. `frontend_root`
/// then made an unserved `FrontEnd/`, `library_root` found no templates, and
/// every discovered device produced zero control surfaces (PLAN-302.01).
///
/// Checked rather than trusted, because the container has no such tree: the
/// build stage compiles under `/src` and the runtime image carries only the
/// binary, `/app/FrontEnd` and `/app/Instruments`. A compile-time path believed
/// on sight would point that run at a directory that does not exist.
fn compiled_repository_root() -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut level = Some(manifest.as_path());
    while let Some(candidate) = level {
        if tree_in_root(candidate, REPOSITORY_MARKER).is_some() {
            return Some(candidate.to_path_buf());
        }
        level = candidate.parent();
    }
    None
}

/// The repository tree every other root is resolved against, and it says which
/// answer it used.
///
/// THE WORKING DIRECTORY IS NOT A FACT ABOUT THIS PROGRAM. It is a fact about
/// whoever started it, and `root` used to be exactly that — `current_dir()`.
/// `rust.py` launches the binary with `cwd` set to the crate folder, four
/// levels below the root, so every repository path this process built was wrong
/// by four levels and each consumer failed in its own quiet way: zero of the 21
/// protocol configs published (`mqtt.rs` printed `is not a directory` on every
/// boot), `broker::select` read no `config.ini` and fell back to the loopback,
/// and the scan wrote its Discovered panels into `orchestrator/FrontEnd/`, a
/// second unserved copy of the tree that `create_dir_all` was happy to make
/// (ccde46f0, 8b48cebe untracked and ignored the 30 files it churned).
///
/// So: the tree this was compiled out of first, the working directory only when
/// that tree is not here — which is the container, and is why the answer is
/// announced. A root that silently disagrees with the tree is how this survived
/// a boot log that printed its own failure twice.
pub fn repository_root() -> PathBuf {
    let working = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    match compiled_repository_root() {
        Some(built) => {
            println!("📁 [ROOT] {} (compiled here; cwd is {})", built.display(), working.display());
            built
        }
        None => {
            println!("📁 [ROOT] {} (working directory; no backend at the compiled root)", working.display());
            working
        }
    }
}

/// The front end tree this process reads and writes: `<root>/APK:FrontEnd`, or
/// `<root>/FrontEnd` — whichever is actually on disk, current name first.
///
/// The front end took the repository's own prefix and `FrontEnd/` became
/// `APK:FrontEnd/`. A hard-coded `FrontEnd` does not fail when that happens, and
/// that is the problem: `create_dir_all` makes the folder, the panels are
/// written into a tree nothing serves, and the display they feed sits frozen
/// with no error anywhere — the same way the Python capture-point builders
/// silently stopped following discovery after the rename.
pub fn frontend_root(root: &Path) -> PathBuf {
    ["APK:FrontEnd", "FrontEnd"]
        .into_iter()
        .find_map(|name| tree_in_root(root, name))
        .unwrap_or_else(|| root.join("FrontEnd"))
}

/// The bench instrument library this process reads:
/// `<root>/APK:PODS/POD:APK/APK:data:INSTRUMENTS/SRC` on a source checkout,
/// `<root>/Instruments` in the container.
///
/// This tree holds the VISA bench and nothing else. It used to hold twelve
/// protocol families beside it under `APK:Libraries/Instruments` — a folder on
/// the front-end side of the checkout that no front-end file ever read. The
/// only readers were here and in `Protocol-visa`, so the bytes now sit beside
/// the code that reads them, and each protocol family sits in the crate that
/// speaks its protocol. `template_roots` is what reaches those.
///
/// It is resolved rather than hard-coded for the reason `frontend_root` is, and
/// this tree had already proved the point the harder way: joining the pre-reorg
/// path found no manifest, `build` returned early, and every discovered device
/// produced zero control surfaces while discovery itself looked perfectly
/// healthy. A missing template library is not an error anyone sees — it is a
/// tab that is simply empty.
pub fn library_root(root: &Path) -> PathBuf {
    [
        // Its own repository under POD:APK_THICK
        "APK:PODS/POD:APK_THICK/APK:INSTRUMENTS",
        "APK:INSTRUMENTS",
        // Its own data repository since the stacks became repositories:
        // `tree_in_root` crosses `APK:PODS/POD:APK/` to reach it.
        "APK:data:INSTRUMENTS/SRC",
        "APK:PODS/APK:BareMetal/SRC/Instruments:VISA",
        "APK:BareMetal/Instruments:VISA",
        "Instruments:VISA",
        "Instruments",
    ]
    .into_iter()
    .find_map(|name| tree_in_root(root, name))
    .unwrap_or_else(|| root.join("Instruments"))
}

/// The tree whose crates carry their own control surfaces.
///
/// THE POD, NOT THE NODE, on a source checkout. The plugin crates left
/// `APK:BareMetal/` to become one repository each —
/// `APK:PODS/POD:APK_THICK/APK:plugin:DANTE/SRC/gui`, and a vendor crate one level
/// further, `APK:plugin:APPLETV/SRC/Discovery:AppleTV/gui` — so the node holds
/// no `gui/` any more and walking it found no family at all. The pod is tried
/// first; the node spellings stay behind it for a staged fixture or an image.
pub fn baremetal_root(root: &Path) -> PathBuf {
    ["POD:APK", "APK:PODS/APK:BareMetal/SRC", "APK:BareMetal"]
        .into_iter()
        .find_map(|name| tree_in_root(root, name))
        .unwrap_or_else(|| root.join("APK:BareMetal"))
}


#[tokio::main]
// Inline comment: Logic for main
async fn main() {
    // Parsed with the ORIGIN of --mqtt-host kept, because "the operator named
    // the loopback" and "nobody said and the default applied" are different
    // instructions once there is a public-first policy. See cli::parse_with_origin.
    let (args, host_named_by_operator) = cli::parse_with_origin();
    println!("🚀 [RUST ORCHESTRATOR] Booting APK.audio Native Core...");

    let root = repository_root();

    // A generator, not a server: write the static /api fallbacks and stop.
    if args.write_api_snapshot {
        api::write_static_snapshots(&root);
        println!("✅ [API] wrote FrontEnd/api/tree.json and FrontEnd/api/grabbag");
        return;
    }

    // The other generator, and the one that needs NO BUS. The console tree is
    // tracked generated data whose only other writer is `Discovered::build()`
    // off a settled retained-MQTT mirror, so a template edit was unlandable
    // with the rig down. The device list was on disk the whole time, in the
    // `.generated-by-apkaudio` stamps beside the panels. PLAN-566.01.
    //
    // Before the broker is selected, deliberately: this run opens no socket.
    //
    // AND IT MAY BE POINTED SOMEWHERE ELSE. `--rebuild-consoles-into <dir>`
    // reads this checkout and writes that one, so the rebuild can be diffed
    // before it is believed — `prune` deletes, and until PLAN-788.01 the only
    // directory this command could write was the tracked tree it was being run
    // to measure.
    if args.rebuild_consoles || args.rebuild_consoles_into.is_some() {
        let into = args.rebuild_consoles_into.clone().unwrap_or_else(|| root.clone());
        if into != root {
            println!("📁 [CONSOLES] writing into {} — the checkout at {} is only read",
                     into.display(), root.display());
        }
        match instruments::rebuild_from_stamps_into(&root, &into) {
            Ok((panels, built)) => {
                println!("✅ [CONSOLES] rebuilt {built} device console(s), {panels} panel(s)");
            }
            Err(reason) => {
                eprintln!("🛑 [CONSOLES] {reason}");
                std::process::exit(1);
            }
        }
        return;
    }

    // One broker address for every agent, decided once and said out loud:
    // the operator's flag, else the declared public broker if it answers, else
    // the local one. broker.rs is the whole of the policy and the reasoning.
    let broker = broker::select(&root, &args, host_named_by_operator);
    broker.announce();
    let mqtt_host = broker.host().to_string();
    let mqtt_port = broker.port();

    // Whether this run is allowed to say which machine it is. One decision,
    // read by the config publisher and the pulse, because two modules
    // disagreeing about it is how a hostname leaks.
    let disclose_host = mqtt::broker_is_local(&mqtt_host) || args.public_telemetry;

    // MQTT Config Publisher
    mqtt::publish_protocol_configs(&root, args.no_mqtt, &broker, disclose_host);

    // The pulse. Every agent below publishes when the network gives it
    // something to say; this one publishes because the process is alive, which
    // is the only way the roster and the street can tell a running orchestrator
    // from a retained memory of one.
    if !args.no_mqtt {
        beat::spawn(mqtt_host.clone(), mqtt_port, disclose_host);
    }

    // NO HOST TELEMETRY FROM HERE (PLAN-3316.01, step 7). `sys_monitor.rs`
    // published this machine's CPU, RAM, load and uptime to
    // `APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/<hostname>/` — the
    // same topics, in the same tree, that the Linux Desktop Monitor probe writes.
    // Two writers on one retained status. The probe is the one that stayed: it
    // is its own container now, APK:PODS/POD:APK_THICK/APK:plugin:DESKTOP_MONITOR, and
    // it keeps the no-public-broker rule this block enforced.

    // Every module can be withdrawn onto the workbench and tested from the bus.
    //
    // NOT behind `disclose_host`: this publishes
    // nothing about the machine. It answers questions asked of the twenty-eight
    // modules, and the eleven that have no thread of their own are exactly the
    // ones with no other way to be asked — so gating it on the broker being
    // local would leave most of the workspace untestable on any bench that
    // points at a shared one. PLAN-459.01.
    if !args.no_mqtt {
        self_test::spawn(mqtt_host.clone(), mqtt_port);
    }

    // Everything below starts now. Read the note above the imports for why the
    // gate that used to stand between these agents and the VISA sweep is gone.

    // The SPOG translator. The OSC, MIDI and AES70 event pumps that started here
    // too are their own containers since PLAN-3316.01 — see services::bridges.
    services::bridges::spawn_all(&root, mqtt_host.clone(), mqtt_port);

    // NO DISCOVERY WORKERS. Chromecast, RAVENNA, SAP, SQL capture, Dante, PTP,
    // AVB/Milan, Printers, AppleTV, NMOS + IS-04 and DNS-SD were threads spawned
    // here, all sharing this process's restart and its raw capabilities. Each is
    // its own container now — APK:PODS/POD:APK_THICK/APK:plugin:* on the image
    // APK:plugins:Build makes — and SQL capture is the Broker-SqlCapture service
    // it already had, which this thread was running a second copy of.
    // PLAN-3316.01 deleted `workers/` rather than leave a launcher that launches
    // nothing.

    // Discovered-device panels and live tables, and the VISA instrument scan
    // that rebuilds them. One mirror serves the scan loop and the watcher that
    // keeps the rows live -- see services::visa_scan.
    services::visa_scan::spawn(root.clone(), mqtt_host.clone(), mqtt_port, args.no_scan);

    // Sub-router for API endpoints
    let api_state = api::ApiState { root_dir: root.clone() };
    let api_router = api::router(api_state);

    let cors = CorsLayer::new()
        .allow_methods([Method::GET, Method::POST])
        .allow_origin(tower_http::cors::Any);

use axum::response::Redirect;

    let app = Router::new()
        .route("/", get(|| async { Redirect::temporary("/index.html") }))
        .nest(api::MOUNT, api_router)
        .route("/api/health", get(|| async { "Rust Core is Healthy" }));

    // The three trees that are NOT the front end, each at the path it has in
    // the repository. Same names on disk, in the image and in a URL, so a link
    // written in any one of the three works in the other two.
    let app = served_trees::mount_repository_trees(app, &root);

    let app = app
        .fallback_service(
            ServeDir::new(frontend_root(&root)).append_index_html_on_directories(true),
        )
        // The entry point must always be revalidated.
        //
        // Widgets are cache-busted with `?v=N` in index.html, which only works
        // if the browser actually re-reads index.html to learn the new N. No
        // Cache-Control was sent at all, so browsers fell back to heuristic
        // caching and kept serving a stale index — which pins every widget at
        // its old version no matter how many times the file is edited or how
        // hard the page is refreshed. Editing a widget then looks like an edit
        // that did nothing.
        //
        // `no-cache` means "revalidate before use", not "do not store": the
        // 304 path still works, so this costs one conditional request per load,
        // not a re-download of the tree.
        .layer(tower_http::set_header::SetResponseHeaderLayer::if_not_present(
            axum::http::header::CACHE_CONTROL,
            axum::http::HeaderValue::from_static("no-cache"),
        ))
        .layer(cors);

    // The prefix rewrite has to happen BEFORE the router matches, and
    // `Router::layer` is explicitly documented to run AFTER routing — so a
    // `from_fn` added there rewrote a URI nothing would look at again, and every
    // `/APK:OS/...` answered 404 while `/OS/...` answered 200. Wrapping the
    // finished Router in the layer is what puts it on the other side of the
    // match. `Shared` is the MakeService that hands the same wrapped service to
    // every connection.
    let app = tower::ServiceBuilder::new()
        .layer(axum::middleware::from_fn(served_trees::rewrite_prefix_middleware))
        .service(app);

    // Run on the frontend port, since orchestrator replaces the python server.
    // SECURITY: binds loopback unless --bind is given explicitly. This server
    // exposes POST /api/frames/save (a file write) with no authentication, so exposing
    // it on the network is an opt-in decision, not the default. See cli.rs.
    let address = SocketAddr::from((args.bind, args.port));
    
    let listener = match tokio::net::TcpListener::bind(address).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("❌ [API] Could not bind {address}: {e}");
            eprintln!("        Another instance might be running. Stop it or change port.");
            return;
        }
    };
    
    // The URL has to name the address we ACTUALLY bound.
    //
    // This used to be derived from the default route — open a UDP socket
    // towards 8.8.8.8 and read back whichever local IP the kernel picked — and
    // then opened that. On the default loopback bind that produced
    // `http://44.44.44.175:8000` while the listener sat on `127.0.0.1:8000`:
    // a URL that cannot connect, launched by a server that is working
    // perfectly. It also made a purely local decision depend on the public
    // internet being routable, which on an air-gapped bench it is not, and on
    // a multi-homed host it picked whichever interface won the default route
    // rather than the one anybody was using.
    let url = format!("http://{}:{}", browsable_host(args.bind), args.port);
    println!("🌐 [API] Frontend API Server listening on {}", url);

    // Bound to every interface? Then other machines can reach this, and the
    // LAN address is worth printing — but printing is all it is worth. The
    // browser being launched is on this host, so it gets `localhost`.
    if args.bind.is_unspecified() {
        if let Some(lan) = lan_address() {
            println!("🌐 [API]   …and on http://{}:{} from the network", lan, args.port);
        }
    }

    if args.open_browser {
        println!("🌐 [WEB] Opening {} in the browser…", url);
        let _ = open::that(url);
    }
    
    if let Err(e) = axum::serve(listener, tower::make::Shared::new(app)).await {
        eprintln!("❌ [API] server error: {e}");
    }
}


/// The host name to put in a URL for a server bound to `bind`.
///
/// `localhost` for both loopback and `0.0.0.0`: it is exactly right for a
/// loopback bind, and for the every-interface bind it is the one name
/// guaranteed to reach the server from the machine the browser is on. A
/// specific address means someone chose it, so it is used verbatim.
fn browsable_host(bind: std::net::IpAddr) -> String {
    if bind.is_loopback() || bind.is_unspecified() {
        "localhost".to_string()
    } else {
        bind.to_string()
    }
}

/// This host's address on the network it routes out of, for display only.
///
/// The old default-route trick, kept but demoted: it is a reasonable *hint* for
/// "which address would someone else use to reach me", and a bad answer to
/// "what URL should I open". No packet is sent — connecting a UDP socket only
/// asks the kernel to pick a route — so this costs nothing and reaches nothing.
/// Returns `None` on a host with no route out, which is a normal state for a
/// bench and not an error.
fn lan_address() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}

/// Topic carrying live scan narration to anyone watching — currently the browser
/// console (`MqttProvider.jsx`), which subscribes and prints each line.
///
/// Non-retained on purpose: this is an *event stream*, not state. A late joiner
/// should not be shown the tail of a scan that finished an hour ago as though it
/// were happening now. The resulting device records ARE retained; the narration
/// about producing them is not.
const SCAN_LOG_TOPIC: &str = "APK.audio/System/Protocols/visa/Scan/Log";

/// Retained scan state: `scanning` | `idle`.
///
/// Retained, unlike the log, because this IS state — a page loaded mid-scan
/// should know a scan is running. The Discovered-tab builder reads it and marks
/// every row amber while a scan is in flight, so a stale table cannot be
/// mistaken for a current one.
const SCAN_STATE_TOPIC: &str = "APK.audio/System/Protocols/visa/Scan/State";


/// Truthy scan trigger: the GUI envelope `{"value":1,...}`, or a bare
/// `1`/`true`/`scan`. `0`, `false`, and empty payloads never trigger.
pub(crate) fn is_truthy_trigger(payload: &str) -> bool {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(payload) {
        return match v.get("value").unwrap_or(&v) {
            serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0,
            serde_json::Value::Bool(b) => *b,
            serde_json::Value::String(s) => s == "1" || s.eq_ignore_ascii_case("true") || s.eq_ignore_ascii_case("scan"),
            _ => false,
        };
    }
    payload == "1" || payload.eq_ignore_ascii_case("true") || payload.eq_ignore_ascii_case("scan")
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod url_tests;
