//! The recovery page: plain HTML with forms and no JavaScript, so it works
//! when a face is broken. It shows what Zenith did by itself, every part of
//! Zenith in the undo store with its versions, the latest settings changes,
//! and buttons to roll back, roll forward, undo a settings change or repair.

use crate::core::Core;
use crate::json::Value;
use crate::settings;
use crate::signin;
use crate::util::{html, utc_minute};

const STYLE: &str = "
:root{color-scheme:light dark;--bg:#f6f7f9;--ink:#1d2330;--ink2:#4d5566;--line:#c9ced6;--card:#fff;--btn:#f1f3f6;--edge:#7d8796;--accent:#2f5fb3;--warn:#8a5a00}
@media (prefers-color-scheme:dark){:root{--bg:#14171d;--ink:#e6e9ef;--ink2:#a7afbd;--line:#3d4553;--card:#1b1f27;--btn:#262c36;--edge:#6b7688;--accent:#8fb0f0;--warn:#e0b25c}}
@font-face{font-family:'Adwaita Sans';src:url(/ui/zenith-ui/fonts/AdwaitaSans.ttf)}
body{margin:0;background:var(--bg);color:var(--ink);font:16px/1.5 'Adwaita Sans',system-ui,sans-serif}
main{max-width:680px;margin:0 auto;padding:40px 24px 64px}
.top{display:flex;align-items:baseline;justify-content:space-between;gap:16px;flex-wrap:wrap}
h1{font-size:28px;font-weight:600;margin:0 0 8px}h2{font-size:20px;font-weight:600;margin:32px 0 8px}
p{margin:0 0 12px;color:var(--ink2)}.card{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:16px 20px;margin:12px 0}
table{border-collapse:collapse;width:100%}td,th{text-align:left;padding:6px 8px;border-top:1px solid var(--line);vertical-align:top}
th{color:var(--ink2);font-weight:600;border-top:0}.now td{font-weight:600}.now td:first-child{box-shadow:inset 3px 0 var(--accent)}
td.t{font-variant-numeric:tabular-nums;white-space:nowrap}.s{text-align:right;white-space:nowrap;color:var(--ink2)}
form{display:inline}button{font:inherit;min-height:36px;padding:0 14px;border-radius:8px;border:1px solid var(--edge);background:var(--btn);color:var(--ink);cursor:pointer;margin:8px 8px 0 0}
button:hover{border-color:var(--accent)}button:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
.msg{border-left:4px solid var(--accent)}.msg.wait{border-left-color:var(--warn)}ul{margin:0;padding-left:20px}a{color:var(--accent)}
label{display:block;font-weight:600;margin:0 0 6px}form.unlock{display:block}
form.unlock button{background:var(--accent);border-color:var(--accent);color:var(--bg)}.card p:last-child{margin-bottom:0}
input[type=password]{font:inherit;box-sizing:border-box;width:100%;min-height:40px;padding:0 12px;border-radius:8px;border:1px solid var(--edge);background:var(--bg);color:var(--ink)}
input:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
code{font:14px ui-monospace,monospace;padding:1px 6px;border:1px solid var(--line);border-radius:5px;white-space:nowrap}
";

/// The page's head and the start of its body, under `title`; `reload`
/// seconds later the page loads itself again (no script needed).
fn open(b: &mut String, title: &str, reload: Option<u64>) {
    b.push_str("<!doctype html><html lang=\"en-GB\"><head><meta charset=\"utf-8\">");
    if let Some(secs) = reload {
        b.push_str(&format!("<meta http-equiv=\"refresh\" content=\"{secs}\">"));
    }
    b.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
    b.push_str(&format!("<title>{}</title><style>", html(title)));
    b.push_str(STYLE);
    b.push_str("</style></head><body><main>");
}

/// The page while Zenith is locked: a passcode form (posting to
/// /recovery/unlock with this start's token) and nothing of the store, so
/// the lock opens even when the shell's scripts are broken. `signin` is
/// `signin::Gate::status`.
pub fn locked_page(token: &str, message: Option<&str>, signin: &Value) -> String {
    let wait = signin
        .get("waitSeconds")
        .and_then(Value::as_f64)
        .unwrap_or(0.0) as u64;
    let mut b = String::new();
    // While a wait runs the page comes back by itself just after it ends.
    let damaged = signin.str_of("damaged").is_some();
    open(
        &mut b,
        "Zenith is locked",
        (wait > 0 && !damaged).then_some(wait + 1),
    );
    b.push_str("<div class=\"top\"><h1>Zenith is locked</h1></div>");
    if let Some(d) = signin.str_of("damaged") {
        b.push_str(&format!("<div class=\"card\"><p>{}</p></div>", html(d)));
    } else if wait > 0 {
        // While a wait runs, one line says so: a form now would only be refused.
        b.push_str(&format!(
            "<div class=\"card msg wait\" role=\"status\"><p>Too many wrong tries. This page reloads in {}, then you can try again.</p></div>",
            html(&signin::how_long(wait))
        ));
    } else {
        if let Some(m) = message {
            b.push_str(&format!(
                "<div class=\"card msg\" role=\"status\"><p>{}</p></div>",
                html(m)
            ));
        }
        b.push_str("<p>Type your passcode to unlock Zenith.</p>");
        b.push_str(&format!(
            "<div class=\"card\"><form method=\"post\" action=\"/recovery/unlock\" class=\"unlock\">\
<input type=\"hidden\" name=\"token\" value=\"{}\">\
<label for=\"passcode\">Passcode</label>\
<input id=\"passcode\" name=\"passcode\" type=\"password\" autocomplete=\"off\" spellcheck=\"false\" autocapitalize=\"off\" required autofocus>\
<button type=\"submit\">Unlock</button></form></div>",
            html(token)
        ));
    }
    b.push_str("<p>This locks Zenith, not the whole desktop. Forgot the passcode? Run <code>zenithd signin-reset</code> in a terminal on this machine.</p>");
    b.push_str("</main></body></html>");
    b
}

fn button(action: &str, token: &str, fields: &[(&str, &str)], label: &str) -> String {
    let mut hidden = format!(
        "<input type=\"hidden\" name=\"token\" value=\"{}\">",
        html(token)
    );
    for (k, v) in fields {
        hidden.push_str(&format!(
            "<input type=\"hidden\" name=\"{}\" value=\"{}\">",
            html(k),
            html(v)
        ));
    }
    format!(
        "<form method=\"post\" action=\"{}\">{hidden}<button type=\"submit\">{}</button></form>",
        html(action),
        html(label)
    )
}

/// The page, with an optional message from the last action; `careful`:
/// behaviour sign-in's trust is low, so careful steps need the passcode
/// first, which a form here takes.
pub fn page(core: &Core, token: &str, message: Option<&str>, careful: bool) -> String {
    let mut b = String::new();
    open(&mut b, "Zenith recovery", None);
    b.push_str(
        "<div class=\"top\"><h1>Zenith recovery</h1><a href=\"/\">Return to Zenith</a></div>",
    );
    b.push_str("<p>This page works without scripts, so you can always get back to a steady state. Nothing here deletes anything: rolling back keeps what it replaces, so you can roll forward again.</p>");
    if let Some(m) = message {
        b.push_str(&format!(
            "<div class=\"card msg\" role=\"status\"><p>{}</p></div>",
            html(m)
        ));
    }
    if careful {
        b.push_str(&format!(
            "<div class=\"card\"><p>Typing or mouse rhythm looks unfamiliar, so undoing a change to a careful setting (such as reach on the local network) or rolling settings back needs your passcode first.</p>\
<form method=\"post\" action=\"/recovery/confirm\" class=\"unlock\">\
<input type=\"hidden\" name=\"token\" value=\"{}\">\
<label for=\"passcode\">Passcode</label>\
<input id=\"passcode\" name=\"passcode\" type=\"password\" autocomplete=\"off\" spellcheck=\"false\" autocapitalize=\"off\" required>\
<button type=\"submit\">Confirm</button></form></div>",
            html(token)
        ));
    }

    b.push_str("<h2>The store</h2><div class=\"card\">");
    match &core.store_error {
        None => b.push_str(&format!(
            "<p>The undo store is open at {}.</p>",
            html(&core.store_root().display().to_string())
        )),
        Some(e) => {
            b.push_str(&format!(
                "<p>The undo store at {} will not open: {}</p><p>What is in its folder:</p><ul>",
                html(&core.store_root().display().to_string()),
                html(e)
            ));
            let listing = core.store_listing();
            if listing.is_empty() {
                b.push_str("<li>Nothing, or the folder cannot be read.</li>");
            }
            for l in listing {
                b.push_str(&format!("<li>{}</li>", html(&l)));
            }
            b.push_str("</ul>");
        }
    }
    b.push_str(&button("/recovery/repair", token, &[], "Check and repair"));
    b.push_str("</div>");

    b.push_str("<h2>Safe Mode and mods</h2><div class=\"card\">");
    let safe_on = core.mods.safe_mode;
    b.push_str(&format!(
        "<p>Safe Mode is <strong>{}</strong>. While Safe Mode is on, every Zenith mod and visual tweak stays paused.</p>",
        if safe_on { "on" } else { "off" }
    ));
    b.push_str(&button(
        "/recovery/safe-mode",
        token,
        &[("enabled", if safe_on { "0" } else { "1" })],
        if safe_on {
            "Exit Safe Mode"
        } else {
            "Start Safe Mode"
        },
    ));
    let mods_list = core.mods.list_json();
    let hist = mods_list.get("history");
    if hist.and_then(|h| h.get("canUndo")) == Some(&Value::Bool(true)) {
        let what = hist
            .and_then(|h| h.str_of("undoWhat"))
            .unwrap_or("last mod change");
        b.push_str(&button(
            "/recovery/mods-undo",
            token,
            &[],
            &format!("Undo mod: {what}"),
        ));
    }
    if hist.and_then(|h| h.get("canRedo")) == Some(&Value::Bool(true)) {
        b.push_str(&button("/recovery/mods-redo", token, &[], "Redo mod"));
    }
    let installed = mods_list
        .get("mods")
        .and_then(Value::as_array)
        .unwrap_or(&[]);
    if installed.is_empty() {
        b.push_str("<p>No Zenith mods are installed. Core is completely clean.</p>");
    } else {
        b.push_str("<table><tr><th>Mod</th><th>Kind</th><th>State</th><th>Action</th></tr>");
        for m in installed {
            let id = m.str_of("id").unwrap_or("");
            let name = m.str_of("name").unwrap_or(id);
            let kind = m.str_of("kind").unwrap_or("tool");
            let enabled = m.get("enabled") == Some(&Value::Bool(true));
            let state = if safe_on && enabled {
                "paused (Safe Mode)"
            } else if enabled {
                "enabled"
            } else {
                "switched off"
            };
            b.push_str(&format!(
                "<tr><td><strong>{}</strong></td><td>{}</td><td>{state}</td><td>{}</td></tr>",
                html(name),
                html(kind),
                button(
                    "/recovery/mod-toggle",
                    token,
                    &[("id", id), ("enabled", if enabled { "0" } else { "1" })],
                    if enabled { "Switch off" } else { "Enable" },
                )
            ));
        }
        b.push_str("</table>");
    }
    b.push_str("</div>");

    b.push_str("<h2>What Zenith did by itself</h2><div class=\"card\">");
    if core.notices.is_empty() {
        b.push_str("<p>Nothing since it started.</p>");
    } else {
        b.push_str("<ul>");
        for n in core.notices.iter().rev() {
            b.push_str(&format!(
                "<li>{}: {}</li>",
                html(&utc_minute(n.at)),
                html(&n.text)
            ));
        }
        b.push_str("</ul>");
    }
    b.push_str("</div>");

    b.push_str("<h2>Settings changes</h2><div class=\"card\">");
    match &core.settings {
        None => b.push_str("<p>Settings are not available until the store opens.</p>"),
        Some(s) => {
            let recent = s.recent(10);
            if recent.is_empty() {
                b.push_str("<p>No settings have changed yet.</p>");
            } else {
                b.push_str(
                    "<table><tr><th>When</th><th>What changed</th><th class=\"s\">State</th></tr>",
                );
                let mut seen_current = false;
                for (c, undone) in recent {
                    let state = if undone {
                        "undone"
                    } else if !seen_current {
                        seen_current = true;
                        "current"
                    } else {
                        "earlier"
                    };
                    b.push_str(&format!(
                        "<tr{}><td class=\"t\">{}</td><td>{}</td><td class=\"s\">{state}</td></tr>",
                        if state == "current" {
                            " class=\"now\""
                        } else {
                            ""
                        },
                        html(&utc_minute(c.at)),
                        html(&settings::describe(c, &core.registry)),
                    ));
                }
                b.push_str("</table>");
            }
            if let Some(c) = s.undo_next() {
                let label = format!("Undo: {}", settings::describe(c, &core.registry));
                b.push_str(&button("/recovery/settings-undo", token, &[], &label));
            }
            if let Some(c) = s.redo_next() {
                let label = format!("Redo: {}", settings::describe(c, &core.registry));
                b.push_str(&button("/recovery/settings-redo", token, &[], &label));
            }
        }
    }
    b.push_str("</div>");

    b.push_str("<h2>Parts of Zenith and their versions</h2>");
    let units = core.units_json();
    let list = units.as_array().unwrap_or(&[]);
    if list.is_empty() {
        b.push_str("<div class=\"card\"><p>No parts are installed in the store yet.</p></div>");
    }
    for u in list {
        let name = u.str_of("name").unwrap_or("");
        let current = u.get("current").and_then(|v| v.as_f64()).map(|v| v as u64);
        b.push_str(&format!(
            "<div class=\"card\"><p><strong>{}</strong>: version {} is in use.</p>",
            html(name),
            current
                .map(|v| v.to_string())
                .unwrap_or_else(|| "unknown".into())
        ));
        b.push_str("<table><tr><th>Version</th><th>State</th><th>History</th></tr>");
        for v in u.get("versions").and_then(|v| v.as_array()).unwrap_or(&[]) {
            let n = v.get("version").and_then(|x| x.as_f64()).unwrap_or(0.0) as u64;
            let is_now = v.get("current") == Some(&crate::json::Value::Bool(true));
            let intact = v.get("intact") == Some(&crate::json::Value::Bool(true));
            let state = match (is_now, intact) {
                (true, true) => "in use",
                (true, false) => "in use, damaged",
                (false, true) => "kept",
                (false, false) => "damaged",
            };
            let changes: Vec<String> = v
                .get("changes")
                .and_then(|c| c.as_array())
                .unwrap_or(&[])
                .iter()
                .filter_map(|c| c.as_str().map(html))
                .collect();
            b.push_str(&format!(
                "<tr{}><td>{n}</td><td>{state}</td><td>{}</td></tr>",
                if is_now { " class=\"now\"" } else { "" },
                changes.join("<br>")
            ));
        }
        b.push_str("</table>");
        b.push_str(&button(
            "/recovery/rollback",
            token,
            &[("unit", name)],
            "Roll back one version",
        ));
        b.push_str(&button(
            "/recovery/roll-forward",
            token,
            &[("unit", name)],
            "Roll forward",
        ));
        b.push_str("</div>");
    }
    b.push_str("</main></body></html>");
    b
}
