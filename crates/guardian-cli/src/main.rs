//! `guardian`: shows what the daemon knows. It cannot weaken protection.

#[macro_use]
mod pipe;
mod autorun;
mod commit_check;
mod github;
mod mcp;

use guardian_posture::early::Release;
use guardian_setup::stand_in;
use serde_json::{Value, json};
use std::{
    error::Error,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
};

const USAGE: &str = "guardian <command> [--json]

  status                      what is protected and how current the data is
  vulnerabilities [folder]    known problems in downloaded packages, for all projects or one
  whats-new [days]            alerts, blocked downloads and new packages, by default of one day
  explain <ecosystem> <package> <version>
                              why a version was refused, and what to use instead
  ask <ecosystem> <package> <version> <reason>
                              asks the person to allow a version that waits. This does not allow it
  check                       how well macOS and your package managers are set up, and what to change
  autorun [folder]            what runs by itself when a project in or below the folder is opened, a coding agent
                              works in it or Git is used there. Without a folder: your settings, login items, cron,
                              shell profiles and your folders of code. Only reads. Exits with 3 if it warns
  github                      lists your GitHub repositories, with your `gh`
  github audit <owner/repo>... | --all
                              how well they are set up, and what to change. Only reads. `--all` leaves out forks
  on, off                     turns all protection on or off, for this Mac and its containers. Off needs Touch ID
  reset-confirmation          lets the password of the Mac confirm again, if Touch ID fails. Needs sudo
  audit [days]                who changed what, by default of 30 days, and whether that history is intact
  logs [lines]                the last lines of the service's log, by default 200
  mcp                         answers coding agents over the Model Context Protocol
  skill                       shows which coding agents know how to work with Guardian Shield
  skill install               tells them, or updates what they know. `skill remove` takes it back, `skill show` prints it
  setup                       shows which tools do not accept the local certificate yet
  setup --apply               changes their settings as shown
  setup --undo                removes these settings and the check before commits
  commit-check                looks for secrets in what is staged for a commit. Git runs it, if turned on in the app.
                              `--named` also warns about passwords that only their name gives away
  commit-check ask <code> <reason>
                              asks the person to let something through that stopped a commit
  container ...               runs Apple's `container`, with the certificate for new containers
  service                     shows whether the background service runs
  command install             makes `guardian` available in every terminal. `command remove` takes it back
  command container install   gives containers of scripts the certificate too: puts a `container` command before Apple's
                              for new terminals. `command container remove` takes it back
  service install             installs it, or updates it to the version next to this program
  service remove              removes it, with all settings, certificates and its history";

fn main() -> Result<(), Box<dyn Error>> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    // Under this name, it stands before Apple's command.
    if std::env::args_os().next().is_some_and(|a| std::path::Path::new(&a).file_name() == Some(stand_in::NAME.as_ref())) {
        return container(&all);
    }
    if let [command, rest @ ..] = &all[..]
        && command == "container"
    {
        return container(rest);
    }
    if let [command, rest @ ..] = &all[..]
        && command == "commit-check"
    {
        return commit_check::run(rest);
    }
    let (flags, args) = split(all);
    // These change files of the person. As root, a link among them could lead to a file of the system.
    let own_files = args.first().is_some_and(|a| a == "setup" || a == "skill") || args.starts_with(&["command".into(), "container".into()]);
    // As root, `gh` would not find the sign-in of the person, and the tools of theirs would run with all rights. Folders
    // of projects are for the person to read, not for root.
    let as_person = own_files || args.first().is_some_and(|a| a == "github" || a == "autorun");
    if as_person && guardian_setup::service::is_root() {
        return Err("Run this without sudo.".into());
    }
    if let [command, what @ ..] = &args[..]
        && command == "github"
    {
        return github::run(&what.iter().map(String::as_str).collect::<Vec<_>>(), &flags);
    }
    if args == ["setup"] {
        return setup(&flags);
    }
    if args.first().is_some_and(|a| a == "service") {
        return service(&args[1..]);
    }
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["mcp"] => return mcp::serve(),
        ["autorun", ref folder @ ..] if folder.len() <= 1 => {
            return autorun::run(folder.first().copied(), flags.iter().any(|f| f == "--json"));
        }
        ["command", what @ ("install" | "remove")] => {
            if !guardian_setup::service::is_root() {
                return Err(format!("This needs an administrator: sudo '{}' command {what}", std::env::current_exe()?.display()).into());
            }
            return guardian_setup::service::link(what == "install");
        }
        ["command", "container", what @ ("install" | "remove")] => return stand_in_command(what == "install"),
        ["skill", ref what @ ..] => return skill(what),
        [switch @ ("on" | "off")] => return app(switch),
        _ => {}
    }
    let question = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["status"] => json!({"command": "status"}),
        ["check"] => json!({"command": "check"}),
        ["vulnerabilities"] => json!({"command": "vulnerabilities"}),
        ["vulnerabilities", folder] => json!({"command": "vulnerabilities", "project": std::fs::canonicalize(folder)?}),
        ["whats-new"] => json!({"command": "whats-new"}),
        ["whats-new", days] => {
            json!({"command": "whats-new", "since": now() - days.parse::<i64>()? * 86_400})
        }
        ["audit"] => json!({"command": "audit"}),
        ["audit", days] => json!({"command": "audit", "since": now() - days.parse::<i64>()? * 86_400}),
        ["logs"] => json!({"command": "logs", "lines": 200}),
        ["logs", lines] => json!({"command": "logs", "lines": lines.parse::<usize>()?}),
        ["reset-confirmation"] => json!({"command": "reset-confirmation"}),
        ["ask", ecosystem, package, version, reason] => {
            json!({"command": "request-approval", "ecosystem": ecosystem, "package": package, "version": version, "reason": reason})
        }
        ["explain", ecosystem, package, version] => {
            json!({"command": "explain", "ecosystem": ecosystem, "package": package, "version": version})
        }
        _ => {
            println!("{USAGE}");
            std::process::exit(2);
        }
    };
    let answer = answer(&question)?;
    if flags.iter().any(|f| f == "--json") {
        println!("{answer}");
    } else {
        print(&question, &answer);
    }
    Ok(())
}

/// Becomes Apple's command.
fn container(args: &[String]) -> Result<(), Box<dyn Error>> {
    use std::os::unix::process::CommandExt;
    let folder = std::path::PathBuf::from(std::env::var_os("GUARDIAN_FOLDER").unwrap_or_else(|| guardian_setup::FOLDER.into()));
    let Some(real) = stand_in::real(&std::env::var_os("PATH").unwrap_or_default()) else {
        eprintln!("container: command not found");
        std::process::exit(127);
    };
    Err(std::process::Command::new(real).args(guardian_setup::container_arguments(&folder, args)).exec().into())
}

fn stand_in_command(on: bool) -> Result<(), Box<dyn Error>> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("no home folder")?);
    let changed = if on {
        stand_in::install(&home, &std::env::var("SHELL").unwrap_or_default(), std::path::Path::new(guardian_setup::FOLDER))?
    } else {
        stand_in::remove(&home)?
    };
    changed.iter().for_each(|f| println!("Changed {}", f.display()));
    println!(
        "{}",
        if on {
            "Installed. It works in new terminals and what they start, not in apps from the Dock."
        } else {
            "Removed. Terminals that are open keep it until you close them."
        }
    );
    Ok(())
}

/// Most answers come from the service. What every user can read needs none.
fn answer(question: &Value) -> Result<Value, Box<dyn Error>> {
    match text(question, "command") {
        // How administrator rights are given is left out on purpose: agents could use it.
        "check" => {
            // The tools should wait as long as the person chose here.
            let wait = ask(&json!({ "command": "status" }))
                .ok()
                .and_then(|s| s["wait_days"].as_u64()?.try_into().ok())
                .unwrap_or(guardian_posture::USUAL_WAIT);
            Ok(json!({ "findings": guardian_posture::mine(&std::env::home_dir().ok_or("no home folder")?, wait) }))
        }
        "explain" => {
            let mut told = ask(question)?;
            let of = |k| text(question, k);
            // Only once a person allowed it. The tool that asks may have a wait of its own.
            if told["allowed_early"] == true
                && let Some(home) = std::env::home_dir()
            {
                let release = Release { ecosystem: of("ecosystem"), package: of("package"), version: of("version") };
                told["if_the_tool_still_waits"] = json!(guardian_posture::early::early(&home, &release, ""));
            }
            Ok(told)
        }
        _ => ask(question),
    }
}

/// In UTC, as in the log.
fn when(at: i64) -> String {
    let (days, s) = (at.div_euclid(86_400), at.rem_euclid(86_400));
    // Days to a date, for the calendar we use.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Only the app may switch the network extension, and it checks that a person agrees.
fn app(switch: &str) -> Result<(), Box<dyn Error>> {
    if !std::path::Path::new(guardian_setup::service::APP).exists() {
        return Err(format!("{} is not installed.", guardian_setup::service::APP).into());
    }
    guardian_setup::service::run_app(switch)?;
    println!("Protection is {switch}.");
    Ok(())
}

fn ask(question: &Value) -> Result<Value, Box<dyn Error>> {
    let socket = std::env::var("GUARDIAN_SOCKET").unwrap_or_else(|_| format!("{}/control.sock", guardian_setup::FOLDER));
    let mut stream = UnixStream::connect(&socket).map_err(|e| format!("Guardian Shield is not running ({e})."))?;
    stream.write_all(format!("{question}\n").as_bytes())?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    let answer: Value = serde_json::from_str(&line)?;
    if let Some(e) = answer["error"].as_str() {
        return Err(e.into());
    }
    Ok(answer)
}

fn mode(to: &[&str]) -> Result<(), Box<dyn Error>> {
    use guardian_setup::service;
    let now = service::served();
    let (served, steps) = match to {
        [] => {
            match now {
                Some(s) => println!("Without a certificate that macOS trusts: tools ask {}.", s.address()),
                None => println!("With a certificate that macOS trusts."),
            }
            return Ok(());
        }
        ["local"] => (Some(true), service::WITHOUT_CERTIFICATE),
        ["local-plain"] => (Some(false), service::WITHOUT_CERTIFICATE),
        ["certificate"] => (None, service::WITH_CERTIFICATE),
        _ => return Err("guardian service mode [certificate|local|local-plain]".into()),
    };
    let warning = (served == Some(false)).then_some(service::WITHOUT_HTTPS);
    if !service::is_root() {
        println!("This will:");
        steps.iter().for_each(|s| println!("  - {s}"));
        warning.iter().for_each(|w| println!("\n{w}"));
        println!("\nIt needs an administrator. To do it:\n  sudo '{}' service mode {}", std::env::current_exe()?.display(), to[0]);
        return Ok(());
    }
    match service::switch(served)? {
        Some(s) => println!("Done: tools ask {}. Others on this Mac run `guardian setup --apply`.", s.address()),
        None => println!("Done: macOS trusts our certificate again."),
    }
    warning.iter().for_each(|w| println!("{w}"));
    Ok(())
}

fn service(args: &[String]) -> Result<(), Box<dyn Error>> {
    use guardian_setup::service;
    if args.first().is_some_and(|a| a == "mode") {
        return mode(&args[1..].iter().map(String::as_str).collect::<Vec<_>>());
    }
    let (steps, act, done): (_, fn() -> _, _) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {
            println!(
                "{}",
                if service::is_running() { "The background service is running." } else { "The background service is not running." }
            );
            return Ok(());
        }
        ["install"] => (service::INSTALL, || service::install(true), "Installed. Next: guardian setup"),
        ["install", "without-trust"] => (service::INSTALL, || service::install(false), "Installed."),
        ["remove"] => (service::REMOVE, service::remove, "Removed. The app itself can go to the Trash now."),
        // What the Homebrew cask runs. An upgrade replaces the app and keeps everything else.
        ["remove", "if-uninstalling"] => match guardian_setup::homebrew::running() {
            guardian_setup::homebrew::Run::Removing => (service::REMOVE, service::remove, "Removed."),
            other => {
                match other {
                    guardian_setup::homebrew::Run::Other(verb) => println!("Homebrew is running `{verb}`, not a removal."),
                    _ => println!("It could not be told what Homebrew is doing."),
                }
                println!(
                    "Nothing was removed: the service, your history and approvals and the settings of your tools stay, and the app updates the service itself.\nTo remove all of it: sudo {}/bin/guardian service remove",
                    guardian_setup::FOLDER
                );
                return Ok(());
            }
        },
        // The app does the part of the person itself.
        ["remove", "without-person"] => (service::REMOVE, service::remove_system, "Removed."),
        _ => return Err("guardian service [install|remove|mode]".into()),
    };
    if !service::is_root() {
        println!("This will:");
        steps.iter().for_each(|s| println!("  - {s}"));
        println!("\nIt needs an administrator. To do it:\n  sudo '{}' service {}", std::env::current_exe()?.display(), args[0]);
        return Ok(());
    }
    act()?;
    println!("{done}");
    Ok(())
}

fn skill(what: &[&str]) -> Result<(), Box<dyn Error>> {
    use guardian_setup::skill::{Skill, State, TEXT};
    let skill = Skill::new(std::path::Path::new(&std::env::var_os("HOME").ok_or("no home folder")?));
    match what {
        [] => {
            for p in skill.places() {
                println!(
                    "{}: {}\n    {}",
                    p.agent,
                    match p.state {
                        State::Ready => "ready",
                        State::Old => "has another version",
                        State::Missing => "not installed",
                    },
                    p.file.display()
                );
            }
            println!("To install or update: guardian skill install");
        }
        ["show"] => print!("{TEXT}"),
        ["install"] if skill.places().is_empty() => return Err("No coding agent was found on this Mac.".into()),
        ["install"] => {
            skill.install()?.iter().for_each(|f| println!("Wrote {}", f.display()));
            println!("Agents know about Guardian Shield from their next session on.");
        }
        ["remove"] => skill.remove()?.iter().for_each(|f| println!("Removed {}", f.display())),
        _ => return Err("guardian skill [install|remove|show]".into()),
    }
    Ok(())
}

/// Words that start with `--` are flags, all others say what to do.
fn split(all: Vec<String>) -> (Vec<String>, Vec<String>) {
    all.into_iter().partition(|a| a.starts_with("--"))
}

/// The port of the server that tools were told until just now, after a switch of the mode.
fn port_before(flags: &[String]) -> Result<Option<u16>, std::num::ParseIntError> {
    flags.iter().find_map(|f| f.strip_prefix(guardian_setup::service::WAS)).map(str::parse).transpose()
}

fn setup(flags: &[String]) -> Result<(), Box<dyn Error>> {
    use guardian_setup::{CERTIFICATE, FOLDER, JAVA, State, check, connect, leave, service, service::Served, undo};
    let home = std::path::PathBuf::from(std::env::var_os("HOME").ok_or("no home folder")?);
    let served = service::served();
    let was = port_before(flags)?.map(|port| Served { tls: true, port }).or(served);
    if flags.iter().any(|f| f == "--leave") {
        for file in leave(&home, was)? {
            println!("Restored {}", file.display());
        }
        return Ok(());
    }
    if flags.iter().any(|f| f == "--undo") {
        let hook = guardian_setup::git_hook::remove(&guardian_setup::git_hook::Places::of(&home))?;
        for file in undo(&home, was)?.into_iter().chain(hook) {
            println!("Restored {}", file.display());
        }
        return Ok(());
    }
    let folder = std::path::PathBuf::from(std::env::var_os("GUARDIAN_FOLDER").unwrap_or_else(|| FOLDER.into()));
    // Pointing Java to a missing file would break every build.
    if [CERTIFICATE, JAVA].iter().any(|f| !folder.join(f).exists()) {
        return Err("The background service is not installed yet.".into());
    }
    let change = flags.iter().any(|f| f == "--apply");
    let shell = std::env::var("SHELL").unwrap_or_default();
    // Run for a person after a switch, there is no shell to ask.
    let shell = if shell.is_empty() { "/bin/zsh".into() } else { shell };
    if change && served.is_none() {
        for file in leave(&home, was)? {
            println!("Restored {}", file.display());
        }
    }
    // After a switch of the mode, only what that is about changes.
    let server_only = flags.iter().any(|f| f == "--server");
    for tool in check(&home, &shell, &folder, served)?.into_iter().filter(|t| t.server || !server_only) {
        match &tool.state {
            State::Ready => println!("{}: ready", tool.name),
            State::Conflict(why) => println!("{}: not changed. {why}\n    {}", tool.name, tool.file.display()),
            State::Change { before, .. } => {
                if change {
                    connect(&home, &shell, &folder, served, Some(tool.name))?;
                }
                println!(
                    "{}: {} {}",
                    tool.name,
                    if change {
                        "changed"
                    } else if before.is_some() {
                        "would change"
                    } else {
                        "would create"
                    },
                    tool.file.display()
                );
                tool.lines.iter().for_each(|l| println!("    + {l}"));
            }
        }
    }
    Ok(())
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

fn print(question: &Value, a: &Value) {
    // Before anything else, as it says what not to do next.
    if let Some(warning) = a["revoke_warning"].as_str() {
        println!("WARNING: malware was found. {warning}\n");
    }
    match text(question, "command") {
        "status" => {
            println!(
                "{}",
                match text(a, "protection") {
                    "on" => "Protection is on.",
                    "off" => "PROTECTION IS OFF: downloads reach the registries unchecked. To start: guardian on",
                    _ => "Could not check whether protection is on. Is this Mac online?",
                }
            );
            if a["port_taken"] == true {
                println!("DOWNLOADS ARE AT RISK: another program holds the port of the server that your tools ask.");
            }
            if let Some(address) = a["tools_ask"].as_str() {
                println!("Without a certificate that macOS trusts: tools ask {address}, their other ways to registries are closed.");
            } else if guardian_setup::service::is_running() && !guardian_setup::service::is_trusted() {
                println!("DOWNLOADS FAIL: macOS does not trust our certificate yet. Open Guardian Shield to finish the update.");
            }
            let wait = if a["wait_days"] == 0 {
                "NEW VERSIONS DO NOT WAIT.".into()
            } else {
                format!("New versions wait {} days.", a["wait_days"])
            };
            println!("{wait} {} packages used, {} downloads blocked this week.", a["packages"], a["blocked_this_week"]);
            println!("{} known advisories, {} open alerts.", a["advisories"], a["open_alerts"]);
            if a["other_machines"].as_u64().is_some_and(|n| n > 0) {
                println!("A virtual machine is running. Downloads inside it are not checked.");
            }
            for m in list(a, "mirrors") {
                println!("{} comes from {}", text(m, "name"), text(m, "url"));
            }
        }
        "check" => {
            for f in list(a, "findings") {
                println!("{:8} {}: {}", text(f, "state"), text(f, "title"), text(f, "text"));
                if !text(f, "fix").is_empty() {
                    println!("         {}", text(f, "fix"));
                }
            }
            println!("How administrator rights are given is shown only in the app.");
        }
        "logs" => println!("{}", text(a, "lines")),
        "audit" => {
            for e in list(a, "entries").iter().rev() {
                println!("{}  {:12} {}  [{}]", when(e["at"].as_i64().unwrap_or(0)), text(e, "action"), text(e, "detail"), text(e, "actor"));
            }
            match a["changed_at"].as_i64() {
                Some(id) => println!("WARNING: this history was changed from outside, first at entry {id}."),
                None => println!("The history is intact."),
            }
        }
        "request-approval" => println!("Asked. It is not allowed yet: a person decides in Guardian Shield."),
        "reset-confirmation" => println!("The password of this Mac can confirm again."),
        "explain" => {
            println!("{}", text(a, "explanation"));
            for e in list(a, "if_the_tool_still_waits") {
                match e["file"].as_str() {
                    Some(file) => println!("If {} still refuses it, add this to {file}:\n{}", text(e, "tool"), text(e, "code")),
                    None => println!("If {} still refuses it: {}", text(e, "tool"), text(e, "code")),
                }
            }
            if let Some(v) = a["used_before_and_fine"].as_str() {
                println!("Used before, without known problems: {v}");
            }
        }
        "vulnerabilities" => {
            let all = list(a, "vulnerabilities");
            for v in all {
                let level = if v["malware"] == true { "Malware".into() } else { v["severity"].as_str().unwrap_or("Unknown").to_owned() };
                let fix = v["fixed_in"].as_str().map_or("no fixed version".into(), |f| format!("fixed in {f}"));
                let now = if v["exploited"] == true { ", exploited right now" } else { "" };
                println!("{level:9} {} {} ({}), {fix}{now}", text(v, "package"), text(v, "version"), text(v, "advisory"));
                for p in list(v, "projects") {
                    println!("          {}", p.as_str().unwrap_or_default());
                }
            }
            if all.is_empty() {
                println!("No known problems in downloaded packages.");
            }
        }
        _ => {
            for v in list(a, "not_set_up") {
                println!("Not set up  {} could not download from {} {}", text(v, "tool"), text(v, "host"), text(v, "project"));
            }
            for v in list(a, "alerts") {
                println!("Alert    {} {} ({})", text(v, "package"), text(v, "version"), text(v, "advisory"));
            }
            for v in list(a, "blocked") {
                println!("Blocked  {} {}: {} {}", text(v, "package"), text(v, "version"), text(v, "reason"), text(v, "project"));
            }
            println!(
                "{} new packages, {} blocked, {} alerts.",
                list(a, "new_packages").len(),
                list(a, "blocked").len(),
                list(a, "alerts").len()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_the_installer_asks_for_is_understood() {
        use guardian_setup::service::{apply_arguments, leave_arguments};
        for (asked, port) in
            [(leave_arguments(42988), Some(42988)), (apply_arguments(Some(42988)), Some(42988)), (apply_arguments(None), None)]
        {
            let (flags, args) = super::split(asked);
            assert_eq!(args, ["setup"]);
            assert_eq!(super::port_before(&flags).unwrap(), port);
        }
    }

    #[test]
    fn dates_are_right() {
        for (at, text) in [(0, "1970-01-01 00:00:00Z"), (951_782_400, "2000-02-29 00:00:00Z"), (1_798_115_696, "2026-12-24 12:34:56Z")] {
            assert_eq!(super::when(at), text);
        }
    }
}
