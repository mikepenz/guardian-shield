//! Sends tools to the server on this Mac, for the mode without a certificate that macOS trusts. Only tools that were
//! tried are here; the others cannot reach their registries until a person lets them go there directly.

use crate::{BUNDLE, Rule, block::Block};

mod gradle;
mod maven;

/// In the folder of the service: what the server shows, for tools.
const FOLDER: &str = "local";

/// Marks of their own, as some of these stand in files that have a block of ours for the certificate.
const SERVER: Block = Block {
    start: "# Guardian Shield server: start (added so this tool downloads through the check on this Mac)",
    end: "# Guardian Shield server: end",
};
/// Cargo has two places in one file.
const CARGO_CERTIFICATE: Block = Block {
    start: "# Guardian Shield server certificate: start (added so Cargo can tell that the server is ours)",
    end: "# Guardian Shield server certificate: end",
};

/// What a tool needs that keeps its list of certificates in a file: the public ones and ours. Nothing without HTTPS.
fn certificates(folder: &std::path::Path, address: &str) -> Option<String> {
    address.starts_with("https:").then(|| folder.join(FOLDER).join(BUNDLE).display().to_string())
}

/// What a rule sets unless it says otherwise.
const BASE: Rule = Rule {
    name: "",
    block: &SERVER,
    signs: &[],
    file: "",
    instead: None,
    elsewhere: None,
    unmarked: &[],
    section: None,
    top: false,
    conflicts: &[],
    others: &[],
    lines: |_, _| Vec::new(),
};

/// Where the server has a host of a registry: the start of the path, without the slash.
fn start(host: &str) -> Option<&'static str> {
    guardian_registry::ALL.iter().flat_map(|e| e.mounts()).find(|(_, h)| *h == host).map(|(start, _)| *start)
}

pub(crate) fn rules(shell: &str) -> Vec<Rule> {
    let profile = if shell.ends_with("bash") { ".bash_profile" } else { ".zshenv" };
    let rule = BASE;
    let mut rules = vec![
        // pnpm and Yarn read this file too. They take the addresses of packages as listed, which are the registry's own,
        // so they are refused until a person lets npm packages go there directly.
        Rule {
            name: "npm",
            signs: &[".npm", ".npmrc", ".nvm"],
            file: ".npmrc",
            // npm writes the file anew and drops comments.
            unmarked: &["registry=", "cafile="],
            conflicts: &["^registry", "^cafile", "^ca=", "^ca[]", "^proxy", "^https-proxy"],
            lines: |folder, address| {
                let mut lines = vec![format!("registry={address}/")];
                lines.extend(certificates(folder, address).map(|file| format!("cafile={file}")));
                lines
            },
            ..rule
        },
        Rule {
            name: "pip",
            signs: &["Library/Application Support/pip", "Library/Caches/pip", ".config/pip", ".pip"],
            // `pip config set` writes the file anew and drops comments.
            unmarked: &["index-url", "cert"],
            file: "Library/Application Support/pip/pip.conf",
            elsewhere: Some(".config/pip/pip.conf"),
            section: Some("[global]"),
            conflicts: &["^index-url", "^index_url", "^cert", "^proxy"],
            others: &[".pip/pip.conf", ".config/pip/pip.conf"],
            lines: |folder, address| {
                let mut lines = vec![format!("index-url = {address}/_pypi/simple/")];
                lines.extend(certificates(folder, address).map(|file| format!("cert = {file}")));
                lines
            },
            ..rule
        },
        Rule {
            name: "Cargo",
            signs: &[".cargo"],
            file: ".cargo/config.toml",
            instead: Some(".cargo/config"),
            // Also written as `source = {…}`, or with spaces in the brackets, which we could not add to.
            conflicts: &["^[source.crates-io]", "^[source.guardian-shield]", "replace-with", "^source", "^[ "],
            lines: |_, address| {
                vec![
                    "[source.crates-io]".into(),
                    "replace-with = \"guardian-shield\"".into(),
                    "[source.guardian-shield]".into(),
                    format!("registry = \"sparse+{address}/_cargo/\""),
                ]
            },
            ..rule
        },
        Rule {
            name: "Cargo certificate",
            block: &CARGO_CERTIFICATE,
            signs: &[".cargo"],
            file: ".cargo/config.toml",
            instead: Some(".cargo/config"),
            section: Some("[http]"),
            conflicts: &["^cainfo", "^http", "^[ "],
            lines: |folder, address| certificates(folder, address).map(|file| format!("cainfo = \"{file}\"")).into_iter().collect(),
            ..rule
        },
        // The file that `go env -w` writes, which editors and terminals read alike. Without HTTPS only: `go` trusts what
        // macOS trusts and takes no list of its own, so it cannot tell that a server with our certificate is ours.
        Rule {
            name: "Go",
            signs: &["go", "Library/Application Support/go", "Library/Caches/go-build"],
            file: "Library/Application Support/go/env",
            unmarked: &["GOPROXY="],
            conflicts: &["GOPROXY"],
            others: &[".zshenv", ".zprofile", ".zshrc", ".bash_profile", ".bashrc", ".profile"],
            lines: |_, address| address.starts_with("http:").then(|| format!("GOPROXY={address}/_go")).into_iter().collect(),
            ..rule
        },
        // These tools send also requests for this Mac to a proxy that is set, which cannot reach our server.
        Rule {
            name: "Proxy exception for this Mac",
            signs: &[".npm", ".npmrc", ".nvm", "Library/Application Support/pip", "Library/Caches/pip", ".config/pip", ".pip", ".cargo"],
            file: profile,
            lines: |_, _| {
                ["NO_PROXY", "no_proxy"]
                    .map(|name| {
                        format!("case \",${{{name}-}},\" in *,127.0.0.1,*) ;; *) export {name}=\"127.0.0.1${{{name}:+,${name}}}\" ;; esac")
                    })
                    .into()
            },
            ..rule
        },
    ];
    rules.extend(maven::rules());
    rules.extend(gradle::rules());
    rules
}

#[cfg(test)]
mod tests {
    use crate::{State, check, connect, leave, service::Served, undo};
    use std::{fs, path::Path};

    const TLS: Option<Served> = Some(Served { tls: true, port: 31999 });
    const PLAIN: Option<Served> = Some(Served { tls: false, port: 31999 });

    fn home(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for folder in [".npm", "Library/Application Support/pip", ".cargo"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        for (file, text) in files {
            fs::create_dir_all(dir.path().join(file).parent().unwrap()).unwrap();
            fs::write(dir.path().join(file), text).unwrap();
        }
        dir
    }
    fn set_up(home: &Path, served: Option<Served>) {
        connect(home, "/bin/zsh", Path::new(crate::FOLDER), served, None).unwrap();
    }
    fn read(home: &Path, file: &str) -> String {
        fs::read_to_string(home.join(file)).unwrap_or_default()
    }
    /// The lines that count, without our marks.
    fn set(home: &Path, file: &str) -> Vec<String> {
        read(home, file).lines().filter(|l| !l.starts_with('#')).map(str::to_owned).collect()
    }

    const PIP: &str = "Library/Application Support/pip/pip.conf";

    #[test]
    fn tools_are_sent_to_the_server_and_leaving_takes_it_back() {
        let own = [
            (".npmrc", "//registry.npmjs.org/:_authToken=x\n@acme:registry=https://npm.acme.test/\n"),
            (PIP, "[global]\ntimeout = 60\n\n[install]\nno-compile = yes\n"),
            (".cargo/config.toml", "[http]\nmultiplexing = false\n[net]\nretry = 3\n"),
        ];
        let dir = home(&own);
        set_up(dir.path(), TLS);
        let bundle = "/Library/GuardianShield/local/bundle.pem";
        assert_eq!(set(dir.path(), ".npmrc")[2..], ["registry=https://127.0.0.1:31999/".into(), format!("cafile={bundle}")]);
        assert_eq!(
            set(dir.path(), PIP),
            [
                "[global]",
                "index-url = https://127.0.0.1:31999/_pypi/simple/",
                &format!("cert = {bundle}"),
                "timeout = 60",
                "",
                "[install]",
                "no-compile = yes"
            ],
            "under the header that was there"
        );
        assert_eq!(
            set(dir.path(), ".cargo/config.toml"),
            [
                "[http]",
                &format!("cainfo = \"{bundle}\""),
                "multiplexing = false",
                "[net]",
                "retry = 3",
                "[source.crates-io]",
                "replace-with = \"guardian-shield\"",
                "[source.guardian-shield]",
                "registry = \"sparse+https://127.0.0.1:31999/_cargo/\"",
            ]
        );
        assert!(read(dir.path(), ".zshenv").contains("export NO_PROXY="));
        let again = check(dir.path(), "/bin/zsh", Path::new(crate::FOLDER), TLS).unwrap();
        assert!(again.iter().all(|t| t.state == State::Ready), "{again:?}");
        leave(dir.path(), TLS).unwrap();
        for (file, text) in own {
            assert_eq!(read(dir.path(), file), text, "{file}");
        }
        set_up(dir.path(), TLS);
        undo(dir.path(), TLS).unwrap();
        for (file, text) in own {
            assert_eq!(read(dir.path(), file), text, "{file}");
        }
    }

    #[test]
    fn a_new_file_gets_the_header_with_the_lines_and_goes_again() {
        let dir = home(&[]);
        set_up(dir.path(), PLAIN);
        assert_eq!(set(dir.path(), ".npmrc"), ["registry=http://127.0.0.1:31999/"], "no certificate without HTTPS");
        assert_eq!(set(dir.path(), PIP), ["[global]", "index-url = http://127.0.0.1:31999/_pypi/simple/"]);
        assert!(!read(dir.path(), ".cargo/config.toml").contains("cainfo"));
        // From plain to HTTPS, the same files are changed.
        set_up(dir.path(), TLS);
        assert_eq!(set(dir.path(), PIP)[..2], ["[global]", "index-url = https://127.0.0.1:31999/_pypi/simple/"]);
        assert!(read(dir.path(), ".cargo/config.toml").contains("cainfo"));
        undo(dir.path(), TLS).unwrap();
        for file in [".npmrc", PIP, ".cargo/config.toml"] {
            assert!(!dir.path().join(file).exists(), "{file}");
        }
    }

    #[test]
    fn go_is_sent_to_the_server_only_without_https() {
        const ENV: &str = "Library/Application Support/go/env";
        let dir = home(&[(ENV, "GOFLAGS=-mod=mod\n")]);
        set_up(dir.path(), TLS);
        assert_eq!(read(dir.path(), ENV), "GOFLAGS=-mod=mod\n", "go cannot tell that our server is ours");
        set_up(dir.path(), PLAIN);
        assert_eq!(set(dir.path(), ENV), ["GOFLAGS=-mod=mod", "GOPROXY=http://127.0.0.1:31999/_go"]);
        set_up(dir.path(), TLS);
        assert_eq!(read(dir.path(), ENV), "GOFLAGS=-mod=mod\n");
        set_up(dir.path(), PLAIN);
        leave(dir.path(), PLAIN).unwrap();
        assert_eq!(read(dir.path(), ENV), "GOFLAGS=-mod=mod\n");

        let own = home(&[(ENV, "GOPROXY=https://goproxy.acme.test\n")]);
        let tools = check(own.path(), "/bin/zsh", Path::new(crate::FOLDER), PLAIN).unwrap();
        assert!(matches!(tools.iter().find(|t| t.name == "Go").unwrap().state, State::Conflict(_)), "{tools:?}");
    }

    #[test]
    fn a_setting_of_the_person_is_not_touched() {
        let dir = home(&[
            (".npmrc", "registry=https://npm.acme.test/\n"),
            (".pip/pip.conf", "[global]\nindex-url = https://pypi.acme.test/simple\n"),
            (".cargo/config.toml", "[source.crates-io]\nreplace-with = \"acme\"\n"),
        ]);
        let tools = check(dir.path(), "/bin/zsh", Path::new(crate::FOLDER), TLS).unwrap();
        for name in ["npm", "pip", "Cargo"] {
            let tool = tools.iter().find(|t| t.name == name).unwrap();
            assert!(matches!(tool.state, State::Conflict(_)), "{name}: {:?}", tool.state);
        }
    }

    #[test]
    fn what_npm_wrote_anew_is_still_ours() {
        let dir = home(&[(".npmrc", "registry=https://127.0.0.1:31999/\ncafile=/Library/GuardianShield/local/bundle.pem\nfund=false\n")]);
        set_up(dir.path(), PLAIN);
        assert_eq!(set(dir.path(), ".npmrc"), ["fund=false", "registry=http://127.0.0.1:31999/"]);
        fs::write(dir.path().join(".npmrc"), "fund=false\nregistry=http://127.0.0.1:31999/\n").unwrap();
        leave(dir.path(), PLAIN).unwrap();
        assert_eq!(read(dir.path(), ".npmrc"), "fund=false\n");
    }

    #[test]
    fn what_pip_wrote_anew_is_still_ours() {
        let dir = home(&[(
            PIP,
            "[global]\nindex-url = https://127.0.0.1:31999/_pypi/simple/\ncert = /Library/GuardianShield/local/bundle.pem\ntimeout = 9\n",
        )]);
        leave(dir.path(), TLS).unwrap();
        assert_eq!(read(dir.path(), PIP), "[global]\ntimeout = 9\n");
    }

    #[test]
    fn a_header_that_we_brought_stays_while_the_person_has_lines_under_it() {
        let dir = home(&[]);
        set_up(dir.path(), TLS);
        fs::write(dir.path().join(PIP), format!("{}timeout = 60\n", read(dir.path(), PIP))).unwrap();
        leave(dir.path(), TLS).unwrap();
        assert_eq!(read(dir.path(), PIP), "[global]\ntimeout = 60\n");
    }

    #[test]
    fn without_https_the_certificate_of_cargo_goes() {
        let dir = home(&[(".cargo/config.toml", "[net]\nretry = 3\n")]);
        set_up(dir.path(), TLS);
        set_up(dir.path(), PLAIN);
        let config = read(dir.path(), ".cargo/config.toml");
        assert!(!config.contains("cainfo") && !config.contains("[http]"), "{config}");
        assert!(config.contains("sparse+http://127.0.0.1:31999/_cargo/"), "{config}");
    }

    #[test]
    fn cargo_is_not_broken_by_a_table_written_in_another_way() {
        for own in ["http = { multiplexing = false }\n", "[ http ]\nmultiplexing = false\n", "source = { x = { directory = \"v\" } }\n"] {
            let dir = home(&[(".cargo/config.toml", own)]);
            let tools = check(dir.path(), "/bin/zsh", Path::new(crate::FOLDER), TLS).unwrap();
            let conflict = tools.iter().any(|t| t.name.starts_with("Cargo") && matches!(t.state, State::Conflict(_)));
            assert!(conflict, "{own}: {tools:?}");
        }
    }

    #[test]
    fn a_pipe_in_place_of_a_file_does_not_hang() {
        let dir = home(&[]);
        let pipe = std::process::Command::new("/usr/bin/mkfifo").arg(dir.path().join(".npmrc")).status().unwrap();
        assert!(pipe.success());
        leave(dir.path(), TLS).unwrap();
        let tools = check(dir.path(), "/bin/zsh", Path::new(crate::FOLDER), TLS).unwrap();
        assert!(matches!(tools.iter().find(|t| t.name == "npm").unwrap().state, State::Conflict(_)));
    }

    /// A home folder with Maven and Gradle in use.
    fn java_home(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for folder in [".m2", ".gradle"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        for (file, text) in files {
            fs::create_dir_all(dir.path().join(file).parent().unwrap()).unwrap();
            fs::write(dir.path().join(file), text).unwrap();
        }
        dir
    }
    const SETTINGS: &str = ".m2/guardian-shield-settings.xml";
    const INIT: &str = ".gradle/init.d/guardian-shield.gradle";

    #[test]
    fn maven_and_gradle_are_sent_to_the_server_and_leaving_takes_it_back() {
        let own = [
            (".mavenrc", "MAVEN_OPTS=-Xmx1g\n"),
            (
                ".m2/settings.xml",
                "<settings><mirrors><mirror><id>mine</id><mirrorOf>*</mirrorOf><url>https://nexus.acme.test/</url></mirror></mirrors></settings>\n",
            ),
            (".gradle/gradle.properties", "org.gradle.parallel=true\n"),
            (".gradle/init.d/own.gradle", "allprojects { }\n"),
        ];
        let dir = java_home(&own);
        set_up(dir.path(), TLS);
        let settings = read(dir.path(), SETTINGS);
        assert!(settings.starts_with("<!-- Guardian Shield server: start"), "{settings}");
        assert!(settings.contains("<url>https://127.0.0.1:31999/_maven/maven2/</url>"), "{settings}");
        assert!(settings.trim_end().ends_with("<!-- Guardian Shield server: end -->"), "{settings}");
        let rc = read(dir.path(), ".mavenrc");
        assert!(rc.starts_with("MAVEN_OPTS=-Xmx1g\n"), "what the person wrote stays first: {rc}");
        assert!(rc.contains("-gs \"$HOME/.m2/guardian-shield-settings.xml\""), "{rc}");
        // The certificate for Java stays beside it: the server is in the same list.
        assert!(rc.contains("javax.net.ssl.trustStore=/Library/GuardianShield/java-trust.jks"), "{rc}");
        let init = read(dir.path(), INIT);
        assert!(init.contains("def guardianServer = 'https://127.0.0.1:31999'") && init.contains("'dl.google.com': '_google'"), "{init}");
        let again = check(dir.path(), "/bin/zsh", Path::new(crate::FOLDER), TLS).unwrap();
        assert!(again.iter().all(|t| t.state == State::Ready), "{again:?}");
        // From HTTPS to plain, the same files change.
        set_up(dir.path(), PLAIN);
        assert!(read(dir.path(), SETTINGS).contains("<url>http://127.0.0.1:31999/_google/dl/android/maven2/</url>"));
        assert!(read(dir.path(), INIT).contains("def guardianServer = 'http://127.0.0.1:31999'"));
        assert_eq!(read(dir.path(), ".mavenrc").matches("Guardian Shield server: start").count(), 1);
        for served in [PLAIN, TLS] {
            leave(dir.path(), served).unwrap();
            for (file, text) in own {
                let now = read(dir.path(), file);
                // The certificate for Java is not part of the server, and stays until the service goes.
                assert!(now.starts_with(text) && !now.contains("Guardian Shield server"), "{file}: {now}");
            }
            assert!(!dir.path().join(SETTINGS).exists() && !dir.path().join(INIT).exists());
            assert!(!dir.path().join(".gradle/init.d").join("guardian-shield.gradle").exists());
            set_up(dir.path(), served);
        }
        undo(dir.path(), TLS).unwrap();
        for (file, text) in own {
            assert_eq!(read(dir.path(), file), text, "{file}");
        }
        assert!(!dir.path().join(SETTINGS).exists() && !dir.path().join(INIT).exists());
    }

    #[test]
    fn maven_with_its_own_global_settings_is_not_sent() {
        for (file, text) in
            [(".mavenrc", "set -- \"$@\" -gs /company/settings.xml\n"), (".mavenrc", "MAVEN_ARGS=--global-settings=/c.xml\n")]
        {
            let dir = java_home(&[(file, text)]);
            let tools = check(dir.path(), "/bin/zsh", Path::new(crate::FOLDER), TLS).unwrap();
            let state = |name: &str| tools.iter().find(|t| t.name == name).map(|t| t.state.clone()).unwrap();
            assert!(matches!(state("Maven server"), State::Conflict(_)), "{text}: {:?}", state("Maven server"));
        }
        // A file of that name that is not ours stays as it is.
        let dir = java_home(&[(SETTINGS, "<settings><offline>true</offline></settings>\n")]);
        let tools = check(dir.path(), "/bin/zsh", Path::new(crate::FOLDER), TLS).unwrap();
        assert!(matches!(tools.iter().find(|t| t.name == "Maven server settings").unwrap().state, State::Conflict(_)));
        // The person's own settings.xml is not read for this: mirrors there come first anyway.
        let dir =
            java_home(&[(".m2/settings.xml", "<settings><mirrors><mirror><mirrorOf>central</mirrorOf></mirror></mirrors></settings>")]);
        let tools = check(dir.path(), "/bin/zsh", Path::new(crate::FOLDER), TLS).unwrap();
        assert!(tools.iter().filter(|t| t.name.starts_with("Maven server")).all(|t| matches!(t.state, State::Change { .. })));
    }

    #[test]
    fn gradle_and_maven_are_left_alone_that_are_not_in_use() {
        let dir = tempfile::tempdir().unwrap();
        set_up(dir.path(), TLS);
        assert!(!dir.path().join(".gradle").exists() && !dir.path().join(".m2").exists() && !dir.path().join(".mavenrc").exists());
    }

    #[test]
    fn without_the_server_nothing_sends_tools_there() {
        let dir = home(&[]);
        set_up(dir.path(), None);
        assert!(!dir.path().join(".npmrc").exists() && !dir.path().join(PIP).exists());
    }
}
