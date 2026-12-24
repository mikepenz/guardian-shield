//! Makes tools accept the local certificate. Some do not ask macOS which certificates to trust and need a setting.
//!
//! Every change is one marked block in a settings file of the user. It can be shown before it is made, is replaced and
//! never repeated, and removing it leaves the file as it was, including edits made in the meantime.

pub mod service;
pub mod skill;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Where the background service lives. No spaces, since some start scripts of tools cannot deal with them.
pub const FOLDER: &str = "/Library/GuardianShield";
/// Our certificate alone, for tools that add it to their own list.
pub const CERTIFICATE: &str = "ca.pem";
/// All public certificates and ours, for Java, which reads only one list.
pub const JAVA: &str = "java-trust.jks";

/// The folder that containers get, with these two and a list for tools that read only one.
pub const TRUST: &str = "trust";
pub const BUNDLE: &str = "bundle.pem";

const START: &str = "# Guardian Shield: start (added so this tool trusts the local certificate)";
const END: &str = "# Guardian Shield: end";

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Ready,
    /// The setting is missing or outdated.
    Change { before: Option<String>, after: String },
    /// Changing this could break something that the user set up. Says what to do.
    Conflict(String),
}

#[derive(Debug)]
pub struct Tool {
    pub name: &'static str,
    pub file: PathBuf,
    /// What the block sets.
    pub lines: Vec<String>,
    pub state: State,
}

struct Rule {
    name: &'static str,
    /// Exists when the tool is in use, relative to the home folder.
    signs: &'static [&'static str],
    file: &'static str,
    /// TOML: a setting at the end would belong to the last table.
    top: bool,
    /// Settings of the user that this would override, or that would override this.
    conflicts: &'static [&'static str],
    /// Other files that can hold them.
    others: &'static [&'static str],
    lines: fn(&Path) -> Vec<String>,
}

fn rules(shell: &str) -> Vec<Rule> {
    let profile = if shell.ends_with("bash") { ".bash_profile" } else { ".zshenv" };
    vec![
        Rule {
            name: "Gradle",
            signs: &[".gradle"],
            file: ".gradle/gradle.properties",
            top: false,
            // Also finds it in `org.gradle.jvmargs`, and a password that would not fit our list.
            conflicts: &["javax.net.ssl.trustStore"],
            others: &[],
            lines: |dir| vec![format!("systemProp.javax.net.ssl.trustStore={}", dir.join(JAVA).display())],
        },
        Rule {
            name: "Maven",
            signs: &[".m2"],
            file: ".mavenrc",
            top: false,
            conflicts: &["javax.net.ssl.trustStore"],
            others: &[],
            lines: |dir| vec![format!("MAVEN_OPTS=\"$MAVEN_OPTS -Djavax.net.ssl.trustStore={}\"", dir.join(JAVA).display())],
        },
        Rule {
            name: "Node and containers",
            signs: &[".npm", ".bun", ".nvm", ".yarn", "Library/pnpm", "Library/Application Support/com.apple.container"],
            file: profile,
            top: false,
            conflicts: &["NODE_EXTRA_CA_CERTS"],
            others: &[".zshenv", ".zprofile", ".zshrc", ".bash_profile", ".bashrc", ".profile"],
            lines: |dir| {
                vec![
                    format!("export NODE_EXTRA_CA_CERTS=\"{}\"", dir.join(CERTIFICATE).display()),
                    // Gives new containers the certificate. The program itself stays as it is.
                    format!("container() {{ \"{}\" container \"$@\"; }}", dir.join("bin/guardian").display()),
                ]
            },
        },
        Rule {
            name: "uv",
            signs: &[".cache/uv", ".local/share/uv", ".config/uv"],
            file: ".config/uv/uv.toml",
            top: true,
            conflicts: &["system-certs", "native-tls"],
            others: &[],
            lines: |_| vec!["system-certs = true".into()],
        },
    ]
}

/// What `container run` and `container create` need, so that tools inside accept the local certificate.
pub fn container_arguments(folder: &Path, args: &[String]) -> Vec<String> {
    const INSIDE: &str = "/etc/guardian-shield";
    let Some((first, rest)) = args.split_first().filter(|(a, _)| matches!(a.as_str(), "run" | "create")) else { return args.to_vec() };
    let bundle = format!("{INSIDE}/{BUNDLE}");
    let mut out = vec![first.clone(), "-v".into(), format!("{}:{INSIDE}:ro", folder.join(TRUST).display())];
    for (name, value) in [
        ("NODE_EXTRA_CA_CERTS", format!("{INSIDE}/{CERTIFICATE}")),
        ("JAVA_TOOL_OPTIONS", format!("-Djavax.net.ssl.trustStore={INSIDE}/{JAVA}")),
        ("CARGO_HTTP_CAINFO", bundle.clone()),
        ("SSL_CERT_FILE", bundle.clone()),
        ("PIP_CERT", bundle.clone()),
        ("REQUESTS_CA_BUNDLE", bundle),
    ] {
        out.extend(["-e".into(), format!("{name}={value}")]);
    }
    out.extend_from_slice(rest);
    out
}

/// Looks at every tool in use. Changes nothing.
pub fn check(home: &Path, shell: &str, folder: &Path) -> io::Result<Vec<Tool>> {
    let mut tools = Vec::new();
    for r in rules(shell).into_iter().filter(|r| r.signs.iter().any(|s| home.join(s).exists())) {
        let (file, lines) = (home.join(r.file), (r.lines)(folder));
        let state = match read(&file) {
            Ok(before) => match r.others.iter().filter(|o| **o != r.file).find_map(|o| Some((o, conflict(&r, &remove(&read(&home.join(o)).ok()??)?)?))) {
                Some((other, line)) => State::Conflict(format!("Already set in ~/{other}: {line}")),
                None => state(&r, before, &lines),
            },
            Err(e) if e.kind() == io::ErrorKind::InvalidData => State::Conflict("This file is not plain text.".into()),
            Err(e) => return Err(e),
        };
        tools.push(Tool { name: r.name, file, lines, state });
    }
    Ok(tools)
}

fn state(r: &Rule, before: Option<String>, lines: &[String]) -> State {
    let text = before.clone().unwrap_or_default();
    let Some(own) = remove(&text) else { return State::Conflict("Our block in this file is damaged. Remove it by hand.".into()) };
    // A setting that is already right needs nothing from us.
    if lines.iter().all(|l| own.lines().any(|o| o.trim() == l)) {
        return State::Ready;
    }
    if let Some(line) = conflict(r, &own) {
        return State::Conflict(format!("Already set to something else: {line}"));
    }
    // Such a line swallows the one after it, which would be ours.
    if !r.top && own.trim_end().ends_with('\\') {
        return State::Conflict("The last line ends with \\ and is not complete.".into());
    }
    let after = add(&own, lines, r.top);
    if after == text { State::Ready } else { State::Change { before, after } }
}

/// A line of the user that sets the same thing.
fn conflict(r: &Rule, text: &str) -> Option<String> {
    text.lines().map(str::trim).filter(|l| !l.starts_with('#')).find(|l| r.conflicts.iter().any(|c| l.contains(c))).map(str::to_owned)
}

/// Makes the change that was shown. Fails if the file is different by now.
pub fn apply(tool: &Tool) -> io::Result<()> {
    let State::Change { before, after } = &tool.state else { return Ok(()) };
    if read(&tool.file)? != *before {
        return Err(io::Error::other(format!("{} was changed in the meantime", tool.file.display())));
    }
    write(&tool.file, after)
}

/// Removes our blocks, for every tool, whether in use or not. Returns the changed files.
pub fn undo(home: &Path) -> io::Result<Vec<PathBuf>> {
    let mut changed = Vec::new();
    for r in rules("zsh").into_iter().chain(rules("bash")) {
        let file = home.join(r.file);
        let Ok(Some(text)) = read(&file) else { continue };
        let own = remove(&text).ok_or_else(|| io::Error::other(format!("the block in {} is damaged", file.display())))?;
        if own == text {
            continue;
        }
        if own.is_empty() { fs::remove_file(&file)? } else { write(&file, &own)? }
        changed.push(file);
    }
    Ok(changed)
}

fn read(file: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Replaces the content in one step. Follows links, since many people keep these files in a repository.
fn write(file: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let real = fs::canonicalize(file).unwrap_or_else(|_| file.to_owned());
    let mut temp = real.clone().into_os_string();
    temp.push(".guardian-new");
    fs::write(&temp, text)?;
    if let Ok(m) = fs::metadata(&real) {
        fs::set_permissions(&temp, m.permissions())?;
    }
    fs::rename(temp, real)
}

fn add(text: &str, lines: &[String], top: bool) -> String {
    let block = format!("{START}\n{}\n{END}", lines.join("\n"));
    match text {
        _ if top => format!("{block}\n{text}"),
        "" => format!("{block}\n"),
        t if t.ends_with('\n') => format!("{t}{block}\n"),
        // Without a line break at the end as well, which tells `remove` to take back the one before the block.
        t => format!("{t}\n{block}"),
    }
}

/// The text without our block. `None` when only a part of the block is left.
fn remove(text: &str) -> Option<String> {
    let Some(start) = text.find(START) else { return (!text.contains(END)).then(|| text.to_owned()) };
    let end = start + text[start..].find(END)? + END.len();
    let (before, after) = (&text[..start], &text[end..]);
    let own = match after.strip_prefix('\n') {
        Some(after) => format!("{before}{after}"),
        None => format!("{}{after}", before.strip_suffix('\n').unwrap_or(before)),
    };
    (!own.contains(START) && !own.contains(END)).then_some(own)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for f in [".gradle", ".m2", ".npm", ".cache/uv"] {
            fs::create_dir_all(dir.path().join(f)).unwrap();
        }
        for (f, text) in files {
            fs::create_dir_all(dir.path().join(f).parent().unwrap()).unwrap();
            fs::write(dir.path().join(f), text).unwrap();
        }
        dir
    }
    fn setup(home: &Path) -> Vec<Tool> {
        check(home, "/bin/zsh", Path::new("/t")).unwrap()
    }

    #[test]
    fn containers_get_the_certificate_and_keep_their_arguments() {
        let args = |a: &[&str]| container_arguments(Path::new("/t"), &a.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>());
        let run = args(&["run", "--rm", "node:lts", "npm", "ci"]);
        assert_eq!((run[0].as_str(), run[2].as_str()), ("run", "/t/trust:/etc/guardian-shield:ro"));
        assert!(run.ends_with(&["--rm", "node:lts", "npm", "ci"].map(String::from)));
        assert_eq!(args(&["ls", "-a"]), ["ls", "-a"]);
        assert_eq!(args(&[]), [""; 0]);
    }

    #[test]
    fn undo_restores_every_file_exactly() {
        let files = [(".gradle/gradle.properties", "a=b\n"), (".zshenv", "export A=1"), (".config/uv/uv.toml", "[pip]\nstrict = true\n")];
        let dir = home(&files);
        let tools = setup(dir.path());
        assert_eq!(tools.len(), 4);
        for t in &tools {
            apply(t).unwrap();
        }
        assert!(setup(dir.path()).iter().all(|t| t.state == State::Ready), "nothing is added twice");
        let uv = fs::read_to_string(dir.path().join(".config/uv/uv.toml")).unwrap();
        assert!(uv.find("system-certs").unwrap() < uv.find("[pip]").unwrap());
        assert_eq!(undo(dir.path()).unwrap().len(), 4);
        for (f, text) in files {
            assert_eq!(fs::read_to_string(dir.path().join(f)).unwrap(), text, "{f}");
        }
        assert!(!dir.path().join(".mavenrc").exists(), "made by us");
        assert_eq!(undo(dir.path()).unwrap(), [""; 0].map(PathBuf::from));
    }

    #[test]
    fn keeps_what_the_user_set_and_later_edits() {
        let dir = home(&[(".gradle/gradle.properties", "systemProp.javax.net.ssl.trustStore=/mine\n"), (".config/uv/uv.toml", "system-certs = true\n"), (".zshenv", "# NODE_EXTRA_CA_CERTS\n")]);
        let tools = setup(dir.path());
        let state = |n: &str| &tools.iter().find(|t| t.name.starts_with(n)).unwrap().state;
        assert!(matches!(state("Gradle"), State::Conflict(why) if why.contains("/mine")));
        assert_eq!(*state("uv"), State::Ready);
        apply(tools.iter().find(|t| t.name.starts_with("Node")).unwrap()).unwrap();
        let file = dir.path().join(".zshenv");
        fs::write(&file, fs::read_to_string(&file).unwrap() + "export LATER=1\n").unwrap();
        undo(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "# NODE_EXTRA_CA_CERTS\nexport LATER=1\n");
    }

    #[test]
    fn sees_settings_in_other_places() {
        for (file, text, tool) in [
            (".gradle/gradle.properties", "org.gradle.jvmargs=-Xmx4g -Djavax.net.ssl.trustStore=/mine\n", "Gradle"),
            (".gradle/gradle.properties", "systemProp.javax.net.ssl.trustStorePassword=x\n", "Gradle"),
            (".gradle/gradle.properties", "a=b \\\n", "Gradle"),
            (".zshrc", "export NODE_EXTRA_CA_CERTS=/company.pem\n", "Node"),
        ] {
            let dir = home(&[(file, text)]);
            let tools = setup(dir.path());
            assert!(matches!(tools.iter().find(|t| t.name.starts_with(tool)).unwrap().state, State::Conflict(_)), "{text}");
        }
    }

    #[test]
    fn only_adds_lines_and_never_touches_others() {
        // Odd content on purpose: Windows line ends, spaces, duplicates, no order.
        let text = "org.gradle.jvmargs=-Xmx4g\r\n  spaced = 1  \n\n\na=1\na=2\n# comment \u{e4}\n";
        let dir = home(&[(".gradle/gradle.properties", text)]);
        let file = dir.path().join(".gradle/gradle.properties");
        let gradle = |folder: &str| check(dir.path(), "/bin/zsh", Path::new(folder)).unwrap().into_iter().find(|t| t.name == "Gradle").unwrap();
        apply(&gradle("/t")).unwrap();
        assert!(fs::read_to_string(&file).unwrap().starts_with(text));
        // Our own block is replaced when it changes, not added again.
        apply(&gradle("/new")).unwrap();
        let now = fs::read_to_string(&file).unwrap();
        assert!(now.starts_with(text) && now.matches(START).count() == 1 && now.contains("/new/") && !now.contains("=/t/"));
        undo(dir.path()).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
    }

    #[test]
    fn refuses_a_changed_file_and_a_damaged_block() {
        let dir = home(&[]);
        let tools = setup(dir.path());
        fs::write(dir.path().join(".zshenv"), "new\n").unwrap();
        assert!(apply(tools.iter().find(|t| t.name.starts_with("Node")).unwrap()).is_err());
        fs::write(dir.path().join(".zshenv"), format!("{START}\nexport A=1\n")).unwrap();
        assert!(setup(dir.path()).iter().any(|t| matches!(t.state, State::Conflict(_))));
        assert!(undo(dir.path()).is_err());
    }

    #[test]
    fn links_and_permissions_stay() {
        use std::os::unix::fs::PermissionsExt;
        let dir = home(&[("dotfiles/zshenv", "a\n")]);
        let real = dir.path().join("dotfiles/zshenv");
        fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
        std::os::unix::fs::symlink(&real, dir.path().join(".zshenv")).unwrap();
        apply(setup(dir.path()).iter().find(|t| t.name.starts_with("Node")).unwrap()).unwrap();
        assert!(fs::symlink_metadata(dir.path().join(".zshenv")).unwrap().is_symlink());
        assert!(fs::read_to_string(&real).unwrap().contains(START));
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o600);
    }
}
