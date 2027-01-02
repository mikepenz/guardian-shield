//! Keys to servers and logins of databases.

use super::{Entry, Rank};

pub const ALL: &[Entry] = &[
    Entry::new(
        "ssh",
        Rank::Servers,
        "SSH keys, also those with a passphrase",
        "Make new keys, add them to every server and service that knows the old ones, check that you get in, and remove the old public keys there.",
        "The sign-in logs of your servers, and keys in `authorized_keys` that you don’t know.",
    )
    .at(&[".ssh/id_ed25519", ".ssh/id_rsa", ".ssh/id_ecdsa", ".ssh/id_ed25519_sk", ".ssh/id_ecdsa_sk", ".ssh/config"]),
    Entry::new(
        "databases",
        Rank::Servers,
        "Database logins",
        "Change the passwords on the database servers.",
        "Connections and changes that you don’t know.",
    )
    .at(&[".pgpass", ".my.cnf", ".mylogin.cnf"]),
];
