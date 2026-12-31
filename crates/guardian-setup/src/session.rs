//! The certificate for Node, Java, Elixir and PHP programs that are started from the Dock or by another app, such as editors. They do
//! not read the shell profile, so macOS gives them the variables. They go away with the login session, so the app sets
//! them each time.

use super::{BLOCK, CERTIFICATE, COMPOSER_BLOCK, HEX_BLOCK, JAVA, JAVA_BLOCK, TRUST_STORE, block::Block, read};
use std::{io, path::Path, process::Command};

/// The list with all certificates, below the folder of the service.
const BUNDLE_IN_FOLDER: &str = "trust/bundle.pem";
const PROFILES: [&str; 2] = [".zshenv", ".bash_profile"];

/// One variable, which is there while its block is in the shell profile.
struct Variable {
    name: &'static str,
    block: &'static Block,
    /// The file it names.
    file: &'static str,
    value: fn(&str) -> String,
}

const VARIABLES: [Variable; 4] = [
    Variable { name: "NODE_EXTRA_CA_CERTS", block: &BLOCK, file: CERTIFICATE, value: str::to_owned },
    Variable { name: "JAVA_TOOL_OPTIONS", block: &JAVA_BLOCK, file: JAVA, value: |list| format!("-D{TRUST_STORE}={list}") },
    Variable { name: "HEX_CACERTS_PATH", block: &HEX_BLOCK, file: BUNDLE_IN_FOLDER, value: str::to_owned },
    Variable { name: "COMPOSER_CAFILE", block: &COMPOSER_BLOCK, file: BUNDLE_IN_FOLDER, value: str::to_owned },
];

/// Asks macOS for the variables of the login session.
fn launchctl(args: &[&str]) -> io::Result<String> {
    let out = Command::new("/bin/launchctl").args(args).output()?;
    if !out.status.success() {
        return Err(io::Error::other("launchctl refused to change the login session"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Follows the settings in the shell profile: each is there while our block for it is there. A value of someone else
/// stays. Programs that already run keep what they have.
pub fn follow(home: &Path, folder: &Path) -> io::Result<()> {
    follow_with(home, folder, launchctl)
}

fn follow_with(home: &Path, folder: &Path, ask: impl Fn(&[&str]) -> io::Result<String>) -> io::Result<()> {
    let profiles: Vec<String> = PROFILES.iter().filter_map(|p| read(&home.join(p)).ok().flatten()).collect();
    for v in VARIABLES {
        let file = folder.join(v.file);
        let path = file.display().to_string();
        let ours = (v.value)(&path);
        let wanted =
            file.exists() && profiles.iter().any(|text| v.block.remove(text).is_some_and(|own| own != *text) && text.contains(&path));
        let now = ask(&["getenv", v.name])?;
        match (wanted, now.as_str()) {
            (true, "") => drop(ask(&["setenv", v.name, &ours])?),
            (false, set) if set == ours => drop(ask(&["unsetenv", v.name])?),
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap, fs};

    #[test]
    fn follows_the_settings_and_leaves_others_alone() {
        let (home, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::create_dir(home.path().join(".npm")).unwrap();
        fs::create_dir(home.path().join(".m2")).unwrap();
        let ours = folder.path().join(CERTIFICATE).display().to_string();
        let list = folder.path().join(JAVA).display().to_string();
        let java = format!("-Djavax.net.ssl.trustStore={list}");
        let set = RefCell::new(HashMap::<String, String>::new());
        let run = || {
            follow_with(home.path(), folder.path(), |args| {
                match args {
                    ["getenv", name] => return Ok(set.borrow().get(*name).cloned().unwrap_or_default()),
                    ["setenv", name, value] => drop(set.borrow_mut().insert((*name).into(), (*value).into())),
                    ["unsetenv", name] => drop(set.borrow_mut().remove(*name)),
                    _ => panic!("{args:?}"),
                }
                Ok(String::new())
            })
            .unwrap();
            let get = |name| set.borrow().get(name).cloned().unwrap_or_default();
            (get("NODE_EXTRA_CA_CERTS"), get("JAVA_TOOL_OPTIONS"))
        };
        let nothing = (String::new(), String::new());
        let connect = || crate::connect(home.path(), "/bin/zsh", folder.path(), None, None).unwrap();
        assert_eq!(run(), nothing, "not set up");
        connect();
        assert_eq!(run(), nothing, "a file that is not there would only cause trouble");
        fs::write(&ours, "").unwrap();
        fs::write(&list, "").unwrap();
        let both = (ours.clone(), java.clone());
        assert_eq!((run(), run()), (both.clone(), both.clone()));
        crate::undo(home.path(), None).unwrap();
        assert_eq!(run(), nothing);
        set.borrow_mut().insert("NODE_EXTRA_CA_CERTS".into(), "/company.pem".into());
        set.borrow_mut().insert("JAVA_TOOL_OPTIONS".into(), "-Xmx1g".into());
        let company = ("/company.pem".to_owned(), "-Xmx1g".to_owned());
        assert_eq!(run(), company);
        connect();
        assert_eq!(run(), company);

        // Elixir's tools get the list with all certificates.
        fs::create_dir(home.path().join(".hex")).unwrap();
        let bundle = folder.path().join(BUNDLE_IN_FOLDER);
        fs::create_dir(bundle.parent().unwrap()).unwrap();
        fs::write(&bundle, "").unwrap();
        connect();
        run();
        assert_eq!(set.borrow().get("HEX_CACERTS_PATH"), Some(&bundle.display().to_string()));
    }
}
