//! Makes tools accept the local certificate. Some do not ask macOS which certificates to trust and need a setting.
//!
//! Every change is one marked block in a settings file of the user. It can be shown before it is made, is replaced and
//! never repeated, and removing it leaves the file as it was, including edits made in the meantime.

mod block;
pub mod git_hook;
pub mod homebrew;
mod local;
pub mod service;
pub mod session;
pub mod skill;
pub mod stand_in;

use service::Served;
use std::{
    fs,
    io::{self, Write as _},
    os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
};

/// Where the background service lives. No spaces, since some start scripts of tools cannot deal with them.
pub const FOLDER: &str = "/Library/GuardianShield";
/// Our certificate alone, for tools that add it to their own list.
pub const CERTIFICATE: &str = "ca.pem";
/// The one of them that macOS has to trust, and the folder with the one for added repositories.
pub const ROOT: &str = "root.pem";
pub const ADDED: &str = "added";
/// Fingerprints of what a person let through the check before commits.
pub const COMMITS: &str = "commits.json";
/// All public certificates and ours, for Java, which reads only one list.
pub const JAVA: &str = "java-trust.jks";

/// The setting of Java that names the list.
pub(crate) const TRUST_STORE: &str = "javax.net.ssl.trustStore";

/// The folder that containers get, with these two and a list for tools that read only one.
pub const TRUST: &str = "trust";
pub const BUNDLE: &str = "bundle.pem";
/// In the folder of the service, while it has the port of the server on this Mac on both addresses: that port.
pub const HELD: &str = "port-held";

const BLOCK: block::Block =
    block::Block { start: "# Guardian Shield: start (added so this tool trusts the local certificate)", end: "# Guardian Shield: end" };
/// Its own marks, as it stands in the same shell profile as the block for Node.
pub(crate) const JAVA_BLOCK: block::Block = block::Block {
    start: "# Guardian Shield Java: start (added so every Java program trusts the local certificate)",
    end: "# Guardian Shield Java: end",
};
/// The one of the Hex client of Elixir, in the same shell profile too.
pub(crate) const HEX_BLOCK: block::Block =
    block::Block { start: "# Guardian Shield Hex: start (added so mix trusts the local certificate)", end: "# Guardian Shield Hex: end" };
/// The one of Composer, in the same shell profile too.
pub(crate) const COMPOSER_BLOCK: block::Block = block::Block {
    start: "# Guardian Shield Composer: start (added so composer trusts the local certificate)",
    end: "# Guardian Shield Composer: end",
};
/// Erlang files take another mark for comments.
const ERLANG_BLOCK: block::Block =
    block::Block { start: "% Guardian Shield: start (added so this tool trusts the local certificate)", end: "% Guardian Shield: end" };

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Ready,
    /// The setting is missing or outdated.
    Change {
        before: Option<String>,
        after: String,
    },
    /// Changing this could break something that the user set up. Says what to do.
    Conflict(String),
}

#[derive(Debug)]
pub struct Tool {
    pub name: &'static str,
    /// Sends tools to the server on this Mac.
    pub server: bool,
    pub file: PathBuf,
    /// What the block sets.
    pub lines: Vec<String>,
    pub state: State,
}

struct Rule {
    name: &'static str,
    /// The marks around its lines.
    block: &'static block::Block,
    /// Exists when the tool is in use, relative to the home folder.
    signs: &'static [&'static str],
    file: &'static str,
    /// Used instead when only this one is there, since the tool reads one of the two.
    instead: Option<&'static str>,
    /// Used instead when the folder of `file` is not there, since the tool then reads another.
    elsewhere: Option<&'static str>,
    /// Starts of our lines, for a tool that writes its settings anew and drops the marks around them.
    unmarked: &'static [&'static str],
    /// The header that our lines stand under, which the file may have already.
    section: Option<&'static str>,
    /// TOML: a setting at the end would belong to the last table.
    top: bool,
    /// Settings of the user that this would override, or that would override this: a part of a line, or with `^` its start.
    conflicts: &'static [&'static str],
    /// Other files that can hold them.
    others: &'static [&'static str],
    /// From the folder of the service and, for the server on this Mac, its address. Without lines there is nothing to set.
    lines: fn(&Path, &str) -> Vec<String>,
}

fn rules(shell: &str) -> Vec<Rule> {
    let profile = if shell.ends_with("bash") { ".bash_profile" } else { ".zshenv" };
    vec![
        Rule {
            name: "Gradle",
            block: &BLOCK,
            signs: &[".gradle"],
            file: ".gradle/gradle.properties",
            instead: None,
            elsewhere: None,
            unmarked: &[],
            section: None,
            top: false,
            // Also finds it in `org.gradle.jvmargs`, and a password that would not fit our list.
            conflicts: &["javax.net.ssl.trustStore"],
            others: &[],
            lines: |dir, _| vec![format!("systemProp.javax.net.ssl.trustStore={}", dir.join(JAVA).display())],
        },
        Rule {
            name: "Maven",
            block: &BLOCK,
            signs: &[".m2"],
            file: ".mavenrc",
            instead: None,
            elsewhere: None,
            unmarked: &[],
            section: None,
            top: false,
            conflicts: &["javax.net.ssl.trustStore"],
            others: &[],
            lines: |dir, _| vec![format!("MAVEN_OPTS=\"$MAVEN_OPTS -Djavax.net.ssl.trustStore={}\"", dir.join(JAVA).display())],
        },
        Rule {
            name: "Node and containers",
            block: &BLOCK,
            signs: &[".npm", ".bun", ".nvm", ".yarn", "Library/pnpm", "Library/Application Support/com.apple.container"],
            file: profile,
            instead: None,
            elsewhere: None,
            unmarked: &[],
            section: None,
            top: false,
            conflicts: &["NODE_EXTRA_CA_CERTS"],
            others: &[".zshenv", ".zprofile", ".zshrc", ".bash_profile", ".bashrc", ".profile"],
            lines: |dir, _| {
                vec![
                    format!("export NODE_EXTRA_CA_CERTS=\"{}\"", dir.join(CERTIFICATE).display()),
                    // Gives new containers the certificate. The program itself stays as it is.
                    format!("container() {{ \"{}\" container \"$@\"; }}", dir.join("bin/guardian").display()),
                ]
            },
        },
        // Gradle and Maven read the files above, but not with a home folder of their own, as tests and other tools often
        // give them. Every Java program reads this variable, and says on its error output that it did.
        Rule {
            name: "Java",
            block: &JAVA_BLOCK,
            signs: &[
                ".gradle",
                ".m2",
                ".android",
                ".sdkman",
                ".jenv",
                ".asdf/installs/java",
                ".local/share/mise/installs/java",
                "Library/Android",
                "Library/Java/JavaVirtualMachines",
            ],
            file: profile,
            instead: None,
            elsewhere: None,
            unmarked: &[],
            section: None,
            top: false,
            conflicts: &["javax.net.ssl.trustStore"],
            others: &[".zshenv", ".zprofile", ".zshrc", ".bash_profile", ".bashrc", ".profile"],
            lines: |dir, _| {
                let list = dir.join(JAVA);
                let list = list.display();
                // Once, however many shells are inside each other, and never a list that is not there.
                vec![format!(
                    "if [ -f \"{list}\" ]; then case \"${{JAVA_TOOL_OPTIONS-}}\" in *{TRUST_STORE}=*) ;; *) export JAVA_TOOL_OPTIONS=\"${{JAVA_TOOL_OPTIONS:+$JAVA_TOOL_OPTIONS }}-D{TRUST_STORE}={list}\" ;; esac; fi"
                )]
            },
        },
        Rule {
            name: "uv",
            block: &BLOCK,
            signs: &[".cache/uv", ".local/share/uv", ".config/uv"],
            file: ".config/uv/uv.toml",
            instead: None,
            elsewhere: None,
            unmarked: &[],
            section: None,
            top: true,
            conflicts: &["system-certs", "native-tls"],
            others: &[],
            lines: |_, _| vec!["system-certs = true".into()],
        },
        // Elixir's Hex brings its own list of certificates and reads no other one, so this is the list with the public ones.
        Rule {
            name: "Elixir",
            block: &HEX_BLOCK,
            signs: &[".hex", ".mix", ".asdf/installs/elixir", ".local/share/mise/installs/elixir"],
            file: profile,
            instead: None,
            elsewhere: None,
            unmarked: &[],
            section: None,
            top: false,
            conflicts: &["HEX_CACERTS_PATH", "cacerts_path"],
            others: &[".hex/hex.config", ".zshenv", ".zprofile", ".zshrc", ".bash_profile", ".bashrc", ".profile"],
            lines: |dir, _| {
                let list = dir.join(TRUST).join(BUNDLE);
                let list = list.display();
                // Never a list that is not there.
                vec![format!("if [ -f \"{list}\" ]; then export HEX_CACERTS_PATH=\"{list}\"; fi")]
            },
        },
        // Before Erlang 28, `rebar3` sees only the certificates that Apple ships.
        Rule {
            name: "rebar3",
            block: &ERLANG_BLOCK,
            signs: &[".config/rebar3", ".cache/rebar3"],
            file: ".config/rebar3/rebar.config",
            instead: None,
            elsewhere: None,
            unmarked: &[],
            section: None,
            top: false,
            conflicts: &["ssl_cacerts_path"],
            others: &[],
            lines: |dir, _| vec![format!("{{ssl_cacerts_path, \"{}\"}}.", dir.join(TRUST).join(BUNDLE).display())],
        },
        // PHP reads the list of OpenSSL, not the keychain. Composer takes another one from this variable.
        Rule {
            name: "Composer",
            block: &COMPOSER_BLOCK,
            signs: &[".composer", ".config/composer", ".cache/composer", "Library/Caches/composer"],
            file: profile,
            instead: None,
            elsewhere: None,
            unmarked: &[],
            section: None,
            top: false,
            conflicts: &["COMPOSER_CAFILE", "\"cafile\""],
            others: &[
                ".composer/config.json",
                ".config/composer/config.json",
                ".zshenv",
                ".zprofile",
                ".zshrc",
                ".bash_profile",
                ".bashrc",
                ".profile",
            ],
            lines: |dir, _| {
                let list = dir.join(TRUST).join(BUNDLE);
                let list = list.display();
                vec![format!("if [ -f \"{list}\" ]; then export COMPOSER_CAFILE=\"{list}\"; fi")]
            },
        },
        // RubyGems reads this, and Bundler does too unless it has a setting of its own. RubyGems adds the file to its
        // certificates, Bundler reads nothing else, so it is the list with the public ones.
        Rule {
            name: "RubyGems and Bundler",
            block: &BLOCK,
            signs: &[
                ".gemrc",
                ".gem",
                ".bundle",
                ".config/gem",
                ".local/share/gem",
                ".cache/gem",
                ".rbenv",
                ".rvm",
                ".rubies",
                ".asdf/installs/ruby",
                ".local/share/mise/installs/ruby",
            ],
            file: ".gemrc",
            instead: Some(".config/gem/gemrc"),
            elsewhere: None,
            unmarked: &[":ssl_ca_cert:"],
            section: None,
            top: false,
            conflicts: &["ssl_ca_cert", "BUNDLE_SSL_CA_CERT"],
            others: &[".bundle/config", ".zshenv", ".zprofile", ".zshrc", ".bash_profile", ".bashrc", ".profile"],
            lines: |dir, _| vec![format!(":ssl_ca_cert: {}", dir.join(TRUST).join(BUNDLE).display())],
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
        ("HEX_CACERTS_PATH", bundle.clone()),
        ("COMPOSER_CAFILE", bundle.clone()),
        ("REQUESTS_CA_BUNDLE", bundle),
    ] {
        out.extend(["-e".into(), format!("{name}={value}")]);
    }
    out.extend_from_slice(rest);
    out
}

/// Looks at every tool in use. Changes nothing. With the server on this Mac, its settings are looked at as well.
pub fn check(home: &Path, shell: &str, folder: &Path, served: Option<Served>) -> io::Result<Vec<Tool>> {
    let mut all: Vec<_> = rules(shell).into_iter().map(|r| (r, false)).collect();
    if served.is_some() {
        all.extend(local::rules(shell).into_iter().map(|r| (r, true)));
    }
    let address = served.map(Served::address).unwrap_or_default();
    let port = served.map(|s| s.port);
    let mut tools = Vec::new();
    for (r, server) in all.into_iter().filter(|(r, _)| r.signs.iter().any(|s| home.join(s).exists())) {
        let mut name = r.instead.filter(|other| !home.join(r.file).exists() && home.join(other).exists()).unwrap_or(r.file);
        if let Some(other) = r.elsewhere.filter(|_| !home.join(r.file).parent().is_some_and(Path::is_dir)) {
            name = other;
        }
        let (file, lines) = (home.join(name), (r.lines)(folder, &address));
        // Nothing to set, such as a certificate without HTTPS: what we set before goes.
        if lines.is_empty() {
            if let Ok(Some(before)) = read(&file)
                && let Some(after) = without_block(&r, &before).filter(|after| *after != before)
            {
                let state = State::Change { before: Some(before), after };
                tools.push(Tool { name: r.name, server, file, lines, state });
            }
            continue;
        }
        let state = match read(&file) {
            Ok(before) => match r
                .others
                .iter()
                .filter(|o| **o != name)
                .find_map(|o| Some((o, conflict(&r, &r.block.remove(&read(&home.join(o)).ok()??)?)?)))
            {
                Some((other, line)) => State::Conflict(format!("Already set in ~/{other}: {line}")),
                None => state(&r, before, &lines, folder, port),
            },
            Err(e) if e.kind() == io::ErrorKind::InvalidData => State::Conflict("This file is not plain text.".into()),
            Err(e) => return Err(e),
        };
        tools.push(Tool { name: r.name, server, file, lines, state });
    }
    Ok(tools)
}

fn state(r: &Rule, before: Option<String>, lines: &[String], folder: &Path, port: Option<u16>) -> State {
    let text = before.clone().unwrap_or_default();
    let Some(own) = without_block(r, &text) else { return State::Conflict("Our block in this file is damaged. Remove it by hand.".into()) };
    let own = without_unmarked(r, own, folder, port);
    // A setting that is already right needs nothing from us.
    if lines.iter().all(|l| own.lines().any(|o| o.trim() == l)) {
        return State::Ready;
    }
    if let Some(line) = conflict(r, &own) {
        return State::Conflict(format!("Already set to something else: {line}"));
    }
    // Another part of ours can stand after this one, such as the `container` command. Only at the top does the place count.
    if !r.top && r.section.map_or_else(|| r.block.holds(&text, lines), |s| r.block.holds_under(&text, s, lines)) {
        return State::Ready;
    }
    // Such a line swallows the one after it, which would be ours.
    if !r.top && own.trim_end().ends_with('\\') {
        return State::Conflict("The last line ends with \\ and is not complete.".into());
    }
    let after = r.section.map_or_else(|| r.block.add(&own, lines, r.top), |s| r.block.add_under(&own, s, lines));
    if after == text { State::Ready } else { State::Change { before, after } }
}

fn without_block(r: &Rule, text: &str) -> Option<String> {
    r.section.map_or_else(|| r.block.remove(text), |header| r.block.remove_under(text, header))
}

/// A line of the user that sets the same thing.
fn conflict(r: &Rule, text: &str) -> Option<String> {
    let sets =
        |line: &str| r.conflicts.iter().any(|c| c.strip_prefix('^').map_or_else(|| line.contains(c), |start| line.starts_with(start)));
    text.lines().map(str::trim).filter(|l| !l.starts_with(['#', ';', '%'])).find(|l| sets(l)).map(str::to_owned)
}

/// Makes the change that was shown. Fails if the file is different by now.
pub fn apply(tool: &Tool) -> io::Result<()> {
    let State::Change { before, after } = &tool.state else { return Ok(()) };
    replace(&tool.file, before.as_deref(), after)?;
    // Nothing but what we had set was in it.
    if after.is_empty() {
        fs::remove_file(&tool.file)?;
    }
    Ok(())
}

/// Makes the change of one tool, or of every one. Each is looked at again right before, as two can share a file.
pub fn connect(home: &Path, shell: &str, folder: &Path, served: Option<Served>, only: Option<&str>) -> io::Result<()> {
    let names: Vec<_> = check(home, shell, folder, served)?.iter().map(|t| t.name).filter(|name| only.is_none_or(|o| o == *name)).collect();
    for name in names {
        if let Some(tool) = check(home, shell, folder, served)?.into_iter().find(|t| t.name == name) {
            apply(&tool)?;
        }
    }
    Ok(())
}

/// Writes a file that was looked at before. Fails if it is different by now.
pub fn replace(file: &Path, before: Option<&str>, after: &str) -> io::Result<()> {
    if read(file)?.as_deref() != before {
        return Err(io::Error::other(format!("{} was changed in the meantime", file.display())));
    }
    write(file, after)
}

/// Removes our blocks, for every tool, whether in use or not, and the `container` command. Returns the changed files.
pub fn undo(home: &Path, served: Option<Served>) -> io::Result<Vec<PathBuf>> {
    let mut changed = remove(home, rules("zsh").into_iter().chain(rules("bash")), served)?;
    changed.extend(leave(home, served)?);
    changed.extend(stand_in::remove(home)?);
    changed.sort();
    changed.dedup();
    Ok(changed)
}

/// Takes back what sends tools to the server on this Mac, for when the certificate is used instead. `served` is what
/// was installed until now. Returns the changed files.
pub fn leave(home: &Path, served: Option<Served>) -> io::Result<Vec<PathBuf>> {
    remove(home, local::rules("zsh").into_iter().chain(local::rules("bash")), served)
}

fn remove(home: &Path, rules: impl Iterator<Item = Rule>, served: Option<Served>) -> io::Result<Vec<PathBuf>> {
    let mut changed = Vec::new();
    for r in rules {
        for file in [Some(r.file), r.instead, r.elsewhere].into_iter().flatten().map(|f| home.join(f)) {
            let Ok(Some(text)) = read(&file) else { continue };
            let own = without_block(&r, &text).ok_or_else(|| io::Error::other(format!("the block in {} is damaged", file.display())))?;
            let own = without_unmarked(&r, own, Path::new(FOLDER), served.map(|s| s.port));
            if own == text {
                continue;
            }
            if own.is_empty() {
                fs::remove_file(&file)?
            } else {
                write(&file, &own)?
            }
            changed.push(file);
        }
    }
    changed.sort();
    changed.dedup();
    Ok(changed)
}

/// The text without our lines where they lost their marks. A line is ours if it leads into our folder or to our server.
fn without_unmarked(r: &Rule, text: String, folder: &Path, port: Option<u16>) -> String {
    if r.unmarked.is_empty() {
        return text;
    }
    let ours = |line: &str| {
        r.unmarked.iter().filter_map(|start| line.strip_prefix(start)).any(|value| {
            // pip writes `index-url = …`, npm `registry=…`.
            let value = value.trim_start_matches([' ', '=']).trim().trim_matches(['"', '\'']);
            let server = |p| ["http", "https"].iter().any(|s| value.starts_with(&format!("{s}://127.0.0.1:{p}/")));
            Path::new(value).starts_with(folder) || port.is_some_and(server)
        })
    };
    text.split_inclusive('\n').filter(|line| !ours(line.trim_end())).collect()
}

fn read(file: &Path) -> io::Result<Option<String>> {
    // Reading a pipe would never end.
    if fs::metadata(file).is_ok_and(|m| !m.is_file()) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "not a plain file"));
    }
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
    let _ = fs::remove_file(&temp);
    // Such a file can hold passwords, so nobody else may read it at any moment.
    let mode = fs::metadata(&real).map_or(0o644, |m| m.permissions().mode());
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp)?.write_all(text.as_bytes())?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(mode))?;
    fs::rename(temp, real)
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = BLOCK.start;
    const END: &str = BLOCK.end;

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
        check(home, "/bin/zsh", Path::new("/t"), None).unwrap()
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
    fn elixir_and_erlang_tools_are_told_where_the_certificates_are() {
        const REBAR: &str = ".config/rebar3/rebar.config";
        let dir = home(&[(REBAR, "% mine\n{plugins, []}.\n"), (".hex/hex.config", "")]);
        connect(dir.path(), "/bin/zsh", Path::new("/t"), None, None).unwrap();
        let rebar = fs::read_to_string(dir.path().join(REBAR)).unwrap();
        assert!(
            rebar.starts_with("% mine\n{plugins, []}.\n%") && rebar.contains("\n{ssl_cacerts_path, \"/t/trust/bundle.pem\"}.\n%"),
            "{rebar}"
        );
        let profile = fs::read_to_string(dir.path().join(".zshenv")).unwrap();
        assert!(profile.contains("export HEX_CACERTS_PATH=\"/t/trust/bundle.pem\""), "{profile}");
        assert!(setup(dir.path()).iter().filter(|t| ["Elixir", "rebar3"].contains(&t.name)).all(|t| t.state == State::Ready));
        undo(dir.path(), None).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join(REBAR)).unwrap(), "% mine\n{plugins, []}.\n");

        let own = home(&[
            (REBAR, "{ssl_cacerts_path, \"/company.pem\"}.\n"),
            (".zshrc", "export HEX_CACERTS_PATH=/company.pem\n"),
            (".mix/x", ""),
        ]);
        for tool in setup(own.path()).iter().filter(|t| ["Elixir", "rebar3"].contains(&t.name)) {
            assert!(matches!(tool.state, State::Conflict(_)), "{tool:?}");
        }
    }

    #[test]
    fn composer_is_told_where_the_certificates_are_unless_told_otherwise() {
        let dir = home(&[(".composer/config.json", "{}")]);
        connect(dir.path(), "/bin/zsh", Path::new("/t"), None, Some("Composer")).unwrap();
        let profile = fs::read_to_string(dir.path().join(".zshenv")).unwrap();
        assert!(profile.contains("export COMPOSER_CAFILE=\"/t/trust/bundle.pem\""), "{profile}");

        let own = home(&[(".config/composer/config.json", "{\"config\":{\"cafile\":\"/company.pem\"}}")]);
        let tools = setup(own.path());
        let composer = tools.iter().find(|t| t.name == "Composer").unwrap();
        assert!(matches!(composer.state, State::Conflict(_)), "{composer:?}");
    }

    #[test]
    fn java_gets_the_list_from_the_shell_once() {
        let dir = home(&[(".zshenv", "export JAVA_TOOL_OPTIONS=-Xss2m\n")]);
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join(JAVA), "").unwrap();
        connect(dir.path(), "/bin/zsh", folder.path(), None, Some("Java")).unwrap();
        let text = fs::read_to_string(dir.path().join(".zshenv")).unwrap();
        // As a shell inside a shell would read it.
        let script = format!("{text}{text}printf %s \"$JAVA_TOOL_OPTIONS\"");
        let run = |shell: &str| {
            let out = std::process::Command::new(shell).args(["-c", &script]).env_remove("JAVA_TOOL_OPTIONS").output().unwrap();
            String::from_utf8(out.stdout).unwrap()
        };
        let list = folder.path().join(JAVA);
        let wanted = format!("-Xss2m -Djavax.net.ssl.trustStore={}", list.display());
        assert_eq!((run("/bin/zsh"), run("/bin/bash")), (wanted.clone(), wanted));
        // Without the list, Java could not reach anything.
        fs::remove_file(list).unwrap();
        assert_eq!(run("/bin/zsh"), "-Xss2m");
        // A list of the person's own stays.
        let mine = home(&[(".zshrc", "export JAVA_TOOL_OPTIONS=-Djavax.net.ssl.trustStore=/mine\n")]);
        let java = setup(mine.path()).into_iter().find(|t| t.name == "Java").unwrap();
        assert!(matches!(java.state, State::Conflict(_)), "{:?}", java.state);
    }

    #[test]
    fn a_tool_stays_connected_when_the_container_command_comes_after_it() {
        let dir = home(&[(".zshenv", "export A=1\n")]);
        let service = tempfile::tempdir().unwrap();
        fs::create_dir_all(service.path().join(stand_in::COMMANDS)).unwrap();
        fs::write(service.path().join(stand_in::COMMANDS).join(stand_in::NAME), "").unwrap();
        let node =
            || check(dir.path(), "/bin/zsh", service.path(), None).unwrap().into_iter().find(|t| t.name == "Node and containers").unwrap();
        apply(&node()).unwrap();
        stand_in::install(dir.path(), "/bin/zsh", service.path()).unwrap();
        assert_eq!(node().state, State::Ready);
        assert!(stand_in::is_installed(dir.path(), "/bin/zsh", service.path()));
    }

    #[test]
    fn undo_restores_every_file_exactly() {
        let files = [(".gradle/gradle.properties", "a=b\n"), (".zshenv", "export A=1"), (".config/uv/uv.toml", "[pip]\nstrict = true\n")];
        let dir = home(&files);
        assert_eq!(setup(dir.path()).len(), 5);
        connect(dir.path(), "/bin/zsh", Path::new("/t"), None, None).unwrap();
        assert!(setup(dir.path()).iter().all(|t| t.state == State::Ready), "nothing is added twice");
        let uv = fs::read_to_string(dir.path().join(".config/uv/uv.toml")).unwrap();
        assert!(uv.find("system-certs").unwrap() < uv.find("[pip]").unwrap());
        assert_eq!(undo(dir.path(), None).unwrap().len(), 4);
        for (f, text) in files {
            assert_eq!(fs::read_to_string(dir.path().join(f)).unwrap(), text, "{f}");
        }
        assert!(!dir.path().join(".mavenrc").exists(), "made by us");
        assert_eq!(undo(dir.path(), None).unwrap(), [""; 0].map(PathBuf::from));
    }

    #[test]
    fn keeps_what_the_user_set_and_later_edits() {
        let dir = home(&[
            (".gradle/gradle.properties", "systemProp.javax.net.ssl.trustStore=/mine\n"),
            (".config/uv/uv.toml", "system-certs = true\n"),
            (".zshenv", "# NODE_EXTRA_CA_CERTS\n"),
        ]);
        let tools = setup(dir.path());
        let state = |n: &str| &tools.iter().find(|t| t.name.starts_with(n)).unwrap().state;
        assert!(matches!(state("Gradle"), State::Conflict(why) if why.contains("/mine")));
        assert_eq!(*state("uv"), State::Ready);
        apply(tools.iter().find(|t| t.name.starts_with("Node")).unwrap()).unwrap();
        let file = dir.path().join(".zshenv");
        fs::write(&file, fs::read_to_string(&file).unwrap() + "export LATER=1\n").unwrap();
        undo(dir.path(), None).unwrap();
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
        let gradle = |folder: &str| {
            check(dir.path(), "/bin/zsh", Path::new(folder), None).unwrap().into_iter().find(|t| t.name == "Gradle").unwrap()
        };
        apply(&gradle("/t")).unwrap();
        assert!(fs::read_to_string(&file).unwrap().starts_with(text));
        // Our own block is replaced when it changes, not added again.
        apply(&gradle("/new")).unwrap();
        let now = fs::read_to_string(&file).unwrap();
        assert!(now.starts_with(text) && now.matches(START).count() == 1 && now.contains("/new/") && !now.contains("=/t/"));
        undo(dir.path(), None).unwrap();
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
        assert!(undo(dir.path(), None).is_err());
    }

    #[test]
    fn ruby_gets_one_setting_for_gem_and_bundler() {
        let own = ":sources:\n- https://rubygems.org/\n";
        for file in [".gemrc", ".config/gem/gemrc"] {
            let dir = home(&[(file, own)]);
            let ruby = || setup(dir.path()).into_iter().find(|t| t.name.starts_with("Ruby")).unwrap();
            assert_eq!(ruby().file, dir.path().join(file));
            apply(&ruby()).unwrap();
            assert_eq!(ruby().state, State::Ready);
            assert_eq!(
                fs::read_to_string(dir.path().join(file)).unwrap(),
                format!("{own}{START}\n:ssl_ca_cert: /t/trust/bundle.pem\n{END}\n")
            );
            undo(dir.path(), None).unwrap();
            assert_eq!(fs::read_to_string(dir.path().join(file)).unwrap(), own);
        }
        // Without settings, the file that RubyGems looks for first is made.
        let dir = home(&[(".rbenv/version", "3.4\n")]);
        apply(setup(dir.path()).iter().find(|t| t.name.starts_with("Ruby")).unwrap()).unwrap();
        assert!(dir.path().join(".gemrc").exists());
        undo(dir.path(), None).unwrap();
        assert!(!dir.path().join(".gemrc").exists());
    }

    #[test]
    fn a_certificate_of_the_user_for_ruby_stays() {
        for (file, text) in [
            (".gemrc", ":ssl_ca_cert: /company.pem\n"),
            (".bundle/config", "---\nBUNDLE_SSL_CA_CERT: \"/company.pem\"\n"),
            (".zshrc", "export BUNDLE_SSL_CA_CERT=/company.pem\n"),
        ] {
            let dir = home(&[(file, text)]);
            let tools = setup(dir.path());
            let ruby = tools.iter().find(|t| t.name.starts_with("Ruby"));
            // A profile alone does not say that Ruby is in use.
            assert_eq!(ruby.is_some(), file != ".zshrc", "{file}");
            fs::create_dir_all(dir.path().join(".gem")).unwrap();
            let tools = setup(dir.path());
            assert!(
                matches!(&tools.iter().find(|t| t.name.starts_with("Ruby")).unwrap().state, State::Conflict(why) if why.contains("company")),
                "{file}"
            );
        }
    }

    #[test]
    fn a_line_that_gem_wrote_anew_is_still_ours() {
        // `gem sources` writes the whole file again, without comments and with quotes.
        let rewritten = |folder: &str| format!("---\n:ssl_ca_cert: \"{folder}/trust/bundle.pem\"\n:verbose: true\n");
        let dir = home(&[(".gemrc", &rewritten("/t"))]);
        let ruby = || setup(dir.path()).into_iter().find(|t| t.name.starts_with("Ruby")).unwrap();
        apply(&ruby()).unwrap();
        let text = fs::read_to_string(dir.path().join(".gemrc")).unwrap();
        assert_eq!((text.matches(":ssl_ca_cert:").count(), text.matches(START).count()), (1, 1));
        fs::write(dir.path().join(".gemrc"), rewritten(FOLDER)).unwrap();
        undo(dir.path(), None).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join(".gemrc")).unwrap(), "---\n:verbose: true\n");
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
