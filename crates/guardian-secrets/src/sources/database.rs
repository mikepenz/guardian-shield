//! Password files of database tools.

use super::{
    Hit, Place,
    tool::{Tool, settings},
};
use crate::reach::Rank;
use crate::{Kind, values};

/// `host:port:database:user:password`, where a `\` takes the colon after it literally.
fn pgpass(text: &str) -> Vec<Hit> {
    let lines = text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with('#'));
    lines
        .filter_map(|(n, line)| {
            let mut escaped = false;
            let mut colons = line.char_indices().filter(|&(_, c)| {
                let splits = c == ':' && !escaped;
                escaped = c == '\\' && !escaped;
                splits
            });
            let (host_end, _) = colons.next()?;
            let (password, _) = colons.nth(2)?;
            let secret = line.get(password + 1..)?.trim_end();
            (secret != "*" && values::is_real(secret))
                .then(|| Hit::new(n + 1, format!("{}.password", &line[..host_end]), Kind::Password, secret))
        })
        .collect()
}

pub const POSTGRES: Tool = Tool::new(
    "postgres",
    "PostgreSQL",
    &[Place::File(".pgpass")],
    pgpass,
    &[("The PostgreSQL tools take the password from the variable `PGPASSWORD`. Give it from the password manager.", None)],
    "On the database server, change the password and put the new one into the item.",
)
.ranked(Rank::Servers);

pub const MYSQL: Tool = Tool::new(
    "mysql",
    "MySQL",
    &[Place::File(".my.cnf")],
    settings,
    &[("The MySQL tools take the password from the variable `MYSQL_PWD`. Give it from the password manager.", None)],
    "On the database server, change the password and put the new one into the item.",
)
.ranked(Rank::Servers);
