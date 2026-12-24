//! The version of a tool that is an npm package, read from the files next to its program.

use std::{
    fs,
    path::{Path, PathBuf},
};

pub struct Package {
    pub folder: PathBuf,
    pub version: (u32, u32),
}

/// `None` if the program is not part of that package, as with a program that only starts another one.
pub fn of(program: &Path, name: &str) -> Option<Package> {
    program.ancestors().skip(1).take(4).find_map(|folder| {
        let json: serde_json::Value = serde_json::from_slice(&fs::read(folder.join("package.json")).ok()?).ok()?;
        if json.get("name")?.as_str()? != name {
            return None;
        }
        let mut parts = json.get("version")?.as_str()?.split(['.', '-']).map(str::parse);
        Some(Package { folder: folder.to_owned(), version: (parts.next()?.ok()?, parts.next()?.ok()?) })
    })
}
