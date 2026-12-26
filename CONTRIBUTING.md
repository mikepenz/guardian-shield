# Contributing

Guardian Shield is a one-person project. Bug reports, ideas and pull requests are welcome.

## Where to say what

| What | Where |
| --- | --- |
| A bug or an idea | [GitHub issues](https://github.com/mikepenz/guardian-shield/issues). Search first, then open one. |
| A vulnerability | Never in an issue or pull request. See [SECURITY.md](SECURITY.md). |
| A change | A pull request against `main`. For a large one, open an issue first. |

A good bug report says which version or commit you use, your macOS version, what you did, what you expected and what
happened instead. Remove tokens, passwords and private package names from logs before you post them.

## Build and test

You need macOS 15 or later on Apple silicon, Xcode, Rust (`rust-toolchain.toml` picks the version) and Apple's
[`container`](https://github.com/apple/container). The web part of the app is installed and built in a container,
never on your Mac.

```sh
scripts/bundle.sh --unsigned                        # the whole app, without an Apple developer team
cargo test --locked                                 # the crates
cargo clippy --locked --all-targets
cargo fmt --check
(cd app/src-tauri && cargo test --locked && cargo clippy --locked --all-targets && cargo fmt --check)
scripts/check-version.sh                            # one version everywhere
```

Code that reads what others wrote (signatures, listings, project files, secrets) has fuzz tests in [`fuzz/`](fuzz).
CI runs each for a minute. To run one yourself: `cargo +nightly fuzz run listings` (needs
[`cargo-fuzz`](https://github.com/rust-fuzz/cargo-fuzz)). A new reader of untrusted input gets one too.

Build the app once before you test `app/src-tauri`, because its tests need the built windows.

## What a pull request needs

- **Tests.** New functionality comes with automated tests of it, in the same pull request. A bug fix comes with a test
  that fails without the fix. If something cannot be tested automatically, say so and say how you checked it.
- **A green CI.** It treats every Rust and Clippy warning as an error, checks formatting, runs the tests, builds the
  bundle, checks dependencies and workflows, scans for secrets and runs CodeQL.
- **The structure that is there.** Each package ecosystem has its own module. A special case is a rule of its own, not
  an exception inside general code.
- **Care with dependencies.** Add one only if it is needed. It must be at least 7 days old, and its license must be
  one that [`deny.toml`](deny.toml) allows. Commit the lock file.
- **No secrets.** No real key, token or password, also not in a test.
- **Plain words.** A title that says what changes for the person who uses the app: it becomes the release note.

## License

Guardian Shield is licensed under [AGPL-3.0](LICENSE). What you contribute is licensed the same way.
