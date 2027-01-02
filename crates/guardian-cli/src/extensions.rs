//! `guardian extensions`: what the editors have installed, and what is known about it. It looks at the folders itself, as
//! the person, and asks the service only about the names and versions.

use crate::{ask, when};
use guardian_import::editors::{Editor, Origin, Places, look};
use serde_json::{Value, json};
use std::{collections::BTreeSet, error::Error, sync::atomic::AtomicBool};

/// Names and versions in one question, which is one line of limited length.
const AT_ONCE: usize = 100;

pub fn run(json: bool) -> Result<(), Box<dyn Error>> {
    let home = std::env::home_dir().ok_or("no home folder")?;
    let editors = look(&Places::of(&home), &AtomicBool::new(false));
    let told = compare(&editors, &ask);
    if json {
        println!("{}", json!({ "editors": editors, "compared": told.as_ref().ok(), "error": told.as_ref().err() }));
    } else {
        print!("{}", written(&editors, told.as_ref().map_err(String::as_str)));
    }
    Ok(())
}

/// How the service is asked.
type Ask<'a> = &'a dyn Fn(&Value) -> Result<Value, Box<dyn Error>>;

/// What the service says about all of it. An error if it was not asked about everything, as half an answer would read as
/// nothing found in the rest.
fn compare(editors: &[Editor], ask: Ask) -> Result<Value, String> {
    let wanted: BTreeSet<(&str, &str, &str)> = editors
        .iter()
        .flat_map(|e| &e.extensions)
        .flat_map(|x| x.ecosystems.iter().map(|&eco| (eco, x.id.as_str(), x.version.as_str())))
        .collect();
    let packages: Vec<Value> = wanted
        .into_iter()
        .map(|(ecosystem, package, version)| json!({ "ecosystem": ecosystem, "package": package, "version": version }))
        .collect();
    let (mut found, mut missing, mut warning) = (Vec::new(), BTreeSet::new(), Value::Null);
    for some in packages.chunks(AT_ONCE) {
        let answer = ask(&json!({ "command": "known", "packages": some })).map_err(|e| e.to_string())?;
        found.extend(answer["found"].as_array().cloned().unwrap_or_default());
        missing.extend(answer["not_loaded"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned));
        if !answer["revoke_warning"].is_null() {
            warning = answer["revoke_warning"].clone();
        }
    }
    Ok(json!({ "found": found, "not_loaded": missing, "revoke_warning": warning }))
}

/// Text that others wrote, without what could change the terminal.
fn plain(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn written(editors: &[Editor], told: Result<&Value, &str>) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let found = told.ok().and_then(|t| t["found"].as_array()).map(Vec::as_slice).unwrap_or_default();
    if let Some(warning) = told.ok().and_then(|t| t["revoke_warning"].as_str()) {
        let _ = writeln!(out, "WARNING: malware was found. {warning}\n");
    }
    let (mut extensions, mut reported, mut unread) = (0, 0, 0);
    for editor in editors {
        let _ = writeln!(out, "{}  {}", plain(&editor.name), plain(&editor.folder.display().to_string()));
        for x in &editor.extensions {
            extensions += 1;
            let origin = match x.origin {
                Origin::File => ", from a file",
                Origin::Gallery | Origin::Unknown => "",
            };
            let installed = x.installed.map(|at| format!(", installed {}", &when(at)[..10])).unwrap_or_default();
            let _ = writeln!(out, "  {} {}{installed}{origin}", plain(&x.id), plain(&x.version));
            let about: Vec<&Value> = found
                .iter()
                .filter(|f| {
                    x.ecosystems.iter().any(|e| f["ecosystem"] == *e) && f["package"] == x.id.as_str() && f["version"] == x.version.as_str()
                })
                .collect();
            reported += usize::from(!about.is_empty());
            for f in about {
                let level = if f["malware"] == true { "MALWARE" } else { "Warning" };
                let text = |k: &str| plain(f[k].as_str().unwrap_or_default());
                let _ = writeln!(out, "    {level}: {} ({})\n    {}", text("why"), text("id"), text("url"));
            }
        }
        if editor.extensions.is_empty() && editor.read {
            let _ = writeln!(out, "  No extensions of yours.");
        }
        for s in &editor.skipped {
            unread += 1;
            let _ = writeln!(out, "  Not read: {} ({})", plain(&s.path.display().to_string()), s.why);
        }
    }
    if editors.is_empty() {
        return "No folder with extensions or plugins was found. What is built into an editor is not read.\n".to_owned();
    }
    let _ = writeln!(out, "\n{extensions} installed in {} editors, {unread} places not read.", editors.len());
    match told {
        Err(e) => {
            let _ = writeln!(out, "Nothing was compared: {e}");
        }
        Ok(told) => {
            let missing: Vec<_> = told["not_loaded"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if reported > 0 {
                let _ = writeln!(out, "{reported} reported. Remove one in the editor, under Extensions or Plugins. Nothing was changed.");
            } else if missing.is_empty() {
                let _ = writeln!(out, "Nothing is known against them in the lists that were read.");
            }
            if !missing.is_empty() {
                let _ = writeln!(
                    out,
                    "NOT compared yet: the lists about {} were not downloaded. With Guardian Shield open, that takes about a minute.",
                    missing.join(", ")
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use guardian_import::editors::{Extension, Skipped};

    fn editor() -> Editor {
        let extension = |id: &str, ecosystems: Vec<&'static str>, origin| Extension {
            id: id.into(),
            version: "1.0.0".into(),
            ecosystems,
            origin,
            installed: Some(0),
            path: "/h/x".into(),
        };
        Editor {
            name: "Visual Studio Code".into(),
            folder: "/h/.vscode/extensions".into(),
            ecosystems: vec!["vscode", "openvsx"],
            extensions: vec![
                extension("pub.bad\u{1b}[2J", vec!["vscode"], Origin::Gallery),
                extension("pub.file", vec!["vscode", "openvsx"], Origin::File),
            ],
            skipped: vec![Skipped { path: "/h/.vscode/extensions/linked".into(), why: "a link, which is not followed" }],
            read: true,
        }
    }

    #[test]
    fn asks_about_each_once_and_says_what_was_found_and_not_compared() {
        let asked = std::cell::RefCell::new(Vec::new());
        let ask = |question: &Value| -> Result<Value, Box<dyn Error>> {
            asked.borrow_mut().extend(question["packages"].as_array().unwrap().clone());
            Ok(json!({
                "found": [{ "ecosystem": "openvsx", "package": "pub.file", "version": "1.0.0", "id": "OVSX-pub.file", "why": "Listed", "url": "https://x", "malware": true }],
                "not_loaded": [], "revoke_warning": "Careful."
            }))
        };
        let editors = [editor(), editor()];
        let told = compare(&editors, &ask).unwrap();
        assert_eq!(asked.borrow().len(), 3);
        let text = written(&editors[..1], Ok(&told));
        assert!(text.starts_with("WARNING: malware was found. Careful."), "{text}");
        assert!(text.contains("pub.file 1.0.0, installed 1970-01-01, from a file\n    MALWARE: Listed (OVSX-pub.file)"), "{text}");
        assert!(text.contains("Not read: /h/.vscode/extensions/linked") && text.contains("1 reported"), "{text}");
        assert!(!text.contains('\u{1b}'), "{text:?}");
    }

    #[test]
    fn nothing_found_is_only_said_of_what_was_compared() {
        let editors = [editor()];
        let none = json!({ "found": [], "not_loaded": [] });
        assert!(written(&editors, Ok(&none)).contains("Nothing is known against them"));
        let missing = json!({ "found": [], "not_loaded": ["VS Code"] });
        let text = written(&editors, Ok(&missing));
        assert!(text.contains("NOT compared yet") && !text.contains("Nothing is known"), "{text}");
        let text = written(&editors, Err("Guardian Shield is not running."));
        assert!(text.contains("Nothing was compared") && !text.contains("Nothing is known"), "{text}");
        let failed = compare(&editors, &|_| Err("gone".into()));
        assert_eq!(failed, Err("gone".to_owned()));
        assert!(written(&[], Ok(&none)).contains("No folder"));
    }
}
