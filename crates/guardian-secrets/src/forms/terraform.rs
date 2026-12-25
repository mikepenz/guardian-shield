//! Terraform Cloud: 14 characters, `.atlasv1.` and a long rest.

use super::*;

fn token(text: &str, at: usize, mark: &'static str) -> Option<Found> {
    let id = behind(text, at, is_alphanumeric);
    let rest = ahead(text, at + mark.len(), is_url_safe);
    let start = at - id.len();
    (id.len() == 14 && long(rest, 60) && !is_filler(rest)).then(|| Found {
        at: start,
        secret: format!("{id}{mark}{rest}"),
        prefix: "",
        sure: true,
    })
}

pub(super) const ISSUER: Issuer = Issuer::stops("Terraform Cloud", &[Form::around("Terraform Cloud token", &[".atlasv1."], token)]);
