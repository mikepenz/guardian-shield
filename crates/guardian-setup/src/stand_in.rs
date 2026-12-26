//! A `container` command that stands before Apple's, so containers started by scripts get the certificate too. The
//! function in the shell profile reaches only what a person types into zsh.
//!
//! The service brings the command along in a folder of its own. It does nothing until a person puts that folder first
//! in the search path. Apple's program is never changed. Apps that are not started from a terminal do not read the
//! path from there, and a program that names the full path of Apple's command goes past this one.

use super::{block::Block, read, write};
use std::{
    ffi::OsStr,
    fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

pub const NAME: &str = "container";
/// Inside the folder of the service.
pub const COMMANDS: &str = "commands";
const BLOCK: Block = Block {
    start: "# Guardian Shield container command: start (added so containers of scripts trust the local certificate)",
    end: "# Guardian Shield container command: end",
};
/// Where it usually is, for programs with a short search path.
const USUAL: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// Apple's command: the first in the search path that is not ours.
pub fn real(path: &OsStr) -> Option<PathBuf> {
    first_other(std::env::split_paths(path).chain(USUAL.map(PathBuf::from)))
}

fn first_other(folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    folders.filter(|f| f.is_absolute()).map(|f| f.join(NAME)).find(|file| {
        let Ok(real) = fs::canonicalize(file) else { return false };
        // Ours leads to `guardian`, whichever copy of it. Starting that would never end.
        real.file_name() != Some(OsStr::new("guardian"))
            && fs::metadata(&real).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

/// Each file is read by another kind of shell: every zsh, one that logs in, and one that a person types into. The later
/// ones often put Homebrew in front again.
fn files(home: &Path, shell: &str) -> Vec<PathBuf> {
    if !shell.ends_with("bash") {
        return [".zshenv", ".zprofile", ".zshrc"].map(|f| home.join(f)).into();
    }
    // Bash reads only the first of these. A new one would hide the others.
    let login = [".bash_profile", ".bash_login", ".profile"].map(|f| home.join(f));
    let login = login.iter().find(|f| f.exists()).unwrap_or(&login[0]).clone();
    vec![login, home.join(".bashrc")]
}

fn lines(folder: &Path) -> Vec<String> {
    let ours = folder.join(COMMANDS);
    let ours = ours.display();
    vec![format!("[ \"${{PATH%%:*}}\" = \"{ours}\" ] || export PATH=\"{ours}:$PATH\"")]
}

fn damaged(file: &Path) -> io::Error {
    io::Error::other(format!("the block in {} is damaged", file.display()))
}

/// The file as it is, and as it should be.
fn wanted(file: &Path, folder: &Path) -> io::Result<(Option<String>, String)> {
    let before = read(file)?;
    let own = BLOCK.remove(before.as_deref().unwrap_or_default()).ok_or_else(|| damaged(file))?;
    let after = BLOCK.add(&own, &lines(folder), false);
    Ok((before, after))
}

pub fn is_installed(home: &Path, shell: &str, folder: &Path) -> bool {
    files(home, shell).iter().all(|f| read(f).ok().flatten().is_some_and(|text| BLOCK.holds(&text, &lines(folder))))
}

/// Returns the changed files. New terminals use it.
pub fn install(home: &Path, shell: &str, folder: &Path) -> io::Result<Vec<PathBuf>> {
    if !folder.join(COMMANDS).join(NAME).exists() {
        return Err(io::Error::other("The background service has to be updated first."));
    }
    if is_installed(home, shell, folder) {
        return Ok(Vec::new());
    }
    // All are looked at before the first one changes.
    let all = files(home, shell).into_iter().map(|f| wanted(&f, folder).map(|w| (f, w))).collect::<io::Result<Vec<_>>>()?;
    let mut changed = Vec::new();
    for (file, (before, after)) in all {
        if before.as_ref() != Some(&after) {
            write(&file, &after)?;
            changed.push(file);
        }
    }
    Ok(changed)
}

/// For every shell, also one that is not in use anymore. Returns the changed files.
pub fn remove(home: &Path) -> io::Result<Vec<PathBuf>> {
    let mut changed = Vec::new();
    for file in [".zshenv", ".zprofile", ".zshrc", ".bash_profile", ".bash_login", ".profile", ".bashrc"].map(|f| home.join(f)) {
        // A file that is not text has nothing of ours.
        let Ok(Some(text)) = read(&file) else { continue };
        let own = BLOCK.remove(&text).ok_or_else(|| damaged(&file))?;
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
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::fs::symlink, process::Command};

    /// A program that says which one it is.
    fn program(file: &Path, says: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, format!("#!/bin/sh\necho {says}\n")).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The folder of the service, with the command in it.
    fn service() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        program(&dir.path().join("bin/guardian"), "ours");
        fs::create_dir(dir.path().join(COMMANDS)).unwrap();
        symlink("../bin/guardian", dir.path().join(COMMANDS).join(NAME)).unwrap();
        dir
    }

    #[test]
    fn finds_the_real_one_and_never_itself() {
        let (service, other) = (service(), tempfile::tempdir().unwrap());
        let ours = service.path().join(COMMANDS);
        let find = |folders: &[&Path]| first_other(folders.iter().map(|f| f.to_path_buf()));
        let brew = other.path().join("brew");
        program(&brew.join(NAME), "real");
        // A folder and a file that cannot run are not it, and neither is a second copy of ours.
        fs::create_dir_all(other.path().join("folder").join(NAME)).unwrap();
        fs::create_dir(other.path().join("text")).unwrap();
        fs::write(other.path().join("text").join(NAME), "").unwrap();
        program(&other.path().join("copy/guardian"), "ours");
        symlink("guardian", other.path().join("copy").join(NAME)).unwrap();
        let [folder, text, copy] = ["folder", "text", "copy"].map(|f| other.path().join(f));
        assert_eq!(find(&[&ours, &folder, &text, &copy, Path::new("relative"), &brew]), Some(brew.join(NAME)));
        assert_eq!(find(&[&ours, &copy]), None);
    }

    #[test]
    fn scripts_find_it_in_every_kind_of_shell() {
        let (service, home) = (service(), tempfile::tempdir().unwrap());
        let brew = home.path().join("brew");
        program(&brew.join(NAME), "real");
        // As Homebrew says to do it, which comes after `.zshenv`.
        let own = format!("export PATH=\"{}:$PATH\"\n", brew.display());
        let written = [".zprofile", ".zshrc", ".profile", ".bashrc"];
        for f in written {
            fs::write(home.path().join(f), &own).unwrap();
        }
        let script = home.path().join("script");
        fs::write(&script, "#!/bin/bash\ncontainer run\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let says = |shell: &str, how: &str| {
            let out = Command::new(shell)
                .args([how, script.to_str().unwrap()])
                .env_clear()
                .env("HOME", home.path())
                .env("PATH", format!("{}:/usr/bin:/bin", brew.display()))
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).lines().last().unwrap_or_default().to_owned()
        };
        let ways = [
            ("/bin/zsh", "-c"),
            ("/bin/zsh", "-lc"),
            ("/bin/zsh", "-ic"),
            ("/bin/zsh", "-lic"),
            ("/bin/bash", "-lc"),
            ("/bin/bash", "-ic"),
        ];
        assert!(ways.iter().all(|(shell, how)| says(shell, how) == "real"));
        for shell in ["/bin/zsh", "/bin/bash"] {
            assert!(!is_installed(home.path(), shell, service.path()));
            assert!(!install(home.path(), shell, service.path()).unwrap().is_empty());
            assert!(is_installed(home.path(), shell, service.path()) && install(home.path(), shell, service.path()).unwrap().is_empty());
        }
        for (shell, how) in ways {
            assert_eq!(says(shell, how), "ours", "{shell} {how}");
        }
        assert!(!home.path().join(".bash_profile").exists(), "it would hide .profile");
        assert_eq!(remove(home.path()).unwrap().len(), 5);
        for f in written {
            assert_eq!(fs::read_to_string(home.path().join(f)).unwrap(), own, "{f}");
        }
        assert!(!home.path().join(".zshenv").exists(), "made by us");
    }

    #[test]
    fn needs_the_command_and_undamaged_files() {
        let (service, home) = (service(), tempfile::tempdir().unwrap());
        assert!(install(home.path(), "/bin/zsh", home.path()).is_err(), "a service from before has none");
        fs::write(home.path().join(".zshrc"), format!("{}\n", BLOCK.start)).unwrap();
        assert!(install(home.path(), "/bin/zsh", service.path()).is_err() && !home.path().join(".zshenv").exists());
    }

    #[test]
    fn stands_next_to_the_setting_for_the_certificate() {
        for first in [true, false] {
            let (service, home) = (service(), tempfile::tempdir().unwrap());
            fs::create_dir(home.path().join(".npm")).unwrap();
            fs::write(home.path().join(".zshenv"), "export A=1").unwrap();
            let tools = || crate::check(home.path(), "/bin/zsh", service.path(), None).unwrap();
            let connect = || tools().iter().for_each(|t| crate::apply(t).unwrap());
            if first {
                connect()
            }
            install(home.path(), "/bin/zsh", service.path()).unwrap();
            connect();
            assert!(is_installed(home.path(), "/bin/zsh", service.path()) && tools().iter().all(|t| t.state == crate::State::Ready));
            // Only this one goes, then everything.
            remove(home.path()).unwrap();
            assert!(tools().iter().all(|t| t.state == crate::State::Ready));
            install(home.path(), "/bin/zsh", service.path()).unwrap();
            crate::undo(home.path(), None).unwrap();
            assert_eq!(fs::read_to_string(home.path().join(".zshenv")).unwrap(), "export A=1");
            assert!(!home.path().join(".zshrc").exists());
        }
    }
}
