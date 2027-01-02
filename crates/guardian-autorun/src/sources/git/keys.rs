//! Which settings of Git make it run something.

use guardian_format::gitconfig::Entry;

#[derive(Debug, PartialEq)]
pub enum Key<'a> {
    /// A command that Git runs, without the `!` that says that a shell reads it.
    Command(&'a str),
    /// The folder of the hooks.
    HooksPath(&'a str),
    /// A switch that turns on something built in.
    Switch(&'a str),
}

pub fn of(entry: &Entry) -> Option<Key<'_>> {
    let value = entry.value.as_deref().filter(|v| !v.trim().is_empty())?;
    let (section, name) = (entry.section.name.as_str(), entry.name());
    let sub = entry.section.subsection.as_deref();
    let command = Some(Key::Command(value));
    let one_of = |names: &[&str]| names.contains(&name);
    let run = match (section, sub) {
        // Nothing can lie there, which is how hooks are turned off.
        ("core", None) if name == "hookspath" => return (value != "/dev/null").then_some(Key::HooksPath(value)),
        // `true` is the watcher that is built into Git.
        ("core", None) if name == "fsmonitor" => {
            return match entry.bool() {
                Some(true) => Some(Key::Switch(value)),
                Some(false) => None,
                None => command,
            };
        }
        ("core", None) => one_of(&["sshcommand", "pager", "editor", "askpass", "gitproxy", "alternaterefscommand"]),
        ("sequence", None) => name == "editor",
        // A yes or no only says whether the usual pager is used.
        ("pager", None) => entry.bool().is_none(),
        ("credential", _) => name == "helper",
        ("filter", Some(_)) => one_of(&["clean", "smudge", "process"]),
        ("diff", None) => name == "external",
        ("diff", Some(_)) => one_of(&["command", "textconv"]),
        ("merge", Some(_)) => name == "driver",
        ("difftool" | "mergetool" | "man" | "browser", Some(_)) => name == "cmd",
        ("interactive", None) => name == "difffilter",
        ("gpg", _) => one_of(&["program", "defaultkeycommand"]),
        ("hook", Some(_)) => name == "command",
        ("trailer", Some(_)) => one_of(&["cmd", "command"]),
        ("sendemail", _) => one_of(&["sendmailcmd", "tocmd", "cccmd", "headercmd"]),
        ("imap", None) => name == "tunnel",
        ("uploadpack", None) => name == "packobjectshook",
        ("lfs", Some(sub)) => sub.starts_with("customtransfer.") && name == "path",
        ("remote", Some(_)) => one_of(&["uploadpack", "receivepack"]) || (one_of(&["url", "pushurl"]) && value.starts_with("ext::")),
        // Only an alias that starts with `!` is run by a shell. The others are commands of Git.
        ("alias", None) => return value.strip_prefix('!').map(Key::Command),
        ("alias", Some(_)) if name == "command" => return value.strip_prefix('!').map(Key::Command),
        _ => false,
    };
    run.then(|| Key::Command(value.strip_prefix('!').or_else(|| value.strip_prefix("ext::")).unwrap_or(value)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_format::gitconfig;

    #[test]
    fn tells_which_settings_run_something() {
        let told = |text: &str| {
            let config = gitconfig::read(text);
            config.entries.iter().filter_map(of).map(|k| format!("{k:?}")).next()
        };
        for (text, wanted) in [
            ("[core]\n fsmonitor = true", Some("Switch(\"true\")")),
            ("[core]\n fsmonitor = false", None),
            ("[core]\n fsmonitor", Some("")),
            ("[core]\n fsmonitor = .git/x", Some("Command(\".git/x\")")),
            ("[CORE]\n HooksPath = h", Some("HooksPath(\"h\")")),
            ("[core]\n hooksPath = /dev/null", None),
            ("[pager]\n log = false", None),
            ("[pager]\n log = delta", Some("Command(\"delta\")")),
            ("[credential \"https://x\"]\n helper = !gh x", Some("Command(\"gh x\")")),
            ("[credential]\n helper =", None),
            ("[alias]\n a = log", None),
            ("[alias]\n a = !make", Some("Command(\"make\")")),
            ("[alias \"b c\"]\n command = !make", Some("Command(\"make\")")),
            ("[filter \"x\"]\n required = true", None),
            ("[gpg \"ssh\"]\n program = p", Some("Command(\"p\")")),
            ("[remote \"o\"]\n url = git@example.invalid:a/b", None),
            ("[remote \"o\"]\n url = ext::sh -c x", Some("Command(\"sh -c x\")")),
            ("[user]\n name = !x", None),
        ] {
            let found = told(text);
            match wanted {
                // A name without a value sets a switch, which has nothing to show.
                Some("") => assert_eq!(found, None, "{text}"),
                wanted => assert_eq!(found.as_deref(), wanted, "{text}"),
            }
        }
    }
}
