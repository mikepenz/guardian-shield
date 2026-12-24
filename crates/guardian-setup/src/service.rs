//! Installs, updates and removes the background service. Needs root.

use crate::{CERTIFICATE, FOLDER};
use std::{
    ffi::{CStr, OsStr},
    fs, io,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

const LABEL: &str = "com.mikepenz.guardianshield.daemon";
const KEYCHAIN: &str = "/Library/Keychains/System.keychain";
pub const APP: &str = "/Applications/Guardian Shield.app";
/// The same rule as in the network extension, which lets only this service reach the registries directly.
const SIGNED: &str = "=anchor apple generic and identifier \"com.mikepenz.guardianshield.daemon\" and certificate leaf[subject.OU] = \"6H5PB3KS9X\"";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const INSTALL: &[&str] = &[
    "check that guardiand is signed by us",
    "copy guardiand and guardian to /Library/GuardianShield/bin",
    "send HTTPS connections of containers to the service, which passes on everything but registries unread",
    "start the service now and with every start of the Mac",
    "trust its certificate for TLS on this Mac; it can only vouch for package registries",
];
pub const REMOVE: &[&str] = &[
    "stop the network extension, so registries are reached directly again",
    "remove our settings from Gradle, Maven, Node and uv",
    "stop the service and delete /Library/GuardianShield, with its history and approvals",
    "no longer trust the certificate",
];

pub fn is_root() -> bool {
    // SAFETY: this call has no conditions.
    unsafe { libc::geteuid() == 0 }
}

fn plist_path() -> PathBuf {
    Path::new("/Library/LaunchDaemons").join(format!("{LABEL}.plist"))
}

fn plist() -> String {
    let arguments = [format!("{FOLDER}/bin/guardiand"), "--data".into(), FOLDER.into(), "--extension".into(), format!("{FOLDER}/extension.sock"), "--containers".into()];
    let arguments: String = arguments.iter().map(|a| format!("\t\t<string>{a}</string>\n")).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n\t<key>Label</key><string>{LABEL}</string>\n\t<key>ProgramArguments</key><array>\n{arguments}\t</array>\n\
         \t<key>RunAtLoad</key><true/>\n\t<key>KeepAlive</key><true/>\n\
         \t<key>StandardOutPath</key><string>{FOLDER}/guardiand.log</string>\n\t<key>StandardErrorPath</key><string>{FOLDER}/guardiand.log</string>\n</dict></plist>\n"
    )
}

/// Runs a tool of macOS and returns its output. All are called by their full path, since root must not search for them.
fn run<S: AsRef<OsStr>>(program: &str, args: &[S]) -> Result<String> {
    let out = Command::new(program).args(args).output()?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(format!("{program} failed: {}", String::from_utf8_lossy(&out.stderr).trim()).into())
}

/// Runs one command in the app, without its windows, and waits for the end.
pub fn run_app(command: &str) -> Result<()> {
    let file = std::env::temp_dir().join(format!("guardian-{}", std::process::id()));
    fs::OpenOptions::new().write(true).create_new(true).open(&file)?;
    let ran = Command::new("/usr/bin/open").args(["-W", "-n", "--stdout"]).arg(&file).args([APP, "--args", command]).status();
    let answer = fs::read_to_string(&file).unwrap_or_default();
    let _ = fs::remove_file(&file);
    ran?;
    // `open` does not pass on whether the app was successful.
    match answer.lines().last() {
        Some("ok") => Ok(()),
        Some(why) => Err(why.into()),
        None => Err("Guardian Shield did not answer".into()),
    }
}

/// Where every terminal finds programs.
const LINK: &str = "/usr/local/bin/guardian";

pub fn is_linked() -> bool {
    fs::read_link(LINK).is_ok_and(|to| to == Path::new(FOLDER).join("bin/guardian"))
}

/// Makes `guardian` available in every terminal, or takes that back. Never touches a program of someone else.
pub fn link(on: bool) -> Result<()> {
    if is_linked() {
        return if on { Ok(()) } else { Ok(fs::remove_file(LINK)?) };
    }
    if !on {
        return Ok(());
    }
    if fs::symlink_metadata(LINK).is_ok() {
        return Err(format!("{LINK} exists already and is not ours").into());
    }
    fs::create_dir_all("/usr/local/bin")?;
    Ok(std::os::unix::fs::symlink(Path::new(FOLDER).join("bin/guardian"), LINK)?)
}

fn target() -> String {
    format!("system/{LABEL}")
}

pub fn is_running() -> bool {
    run("/bin/launchctl", &["print", &target()]).is_ok_and(|o| o.contains("state = running"))
}

fn stop() -> Result<()> {
    let _ = run("/bin/launchctl", &["bootout", &target()]);
    // It answers before the service has really ended.
    wait(|| run("/bin/launchctl", &["print", &target()]).is_err()).then_some(()).ok_or_else(|| "the service does not stop".into())
}

fn wait(done: impl Fn() -> bool) -> bool {
    (0..150).any(|_| {
        done() || {
            std::thread::sleep(Duration::from_millis(100));
            false
        }
    })
}

/// Only root may be able to change what root runs.
fn folder(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_err() {
        fs::DirBuilder::new().mode(0o755).create(path)?;
    }
    let m = fs::symlink_metadata(path)?;
    if !m.is_dir() || m.uid() != 0 || m.mode() & 0o022 != 0 {
        return Err(format!("{} is not a folder that only root can change", path.display()).into());
    }
    Ok(())
}

/// Whether macOS trusts the certificate for TLS.
pub fn is_trusted() -> bool {
    let Some(hash) = fingerprint(&Path::new(FOLDER).join(CERTIFICATE)) else { return false };
    let Ok(dir) = run("/usr/bin/mktemp", &["-d", "-t", "guardian"]) else { return false };
    let file = Path::new(dir.trim()).join("trust.plist");
    let exported = run("/usr/bin/security", &["trust-settings-export".as_ref(), "-d".as_ref(), file.as_os_str()]);
    let known = fs::read(&file).unwrap_or_default();
    let _ = fs::remove_dir_all(dir.trim());
    exported.is_ok() && known.windows(hash.len()).any(|w| w == hash.as_bytes())
}

/// Trusts it in the name of the person who runs this. macOS shows its own window for that, which root cannot open.
pub fn trust() -> Result<()> {
    let args = ["add-trusted-cert", "-d", "-r", "trustRoot", "-p", "ssl"].map(OsStr::new);
    run("/usr/bin/security", &[&args[..], &[Path::new(FOLDER).join(CERTIFICATE).as_os_str()]].concat()).map(drop)
}

/// Installs the programs next to the running one, or updates to them. What the service knows is kept.
/// The app trusts the certificate afterwards, since macOS refuses that behind its password window.
pub fn install(trust: bool) -> Result<()> {
    let source = std::env::current_exe()?.canonicalize()?;
    let source = source.parent().ok_or("no folder")?;
    let bin = Path::new(FOLDER).join("bin");
    folder(Path::new(FOLDER))?;
    folder(&bin)?;
    let new = |name: &str| bin.join(format!("{name}.new"));
    for name in ["guardiand", "guardian"] {
        let _ = fs::remove_file(new(name));
        fs::copy(source.join(name), new(name)).map_err(|e| format!("{name} is not next to this program: {e}"))?;
        std::os::unix::fs::chown(new(name), Some(0), Some(0))?;
        fs::set_permissions(new(name), fs::Permissions::from_mode(0o755))?;
    }
    // The copy is checked, which nobody else can change anymore. Until here the old service still runs.
    let check = Command::new("/usr/bin/codesign").args(["--verify", "--strict", "-R", SIGNED]).arg(new("guardiand")).output()?;
    if !check.status.success() {
        ["guardiand", "guardian"].iter().for_each(|n| drop(fs::remove_file(new(n))));
        return Err("guardiand is not signed by us, so the network extension would not accept it. Nothing was changed.".into());
    }
    let certificate = Path::new(FOLDER).join(CERTIFICATE);
    let old = fs::read(&certificate).ok().zip(fingerprint(&certificate));
    stop()?;
    for name in ["guardiand", "guardian"] {
        fs::rename(new(name), bin.join(name))?;
    }
    let temp = plist_path().with_extension("new");
    fs::write(&temp, plist())?;
    fs::set_permissions(&temp, fs::Permissions::from_mode(0o644))?;
    fs::rename(&temp, plist_path())?;
    let socket = Path::new(FOLDER).join("control.sock");
    let _ = fs::remove_file(&socket);
    run("/bin/launchctl", &["bootstrap".as_ref(), "system".as_ref(), plist_path().as_os_str()])?;
    if !wait(|| socket.exists()) {
        return Err(format!("the service did not start, see {FOLDER}/guardiand.log").into());
    }
    let current = fs::read(&certificate)?;
    if let Some((bytes, hash)) = old
        && bytes != current
    {
        let _ = run("/usr/bin/security", &["delete-certificate", "-Z", &hash, "-t", KEYCHAIN]);
    }
    if trust && !is_trusted() {
        let args = ["add-trusted-cert", "-d", "-r", "trustRoot", "-p", "ssl", "-k", KEYCHAIN].map(OsStr::new);
        run("/usr/bin/security", &[&args[..], &[certificate.as_os_str()]].concat())?;
    }
    Ok(())
}

fn fingerprint(certificate: &Path) -> Option<String> {
    let args = ["x509".as_ref(), "-noout".as_ref(), "-fingerprint".as_ref(), "-sha1".as_ref(), "-in".as_ref(), certificate.as_os_str()];
    Some(run("/usr/bin/openssl", &args).ok()?.trim().rsplit('=').next()?.replace(':', ""))
}

/// Takes everything back, in the order that never leaves a tool pointing at something that is gone.
pub fn remove() -> Result<()> {
    if let Some((uid, gid, home)) = caller() {
        let person = |program: &Path, args: &[&str]| {
            // Not as root: these are files and settings of the person.
            Command::new(program).args(args).uid(uid).gid(gid).env("HOME", &home).stdin(Stdio::null()).status()
        };
        // While the extension runs without the service, no registry can be reached at all.
        if Path::new(APP).exists() && !person(&std::env::current_exe()?, &["off"])?.success() {
            return Err("the network extension was not stopped, so nothing was removed".into());
        }
        if !person(&std::env::current_exe()?, &["setup", "--undo"])?.success() {
            return Err("the settings of your tools could not be restored, so nothing else was removed".into());
        }
    } else {
        return Err("run this with sudo from your own account, so the settings of your tools can be restored".into());
    }
    stop()?;
    link(false)?;
    let certificate = Path::new(FOLDER).join(CERTIFICATE);
    if let Some(hash) = fingerprint(&certificate) {
        let _ = run("/usr/bin/security", &["remove-trusted-cert".as_ref(), "-d".as_ref(), certificate.as_os_str()]);
        let _ = run("/usr/bin/security", &["delete-certificate", "-Z", &hash, KEYCHAIN]);
        // The app puts it into the keychain of the person.
        if let Some((uid, gid, home)) = caller() {
            let _ = Command::new("/usr/bin/security").args(["delete-certificate", "-Z", &hash]).uid(uid).gid(gid).env("HOME", home).output();
        }
    }
    for gone in [fs::remove_file(plist_path()), fs::remove_dir_all(FOLDER)] {
        if let Err(e) = gone
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e.into());
        }
    }
    Ok(())
}

/// Who called sudo.
fn caller() -> Option<(u32, u32, PathBuf)> {
    let uid: u32 = std::env::var("SUDO_UID").ok()?.parse().ok().filter(|u| *u != 0)?;
    // SAFETY: the result is read before any other call could change it, and this program has one thread.
    unsafe {
        let person = libc::getpwuid(uid);
        if person.is_null() {
            return None;
        }
        let home = CStr::from_ptr((*person).pw_dir).to_string_lossy().into_owned();
        Some((uid, (*person).pw_gid, home.into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_description_is_valid() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.plist");
        fs::write(&file, plist()).unwrap();
        run("/usr/bin/plutil", &["-lint".as_ref(), file.as_os_str()]).unwrap();
        let first = run("/usr/bin/plutil", &["-extract".as_ref(), "ProgramArguments.0".as_ref(), "raw".as_ref(), file.as_os_str()]).unwrap();
        assert_eq!(first.trim(), "/Library/GuardianShield/bin/guardiand");
    }

    #[test]
    fn root_only_uses_folders_that_only_root_can_change() {
        let dir = tempfile::tempdir().unwrap();
        assert!(folder(dir.path()).is_err(), "belongs to a user");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink("/Library", &link).unwrap();
        assert!(folder(&link).is_err());
    }
}
