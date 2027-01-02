//! What opens everything else: the keychain, email, password managers, browser sessions and wallets.

use super::{Entry, Rank};

pub const ALL: &[Entry] = &[
    Entry::new(
        "email",
        Rank::Access,
        "Email",
        "Change the password and sign out all other sessions, from another device. Whoever reads your email can reset most other passwords.",
        "Rules that forward or hide mail, new app passwords and devices, and the list of sign-ins.",
    )
    .always(),
    Entry::new(
        "keychain",
        Rank::Access,
        "Keychain and your Apple Account",
        "From another device, change the password of your Apple Account, then of what else the keychain holds.",
        "New devices and sign-ins on your Apple Account.",
    )
    .at(&["Library/Keychains/login.keychain-db"])
    .always(),
    Entry::new(
        "password-manager",
        Rank::Access,
        "Password manager",
        "From another device, change its main password and sign out other sessions. An open session on this Mac could read what it holds.",
        "New devices and sessions, and exports.",
    )
    .at(&[".config/op", "Library/Application Support/Bitwarden", "Library/Application Support/Bitwarden CLI"])
    .or_app(&["Applications/1Password.app", "Applications/Bitwarden.app", "Applications/KeePassXC.app", "Applications/Proton Pass.app"]),
    Entry::new(
        "browsers",
        Rank::Access,
        "Signed-in browser sessions",
        "On the websites that matter, sign out all sessions from another device. A stolen session works without your password or second factor.",
        "The list of sessions and devices on each website.",
    )
    .at(&[
        "Library/Application Support/Google/Chrome",
        "Library/Application Support/Firefox/Profiles",
        "Library/Application Support/BraveSoftware",
        "Library/Application Support/Microsoft Edge",
        "Library/Application Support/Arc",
    ])
    // Safari is on every Mac.
    .always(),
    Entry::new(
        "wallets",
        Rank::Access,
        "Crypto wallets",
        "On a clean device, make a new wallet with a new recovery phrase and move what you have there.",
        "Transfers that you did not make.",
    )
    .at(&[
        "Library/Application Support/Exodus",
        "Library/Application Support/Bitcoin",
        "Library/Application Support/Ledger Live",
        ".electrum",
        ".ethereum/keystore",
        ".config/solana/id.json",
    ]),
];
