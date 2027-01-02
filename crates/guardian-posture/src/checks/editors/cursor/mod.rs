//! Cursor, which its maker now calls Grok Build. An install that was updated keeps the app named `Cursor.app`, a new one
//! is `Grok Build.app`. What an administrator sets as a policy is not looked at.

pub mod tasks;
pub mod trust;

use super::app::App;
use crate::{
    Mac,
    edit::{Edit, Form},
};
use serde_json::{Map, Value};
use std::io;

const APP: App = App {
    bundles: &["Cursor.app", "Grok Build.app"],
    short: "Cursor",
    program: "cursor",
    settings: "Library/Application Support/Cursor/User/settings.json",
};

/// The maker does not say where the settings are, so their folder has to be there before anything is said about them. A
/// fix in a file that nothing reads would look like protection.
fn settings(mac: &Mac) -> io::Result<Map<String, Value>> {
    if APP.has_settings_folder(mac) { APP.settings(mac) } else { Err(io::Error::other("the settings of Cursor were not found")) }
}

/// A setting of the person that gets this value, which is JSON.
fn set(name: &'static str, value: &str) -> Vec<Edit> {
    vec![Edit { file: APP.settings, form: Form::Json, name, value: Some(value.to_owned()) }]
}
