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
//! rebuilds; `services::bridges` owns the OSC, MIDI and AES70 event pumps. Each
//! boundary was derived from the compiler rather than drawn by eye
//! (PLAN-45.02, PLAN-19.05).

mod api;
mod beat;
mod broker;
mod cli;
mod discovered;
mod instruments;
mod mqtt;
mod sys_monitor;
#[path = "visa_constants.rs"]
mod visa_constants;

mod services;
mod workers;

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

/// The directory `APK:DOCKERS/` puts between the repository root and every tree
/// filed under a stack.
pub(crate) const CONTAINER_SPLIT: &str = "APK:DOCKERS";

/// The tree that says a candidate is the repository: the front end this process
/// serves, not a folder this crate happens to sit inside.
const REPOSITORY_MARKER: &str = "APK:FrontEnd/Gui_Frames";

/// `<root>/<tree>` if it is there, otherwise the same tree one stack across —
/// `<root>/APK:DOCKERS/<stack>/<tree>`.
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
fn tree_in_root(root: &Path, tree: &str) -> Option<PathBuf> {
    let joined = |base: &Path| tree.split('/').fold(base.to_path_buf(), |p, s| p.join(s));
    let direct = joined(root);
    if direct.is_dir() {
        return Some(direct);
    }
    let mut stacks: Vec<PathBuf> = std::fs::read_dir(root.join(CONTAINER_SPLIT))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    stacks.sort();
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

/// The instrument library this process reads: `<root>/APK:Libraries/Instruments`
/// on a source checkout, `<root>/Instruments` in the container.
///
/// The same rename that moved `FrontEnd/` caught this tree too — it is now
/// `APK:Libraries/Instruments/` — and the container still lands it at
/// `/app/Instruments` because that is where the Dockerfile copies it. Both are
/// real layouts, so both are tried, current name first.
///
/// It is resolved rather than hard-coded for the reason `frontend_root` is, and
/// this tree had already proved the point the harder way: joining the pre-reorg
/// path found no manifest, `build` returned early, and every discovered device
/// produced zero control surfaces while discovery itself looked perfectly
/// healthy. A missing template library is not an error anyone sees — it is a
/// tab that is simply empty.
pub fn library_root(root: &Path) -> PathBuf {
    ["APK:Libraries/Instruments", "Instruments"]
        .into_iter()
        .find_map(|name| tree_in_root(root, name))
        .unwrap_or_else(|| root.join("Instruments"))
}

/// The APK OS shell: `<root>/APK:OS`, the desktop and every window it opens.
///
/// Served rather than merely present, because the OS calls this process's own
/// `/api` and a page fetched from a second origin does not get to. Before the
/// container carried it, the only way to see the desktop was the Python server
/// in that tree — a second server, on a second port, with its own idea of where
/// the repository is.
pub fn os_root(root: &Path) -> PathBuf {
    tree_in_root(root, "APK:OS").unwrap_or_else(|| root.join("APK:OS"))
}

/// The Soft Apps: `<root>/APK:Softapps` — SCAN, SAMPLE and PLAY, TOUCH, TIME,
/// GAMES, DXF and the rest.
///
/// These are what the OS windows open. An image with `APK:OS` and without this
/// tree is a desktop of tiles that all 404, which is worse than a desktop that
/// is not there: the shell paints, so it reads as a broken app rather than a
/// missing one.
pub fn softapps_root(root: &Path) -> PathBuf {
    tree_in_root(root, "APK:Softapps").unwrap_or_else(|| root.join("APK:Softapps"))
}

/// The trees served beside the front end: the directory as the repository spells
/// it, and the colon-free prefix it is actually mounted at.
///
/// THE TWO COLUMNS DIFFER BECAUSE AXUM CANNOT ROUTE A COLON. `matchit` (0.7,
/// under axum 0.7) reads `:` as the start of a path parameter WHEREVER it
/// appears, not only at the head of a segment — so `/APK:OS` parses as the
/// literal `APK` followed by a capture named `OS`, and `/APK:Softapps` as the
/// same literal followed by a capture named `Softapps`. Two different-looking
/// routes, one identical shape. Registering both panics at startup with
/// "insertion failed due to conflict with previously registered route", after
/// every agent has already announced itself, so the log reads like a healthy
/// boot until the last line.
///
/// `rewrite_repository_prefix` below is what keeps the repository's own names working
/// in a URL anyway.
const SERVED_TREES: [(&str, &str); 3] = [
    ("APK:OS", "/OS"),
    ("APK:Softapps", "/Softapps"),
    ("APK:Libraries", "/Libraries"),
];

/// Rewrite `/APK:OS/…` to `/OS/…` before the router sees it — and `/APK%3AOS/…`
/// with it.
///
/// One name in the checkout, in the image and in a link. Every path in this
/// repository carries the `APK:` prefix and documents link to these trees that
/// way, so a URL that dropped it would be a fourth spelling of the same
/// directory. The router cannot hold the colon (see `SERVED_TREES`), so the
/// rewrite happens one layer above it and the mount points stay an
/// implementation detail.
///
/// BOTH ENCODINGS, because both are real traffic. A colon is legal unencoded in
/// a path segment, so a browser following `href="APK:OS/index.html"` sends it
/// raw — while the repository's own root `index.html` links
/// `./APK%3AOS/index.html`, and nginx serves that today. Handling one and not
/// the other is a 404 on exactly half the links that exist.
fn rewrite_repository_prefix(path: &str) -> Option<String> {
    for (directory, mount) in SERVED_TREES {
        // `APK:OS` and `APK%3AOS` / `APK%3aOS` are the same directory.
        let (head, tail) = directory.split_once(':')?;
        for spelling in [format!("/{head}:{tail}"), format!("/{head}%3A{tail}"), format!("/{head}%3a{tail}")] {
            if path == spelling {
                return Some(format!("{mount}/"));
            }
            if let Some(rest) = path.strip_prefix(&format!("{spelling}/")) {
                return Some(format!("{mount}/{rest}"));
            }
        }
    }
    None
}

/// A static tree mounted only when it is actually on disk.
///
/// `ServeDir` over a missing directory is not an error at construction — it
/// builds happily and answers 404 to everything, so a tree that failed to reach
/// the image is indistinguishable from a tree with nothing in it. Announcing
/// the decision at boot is what makes the difference visible in the log that
/// already says which repository root won.
fn mount_tree(app: Router, mount: &str, public_name: &str, directory: PathBuf) -> Router {
    if !directory.is_dir() {
        println!("📁 [SERVE] /{public_name} — not on disk at {}, not mounted", directory.display());
        return app;
    }
    println!("📁 [SERVE] /{public_name} (mounted {mount}) -> {}", directory.display());
    app.nest_service(
        mount,
        ServeDir::new(directory).append_index_html_on_directories(true),
    )
}

#[cfg(test)]
mod serve_tests {
    use super::rewrite_repository_prefix;

    #[test]
    fn both_spellings_of_the_colon_reach_the_same_mount() {
        assert_eq!(rewrite_repository_prefix("/APK:OS/index.html").as_deref(), Some("/OS/index.html"));
        assert_eq!(rewrite_repository_prefix("/APK%3AOS/index.html").as_deref(), Some("/OS/index.html"));
        assert_eq!(rewrite_repository_prefix("/APK%3aOS/index.html").as_deref(), Some("/OS/index.html"));
    }

    #[test]
    fn a_bare_tree_root_keeps_its_trailing_slash() {
        // Without it `append_index_html_on_directories` has no directory to
        // append to and the tree root 404s while every file under it works.
        assert_eq!(rewrite_repository_prefix("/APK:Softapps").as_deref(), Some("/Softapps/"));
    }

    #[test]
    fn each_tree_goes_to_its_own_mount() {
        assert_eq!(rewrite_repository_prefix("/APK:Softapps/TOUCH/").as_deref(), Some("/Softapps/TOUCH/"));
        assert_eq!(rewrite_repository_prefix("/APK:Libraries/Instruments/").as_deref(), Some("/Libraries/Instruments/"));
    }

    #[test]
    fn the_front_end_is_untouched() {
        // It is the fallback ServeDir, not a mount, and must not be rewritten.
        assert_eq!(rewrite_repository_prefix("/index.html"), None);
        assert_eq!(rewrite_repository_prefix("/APK:FrontEnd/index.html"), None);
        assert_eq!(rewrite_repository_prefix("/api/health"), None);
    }

    #[test]
    fn a_near_miss_is_not_a_match() {
        assert_eq!(rewrite_repository_prefix("/APK:OSemething/x"), None);
    }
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

    // One broker address for every agent, decided once and said out loud:
    // the operator's flag, else the declared public broker if it answers, else
    // the local one. broker.rs is the whole of the policy and the reasoning.
    let broker = broker::select(&root, &args, host_named_by_operator);
    broker.announce();
    let mqtt_host = broker.host().to_string();
    let mqtt_port = broker.port();

    // Whether this run is allowed to say which machine it is. One decision,
    // read by the config publisher, the pulse and the system monitor, because
    // three modules disagreeing about it is how a hostname leaks.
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

    // Host telemetry — this machine's own hostname, CPU, RAM, load and uptime,
    // republished every 5s to
    // `APK.audio/System/BareMetal/MonitorProbes/LinuxDesktop/<hostname>/`.
    //
    // The module has been compiled and never called since it was written, which
    // is why the build carried five dead-code warnings. Wiring it up is one
    // line; the reason it stayed unwired for so long is the line below it.
    //
    // Every other agent here describes OTHER people's equipment. This one
    // describes the bench, and `--mqtt-host` still defaults to a public test
    // broker, so an unconditional call would put a rolling profile of the
    // operator's machine somewhere anyone can subscribe to. It publishes to a
    // broker we own, or it says out loud that it did not.
    if disclose_host {
        sys_monitor::spawn_sys_monitor(mqtt_host.clone(), mqtt_port);
    } else {
        println!(
            "🛑 [SYS MONITOR] standing down — broker {mqtt_host} is not local, and \
             host telemetry (hostname, CPU, RAM, load, uptime) is not published to \
             a public broker. --public-telemetry publishes it anyway; --local-only \
             keeps the whole run on the bench."
        );
    }

    // Everything below starts now. Read the note above the imports for why the
    // gate that used to stand between these agents and the VISA sweep is gone.

    // The three protocol bridges -- OSC, MIDI, AES70 -- each an event pump onto
    // the bus on its own task. See services::bridges.
    services::bridges::spawn_all(&root, mqtt_host.clone(), mqtt_port, args.osc_bind);

    // Protocol discovery workers — see workers::discovery
    workers::discovery::spawn_all(mqtt_host.clone(), mqtt_port, root.clone());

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

    let mut app = Router::new()
        .route("/", get(|| async { Redirect::temporary("/index.html") }))
        .nest("/api", api_router)
        .route("/api/health", get(|| async { "Rust Core is Healthy" }));

    // The three trees that are NOT the front end, each at the path it has in
    // the repository. Same names on disk, in the image and in a URL, so a link
    // written in any one of the three works in the other two.
    //
    // Mounted BEFORE the fallback and as nested services, not merged into it:
    // `fallback_service` is one directory, and these are siblings of it rather
    // than children. A colon in a URL path is legal — it is only the FIRST
    // segment of a URI that a colon turns into a scheme, and every one of these
    // is preceded by `/`.
    for (directory_name, mount) in SERVED_TREES {
        let directory =
            tree_in_root(&root, directory_name).unwrap_or_else(|| root.join(directory_name));
        app = mount_tree(app, mount, directory_name, directory);
    }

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
        .layer(axum::middleware::from_fn(
            |mut request: axum::extract::Request, next: axum::middleware::Next| async move {
                if let Some(rewritten) = rewrite_repository_prefix(request.uri().path()) {
                    let query = request.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
                    if let Ok(uri) = format!("{rewritten}{query}").parse() {
                        *request.uri_mut() = uri;
                    }
                }
                next.run(request).await
            },
        ))
        .service(app);

    // Run on the frontend port, since orchestrator replaces the python server.
    // SECURITY: binds loopback unless --bind is given explicitly. This server
    // exposes POST /api/save (a file write) with no authentication, so exposing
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
