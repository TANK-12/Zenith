//! Zenith's Rust app hub and native Forge apps: declarative registry, pins,
//! recents and pure-Rust app backends.

pub mod calendar;
pub mod clipboard;
pub mod files;
pub mod hub;
pub mod json;
pub mod librarian;
pub mod logs;
pub mod mission;
pub mod prompts;
pub mod util;
pub mod wallpapers;

use hub::{ActivityEvent, HubStore};
use std::path::Path;
use util::json_err;

/// This crate's name, as the dev map and logs show it.
pub const NAME: &str = "zenith-hub";

/// Execution context passed to per-app Rust backends.
pub struct AppContext<'a> {
    /// Zenith home folder (`$ZENITH_HOME`).
    pub home: &'a Path,
    /// User home folder (`$HOME`, isolated in tests via `Config.user_home`).
    pub user_home: &'a Path,
    /// Forge checkout folder (`$FORGE_ROOT`, read-only).
    pub forge_root: &'a Path,
    /// Zenith repository root (`$ZENITH_REPO`, read-only).
    pub repo_root: &'a Path,
    /// Whether the request came over paired remote reach rather than loopback.
    pub remote: bool,
    /// Recent hub app-open events (used by Calendar's timeline).
    pub activity: &'a [ActivityEvent],
    /// Recent `zenithd` notices `(at_ms, text)` (used by Logs).
    pub notices: &'a [(u64, String)],
}

/// Checks whether a native app declared `localOnly` in `hub-apps.json`.
pub fn is_local_only(registry_text: &str, app_id: &str) -> bool {
    let Ok(reg) = json::parse(registry_text) else {
        return true;
    };
    reg.get("apps")
        .and_then(json::Value::as_array)
        .and_then(|arr| arr.iter().find(|a| a.str_of("id") == Some(app_id)))
        .and_then(|a| a.bool_of("localOnly"))
        .unwrap_or(false)
}

/// Dispatches `GET /api/hub` and `POST /api/hub/<action>`.
pub fn dispatch_hub(
    store: &mut HubStore,
    registry_text: &str,
    forge_apps_text: &str,
    remote: bool,
    method: &str,
    action: &str,
    body: &str,
) -> (u16, String) {
    let registry = json::parse(registry_text).unwrap_or(json::Value::Null);
    let forge_apps = json::parse(forge_apps_text).unwrap_or(json::Value::Null);
    match (method, action) {
        ("GET", "") => util::json_ok(&store.overview(&registry, &forge_apps, remote)),
        ("POST", act) => hub::handle_hub_post(store, &registry, &forge_apps, remote, act, body),
        _ => json_err(404, "not found"),
    }
}

/// Dispatches `/api/app/<app_id>/<subpath>` to the matching pure-Rust app backend.
pub fn dispatch_app(
    ctx: &AppContext<'_>,
    registry_text: &str,
    app_id: &str,
    method: &str,
    subpath: &str,
    query: &str,
    body: &str,
) -> (u16, String) {
    if ctx.remote && is_local_only(registry_text, app_id) {
        return json_err(403, "this app runs only on the main machine");
    }
    match app_id {
        "calendar" => calendar::handle(ctx, method, subpath, query, body),
        "clipboard" => clipboard::handle(ctx, method, subpath, query, body),
        "files" => files::handle(ctx, method, subpath, query, body),
        "librarian" => librarian::handle(ctx, method, subpath, query, body),
        "logs" => logs::handle(ctx, method, subpath, query, body),
        "mission" => mission::handle(ctx, method, subpath, query, body),
        "prompts" => prompts::handle(ctx, method, subpath, query, body),
        "wallpapers" => wallpapers::handle(ctx, method, subpath, query, body),
        _ => json_err(
            404,
            format!("no Rust backend registered for app '{app_id}'"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_home(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "zenith-hub-test-{tag}-{}-{}",
            std::process::id(),
            util::now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn name_matches_the_folder() {
        assert_eq!(NAME, "zenith-hub");
    }

    #[test]
    fn hub_merges_native_and_bridge_apps_with_pins_recents_and_undo() {
        let home = temp_home("merge");
        let (mut store, note) = HubStore::open(&home);
        assert!(note.is_none());

        let reg = r#"{
            "sections": [{"id": "life", "label": "Life"}, {"id": "system", "label": "System"}],
            "apps": [
                {"id": "today", "label": "Today & Focus", "section": "life", "defaultPinned": true, "replaces": ["focus"]},
                {"id": "files", "label": "Files", "section": "system", "localOnly": true, "replaces": ["files"]}
            ]
        }"#;
        let forge = r#"{
            "forge": "open",
            "apps": [
                {"name": "focus", "label": "Focus", "state": "running", "section": "life"},
                {"name": "claude", "label": "Parley", "state": "running", "section": "assistants"}
            ]
        }"#;

        let (code, body) = dispatch_hub(&mut store, reg, forge, false, "GET", "", "");
        assert_eq!(code, 200);
        let v = json::parse(&body).unwrap();
        assert_eq!(v.get("counts").unwrap().u64_of("native"), Some(2));
        assert_eq!(v.get("counts").unwrap().u64_of("bridge"), Some(2));
        assert_eq!(v.get("counts").unwrap().u64_of("runningBridge"), Some(2));
        assert_eq!(v.get("counts").unwrap().u64_of("portedBridge"), Some(1));
        assert_eq!(v.get("pinned").unwrap().as_array().unwrap().len(), 1);
        assert_eq!(
            v.get("pinned").unwrap().as_array().unwrap()[0].str_of("shortcut"),
            Some("Alt+1")
        );

        // Pin Files, record an open, then undo the pin and verify persistence across reopen.
        let (code, _) = dispatch_hub(
            &mut store,
            reg,
            forge,
            false,
            "POST",
            "pin",
            r#"{"id":"files","label":"Files"}"#,
        );
        assert_eq!(code, 200);
        let (code, _) = dispatch_hub(
            &mut store,
            reg,
            forge,
            false,
            "POST",
            "open",
            r#"{"id":"files","label":"Files","runtime":"rust"}"#,
        );
        assert_eq!(code, 200);

        let (mut reopened, note2) = HubStore::open(&home);
        assert!(note2.is_none());
        let (_, body2) = dispatch_hub(&mut reopened, reg, forge, false, "GET", "", "");
        let v2 = json::parse(&body2).unwrap();
        assert_eq!(v2.get("pinned").unwrap().as_array().unwrap().len(), 2);
        assert_eq!(v2.get("recents").unwrap().as_array().unwrap().len(), 1);
        assert_eq!(reopened.activity().len(), 1);

        // Remote session marks localOnly native app as on-main-machine and refuses dispatch.
        let (_, remote_body) = dispatch_hub(&mut reopened, reg, forge, true, "GET", "", "");
        let vr = json::parse(&remote_body).unwrap();
        let files_remote = &vr.get("nativeApps").unwrap().as_array().unwrap()[1];
        assert_eq!(files_remote.str_of("state"), Some("on-main-machine"));

        let ctx = AppContext {
            home: &home,
            user_home: &home,
            forge_root: &home,
            repo_root: &home,
            remote: true,
            activity: &[],
            notices: &[],
        };
        let (rc, _) = dispatch_app(&ctx, reg, "files", "GET", "", "", "");
        assert_eq!(rc, 403);

        // Undo pin on original store.
        let (uc, ubody) = dispatch_hub(&mut store, reg, forge, false, "POST", "undo", "{}");
        assert_eq!(uc, 200);
        let vu = json::parse(&ubody).unwrap();
        assert_eq!(vu.get("pinned").unwrap().as_array().unwrap().len(), 1);

        let _ = fs::remove_dir_all(&home);
    }
}
