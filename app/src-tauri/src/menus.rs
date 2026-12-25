//! The menu at the top of the screen, and the one behind a right click on the menu bar icon.

use crate::{protection, service, show};
use serde_json::json;
use std::sync::Mutex;
use tauri::{
    ActivationPolicy, AppHandle, Manager, Wry,
    menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder},
};

const NAME: &str = "Guardian Shield";

/// What the menu of the icon depends on.
#[derive(Clone, PartialEq)]
pub struct Now {
    /// As the icon shows it.
    pub state: &'static str,
    pub running: bool,
    /// Also while something waits, which the icon shows instead.
    pub paused: bool,
    pub waiting: usize,
    /// New versions have to wait at all.
    pub waits: bool,
}

/// A line without a name is a separator, and one without an id only tells something.
type Line = (&'static str, String);

fn lines(now: &Now) -> Vec<Line> {
    let line = |id, text: &str| (id, text.to_owned());
    let separator = || line("", "");
    let off = now.state == "off";
    let mut lines = vec![line(
        "",
        match now.state {
            _ if !now.running => "The Service Is Not Running",
            "off" => "Protection Is Off",
            _ if now.paused => "The Wait Is Paused",
            _ => "Protection Is On",
        },
    )];
    lines.push(separator());
    lines.push(line("open", &format!("Open {NAME}")));
    match now.waiting {
        0 => {}
        1 => lines.push(line("approvals", "1 Package Waits for You…")),
        n => lines.push(("approvals", format!("{n} Packages Wait for You…"))),
    }
    lines.push(separator());
    match now.state {
        _ if !now.running => lines.push(line("setup", "See What to Do…")),
        "off" => lines.push(line("on", "Turn On Protection")),
        _ if now.paused => lines.push(line("resume", "Resume the Wait")),
        _ if now.waits => lines.push(line("pause", "Pause the Wait for 15 Minutes")),
        _ => {}
    }
    lines.extend([
        line("projects", "Projects"),
        line("history", "History"),
        line("settings", "Settings…"),
        separator(),
        line("quit", &format!("Quit {NAME}")),
    ]);
    if now.running && !off {
        lines.push(line("", "Protection Stays On Without the App"));
    }
    lines
}

pub fn for_icon(app: &AppHandle, now: &Now) -> tauri::Result<Menu<Wry>> {
    let mut menu = MenuBuilder::new(app);
    for (id, text) in lines(now) {
        menu = match (id, text.as_str()) {
            ("", "") => menu.separator(),
            ("", text) => menu.item(&MenuItemBuilder::new(text).enabled(false).build(app)?),
            (id, text) => menu.item(&MenuItemBuilder::with_id(id, text).build(app)?),
        };
    }
    menu.build()
}

/// Replaces the menu only when it says something else, since it could be open.
pub fn update(app: &AppHandle, now: Now) {
    static SHOWN: Mutex<Option<Now>> = Mutex::new(None);
    let mut shown = SHOWN.lock().unwrap();
    if shown.as_ref() == Some(&now) {
        return;
    }
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("tray"), for_icon(app, &now))
        && tray.set_menu(Some(menu)).is_ok()
    {
        *shown = Some(now);
    }
}

/// Like the usual one, but ⌘Q leaves the menu bar icon there. Quitting from the Dock, or when the Mac shuts down, ends the app.
pub fn for_app(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let own = SubmenuBuilder::new(app, NAME)
        .about(None)
        .separator()
        .item(&MenuItemBuilder::with_id("settings", "Settings…").accelerator("Cmd+,").build(app)?)
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&MenuItemBuilder::with_id("close", "Close to Menu Bar").accelerator("Cmd+Q").build(app)?)
        .item(&MenuItemBuilder::with_id("quit", format!("Quit {NAME} Completely")).accelerator("Cmd+Alt+Q").build(app)?)
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit").undo().redo().separator().cut().copy().paste().select_all().build()?;
    let window = SubmenuBuilder::new(app, "Window").minimize().maximize().separator().close_window().build()?;
    MenuBuilder::new(app).items(&[&own, &edit, &window]).build()
}

/// Hides the windows. The icon stays, and with it notifications and questions.
pub fn close(app: &AppHandle) {
    for w in app.webview_windows().values() {
        let _ = w.hide();
    }
    let _ = app.set_activation_policy(ActivationPolicy::Accessory);
}

pub fn chosen(app: &AppHandle, id: &str) {
    match id {
        "open" => show(app, ""),
        "approvals" | "projects" | "history" | "settings" | "setup" => show(app, id),
        "close" => close(app),
        "quit" => app.exit(0),
        "pause" => act(app, async { service::act(json!({ "command": "allow-all", "minutes": 15 })).await.map(drop) }),
        "resume" => act(app, async { service::act(json!({ "command": "resume" })).await.map(drop) }),
        "on" => act(app, protection(true)),
        _ => {}
    }
}

/// A menu has no place for an error, so the window shows how things are.
fn act(app: &AppHandle, action: impl Future<Output = Result<(), String>> + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = action.await
            && e != "cancelled"
        {
            guardian_log::error!("from the menu: {e}");
            show(&app, "setup");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_offers_what_fits() {
        let ids = |state, running, waiting, waits| {
            lines(&Now { state, running, waiting, waits, paused: false })
                .into_iter()
                .map(|l| l.0)
                .filter(|id| !id.is_empty())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("ok", true, 0, true), ["open", "pause", "projects", "history", "settings", "quit"]);
        assert_eq!(ids("waiting", true, 2, true)[1..3], ["approvals", "pause"]);
        let paused = lines(&Now { state: "waiting", running: true, paused: true, waiting: 1, waits: true });
        assert!(paused.iter().any(|l| l.0 == "resume") && !paused.iter().any(|l| l.0 == "pause"));
        assert_eq!(ids("ok", true, 0, false)[1], "projects", "there is no wait to pause");
        assert_eq!(ids("off", true, 0, true)[1], "on");
        assert_eq!(ids("off", false, 0, true)[1], "setup");
        let promise =
            |state, running| lines(&Now { state, running, paused: false, waiting: 0, waits: true }).last().unwrap().1.contains("Stays On");
        assert!(promise("ok", true) && !promise("off", true) && !promise("off", false));
    }
}
