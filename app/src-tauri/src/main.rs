//! The app: windows, menu bar icon and notifications. All decisions are made by the background service.

mod bridge;
mod claude;
mod editors;
mod import;
mod menus;
mod mode;
mod report;
mod service;
mod uninstall;

use guardian_posture::early::{Early, Release};
use guardian_setup::git_hook::Extras;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};
use tauri::{
    ActivationPolicy, AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, RunEvent, Theme, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
    image::Image,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    window::{Effect, EffectState, EffectsBuilder},
};

type Result<T> = std::result::Result<T, String>;
static APP: OnceLock<AppHandle> = OnceLock::new();
/// Only one round of notifications at a time, or one could be shown twice.
static NOTICING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Whether another round is already in line. It sees everything that changed up to when it starts.
static NEXT: AtomicBool = AtomicBool::new(false);
/// The held downloads that were told about.
static TOLD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// Whether the service answered the last time.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// When the pause ends that the menu bar icon shows. 0 without one.
static PAUSED_UNTIL: AtomicI64 = AtomicI64::new(0);
/// Where the menu bar icon is, so the small window can hang below it.
static ICON: Mutex<Option<(f64, f64)>> = Mutex::new(None);
/// When the small window was last hidden because something else was clicked.
static BLURRED: Mutex<Option<Instant>> = Mutex::new(None);
/// Whether the small window was open when the button went down on the menu bar icon.
static WAS_OPEN: AtomicBool = AtomicBool::new(false);

fn main() {
    service::drop_foreign_connections();
    claude::forget();
    if let Ok(folder) = logs() {
        let _ = std::fs::create_dir_all(&folder).and_then(|()| guardian_log::start(&folder.join("app.log")));
    }
    let command = std::env::args().nth(1).filter(|a| matches!(a.as_str(), "on" | "off"));
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            ask,
            ask_together,
            notification_permission,
            allow_notifications,
            checks,
            apply_fix,
            early,
            open_pane,
            report,
            secrets,
            conversation_secrets,
            remove_conversation_secret,
            github_repositories,
            github_audit,
            claude::send_to_claude,
            claude::claude_terminals,
            commit_check,
            set_commit_check,
            protection,
            open_screen,
            open_settings,
            menu_size,
            menu_close,
            setup_state,
            setup_apply,
            mode::mode_plan,
            mode::mode_switch,
            install_service,
            install_command,
            remove_command,
            install_container,
            remove_container,
            setup_undo,
            uninstall::uninstall,
            uninstall::leave,
            skill_state,
            skill_install,
            skill_remove,
            open_link,
            theme,
            confirm_with,
            login,
            choose_folder,
            show_folder,
            editors::installed_extensions,
            import::import_state,
            import::import_run,
            import::import_stop,
            check_repositories
        ])
        .menu(menus::for_app)
        .on_menu_event(|app, event| menus::chosen(app, event.id().as_ref()))
        .on_window_event(|window, event| match event {
            // The menu bar icon stays, so protection and notifications go on.
            WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                api.prevent_close();
                menus::close(window.app_handle());
            }
            WindowEvent::Focused(false) if window.label() == "menu" && window.is_visible().unwrap_or(false) => {
                *BLURRED.lock().unwrap() = Some(Instant::now());
                let _ = window.hide();
            }
            _ => {}
        })
        .setup(move |app| {
            let app = app.handle().clone();
            let _ = APP.set(app.clone());
            app.set_activation_policy(ActivationPolicy::Accessory)?;
            if let Some(command) = command.clone() {
                // For `guardian on` and `guardian off`: no window, one line as the answer.
                tauri::async_runtime::spawn(async move {
                    println!(
                        "{}",
                        match protection(command == "on").await {
                            Ok(()) => "ok".to_owned(),
                            Err(e) => explain(&e),
                        }
                    );
                    app.exit(0);
                });
                return Ok(());
            }
            start(&app)?;
            std::thread::spawn(session);
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the app starts");
    app.run(|app, event| {
        // A click on the icon in the Dock or in Finder.
        if let RunEvent::Reopen { .. } = event {
            show(app, "");
        }
    });
}

fn start(app: &AppHandle) -> tauri::Result<()> {
    app.set_theme(look(&saved_theme(app)));
    TrayIconBuilder::with_id("tray")
        .icon_templated(icon("ok"))
        .tooltip("Guardian Shield")
        .menu(&menus::for_icon(app, &menus::Now { state: "ok", running: true, paused: false, waiting: 0, waits: true })?)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            let TrayIconEvent::Click { button: MouseButton::Left, button_state, rect, .. } = event else { return };
            if button_state == MouseButtonState::Down {
                // The press alone can already take the focus away, which hides the window before the button is up.
                let visible = tray.app_handle().get_webview_window("menu").is_some_and(|w| w.is_visible().unwrap_or(false));
                WAS_OPEN.store(was_open(visible, BLURRED.lock().unwrap().map(|at| at.elapsed())), Ordering::Release);
                return;
            }
            let (at, size) = (rect.position.to_physical::<f64>(1.0), rect.size.to_physical::<f64>(1.0));
            *ICON.lock().unwrap() = Some((at.x + size.width / 2.0, at.y + size.height));
            toggle_menu(tray.app_handle(), WAS_OPEN.swap(false, Ordering::AcqRel));
        })
        .build(app)?;
    let menu = WebviewWindowBuilder::new(app, "menu", WebviewUrl::App("index.html#menu".into()))
        .title("Guardian Shield")
        .inner_size(336.0, 300.0)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .effects(EffectsBuilder::new().effect(Effect::HudWindow).state(EffectState::Active).radius(14.0).build());
    menu.build()?;
    bridge::notifications(chosen);
    let handle = app.clone();
    std::thread::spawn(move || service::watch(|running| changed(&handle, running)));
    import::repeat(app.clone());
    tauri::async_runtime::spawn(async {
        loop {
            tell_whether_we_can_tell().await;
            tokio::time::sleep(Duration::from_secs(20)).await;
        }
    });
    // With the Mac it starts quietly in the menu bar.
    if !bridge::opened_at_login() {
        show(app, "");
    }
    Ok(())
}

fn icon(state: &str) -> Image<'static> {
    let png: &[u8] = match state {
        "waiting" => include_bytes!("../icons/tray-waiting.png"),
        "paused" => include_bytes!("../icons/tray-paused.png"),
        "off" => include_bytes!("../icons/tray-off.png"),
        _ => include_bytes!("../icons/tray-ok.png"),
    };
    Image::from_bytes(png).expect("our own icon")
}

/// Shows the main window, optionally at one screen.
fn show(app: &AppHandle, screen: &str) {
    let _ = app.set_activation_policy(ActivationPolicy::Regular);
    // The Dock forgets it whenever the app leaves.
    tauri::async_runtime::spawn(bridge::call("dock-icon", ""));
    if let Some(w) = app.get_webview_window("main") {
        let _ = (w.show(), w.unminimize(), w.set_focus());
        if !screen.is_empty() {
            let _ = app.emit_to("main", "go", screen);
        }
        return;
    }
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App(format!("index.html#{screen}").into()))
        .title("Guardian Shield")
        .inner_size(1120.0, 780.0)
        .min_inner_size(640.0, 480.0)
        // On a small screen the window would start larger than it.
        .prevent_overflow()
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .transparent(true)
        .effects(EffectsBuilder::new().effect(Effect::Sidebar).state(EffectState::FollowsWindowActiveState).build())
        .center();
    if let Ok(w) = window.build() {
        let _ = w.set_focus();
    }
}

/// Whether a press on the icon is meant to close the small window: it is open, or the press itself just hid it.
fn was_open(visible: bool, blurred: Option<Duration>) -> bool {
    visible || blurred.is_some_and(|ago| ago < Duration::from_millis(300))
}

/// A click on the icon opens the small window, and the next one closes it.
fn toggle_menu(app: &AppHandle, open: bool) {
    let Some(w) = app.get_webview_window("menu") else { return };
    if open {
        let _ = w.hide();
        // Otherwise our main window would come to the front, which nobody asked for.
        bridge::give_front_back();
        return;
    }
    place_menu(app);
    bridge::keep_front();
    let _ = (w.show(), w.set_focus());
}

fn place_menu(app: &AppHandle) {
    let (Some(w), Some((x, y))) = (app.get_webview_window("menu"), *ICON.lock().unwrap()) else { return };
    let Ok(size) = w.outer_size() else { return };
    let (mut left, mut gap) = (x - f64::from(size.width) / 2.0, 6.0);
    // On the screen with the icon, and never beyond its right edge.
    let screens = w.available_monitors().unwrap_or_default();
    if let Some(m) =
        screens.iter().find(|m| (f64::from(m.position().x)..f64::from(m.position().x) + f64::from(m.size().width)).contains(&x))
    {
        gap *= m.scale_factor();
        left = left.min(f64::from(m.position().x) + f64::from(m.size().width) - f64::from(size.width) - gap);
    }
    let _ = w.set_position(PhysicalPosition::new(left, y + gap));
}

/// The service has something new, or it came or went.
fn changed(app: &AppHandle, running: bool) {
    let _ = app.emit("changed", running);
    let app = app.clone();
    if RUNNING.swap(running, Ordering::AcqRel) && !running {
        tauri::async_runtime::spawn(gone());
    }
    tauri::async_runtime::spawn(async move {
        // A change during a round must not be lost: what it was about may be waiting for an answer right now.
        if NEXT.swap(true, Ordering::AcqRel) {
            return;
        }
        let one = NOTICING.lock().await;
        NEXT.store(false, Ordering::Release);
        let (state, waiting) = notice(&app, running).await;
        let waits = service::ask(json!({ "command": "settings" })).await.is_ok_and(|s| s["min_age"] != 0);
        drop(one);
        if let Some(tray) = app.tray_by_id("tray") {
            let _ = tray.set_icon_templated(Some(icon(state)));
            let _ = tray.set_tooltip(Some(match state {
                "waiting" => "Guardian Shield: a package waits for you",
                "paused" => "Guardian Shield: the wait is paused",
                "off" => "Guardian Shield: protection is off",
                _ => "Guardian Shield",
            }));
        }
        menus::update(&app, menus::Now { state, running, paused: PAUSED_UNTIL.load(Ordering::Acquire) != 0, waiting, waits });
        // The number on the icon in the Dock. It belongs to the app, so any window will do.
        if let Some(w) = app.get_webview_window("menu") {
            let _ = w.set_badge_count(i64::try_from(waiting).ok().filter(|n| *n > 0));
        }
    });
}

/// Tells that the service ended, unless it is back soon, as after an update.
async fn gone() {
    tokio::time::sleep(Duration::from_secs(45)).await;
    if !RUNNING.load(Ordering::Acquire) && !uninstall::GONE.load(Ordering::Acquire) {
        let about = json!({ "screen": "setup" }).to_string();
        let _ = bridge::call("notify", &json!({ "id": "gone", "kind": "bad", "title": "The background service stopped", "body": "Package downloads fail until it runs again. Open Guardian Shield to start it.", "about": about }).to_string()).await;
    }
}

/// The service does not tell when a pause runs out, so look again then.
fn look_again(app: &AppHandle, until: i64) {
    if PAUSED_UNTIL.swap(until, Ordering::AcqRel) == until || until == 0 {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let end = SystemTime::UNIX_EPOCH + Duration::from_secs(until.unsigned_abs() + 1);
        // In short steps, as a timer stands still while the Mac sleeps.
        while let Ok(left) = end.duration_since(SystemTime::now()) {
            tokio::time::sleep(left.min(Duration::from_secs(20))).await;
            if PAUSED_UNTIL.load(Ordering::Acquire) != until {
                return;
            }
        }
        changed(&app, true);
    });
}

/// Tells about what is new since the last time, also if the app was not running then. Returns the state of the icon and how many packages wait for an answer.
async fn notice(app: &AppHandle, running: bool) -> (&'static str, usize) {
    let file = app.path().app_data_dir().unwrap_or_else(|_| PathBuf::from("/nonexistent")).join("noticed");
    let since = std::fs::read_to_string(&file).ok().and_then(|t| t.trim().parse::<i64>().ok());
    if !running {
        return ("off", 0);
    }
    let Ok(n) = service::ask(json!({ "command": "notices", "since": since.unwrap_or(i64::MAX) })).await else { return ("off", 0) };
    if let (Some(folder), Some(now)) = (file.parent(), n["now"].as_i64()) {
        let _ = std::fs::create_dir_all(folder);
        let _ = std::fs::write(&file, now.to_string());
    }
    let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let list = |k: &str| n[k].as_array().cloned().unwrap_or_default();
    let place = |v: &Value| {
        v["project"]
            .as_str()
            .and_then(|p| p.rsplit('/').next())
            .filter(|p| !p.is_empty())
            .map_or("Something on this Mac".to_owned(), str::to_owned)
    };
    let mut out = Vec::new();
    let mut waiting = list("waiting");
    waiting.retain(|w| is_news(&mut TOLD.lock().unwrap(), w));
    for w in waiting.iter().take(3) {
        let old = w["used"].as_str().map_or(String::new(), |v| format!(" {v} still works."));
        let agent = if text(w, "note").is_empty() { "" } else { "An agent asks for it. " };
        let why = match text(w, "why").as_str() {
            "" => "too new",
            "other-signer" => "signed with a new key",
            _ => "not signed",
        };
        // A download that is kept open asks for an answer now.
        let body = match w["held_until"].as_i64() {
            Some(until) => {
                let minutes = (until - n["now"].as_i64().unwrap_or(until) + 59).max(60) / 60;
                let minutes = if minutes == 1 { "a minute".to_owned() } else { format!("{minutes} minutes") };
                format!("{agent}{} is waiting for it. Allow it within {minutes}, or it is refused: it is {why}.", place(w))
            }
            None => format!("{agent}{} asked for it, but it is {why}.{old}", place(w)),
        };
        out.push(("waiting", w.clone(), format!("{} {} waits", text(w, "package"), text(w, "version")), body));
    }
    if waiting.len() > 3 {
        out.push((
            "more",
            json!({ "screen": "approvals" }),
            "More versions wait".into(),
            format!("{} more than shown. Open Guardian Shield to decide.", waiting.len() - 3),
        ));
    }
    for b in list("blocked").iter().take(3) {
        let why = match text(b, "reason").as_str() {
            "malware" => "It is known malware.",
            "vulnerable" => "It has a serious known problem.",
            "insecure" => "It was asked for without encryption.",
            "denied" => "It is on your Never allow list.",
            _ => "It was changed after it was published.",
        };
        out.push((
            "bad",
            b.clone(),
            format!("{} {} was blocked", text(b, "package"), text(b, "version")),
            format!("{why} {} asked for it.", place(b)),
        ));
    }
    if n["confirmation_reset"] == true {
        out.push((
            "bad",
            json!({ "screen": "settings" }),
            "Your password can confirm again".into(),
            "An administrator removed “Fingerprint only” or the PIN. If that wasn’t you, look into it.".into(),
        ));
    }
    if n["changed_outside"] == true {
        out.push((
            "bad",
            json!({ "screen": "history" }),
            "Something changed the rules".into(),
            "Not this app, but another program with administrator rights. See the history and check your settings.".into(),
        ));
    }
    if n["protection_lost"] == true {
        out.push((
            "bad",
            json!({ "screen": "setup" }),
            "Packages are no longer checked".into(),
            "The network extension is off or doesn’t answer. Open Guardian Shield to turn it on again.".into(),
        ));
    }
    if n["containers_lost"] == true {
        out.push(("bad", json!({ "screen": "history" }), "Containers are no longer checked".into(), "Another program changed the packet filter of macOS, and Guardian Shield could not put its rules back. Restart the Mac, or that program.".into()));
    }
    for m in list("moved").iter().take(3) {
        let title = format!("{} {} moved", text(m, "package"), text(m, "version"));
        let body = "The same version now stands for other code. Do not update until its authors explain it.";
        out.push(("bad", json!({ "screen": "overview" }), title, body.into()));
    }
    for d in list("differing").iter().take(3) {
        let title = format!("Check {} {}", text(d, "package"), text(d, "version"));
        let body = format!("The downloaded file is not the one {} lists. It was not blocked.", text(d, "name"));
        out.push(("bad", json!({ "screen": "packages" }), title, body));
    }
    // What is about an extension has words of its own.
    let (add_ons, alerts): (Vec<_>, Vec<_>) = list("alerts").into_iter().partition(|a| a["noun"].is_string());
    for (about, title, body) in editors::notices(&add_ons).into_iter().take(3) {
        out.push(("bad", about, title, body));
    }
    for a in alerts.iter().filter(|a| a["malware"] == true).take(3) {
        out.push((
            "bad",
            a.clone(),
            format!("{} {} is malware", text(a, "package"), text(a, "version")),
            "You downloaded it before this was known. Some malware reacts to a revoked token, so if you can, remove it before you revoke."
                .into(),
        ));
    }
    // Many at once say one thing: have a look.
    let quiet = |all: &[Value]| all.iter().filter(|a| a["malware"] != true).count();
    let (packages, extensions) = (quiet(&alerts), quiet(&add_ons));
    let rest = packages + extensions;
    if rest > 0 {
        let place = match (packages, extensions) {
            (_, 0) => "In packages your projects use.",
            (0, _) => "About extensions and plugins of your editors. Nothing was removed.",
            _ => "In packages your projects use, and about extensions and plugins of your editors.",
        };
        out.push((
            "bad",
            json!({ "screen": "packages" }),
            format!("{rest} new known {}", if rest == 1 { "problem" } else { "problems" }),
            place.into(),
        ));
    }
    // What a person asked to be told about of what the feeds bring.
    let news = list("news");
    for i in news.iter().take(3) {
        let title = text(i, "subject");
        // Two items about one product have the same title, and neither may replace the other.
        let about = json!({ "screen": "news", "id": format!("{} {}", text(i, "feed"), text(i, "key")) });
        out.push(("news", about, title, format!("{} ({})", text(i, "title"), text(i, "source"))));
    }
    if news.len() > 3 {
        let title = format!("{} more for your alerts", news.len() - 3);
        out.push(("news", json!({ "screen": "news" }), title, "Open News to read them.".into()));
    }
    for (kind, about, title, body) in out {
        // What opens a screen is told apart by its title, unless it names itself.
        let id = if let Some(id) = about["id"].as_str() {
            id.to_owned()
        } else if about["screen"].is_string() {
            title.clone()
        } else {
            format!("{}{}{}", text(&about, "ecosystem"), text(&about, "package"), text(&about, "version"))
        };
        let mut notification = json!({ "id": id, "kind": kind, "title": title, "body": body, "about": about.to_string() });
        if about["held_until"].is_i64() {
            notification["sound"] = "yes".into();
        }
        let _ = bridge::call("notify", &notification.to_string()).await;
    }
    look_again(app, n["paused_until"].as_i64().unwrap_or(0));
    if n["off"] == true || n["protection"] == "off" {
        return ("off", 0);
    }
    let all = service::ask(json!({ "command": "notices", "since": 0 })).await.unwrap_or_default();
    match all["waiting"].as_array().map_or(0, Vec::len) {
        0 if n["paused_until"].is_i64() => ("paused", 0),
        0 => ("ok", 0),
        waiting => ("waiting", waiting),
    }
}

/// Whether something that waits is still to be told about. The service names a held download for as long as it is held.
fn is_news(told: &mut BTreeSet<String>, w: &Value) -> bool {
    let Some(until) = w["held_until"].as_i64() else { return true };
    told.insert(format!("{} {} {} {until}", w["ecosystem"], w["package"], w["version"]))
}

/// A button of a notification was pressed.
fn chosen(answer: &str) {
    let (action, about) = answer.split_once(' ').unwrap_or((answer, "{}"));
    let about: Value = serde_json::from_str(about).unwrap_or_default();
    let command =
        |name: &str| json!({ "command": name, "ecosystem": about["ecosystem"], "package": about["package"], "version": about["version"] });
    let command = match action {
        "allow" => command("allow"),
        "wait" => command("keep-waiting"),
        _ => {
            if let Some(app) = APP.get() {
                show(app, about["screen"].as_str().unwrap_or("approvals"));
            }
            return;
        }
    };
    tauri::async_runtime::spawn(service::act(command));
}

/// For the few errors that need more than their own words.
fn explain(e: &str) -> String {
    match e {
        "not-removed-off" => "Nothing was removed, but protection is still off. Turn it on again.".into(),
        "cancelled" => "Cancelled. Nothing was changed.".into(),
        "not-running" => "The background service is not running.".into(),
        "needs-approval" => {
            "macOS asks for your permission first: System Settings > General > Login Items & Extensions > Network Extensions.".into()
        }
        "needs-restart" => "Restart the Mac to finish.".into(),
        "no-fingerprint" => "Touch ID is not available. If it stays that way: sudo guardian reset-confirmation".into(),
        "fingerprints-changed" => "The fingerprints of this Mac changed. If that was you: sudo guardian reset-confirmation".into(),
        _ if e.starts_with("pin-w") => "Too many wrong PINs. Wait a while, then try again.".into(),
        _ => e.into(),
    }
}

/// Every question and command of the windows for the service.
#[tauri::command]
async fn ask(command: Value) -> Result<Value> {
    if command["command"] == "protection" {
        // The network extension belongs to it.
        return protection(command["on"] == true).await.map(|()| json!({ "ok": true }));
    }
    let holds = command["command"] == "set" && command["key"] == "hold_minutes";
    let answer = service::act(command).await?;
    // Otherwise the first download after switching it on would not be held yet.
    if holds {
        tell_whether_we_can_tell().await;
    }
    Ok(answer)
}

/// What macOS allows: `allowed`, `ask`, `denied` or `silent`. Asking this shows no question.
#[tauri::command]
async fn notification_permission() -> Result<String> {
    bridge::call("notification-permission", "").await
}

/// Has macOS ask, or opens its settings where only the person can change the answer.
#[tauri::command]
async fn allow_notifications() -> Result<String> {
    let now = bridge::call("allow-notifications", "").await?;
    // The next download is held without waiting for the next look.
    tell_whether_we_can_tell().await;
    Ok(now)
}

/// Whether a notification would reach the person now.
async fn can_tell() -> bool {
    bridge::call("can-tell", "").await.is_ok_and(|a| a == "on")
}

/// A download only waits for an answer while the person can be told about it, so the service hears that again and again.
async fn tell_whether_we_can_tell() {
    let holds = service::ask(json!({ "command": "settings" })).await.is_ok_and(|s| s["hold_minutes"].as_i64().is_some_and(|m| m > 0));
    if holds {
        let on = can_tell().await;
        let _ = service::ask(json!({ "command": "can-tell", "on": on })).await;
    }
}

/// Allowing and keeping back several versions at once, with one confirmation.
#[tauri::command]
async fn ask_together(commands: Vec<Value>) -> Result<()> {
    service::act_on_all(commands).await
}

#[tauri::command]
async fn protection(on: bool) -> Result<()> {
    let done = switch(on).await;
    match &done {
        Ok(()) => guardian_log::info!(on, "protection was switched"),
        Err(e) => guardian_log::error!(on, "protection was not switched: {e}"),
    }
    done
}

async fn switch(on: bool) -> Result<()> {
    if on {
        bridge::call("activate", "").await?;
        bridge::call("start", "").await?;
        return service::act(json!({ "command": "protection", "on": true })).await.map(drop);
    }
    // Works without the service as well: then registries cannot be reached at all, and this is the way out.
    match service::act(json!({ "command": "protection", "on": false })).await {
        Err(e) if e != "not-running" => return Err(e),
        _ => {}
    }
    bridge::call("stop", "").await.map(drop)
}

#[tauri::command]
fn open_screen(app: AppHandle, screen: String) {
    if let Some(w) = app.get_webview_window("menu") {
        let _ = w.hide();
    }
    show(&app, &screen);
}

#[tauri::command]
async fn open_settings() -> Result<()> {
    bridge::call("open", "x-apple.systempreferences:com.apple.LoginItems-Settings.extension").await.map(drop)
}

/// How many days new versions wait. The fixes for the tools use the same.
async fn chosen_wait() -> u32 {
    let days = service::ask(json!({ "command": "settings" })).await.ok().and_then(|s| s["min_age"].as_u64()?.try_into().ok());
    days.unwrap_or(guardian_posture::USUAL_WAIT)
}

/// How well this Mac is set up, as far as every user can read it. The service tells the rest.
#[tauri::command]
async fn checks() -> Result<Value> {
    let (home, wait) = (home()?, chosen_wait().await);
    let all = tauri::async_runtime::spawn_blocking(move || guardian_posture::mine(&home, wait)).await.map_err(|e| e.to_string())?;
    serde_json::to_value(all).map_err(|e| e.to_string())
}

/// Makes the change that was shown for a check, then checks again. The window never says what to write, only what the
/// person saw, and nothing else is done.
#[tauri::command]
async fn apply_fix(id: String, shown: Value) -> Result<Value> {
    let (home, wait) = (home()?, chosen_wait().await);
    let (changes, now) = guardian_posture::fix(&home, wait, &id);
    if changes.is_empty() || json!(now) != shown {
        return Err("This changed in the meantime. Check again.".into());
    }
    for c in changes {
        guardian_setup::replace(&c.file, c.before.as_deref(), &c.after).map_err(|e| e.to_string())?;
        guardian_log::info!(id, "a setting of a tool was fixed");
    }
    serde_json::to_value(guardian_posture::again(&home, wait, &id)).map_err(|e| e.to_string())
}

/// How to use a version that a person just allowed, in tools with a wait of their own.
#[tauri::command]
async fn early(ecosystem: String, package: String, version: String, asked: String) -> Result<Vec<Early>> {
    let release = Release { ecosystem: &ecosystem, package: &package, version: &version };
    Ok(guardian_posture::early::early(&home()?, &release, &asked))
}

/// Everything that helps to find a problem of this app, without names of projects, packages or servers.
#[tauri::command]
async fn report() -> Result<String> {
    Ok(report::text(&setup_state().await?, &logs()?.join("app.log")).await)
}

/// The folders of the known projects that are still there.
async fn project_folders() -> Vec<PathBuf> {
    // Without the service, the usual places are still worth a look.
    service::ask(json!({ "command": "projects" })).await.map(|answer| folders_in(&answer)).unwrap_or_default()
}

/// The folders of the projects in the service's answer, without the deleted ones.
fn folders_in(answer: &Value) -> Vec<PathBuf> {
    answer["projects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["gone"].is_null() || p["gone"] == false)
        .filter_map(|p| p["path"].as_str())
        .filter(|p| p.starts_with('/'))
        .map(PathBuf::from)
        .collect()
}

/// What the last look through the conversations saw, so that the next one reads only changed files. Holds no secret.
static SEEN: LazyLock<Mutex<guardian_secrets::Cache>> = LazyLock::new(Mutex::default);

/// Runs a look through the conversations, or a change of them, off the thread of the windows. One at a time.
async fn in_conversations<T: serde::Serialize + Send + 'static>(
    run: impl FnOnce(&Path, &[PathBuf], &mut guardian_secrets::Cache) -> std::result::Result<T, &'static str> + Send + 'static,
) -> Result<Value> {
    let folders = project_folders().await;
    let home = home()?;
    let done = tauri::async_runtime::spawn_blocking(move || {
        // A look that failed half way left nothing wrong behind.
        let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
        run(&home, &folders, &mut seen)
    });
    serde_json::to_value(done.await.map_err(|e| e.to_string())??).map_err(|e| e.to_string())
}

/// Secrets that ended up in conversations with AI agents. Like the list of secrets in files, only when a person asks,
/// and neither the service nor agents get it.
#[tauri::command]
async fn conversation_secrets() -> Result<Value> {
    in_conversations(|home, folders, seen| Ok(guardian_secrets::conversations(home, folders, seen))).await
}

/// Overwrites one of them in every conversation that holds it. The window asks the person first.
#[tauri::command]
async fn remove_conversation_secret(id: String) -> Result<Value> {
    in_conversations(move |home, folders, seen| guardian_secrets::remove_from_conversations(home, folders, seen, &id)).await
}

/// Secrets in plain text, and how to move each into a password manager. Only when a person asks for it.
/// Neither the service nor agents get this list: it says where to look.
#[tauri::command]
async fn secrets() -> Result<Value> {
    let folders = project_folders().await;
    let home = home()?;
    let (count, report) = (
        folders.len(),
        tauri::async_runtime::spawn_blocking(move || guardian_secrets::scan(&home, &folders)).await.map_err(|e| e.to_string())?,
    );
    let findings: Vec<Value> = report.findings.iter().map(|f| json!({ "finding": f, "plan": guardian_secrets::plan(f) })).collect();
    Ok(json!({ "findings": findings, "unread": report.unread, "projects": count }))
}

/// The repositories of the person, as their `gh` tells. Only when a person asks for it. Neither the service nor agents
/// get what is found: it says where the weak places are.
#[tauri::command]
async fn github_repositories() -> Result<Value> {
    github(|client| client.repositories()).await
}

/// How well one repository is set up. Only asks GitHub.
#[tauri::command]
async fn github_audit(repository: String) -> Result<Value> {
    github(move |client| client.audit(&repository)).await
}

async fn github<T: serde::Serialize + Send + 'static>(
    ask: impl FnOnce(guardian_github::Client) -> std::result::Result<T, guardian_github::Problem> + Send + 'static,
) -> Result<Value> {
    let home = home()?;
    let answer = tauri::async_runtime::spawn_blocking(move || ask(guardian_github::Client::of(&home)?));
    let answer = answer.await.map_err(|e| e.to_string())?.map_err(|e| e.code())?;
    serde_json::to_value(answer).map_err(|e| e.to_string())
}

/// The check for secrets before commits: whether it is on, what turning it on writes, and which Git runs it.
#[tauri::command]
async fn commit_check() -> Result<Value> {
    use guardian_setup::git_hook::{self, State};
    let places = git_hook::Places::of(&home()?);
    let folder = Path::new(guardian_setup::FOLDER);
    let (on, extras, current, problem) = match git_hook::state(&places, folder) {
        State::Off => (false, Extras::default(), true, None),
        State::On { extras, current } => (true, extras, current, None),
        State::Conflict(why) => (false, Extras::default(), true, Some(why)),
    };
    // Each as the file will be: what is on stays on.
    let preview = |extras| {
        let (file, lines) = git_hook::preview(&places, folder, extras);
        json!({ "file": file.display().to_string(), "lines": lines })
    };
    let gits = tauri::async_runtime::spawn_blocking(git_hook::gits).await.map_err(|e| e.to_string())?;
    let gits: Vec<Value> =
        gits.iter().map(|g| json!({ "path": g.path.display().to_string(), "version": g.version, "covered": g.covered })).collect();
    let services: Vec<Value> = guardian_secrets::forms::services().map(|(name, stops)| json!({ "name": name, "stops": stops })).collect();
    Ok(json!({
        "on": on, "strict": extras.strict, "named": extras.named, "current": current, "problem": problem, "gits": gits, "services": services,
        "preview": preview(Extras::default()), "strict_preview": preview(Extras { strict: true, ..extras }), "named_preview": preview(Extras { named: true, ..extras }),
    }))
}

/// Changes Git's settings as shown before. Checking less needs a person.
#[tauri::command]
async fn set_commit_check(on: bool, strict: bool, named: bool) -> Result<()> {
    use guardian_setup::git_hook::{self, State};
    let was = match git_hook::state(&git_hook::Places::of(&home()?), Path::new(guardian_setup::FOLDER)) {
        State::On { extras, .. } => extras,
        _ => Extras::default(),
    };
    let wanted = on.then_some(Extras { strict, named });
    for command in commit_commands(was, wanted) {
        match service::act(command).await {
            // It can always be turned off, like protection.
            Err(e) if on || e != "not-running" => return Err(e),
            _ => {}
        }
    }
    write_commit_check(wanted)
}

/// What the service is told: one command for each switch that changes, so each is confirmed and kept in the history
/// on its own. `None` turns the check off.
fn commit_commands(was: Extras, wanted: Option<Extras>) -> Vec<Value> {
    let Some(now) = wanted else { return vec![json!({ "command": "commit-check", "skipped": false, "on": false })] };
    let mut all = Vec::new();
    if now.strict != was.strict {
        all.push(json!({ "command": "commit-check", "skipped": true, "on": now.strict }));
    }
    if now.named != was.named {
        all.push(json!({ "command": "commit-check", "named": true, "on": now.named }));
    }
    if all.is_empty() {
        all.push(json!({ "command": "commit-check", "skipped": false, "on": true }));
    }
    all
}

/// Never asks the person. `None` takes our lines out, which leaves Git's settings as they were.
fn write_commit_check(wanted: Option<Extras>) -> Result<()> {
    use guardian_setup::git_hook;
    let places = git_hook::Places::of(&home()?);
    let done = match wanted {
        Some(extras) => git_hook::add(&places, Path::new(guardian_setup::FOLDER), extras),
        None => git_hook::remove(&places).map(drop),
    };
    done.map_err(|e| e.to_string())?;
    guardian_log::info!(on = wanted.is_some(), extras = format!("{wanted:?}"), "the check before commits was changed");
    Ok(())
}

/// The page of System Settings where a person can change what a check found.
#[tauri::command]
async fn open_pane(id: String) -> Result<()> {
    bridge::call("open", guardian_posture::pane(&id).ok_or("there is no page for this")?).await.map(drop)
}

/// Pages about packages and reports, in the browser.
#[tauri::command]
async fn open_link(url: String) -> Result<()> {
    if !url.starts_with("https://") {
        return Err("only web pages can be opened".into());
    }
    bridge::call("open", &url).await.map(drop)
}

/// A project folder, in a Finder window.
#[tauri::command]
async fn show_folder(path: String) -> Result<()> {
    bridge::call("show-folder", &path).await.map(drop)
}

/// Empty if the person chose none.
#[tauri::command]
async fn choose_folder() -> Result<String> {
    bridge::call("choose-folder", "").await
}

fn theme_file(app: &AppHandle) -> Option<PathBuf> {
    Some(app.path().app_data_dir().ok()?.join("theme"))
}

fn saved_theme(app: &AppHandle) -> String {
    theme_file(app).and_then(|f| std::fs::read_to_string(f).ok()).filter(|t| look(t).is_some()).unwrap_or_else(|| "system".into())
}

fn look(name: &str) -> Option<Theme> {
    match name {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        _ => None,
    }
}

/// Which look the windows have. With a name, changes it.
#[tauri::command]
fn theme(app: AppHandle, name: Option<String>) -> Result<String> {
    if let Some(name) = name {
        let file = theme_file(&app).ok_or("no folder for settings")?;
        std::fs::create_dir_all(file.parent().ok_or("no folder for settings")?)
            .and_then(|()| std::fs::write(&file, &name))
            .map_err(|e| e.to_string())?;
        app.set_theme(look(&name));
    }
    Ok(saved_theme(&app))
}

/// The small window is done with.
#[tauri::command]
fn menu_close(app: AppHandle) {
    if let Some(w) = app.get_webview_window("menu") {
        let _ = w.hide();
        bridge::give_front_back();
    }
}

/// The small window is as high as its content.
#[tauri::command]
fn menu_size(app: AppHandle, height: f64) {
    if let Some(w) = app.get_webview_window("menu") {
        let _ = w.set_size(LogicalSize::new(336.0, height.clamp(80.0, 700.0)));
        place_menu(&app);
    }
}

fn tools() -> Result<Vec<guardian_setup::Tool>> {
    let served = guardian_setup::service::served();
    guardian_setup::check(&home()?, &shell(), &PathBuf::from(guardian_setup::FOLDER), served).map_err(|e| e.to_string())
}

/// Whether the service that runs is the one that came with this app.
async fn is_current() -> bool {
    let Ok(ours) = std::env::current_exe().map(|e| e.with_file_name("guardiand")) else { return false };
    let ours = bridge::call("code", &ours.to_string_lossy()).await;
    ours.is_ok() && ours == bridge::call("code", &format!("{}/bin/guardiand", guardian_setup::FOLDER)).await
}

#[tauri::command]
async fn setup_state() -> Result<Value> {
    use guardian_setup::State;
    let served = guardian_setup::service::served();
    let running = guardian_setup::service::is_running();
    let tools: Vec<Value> = if running { tools()? } else { Vec::new() }
        .iter()
        .map(|t| {
            let (state, why) = match &t.state {
                State::Ready => ("ready", ""),
                State::Change { .. } => ("change", ""),
                State::Conflict(why) => ("conflict", why.as_str()),
            };
            json!({ "name": t.name, "file": t.file.display().to_string(), "lines": t.lines, "state": state, "why": why, "server": t.server })
        })
        .collect();
    Ok(json!({
        "service": running && is_current().await,
        "installed": running,
        // With tools asking the server on this Mac, macOS is not meant to trust anything of ours, so nothing is left to do
        // here. `mode` is what tells which of the two it is.
        "trusted": served.is_some() || guardian_setup::service::is_trusted(),
        "mode": mode::Mode::of(served).id(),
        "address": served.map(guardian_setup::service::Served::address),
        "extension": bridge::call("extension", "").await.unwrap_or_default(),
        "extension_old": bridge::call("extension-version", "").await.is_ok_and(|v| v == "old"),
        "command": guardian_setup::service::is_linked(),
        "container": container()?,
        "fingerprint": bridge::call("has-fingerprint", "").await.is_ok(),
        "tools": tools,
        "login": bridge::call("login", "").await.unwrap_or_default() == "on",
    }))
}

/// Changes the settings files as shown before: of one tool, or of all.
#[tauri::command]
fn setup_apply(only: Option<String>) -> Result<()> {
    let served = guardian_setup::service::served();
    guardian_setup::connect(&home()?, &shell(), &PathBuf::from(guardian_setup::FOLDER), served, only.as_deref())
        .map_err(|e| e.to_string())?;
    session();
    Ok(())
}

/// Gives programs outside of a terminal the certificate too, or takes it back.
fn session() {
    let done =
        home().and_then(|home| guardian_setup::session::follow(&home, &PathBuf::from(guardian_setup::FOLDER)).map_err(|e| e.to_string()));
    if let Err(e) = done {
        guardian_log::warn!("the certificate for programs outside of a terminal is not set: {e}");
    }
}

#[tauri::command]
async fn confirm_with(way: String) -> Result<Value> {
    service::confirm_with(&way).await
}

/// Installs the service, or updates it. It also has macOS trust its certificate, unless the person is about to choose the
/// server on this Mac instead (`trust: false`), where nothing of ours is trusted.
#[tauri::command]
async fn install_service(trust: Option<bool>) -> Result<()> {
    use guardian_setup::service;
    as_admin("service install without-trust", "Guardian Shield installs its background service.").await?;
    if trust == Some(false) {
        return Ok(());
    }
    let trusted = tauri::async_runtime::spawn_blocking(|| {
        let needed = service::served().is_none() && !service::is_trusted();
        if needed { service::trust().map_err(|e| e.to_string()) } else { Ok(()) }
    });
    trusted.await.map_err(|e| e.to_string())?.inspect_err(|e| guardian_log::error!("the certificate is not trusted: {e}"))?;
    trust_no_other().await;
    Ok(())
}

/// macOS may still trust certificates that were replaced. Everything works with them there, so a refusal is no error.
async fn trust_no_other() {
    let done = tauri::async_runtime::spawn_blocking(|| {
        use guardian_setup::service;
        let keep = if service::served().is_some() { Vec::new() } else { service::certificates() };
        service::trust_only(&keep).map_err(|e| e.to_string())
    })
    .await;
    if let Err(e) = done.map_err(|e| e.to_string()).flatten() {
        guardian_log::warn!("an old certificate is still trusted: {e}");
    }
}

/// Checks exactly these repositories from now on. Other servers need another certificate, which macOS asks about first.
/// Until the person agrees, everything stays as it is.
#[tauri::command]
async fn check_repositories(ids: Vec<i64>) -> Result<()> {
    use guardian_setup::service as setup;
    let blocking = |f: fn() -> std::result::Result<(), String>| async move {
        tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?
    };
    if setup::served().is_some() {
        return Err("Added repositories are not checked while tools ask the server on this Mac.".into());
    }
    let made = service::act(json!({ "command": "prepare-repositories", "ids": ids })).await?;
    if made["certificate"].is_string() {
        blocking(|| setup::trust_in(&setup::prepared()).map_err(|e| e.to_string()))
            .await
            .inspect_err(|e| guardian_log::error!("the certificate is not trusted: {e}"))?;
    }
    service::act(json!({ "command": "cover-repositories", "ids": ids })).await?;
    trust_no_other().await;
    Ok(())
}

#[tauri::command]
async fn install_command() -> Result<()> {
    as_admin("command install", "Guardian Shield adds the guardian command to your terminal.").await
}

#[tauri::command]
async fn remove_command() -> Result<()> {
    as_admin("command remove", "Guardian Shield removes the guardian command from your terminal.").await
}

/// Whether containers of scripts get the certificate. Nothing on a Mac without Apple's `container`.
fn container() -> Result<Option<bool>> {
    use guardian_setup::stand_in;
    let on = stand_in::is_installed(&home()?, &shell(), Path::new(guardian_setup::FOLDER));
    Ok((on || stand_in::real(&std::env::var_os("PATH").unwrap_or_default()).is_some()).then_some(on))
}

#[tauri::command]
fn install_container() -> Result<()> {
    let files = guardian_setup::stand_in::install(&home()?, &shell(), Path::new(guardian_setup::FOLDER)).map_err(|e| e.to_string())?;
    guardian_log::info!("the container command is installed: {files:?}");
    Ok(())
}

#[tauri::command]
fn remove_container() -> Result<()> {
    let files = guardian_setup::stand_in::remove(&home()?).map_err(|e| e.to_string())?;
    guardian_log::info!("the container command is removed: {files:?}");
    Ok(())
}

fn shell() -> String {
    std::env::var("SHELL").unwrap_or_default()
}

/// Takes our lines out of the settings files again.
#[tauri::command]
fn setup_undo() -> Result<()> {
    let files = guardian_setup::undo(&home()?, guardian_setup::service::served()).map_err(|e| e.to_string())?;
    guardian_log::info!("tools disconnected: {files:?}");
    session();
    Ok(())
}

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| "no home folder".into())
}

fn logs() -> Result<PathBuf> {
    Ok(home()?.join("Library/Logs/Guardian Shield"))
}

/// Which coding agents know how to work with us.
#[tauri::command]
fn skill_state() -> Result<Vec<Value>> {
    use guardian_setup::skill::{Skill, State};
    let state = |s| match s {
        State::Ready => "ready",
        State::Old => "old",
        State::Missing => "missing",
    };
    Ok(Skill::new(&home()?)
        .places()
        .iter()
        .map(|p| json!({ "agent": p.agent, "file": p.file.display().to_string(), "state": state(p.state) }))
        .collect())
}

#[tauri::command]
fn skill_install() -> Result<()> {
    guardian_setup::skill::Skill::new(&home()?).install().map(drop).map_err(|e| e.to_string())
}

#[tauri::command]
fn skill_remove() -> Result<()> {
    guardian_setup::skill::Skill::new(&home()?).remove().map(drop).map_err(|e| e.to_string())
}

/// macOS asks for an administrator. The program next to this one does the rest.
async fn as_admin(command: &'static str, prompt: &'static str) -> Result<()> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = program.parent().ok_or("no folder")?.to_owned();
    // The script and the path go in as arguments and are quoted there, so nothing in them can become a command.
    let script = format!(
        "on run a\ndo shell script \"/bin/sh -c \" & quoted form of (item 1 of a) & \" sh /Library \" & quoted form of (item 2 of a) & \" {command}\" with prompt \"{prompt}\" with administrator privileges\nend run"
    );
    let run = move || {
        std::process::Command::new("/usr/bin/osascript").args(["-e", &script, &guardian_setup::service::run_checked()]).arg(folder).output()
    };
    let out = tauri::async_runtime::spawn_blocking(run).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    guardian_log::error!(command, "as administrator: {}", why.trim());
    Err(if why.contains("-128") { "cancelled".into() } else { why.trim().to_owned() })
}

#[tauri::command]
async fn login(on: bool) -> Result<bool> {
    bridge::call("login", if on { "on" } else { "off" }).await.map(|s| s == "on")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scans_get_the_folders_of_the_projects() {
        let answer = json!({ "projects": [{ "path": "/work/a", "gone": false }, { "path": "/work/deleted", "gone": true }, { "path": "not/a/folder" }] });
        assert_eq!(folders_in(&answer), [PathBuf::from("/work/a")]);
    }

    #[test]
    fn a_held_download_is_told_about_once() {
        let mut told = BTreeSet::new();
        let held = |until| json!({ "ecosystem": "npm", "package": "a", "version": "1", "held_until": until });
        assert!(is_news(&mut told, &held(60)) && !is_news(&mut told, &held(60)));
        assert!(is_news(&mut told, &held(900)), "held again later");
        let waits = json!({ "ecosystem": "npm", "package": "a", "version": "1", "held_until": null });
        assert!(is_news(&mut told, &waits) && is_news(&mut told, &waits), "the service names these only once");
    }

    #[test]
    fn a_second_click_on_the_icon_closes_the_small_window() {
        let ms = |n| Some(Duration::from_millis(n));
        assert!(was_open(true, None), "open");
        assert!(was_open(false, ms(5)), "the press itself took the focus away");
        assert!(!was_open(false, None), "never open");
        assert!(!was_open(false, ms(2000)), "closed a while ago by a click elsewhere");
    }

    #[test]
    fn every_switch_of_the_commit_check_asks_before_it_checks_less() {
        let all = [false, true].into_iter().flat_map(|strict| [false, true].map(|named| Extras { strict, named }));
        for was in all.clone() {
            for wanted in all.clone().map(Some).chain([None]) {
                let less = wanted.is_none_or(|now| (was.strict && !now.strict) || (was.named && !now.named));
                let asks = commit_commands(was, wanted).iter().any(|c| guardian_consent::reason(c, &Value::Null).is_some());
                assert_eq!(asks, less, "{was:?} to {wanted:?}");
            }
        }
    }
}
