<h1 align="center">Guardian Shield</h1>

<p align="center">
  <a href="LICENSE"><img alt="License: AGPL-3.0" src="https://img.shields.io/badge/license-AGPL--3.0-b14e1b"></a>
  <a href="https://mikepenz.github.io/guardian-shield/install.html"><img alt="macOS 15 or later, Apple silicon" src="https://img.shields.io/badge/macOS-15%2B%20%C2%B7%20Apple%20silicon-444"></a>
  <a href="docs/threat-model.md"><img alt="Threat model" src="https://img.shields.io/badge/threat%20model-published-444"></a>
  <a href="https://github.com/mikepenz/guardian-shield/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/mikepenz/guardian-shield/actions/workflows/ci.yml/badge.svg?event=schedule"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/mikepenz/guardian-shield"><img alt="OpenSSF Scorecard" src="https://api.scorecard.dev/projects/github.com/mikepenz/guardian-shield/badge"></a>
  <a href="https://www.bestpractices.dev/projects/18735"><img alt="OpenSSF Best Practices" src="https://www.bestpractices.dev/projects/18735/badge"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/art/hero-dark.svg">
    <img src="site/art/hero-light.svg" width="860" alt="Package downloads from npm, PyPI, Cargo, Gradle, Homebrew, Go, NuGet and more pass through Guardian Shield on your Mac. A version comes through checked, waits until it is old enough, or is blocked as malware.">
  </picture>
</p>

<p align="center">
  <a href="#quickstart">Quickstart</a> •
  <a href="#showcase">Showcase</a> •
  <a href="#reference">Reference</a> •
  <a href="https://mikepenz.github.io/guardian-shield/">Documentation</a>
</p>

| | |
| --- | --- |
| ⏳ **New versions wait** | A package version younger than 7 days (you choose) is refused until it is old enough, or until you allow it. |
| 🛑 **Known malware is refused** | Versions that a public advisory lists as malware never get through. No approval overrides it. Versions with a critical problem are refused too, unless you turn that off. |
| 🔐 **Files are compared** | Checksums for npm, PyPI and crates.io, and signatures for npm, before a file reaches your tool. |
| 📦 **Many ecosystems** | npm, PyPI, Cargo, Gradle and Maven, Go, NuGet, Dart, R, Elixir and Erlang, Haskell, PHP, Homebrew, RubyGems, Swift, your own mirrors, and Apple's `container`. |
| 🚨 **Known problems, exploited first** | Everything your projects use is checked against new reports, with the version that fixes each. What attackers use right now comes first. |
| 📰 **News about attacks** | What was reported in the last 7 days about your packages. Feeds of attacks and breaches, and alerts for words you pick, are optional. |
| 🤖 **Agents can ask, not approve** | A skill and an MCP server explain a refused download. Only you can allow anything, with Touch ID. |
| 🔑 **Secrets** | Finds them in settings files and in your conversations with AI agents, and can remove them from the conversations. An optional check stops a commit with a token or private key, or with a version or container image that is not pinned. |
| 💻 **Your Mac** | Checks how macOS and your package managers are set up, and says what to change. |
| 🐙 **Your GitHub repositories** | Optional, read-only check of Actions, branch rules, release tags, secret scanning and workflows with your own `gh`, with what to change. |
| 🔎 **Releases you can check** | One public workflow builds, signs and notarizes every release, and the Homebrew cask is only updated after the same checks. Each file has a signed build attestation, and the repository is graded in public by the [OpenSSF Scorecard](https://scorecard.dev/viewer/?uri=github.com/mikepenz/guardian-shield). [How to verify](docs/releasing.md#verify-a-release). |

> [!WARNING]
> **Early software.** It runs a service as root and installs a certificate that your Mac trusts, for the package registry hosts only. It has not been audited by anyone else. Read the [threat model](docs/threat-model.md) before you install it.

## Quickstart

1. **Install the app** (macOS 15 or later, Apple silicon). With [Homebrew](https://brew.sh), the easiest way:

   ```sh
   brew install --cask mikepenz/tap/guardian-shield
   ```

   Or download `GuardianShield-<version>-macos-arm64.dmg` from the [latest release](https://github.com/mikepenz/guardian-shield/releases/latest), open it and drag the app to Applications. It is signed and notarized. Both come from one public workflow and carry a signed build attestation; [how to check a download](docs/releasing.md#verify-a-release).

   <details>
   <summary>Build from source instead</summary>

   You need Xcode, Rust, Apple's [`container`](https://github.com/apple/container) and an Apple Developer team ([details](https://mikepenz.github.io/guardian-shield/install.html#requirements)).

   ```sh
   git clone https://github.com/mikepenz/guardian-shield.git
   cd guardian-shield
   scripts/bundle.sh
   ```

   The signing team of the author is fixed in the code, because the service accepts only an app signed by it. To build your own, replace the team id (`git grep 6H5PB3KS9X`) and set `IDENTITY` when you run the script.

   </details>

2. **Open Guardian Shield** from Applications and follow the first run: service, certificate, network extension. Each step can be undone.

3. **Use your tools as before.** A version that came out an hour ago waits, and shows up under Approvals. In a terminal:

   ```sh
   guardian status
   guardian explain npm some-package 1.2.3
   guardian hit                           # is known malware still on this Mac?
   ```

## Showcase

All pictures are made from the preview build of the app, with made-up data, by [`scripts/screenshots.sh`](scripts/screenshots.sh).

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/art/overview-dark.png">
    <img src="site/art/overview-light.png" width="860" alt="Overview: downloads of the last 24 hours by ecosystem, with the ones that waited or were blocked marked, and a list of what needs you">
  </picture>
  <br>
  <sub><b>Overview.</b> The last 24 hours, one lane per ecosystem. Amber waited, red was blocked.</sub>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/art/approvals-dark.png">
    <img src="site/art/approvals-light.png" width="860" alt="Approvals: a version that waits, with its age and the choice to allow it, trust the package or block it">
  </picture>
  <br>
  <sub><b>Approvals.</b> A new version waits. Allow this one, trust the package, or block it. Malware can never be approved.</sub>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/art/packages-dark.png">
    <img src="site/art/packages-light.png" width="860" alt="Packages: everything your projects use, with known problems and the version that fixes each">
  </picture>
  <br>
  <sub><b>Packages.</b> Everything your projects use, checked against new reports, with the version that fixes each problem.</sub>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/art/news-dark.png">
    <img src="site/art/news-light.png" width="860" alt="News: what concerns your projects, then what was reported in the last days">
  </picture>
  <br>
  <sub><b>News.</b> What concerns you first, then what else was reported.</sub>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/art/secrets-dark.png">
    <img src="site/art/secrets-light.png" width="860" alt="Secrets: secrets found in files, with the steps to move one into a password manager">
  </picture>
  <br>
  <sub><b>Secrets.</b> Where each one is, never what it is, and how to move it out of the file.</sub>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/art/github-dark.png">
    <img src="site/art/github-light.png" width="860" alt="GitHub: repositories with what is not safe and the command that changes it">
  </picture>
  <br>
  <sub><b>GitHub.</b> Which of your repositories are open, and what to change.</sub>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="site/art/menu-bar-dark.png">
    <img src="site/art/menu-bar-light.png" width="380" alt="The menu bar window asks about one package that waits">
  </picture>
  <br>
  <sub><b>Menu bar.</b> One question at a time.</sub>
</p>

---

# Reference

| Topic | Where |
| --- | --- |
| Install (Homebrew, download), check a download, first run, removal | [Install](https://mikepenz.github.io/guardian-shield/install.html) |
| What is checked, and how, also without a certificate that macOS trusts | [How it works](https://mikepenz.github.io/guardian-shield/how-it-works.html) |
| Every screen of the app | [The app](https://mikepenz.github.io/guardian-shield/app.html) |
| The `guardian` command | [Commands](https://mikepenz.github.io/guardian-shield/commands.html) |
| Coding agents, MCP, the skill | [Agent setup](https://mikepenz.github.io/guardian-shield/agents.html) |
| Secrets in files, agent conversations and commits | [Secrets](https://mikepenz.github.io/guardian-shield/secrets.html) |
| Checking your GitHub repositories | [GitHub audit](https://mikepenz.github.io/guardian-shield/github.html) |
| What it protects, trusts and leaks | [Security](https://mikepenz.github.io/guardian-shield/security.html) and the full [threat model](docs/threat-model.md) |
| How a release is built, and how to verify one | [docs/releasing.md](docs/releasing.md) |
| Reporting a vulnerability | [SECURITY.md](SECURITY.md) (private report on GitHub, no e-mail) |
| Ideas for later versions | [docs/future.md](docs/future.md) |
| Design decisions and rules | [design/README.md](design/README.md) |

## Repository layout

| Path | What |
| --- | --- |
| `crates/guardiand`, `crates/guardian-proxy` | The root service and the checking proxy. |
| `crates/guardian-core`, `-registry`, `-pgp`, `-import` | Rules and storage, the readers of each ecosystem, signatures, import of what is on the Mac. |
| `crates/guardian-sweep` | Looks whether known malware is still on the Mac, and for what it is known to leave behind (`indicators.toml`). Reads only, as the person. |
| `crates/guardian-secrets`, `-commit` | Detection of secrets, and the check before commits. |
| `crates/guardian-github` | The read-only audit of your GitHub repositories. |
| `crates/guardian-posture`, `-setup`, `-consent` | Checks of the Mac and of tool settings, installation, confirmations. |
| `crates/guardian-cli` | The `guardian` command and the MCP server. |
| `app/` | The window and menu bar app (Tauri, Svelte). `app/src-tauri` is its Rust side. |
| `macos/` | The network extension and the host app, in Swift. |
| `site/` | The documentation site and its pictures. |
| `.github/workflows/` | CI, the release (build, sign, notarize, attest, publish), Scorecard, the site. See [docs/releasing.md](docs/releasing.md). |

## Build and test

```sh
scripts/cargo test --workspace      # Rust, with a faster nightly Cargo if present
scripts/cargo clippy --workspace
cargo +nightly fuzz run listings     # or openpgp, project_files, secrets, github; needs cargo-fuzz
cargo fmt                           # CI fails on code that is not formatted (run it in app/src-tauri too)
scripts/check-version.sh            # the version is the same in every file that has one
scripts/bench.sh                    # benchmarks, see docs/benchmarks.md
scripts/screenshots.sh              # preview build in a container, then the screenshots in site/art
python3 -I scripts/hero.py          # the banner, light and dark, in site/art
```

The web part of the app is installed and built in a container, never on your Mac, with install scripts off. Our own Rust dependencies follow the rule the app enforces: nothing younger than 7 days (`.cargo/config.toml`).

## License

[AGPL-3.0](LICENSE). The app bundles the fonts Inter and Playfair Display under the SIL Open Font License; their texts are in [`app/public/fonts`](app/public/fonts). Some of the rules that find secrets are those of [Betterleaks](https://github.com/betterleaks/betterleaks), under the [MIT License](app/public/licenses/betterleaks.txt).
