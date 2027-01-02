//! VS Code. What counts for the whole app is read from the settings of the default profile, and what an administrator
//! sets as a policy is not looked at.

pub mod tasks;
pub mod trust;
pub mod updates;

use super::app::App;
use crate::edit::{Edit, Form};

const APP: App = App {
    bundles: &["Visual Studio Code.app"],
    short: "Code",
    program: "code",
    settings: "Library/Application Support/Code/User/settings.json",
};

/// A setting of the person that gets this value, which is JSON.
fn set(name: &'static str, value: impl Into<String>) -> Vec<Edit> {
    vec![Edit { file: APP.settings, form: Form::Json, name, value: Some(value.into()) }]
}
