// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The repository trees this process serves over HTTP beside the front end,
//! and the one thing that makes the repository's own names survive a URL.
//!
//! Owns `APK:OS`, `APK:Softapps` and `APK:BareMetal`: where each is on disk,
//! what it is mounted at, and the rewrite that lets a link keep the colon. The
//! front end is NOT here -- it is `main`'s fallback `ServeDir`, one directory
//! rather than a sibling mount, and `rewrite_repository_prefix` must go on
//! leaving it alone.
//!
//! SPLIT OUT OF `main.rs` FOR PLAN-343.01. It arrived there whole in
//! `1984976fb` -- 167 lines of static-file serving inside an entry point whose
//! own contract says it resolves roots, serves one router and spawns threads.
//! `main.rs` had been carved down to 482 lines by PLAN-45.02 and this put a
//! third of that back, which is what `god function.md` means by refactoring a
//! moving target.
//!
//! Not under `services::`, deliberately: a service there owns a task and an
//! MQTT client of its own, and this owns neither. It is router assembly that
//! `main` calls twice and never speaks to again.

use axum::Router;
use std::path::{Path, PathBuf};
use tower_http::services::ServeDir;

use crate::tree_in_root;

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
/// `APK:BareMetal` replaced `APK:Libraries` here on 2026-09-05. The tree it
/// served held one directory — `Instruments/` — whose readers were all in this
/// binary and in `Protocol-visa`; the bytes moved beside them, and the mount
/// followed rather than being dropped, because the panels a browser fetches are
/// still files under a crate's `gui/`.
/// **The only statement of which trees are served, and the only one there may
/// be.** `os_root` and `softapps_root` sat above this: accessors for two of the
/// three names, dead since `mount_tree` began going through this table, kept
/// alive by a test that called them. Deleted under PLAN-343.01. A per-tree
/// accessor added back would be a second list to keep in step.
pub(crate) const SERVED_TREES: [(&str, &str); 3] = [
    ("APK:OS", "/OS"),
    ("APK:Softapps", "/Softapps"),
    ("APK:BareMetal", "/BareMetal"),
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
pub(crate) fn rewrite_repository_prefix(path: &str) -> Option<String> {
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
        assert_eq!(rewrite_repository_prefix("/APK:BareMetal/Instruments:VISA/").as_deref(), Some("/BareMetal/Instruments:VISA/"));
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

/// Mount every tree in `SERVED_TREES` on `app`, at the path it has in the
/// repository.
///
/// Mounted BEFORE the fallback and as nested services, not merged into it:
/// `fallback_service` is one directory, and these are siblings of it rather
/// than children. A colon in a URL path is legal -- it is only the FIRST
/// segment of a URI that a colon turns into a scheme, and every one of these is
/// preceded by `/`.
/// Where one of `SERVED_TREES` is on disk: its name WITHOUT the repository
/// prefix first — the checkout dropped it (`PODS/POD.THIN/OS`,
/// `PODS/POD.THIN/Softapps`, `PODS/POD.THICK/NODE.BareMetal`) — then as spelled.
///
/// Unprefixed first on purpose: an empty `APK:Softapps/` skeleton survives in
/// `PODS/POD.THICK/APK:web:Frontend-Assets/SRC/`, and the prefixed name finds
/// it and mounts nothing.
///
/// AND THE NODE BY ITS CHECKOUT NAME. The image copies the node's sources to
/// `/app/BareMetal`, so `BareMetal` answers there; a checkout files them as
/// `PODS/POD.THICK/NODE.BareMetal/SRC` (the POD.task rename, 2026-10-16), which
/// neither spelling reaches — `/BareMetal` mounted `<root>/APK:BareMetal`, a
/// path that does not exist. Tried last, so the image's answer is unchanged.
pub(crate) fn served_tree(root: &Path, directory_name: &str) -> PathBuf {
    directory_name
        .strip_prefix("APK:")
        .and_then(|bare| tree_in_root(root, bare))
        .or_else(|| tree_in_root(root, directory_name))
        .or_else(|| {
            CHECKOUT_NAMES
                .iter()
                .filter(|(served, _)| *served == directory_name)
                .find_map(|(_, on_disk)| tree_in_root(root, on_disk))
        })
        .unwrap_or_else(|| root.join(directory_name))
}

/// A served tree's name on a source checkout, where it is not its own.
const CHECKOUT_NAMES: [(&str, &str); 1] = [("APK:BareMetal", "NODE.BareMetal/SRC")];

pub(crate) fn mount_repository_trees(mut app: Router, root: &Path) -> Router {
    for (directory_name, mount) in SERVED_TREES {
        let directory =
            served_tree(root, directory_name);
        app = mount_tree(app, mount, directory_name, directory);
    }
    app
}

/// The prefix rewrite, as a `from_fn` middleware body.
///
/// It has to run BEFORE the router matches. `main` is what puts it there, by
/// wrapping the finished `Router` rather than calling `Router::layer` -- see
/// the note at that call site, which is a fact about assembly order and stays
/// with the assembly.
pub(crate) async fn rewrite_prefix_middleware(
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    if let Some(rewritten) = rewrite_repository_prefix(request.uri().path()) {
        let query = request.uri().query().map(|q| format!("?{q}")).unwrap_or_default();
        if let Ok(uri) = format!("{rewritten}{query}").parse() {
            *request.uri_mut() = uri;
        }
    }
    next.run(request).await
}

