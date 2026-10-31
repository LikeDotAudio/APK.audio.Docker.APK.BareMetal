// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
use axum::{
    extract::{Query, State},
    response::{IntoResponse, Json},
    routing::{get, post},
    Router, http::{header, HeaderMap, StatusCode},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use ini::Ini;
use std::collections::HashSet;
use walkdir::WalkDir;

#[derive(Clone)]
pub struct ApiState {
    pub root_dir: PathBuf,
}

/// Where the editor's API is mounted: `/api/frames/{tree,frame,grabbag,config,save}`.
///
/// NOT `/api`. `APK:OS/server.py` answers `/api/tree`, `/api/frame` and
/// `/api/config` too, with different query shapes (`?display=` means nothing
/// here), so while both claimed the bare prefix no single origin could serve the
/// editor and the OS at once — whichever server owned the page answered the
/// other's calls wrongly rather than not at all. Each backend now owns a prefix
/// (the OS takes `/api/os/`) and the WebPortal gateway routes on it. PLAN-3314.01.
///
/// `main.rs` nests the router here and the FrontEnd callers spell the same
/// string; the static fallbacks (`FrontEnd/api/tree.json`, `FrontEnd/api/grabbag`)
/// deliberately stay where they are, because they are files, not routes.
pub const MOUNT: &str = "/api/frames";

// Inline comment: Logic for router
pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/tree", get(get_tree))
        .route("/frame", get(get_frame))
        .route("/grabbag", get(get_grabbag))
        .route("/config", get(get_config))
        .route("/save", post(save_file))
        .with_state(state)
}

/// The recursive `{name,type,path,children|content}` tree.
///
/// `inline == false` drops the `content` key and answers the LISTING alone, so
/// `/tree?content=0` costs a directory walk instead of the whole panel corpus.
/// Every frame is then fetched one at a time from `/frame?path=`, which reads
/// the SAME `path` strings this function emits.
///
/// Inlining stays the default: the committed `FrontEnd/api/tree.json` fallback
/// is a snapshot of the inlined answer and the shell's tab layer takes
/// `node.content` straight off the tree node. A default flipped here blanks
/// every panel with no error in it.
fn get_directory_tree(path: &Path, base_path: &Path, inline: bool) -> Value {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let mut children = Vec::new();
    
    if let Ok(entries) = fs::read_dir(path) {
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        
        for entry in entries {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.starts_with('.') || file_name.starts_with("__") {
                continue;
            }
            let full_path = entry.path();
            if full_path.is_dir() {
                children.push(get_directory_tree(&full_path, base_path, inline));
            } else if file_name.ends_with(".json") {
                let rel_path = full_path.strip_prefix(base_path).unwrap_or(&full_path).to_string_lossy().to_string();
                let rel_path_str = if !rel_path.starts_with('/') {
                    format!("/{}", rel_path)
                } else {
                    rel_path
                };

                let mut child = json!({
                    "name": file_name,
                    "type": "file",
                    "path": rel_path_str
                });
                if inline {
                    let content = fs::read_to_string(&full_path)
                        .and_then(|s| serde_json::from_str::<Value>(&s).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e)))
                        .unwrap_or_else(|e| json!({"error": format!("Could not parse JSON: {}", e)}));
                    child["content"] = content;
                }
                children.push(child);
            }
        }
    }
    
    json!({
        "name": name,
        "type": "directory",
        "children": children
    })
}

#[derive(Deserialize)]
struct TreeQuery {
    /// `content=0` (or `false`/`no`) asks for the listing without frame bodies.
    /// Absent means inlined, which is what every reader expects today.
    content: Option<String>,
}

// Inline comment: Logic for get_tree
async fn get_tree(State(state): State<ApiState>, Query(query): Query<TreeQuery>) -> impl IntoResponse {
    let inline = !matches!(query.content.as_deref(), Some("0") | Some("false") | Some("no"));
    Json(build_tree_with(&state.root_dir, inline))
}

/// The panel tree as `/api/tree` serves it, frame bodies inlined.
pub fn build_tree(root: &Path) -> Value {
    build_tree_with(root, true)
}

/// The same tree, with the caller deciding whether frame bodies come with it.
pub fn build_tree_with(root: &Path, inline: bool) -> Value {
    let gui_frames = crate::frontend_root(root).join("Gui_Frames");
    get_directory_tree(&gui_frames, &gui_frames, inline)
}

#[derive(Deserialize)]
struct FrameQuery {
    path: String,
}

/// One frame, by the `path` `/tree` already gave for it — the half of
/// `?content=0` that makes the listing usable.
///
/// It reuses `resolve_within`, which is `POST /save`'s hardened resolver: `..`
/// is refused as a COMPONENT before the filesystem is touched, and the parent
/// is canonicalised so a symlink pointing out of `Gui_Frames` fails too. A
/// second, textual path check here is exactly the bug that resolver was written
/// to close, so there is not one.
async fn get_frame(State(state): State<ApiState>, Query(query): Query<FrameQuery>) -> impl IntoResponse {
    let gui_frames = crate::frontend_root(&state.root_dir).join("Gui_Frames");
    let clean_rel = query.path.trim_start_matches('/');

    let abs_path = match resolve_within(&gui_frames, clean_rel) {
        Some(p) if p.to_string_lossy().ends_with(".json") => p,
        _ => {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({"ok": false, "error": "Path outside Gui_Frames"})),
            )
        }
    };

    let text = match fs::read_to_string(&abs_path) {
        Ok(t) => t,
        Err(_) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"ok": false, "error": format!("no such frame: {clean_rel}")})),
            )
        }
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(content) => (
            StatusCode::OK,
            Json(json!({"path": format!("/{clean_rel}"), "content": content})),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"ok": false, "error": format!("Could not parse JSON: {e}")})),
        ),
    }
}

#[derive(Deserialize)]
struct ConfigQuery {
    proto: Option<String>,
}

// Inline comment: Logic for get_config
async fn get_config(State(state): State<ApiState>, Query(query): Query<ConfigQuery>) -> impl IntoResponse {
    if let Some(proto) = query.proto {
        if !proto.chars().all(|c| c.is_ascii_alphanumeric()) {
            return (StatusCode::BAD_REQUEST, Json(json!({"ok": false, "error": "Invalid protocol"})));
        }
        // Resolved, not spelled: the crate folders were renamed to `Protocol-*`
        // on 2026-09-02 and this route answered 404 for all 22 of them until it
        // stopped building the name itself. See `broker::protocol_token`.
        let Some(ini_path) =
            crate::broker::protocol_crate_dir(&state.root_dir, &proto).map(|d| d.join("config.ini"))
        else {
            return (StatusCode::NOT_FOUND, Json(json!({"ok": false, "error": format!("no crate for protocol: {proto}")})));
        };
        if let Ok(conf) = Ini::load_from_file(&ini_path) {
            let mut config_map = serde_json::Map::new();
            for (sec, prop) in conf.iter() {
                let sec_name = sec.as_deref().unwrap_or("").to_string();
                let mut prop_map = serde_json::Map::new();
                for (k, v) in prop.iter() {
                    prop_map.insert(k.to_string(), json!(v));
                }
                config_map.insert(sec_name, json!(prop_map));
            }
            let rel = ini_path.strip_prefix(&state.root_dir).unwrap_or(&ini_path).to_string_lossy().to_string();
            return (StatusCode::OK, Json(json!({
                "ok": true,
                "proto": proto,
                "path": rel,
                "config": config_map
            })));
        }
        (StatusCode::NOT_FOUND, Json(json!({"ok": false, "error": "Not found"})))
    } else {
        (StatusCode::BAD_REQUEST, Json(json!({"ok": false, "error": "Missing proto param"})))
    }
}

#[derive(Deserialize)]
struct SavePayload {
    path: String,
    content: Value,
}

// Inline comment: Logic for strip_volatile
fn strip_volatile(val: &mut Value) {
    match val {
        Value::Object(map) => {
            map.remove("current_value");
            for v in map.values_mut() {
                strip_volatile(v);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                strip_volatile(v);
            }
        }
        _ => {}
    }
}

// Inline comment: Logic for save_file
/// Resolve a caller-supplied relative path to an absolute path that is provably
/// inside `base`, or return `None`.
///
/// SECURITY: the previous implementation used `abs.starts_with(&base)` on an
/// **unnormalised** path. `Path::starts_with` compares path *components* and does
/// not resolve `..`, so `base/../../../tmp/x.json` literally begins with the
/// components of `base` and passed the check — the OS then resolved `..` at write
/// time and the file landed outside the tree. That made `POST /api/save` an
/// arbitrary-file-write. Verified by execution before this fix.
///
/// The rules now are structural rather than textual:
///   1. reject absolute paths and Windows-style prefixes outright,
///   2. reject any `..` component *before* touching the filesystem — no symlink
///      or TOCTOU trick can reintroduce it,
///   3. canonicalise the resolved **parent** and require it to sit inside the
///      canonicalised base, which also defeats symlinks pointing outward.
///
/// The `.json` suffix check remains, but as a secondary filter — never as the
/// control that keeps writes inside the tree.
fn resolve_within(base: &Path, rel: &str) -> Option<PathBuf> {
    use std::path::Component;

    let candidate = Path::new(rel);

    // (1) + (2): only plain names are allowed. This rejects `/etc/x`, `C:\…`,
    // and every form of `..` — including one hidden mid-path like `a/../../b`.
    if !candidate.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }

    let base_real = base.canonicalize().ok()?;
    let abs = base_real.join(candidate);

    // (3) The file may not exist yet, so canonicalise the parent directory that
    // will contain it. A symlinked parent pointing outside the tree fails here.
    let parent_real = abs.parent()?.canonicalize().ok()?;
    if !parent_real.starts_with(&base_real) {
        return None;
    }

    Some(parent_real.join(abs.file_name()?))
}

/// The environment variable holding the write token for `POST /save`.
///
/// THE ONE WRITE ON THIS SERVER NEEDS A CREDENTIAL (2026-10-30 audit). The
/// gateway (WEB.Traffic-Router) already puts the bench credential in front of
/// every non-reading method, but this server also answers on loopback and on
/// `docker0`, where any local process or any container on the bridge could
/// overwrite a panel in the shared `gui-frames` volume without passing the
/// gateway. So the write is checked HERE too, with the gateway's posture: THE
/// DEFAULT IS A LOCK. Until this variable is set every save answers 401; once
/// it is, a save must carry `Authorization: Bearer <token>`. No in-tree page
/// calls `/save` today (panels move to the bus, `Gui/Panels/<device>`), so the
/// lock costs nothing that works.
pub const WRITE_TOKEN_ENV: &str = "APK_FRAMES_WRITE_TOKEN";

/// Why a write was refused, or `None` when it may proceed.
///
/// `expected` is the configured token (`None` or empty = locked). The compare
/// is constant-time over the token's bytes so a timing probe learns nothing
/// but its length.
fn write_refusal(headers: &HeaderMap, expected: Option<&str>) -> Option<&'static str> {
    let expected = match expected {
        Some(token) if !token.is_empty() => token,
        _ => return Some("frame writes are locked: APK_FRAMES_WRITE_TOKEN is not set on this node"),
    };
    let presented = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim);
    let Some(presented) = presented else {
        return Some("a frame write needs `Authorization: Bearer <APK_FRAMES_WRITE_TOKEN>`");
    };
    let (a, b) = (presented.as_bytes(), expected.as_bytes());
    let mut differ = (a.len() != b.len()) as u8;
    for i in 0..b.len() {
        differ |= b[i] ^ a.get(i).copied().unwrap_or(0);
    }
    if differ == 0 { None } else { Some("the frame write token does not match") }
}

async fn save_file(State(state): State<ApiState>, headers: HeaderMap, Json(mut payload): Json<SavePayload>) -> impl IntoResponse {
    let configured = std::env::var(WRITE_TOKEN_ENV).ok();
    if let Some(why) = write_refusal(&headers, configured.as_deref()) {
        eprintln!("   🔒 [API] Refused save of {:?}: {why}", payload.path);
        return (StatusCode::UNAUTHORIZED, Json(json!({"ok": false, "error": why})));
    }
    let clean_rel = payload.path.trim_start_matches('/');
    let gui_frames_dir = crate::frontend_root(&state.root_dir).join("Gui_Frames");

    let abs_path = match resolve_within(&gui_frames_dir, clean_rel) {
        Some(p) if p.to_string_lossy().ends_with(".json") => p,
        _ => {
            eprintln!("   🚫 [API] Rejected save path: {:?}", payload.path);
            return (StatusCode::FORBIDDEN, Json(json!({"ok": false, "error": "Path outside Gui_Frames"})));
        }
    };

    let mut backup_name = None;
    if abs_path.exists() {
        let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let name = abs_path.file_name().unwrap().to_string_lossy();
        let backup_path = abs_path.with_file_name(format!("{}_{}.old", ts, name));
        if let Ok(_) = fs::copy(&abs_path, &backup_path) {
            backup_name = Some(backup_path.file_name().unwrap().to_string_lossy().to_string());
        }
    }
    
    strip_volatile(&mut payload.content);
    
    if let Ok(_) = fs::write(&abs_path, serde_json::to_string_pretty(&payload.content).unwrap()) {
        (StatusCode::OK, Json(json!({"ok": true, "saved": payload.path, "backup": backup_name})))
    } else {
        (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"ok": false, "error": "Write failed"})))
    }
}

/// The first fenced ```json block of a markdown document, parsed.
///
/// NO CALLER SINCE 2026-09-10, and kept deliberately rather than deleted. Its
/// caller was `build_grabbag`'s `libControl` leg, which walked for a `Readme.md`
/// that no longer exists anywhere in this repository (PLAN-1130.01). The RULE
/// this implements — a widget's schema is the fenced JSON of its own document —
/// is the one a restored per-widget document would be read by, and it is
/// asserted by `api_readme_tests.rs` (PLAN-1095.01). Deleting it would delete
/// that assertion with it and leave the decision to be re-taken from nothing.
#[cfg_attr(not(test), allow(dead_code))]
fn extract_readme_json(text: &str) -> Option<Value> {
    let re = regex::Regex::new(r"(?s)```json\s*\n(.*?)\n```").ok()?;
    if let Some(caps) = re.captures(text) {
        let json_str = caps.get(1)?.as_str();
        match serde_json::from_str(json_str) {
            Ok(val) => Some(val),
            Err(e) => {
                println!("Failed to parse JSON: {}", e);
                None
            }
        }
    } else {
        println!("Regex didn't match.");
        None
    }
}

// Inline comment: Logic for add_components
fn add_components(content: &Value, category: &str, relpath: &str, components: &mut Vec<Value>, legends: &mut serde_json::Map<String, Value>, seen: &mut HashSet<String>) {
    if let Value::Object(map) = content {
        for (key, schema) in map {
            if key == "_LEGEND" {
                if let Value::Object(lmap) = schema {
                    for (lk, lv) in lmap {
                        if let Value::Array(arr) = lv {
                            let bucket = legends.entry(lk.clone()).or_insert(json!([])).as_array_mut().unwrap();
                            for item in arr {
                                if !bucket.contains(item) {
                                    bucket.push(item.clone());
                                }
                            }
                        }
                    }
                }
                continue;
            }
            if key == "_README" {
                continue;
            }
            if let Value::Object(smap) = schema {
                if !smap.contains_key("type") { continue; }
                if seen.contains(key) { continue; }
                seen.insert(key.clone());
                
                components.push(json!({
                    "name": key,
                    "category": category,
                    "type": smap.get("type").unwrap_or(&json!("unknown")),
                    "schema": schema,
                    "path": relpath
                }));
            }
        }
    }
}

// Inline comment: Logic for get_grabbag
async fn get_grabbag(State(state): State<ApiState>) -> impl IntoResponse {
    Json(build_grabbag(&state.root_dir))
}

/// The widget grab-bag as `/api/grabbag` serves it.
pub fn build_grabbag(root: &Path) -> Value {
    let frontend = crate::frontend_root(root);
    let mut components = Vec::new();
    let mut legends = serde_json::Map::new();
    let mut seen = HashSet::new();
    
    // THERE IS NO `libControl` LEG ANY MORE, and its absence is the fix rather
    // than an omission. It walked `<frontend>/libControl` for any file named
    // `readme.md` and pulled the fenced `json` block out of it. Not one such
    // file exists: all three `libControl` trees in this repository hold zero
    // `Readme.md` of any casing, because the widget documents that used to be
    // there were renamed `MANUAL PROCESSED - README.<WIDGET>.md` and moved into
    // `APK:Documentation/003_📖🔧🧩 Manual and Artifacts/` -- a name the
    // comparison does not match, in a tree the walk does not reach. So the leg
    // contributed exactly zero components on every run, silently, and a leg
    // that has stopped producing looked identical to one that never produced.
    //
    // IT IS NOT REPOINTED AT THE MANUAL TREE. That tree is documentation
    // OUTPUT; `sample.json` beside the widget is what a live schema is written
    // as, which is what the surviving leg below already reads. Repointing would
    // have made the API serve a rendered artefact and left two mechanisms for
    // one question. PLAN-1130.01.
    //
    // `extract_readme_json` stays: `api_readme_tests.rs` asserts the fenced-JSON
    // rule it implements (PLAN-1095.01), and that rule is what a restored
    // per-widget document would be read by.
    // THE ONE LEG: `oaGuiElements`, and its root is SEARCHED rather than
    // guessed. It was `frontend.join("..").join("oaGuiElements")` -- a sibling
    // of the front end -- and that directory has never existed at that address;
    // the tree is at `APK:Softapps/PythonAudioConsoleElements/oaGuiElements`,
    // 43 `sample.json` deep. With both legs pointing at nothing, `/api/grabbag`
    // answered `components: []` on every request. `tree_in_root` is the same
    // search `frontend_root` uses, so this survives a checkout, the container
    // layout, and the 2026-09-06 stack split the way the other trees do.
    //
    // BOTH SPELLINGS OF THE SOFTAPP. It is `PROTOTYPE.PythonAudioConsoleElements`
    // now, beside the `AUDIO.*` / `CAPTURE.*` names the rest of `APK:Softapps`
    // took, and the bare name stopped resolving with no error: the endpoint went
    // back to `components: []`. Current name first.
    //
    // AND A THIRD PLACE: the Softapps are grouped by purpose now and the tree
    // lost its prefix — `PODS/POD.THIN/Softapps/MANAGEMENT_AND_UTILITIES/…`.
    //
    // AND A FOURTH (2026-10-30): the softapp archived its Python snapshot under
    // `archive/python-snapshot/` ("the Web Audio strip is the product"). The 43
    // `sample.json` schemas moved with it unchanged, so the grab-bag reads them
    // there rather than going back to `components: []`. Whether the grab-bag
    // should take its widgets from the Web Audio strip instead is that
    // softapp's decision, not this crate's.
    let oag_root = [
        "Softapps/MANAGEMENT_AND_UTILITIES/PROTOTYPE.PythonAudioConsoleElements/oaGuiElements",
        "Softapps/MANAGEMENT_AND_UTILITIES/PROTOTYPE.PythonAudioConsoleElements/archive/python-snapshot/oaGuiElements",
        "APK:Softapps/PROTOTYPE.PythonAudioConsoleElements/oaGuiElements",
        "APK:Softapps/PythonAudioConsoleElements/oaGuiElements",
    ]
    .into_iter()
    .find_map(|tree| crate::tree_in_root(root, tree))
    .unwrap_or_else(|| frontend.join("..").join("oaGuiElements"));
    if oag_root.exists() {
        for entry in WalkDir::new(&oag_root).into_iter().filter_map(|e| e.ok()) {
            if entry.file_name() == "sample.json" {
                if let Ok(text) = fs::read_to_string(entry.path()) {
                    if let Ok(content) = serde_json::from_str(&text) {
                        let rel = entry.path().strip_prefix(&oag_root).unwrap();
                        let mut parts = rel.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>();
                        parts.pop();
                        let meaningful: Vec<_> = parts.into_iter().filter(|p| p != "Core" && p != "Assets" && p != ".").collect();
                        let category = if !meaningful.is_empty() { meaningful[0].clone() } else { "General".to_string() };
                        let path_str = entry.path().strip_prefix(&oag_root).unwrap().to_string_lossy().to_string();
                        add_components(&content, &category, &path_str, &mut components, &mut legends, &mut seen);
                    }
                }
            }
        }
    }
    
    components.sort_by(|a, b| {
        let cat_a = a["category"].as_str().unwrap_or("").to_lowercase();
        let cat_b = b["category"].as_str().unwrap_or("").to_lowercase();
        match cat_a.cmp(&cat_b) {
            std::cmp::Ordering::Equal => {
                let name_a = a["name"].as_str().unwrap_or("").to_lowercase();
                let name_b = b["name"].as_str().unwrap_or("").to_lowercase();
                name_a.cmp(&name_b)
            },
            other => other,
        }
    });
    
    json!({
        "components": components,
        "legends": legends
    })
}

/// Write the static fallbacks the browser uses when the orchestrator is not
/// answering: `FrontEnd/api/tree.json` and `FrontEnd/api/grabbag`.
///
/// `index.html` fetches the live endpoints first and falls back to these, so a
/// snapshot that drifts is a UI that renders yesterday's panels with no error.
/// NOT regenerated on a panel build: the one writer is `--write-api-snapshot`
/// (`main.rs`), a run-and-exit mode, so it still has to be run by hand after a
/// `Gui_Frames` change (PLAN-3364.01). What keeps that from being forgotten is
/// `--write-api-snapshot --check` (`check_static_snapshots` below), which
/// writes nothing and exits 1 when either file is stale, and
/// `PODS/POD.THIN/WEB.Frontend-Assets/.apk.scripts/check_api_snapshot.py`,
/// which builds this binary and runs it that way (`--write` to regenerate).
/// Neither is wired to a commit hook, deliberately: a 2.5 MB file regenerated
/// on every commit is a diff nobody asked for (LOOSE-api-snapshot).
///
/// Compact separators, matching what is committed: this is a 2.5 MB file, and
/// pretty-printing it would triple the size of every diff that touches a panel.
pub fn write_static_snapshots(root: &Path) {
    let api_dir = crate::frontend_root(root).join("api");
    if let Err(e) = fs::create_dir_all(&api_dir) {
        println!("⚠️  [API] could not create {}: {e}", api_dir.display());
        return;
    }
    for (name, value) in static_snapshots(root) {
        match serde_json::to_string(&value) {
            Ok(body) => {
                if let Err(e) = fs::write(api_dir.join(name), ascii_escaped(&body)) {
                    println!("⚠️  [API] could not write {name}: {e}");
                }
            }
            Err(e) => println!("⚠️  [API] could not serialize {name}: {e}"),
        }
    }
}

/// The two snapshots, as `write_static_snapshots` would write them.
fn static_snapshots(root: &Path) -> [(&'static str, Value); 2] {
    [("tree.json", build_tree(root)), ("grabbag", build_grabbag(root))]
}

/// Which snapshot files on disk no longer match what `write_static_snapshots`
/// would write now — missing, unreadable or different — with a reason each.
/// Writes nothing. Empty means current.
///
/// Compared as PARSED JSON, not bytes: the committed copies may still carry
/// Python's float spelling (`1e-06` where serde writes `1e-6`, see
/// `ascii_escaped`), which no consumer can observe and must not read as stale.
pub fn check_static_snapshots(root: &Path) -> Vec<String> {
    let api_dir = crate::frontend_root(root).join("api");
    static_snapshots(root)
        .into_iter()
        .filter_map(|(name, wanted)| {
            let path = api_dir.join(name);
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(e) => return Some(format!("{}: {e}", path.display())),
            };
            match serde_json::from_str::<Value>(&text) {
                Ok(on_disk) if on_disk == wanted => None,
                Ok(_) => Some(format!("{}: differs from a fresh build", path.display())),
                Err(e) => Some(format!("{}: not JSON ({e})", path.display())),
            }
        })
        .collect()
}

/// Escape every non-ASCII character as `\uXXXX`, matching the escape convention
/// of the committed snapshots (Python's `json.dump` defaults to
/// `ensure_ascii=True`).
///
/// Cosmetic to any parser, and kept only so the artifact stays in the format it
/// has always had — greppable as ASCII, and diffable against older copies.
///
/// This does NOT make the output byte-identical to the Python's: serde_json
/// renders float exponents as `1e-6` where Python writes `1e-06`. Normalising
/// that would mean a blanket rewrite over 2.5 MB of embedded panel content to
/// fix a difference no consumer can observe, so it is left alone. The documents
/// are verified equal by parsing, not by comparing bytes.
///
/// Safe as a post-pass because JSON's structural characters are all ASCII, so
/// anything non-ASCII is necessarily inside a string literal.
fn ascii_escaped(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_ascii() {
            out.push(c);
        } else if (c as u32) <= 0xFFFF {
            out.push_str(&format!("\\u{:04x}", c as u32));
        } else {
            // Outside the BMP: Python emits a surrogate pair.
            let v = c as u32 - 0x1_0000;
            out.push_str(&format!(
                "\\u{:04x}\\u{:04x}",
                0xD800 + (v >> 10),
                0xDC00 + (v & 0x3FF)
            ));
        }
    }
    out
}

#[cfg(test)]
#[path = "api_write_auth_tests.rs"]
mod api_write_auth_tests;

#[cfg(test)]
#[path = "api_readme_tests.rs"]
mod api_readme_tests;

#[cfg(test)]
#[path = "api_snapshot_tests.rs"]
mod api_snapshot_tests;

#[cfg(test)]
mod path_safety_tests {
    use super::resolve_within;
    use std::fs;

    /// Build a throwaway `base/` with a real subdirectory, plus a sibling
    /// `outside/` that traversal payloads try to reach.
    fn fixture(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("apkaudio_path_test_{tag}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("base/sub")).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        root
    }

    #[test]
    fn accepts_paths_inside_the_tree() {
        let root = fixture("ok");
        let base = root.join("base");
        assert!(resolve_within(&base, "panel.json").is_some());
        assert!(resolve_within(&base, "sub/panel.json").is_some());
    }

    /// The regression this guard exists for. Every payload here passed the old
    /// `starts_with` check and wrote outside the tree.
    #[test]
    fn rejects_traversal() {
        let root = fixture("traversal");
        let base = root.join("base");
        for evil in [
            "../outside/pwned.json",
            "../../outside/pwned.json",
            "sub/../../outside/pwned.json",
            "./../outside/pwned.json",
            "sub/../sub/../../outside/pwned.json",
        ] {
            assert!(
                resolve_within(&base, evil).is_none(),
                "traversal payload was accepted: {evil}"
            );
        }
    }

    #[test]
    fn rejects_absolute_paths() {
        let root = fixture("absolute");
        let base = root.join("base");
        assert!(resolve_within(&base, "/etc/passwd.json").is_none());
        assert!(resolve_within(&base, "/tmp/pwned.json").is_none());
    }

    /// A parent that symlinks out of the tree must fail even though the path
    /// contains no `..` — this is why the parent is canonicalised.
    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_parent() {
        let root = fixture("symlink");
        let base = root.join("base");
        std::os::unix::fs::symlink(root.join("outside"), base.join("escape")).unwrap();
        assert!(resolve_within(&base, "escape/pwned.json").is_none());
    }
}
