# Releasing Guardian Shield

A release is made by one workflow, `.github/workflows/release.yml`, when a `v*` tag is pushed. Nobody builds, signs
or uploads anything by hand. This page says what the workflows do, how anyone can check a release, and what the
maintainer sets up once.

## The workflows

| Workflow | When | What it does |
| --- | --- | --- |
| `ci.yml` | every pull request, every Monday, and as the first gate of a release | formatting, clippy and tests of the crates and the app; test coverage of the crates; fuzz tests of the code that reads untrusted input; the whole app bundle built the way the release builds it (not signed); `cargo-deny` and `npm audit` for the dependencies; a check that every action is pinned to a commit; an audit of the workflows (`zizmor`); a secret scan of the whole history (`gitleaks`) |
| `scorecard.yml` | every push to `main`, every Monday | [OpenSSF Scorecard](https://scorecard.dev/) grades how the repository is run and publishes the result |
| `pages.yml` | a push to `main` that changes `site/` | publishes the documentation site |
| `release.yml` | a `v*` tag | builds, signs, notarizes, attests and publishes (below) |

Every action in every workflow is pinned to a full commit SHA, the default token can only read, and each job asks for
the least it needs. Renovate opens the pull requests that move the pins, with the
[shared settings](https://github.com/mikepenz/convention/blob/develop/default.json) of the maintainer's projects: it
waits 7 days after a new version, except for security fixes, and merges smaller updates itself once the checks pass.

## What a release does

```
verify-version → ci → build → sign-macos → release
                       changelog ───────────↗
```

1. **verify-version**: the tag must say the same version as `Cargo.toml`, the app, `tauri.conf.json`,
   `package.json` and the Xcode project (`scripts/check-version.sh`), and the tagged commit must be on `main`.
   `v1.2.0-rc.1` releases the 1.2.0 code as a prerelease.
2. **ci**: the full CI, on the tagged commit.
3. **build**: windows, Rust, network extension and the bundle, with `scripts/bundle.sh --unsigned`. This is the only
   job that runs build scripts and npm packages, and it has no secrets.
4. **sign-macos**: the only job that can read the signing secrets. It has no checkout, no Rust, no Node and runs no
   script of this repository; everything it does is in the workflow file. It signs from the inside out (network
   extension, service, command line tool, app) with the hardened runtime, notarizes the app and staples the ticket,
   puts it in a disk image, signs, notarizes and staples that too, and checks the result with `spctl`.
   It runs in the `release` environment, which only `v*` tags can use.
5. **check-signed**: opens the signed disk image that will be published and runs `scripts/check-bundle.sh` on the app:
   no build placeholder left in a property list, app and network extension of one version and one build number, the
   extension's Mach service named after its app group, the provider class in the executable, the hardened runtime
   everywhere and only entitlements that the provisioning profiles allow. These are what macOS checks when it takes
   the extension, and none of them shows in a build. CI runs the same script on the unsigned bundle. No secrets.
6. **changelog**: release notes from the pull requests that went into the release, sorted by label
   (`.github/release-changelog.json`), plus commits that landed without a pull request.
7. **release**: SHA-256 of every file, a signed build attestation for every file, a check of that attestation, then a
   draft release with all the files, and only then the publication. (With immutable releases a published release
   can no longer get a file, so the files are attached before it is published.)

Without every secret the signing job stops. There is no way to publish an unsigned release.

## Homebrew

Stable releases (no `-rc` in the tag) are installed with `brew install --cask mikepenz/tap/guardian-shield`. The
cask is in [`mikepenz/homebrew-tap`](https://github.com/mikepenz/homebrew-tap). The last job of the release sends the
version to that repository, and its workflow checks the build attestation, the SHA-256 against
`CHECKSUMS-SHA256.txt`, and Apple's notarization before it opens a pull request with the new cask. A person merges it.
If the event does not arrive, run the workflow "Update guardian-shield cask" in the tap by hand with the version.

## Verify a release

You need the [GitHub CLI](https://cli.github.com/). Download the `.dmg` and `CHECKSUMS-SHA256.txt` from the release.

```sh
# 1. the file is the one that was published
shasum -a 256 -c CHECKSUMS-SHA256.txt

# 2. this repository's release workflow made it (Sigstore attestation), from the commit and tag you expect
gh attestation verify GuardianShield-<version>-macos-arm64.dmg --repo mikepenz/guardian-shield \
  --signer-workflow mikepenz/guardian-shield/.github/workflows/release.yml

#    Or from the file: the same statement is attached to the release, so GitHub's attestation store is not asked
gh attestation verify GuardianShield-<version>-macos-arm64.dmg --repo mikepenz/guardian-shield \
  --bundle GuardianShield-<version>.intoto.jsonl

# 3. Apple's side: the ticket is attached, and Gatekeeper accepts it
xcrun stapler validate GuardianShield-<version>-macos-arm64.dmg
spctl --assess --type open --context context:primary-signature --verbose=4 GuardianShield-<version>-macos-arm64.dmg
```

`gh attestation verify` prints nothing when it succeeds in a script or pipe; its exit code 0 is the answer
(`--format json` shows the statement). The `.intoto.jsonl` file is also what OpenSSF Scorecard looks for to see
that a release is signed.

The attestation names the repository, the workflow file, the commit and the tag. The release page links the workflow
run, whose log shows every step. Run `gh attestation verify ... --format json` to read the whole statement.

What this proves: the file was made by that workflow, from that commit, on a GitHub runner, and it is the file you
hold. What it does not prove: that the code is free of mistakes (read it, or trust the review), or that the build can
be repeated byte for byte (it cannot: the Apple signature and the notarization ticket are different every time).

## Set up once (maintainer)

These are settings in GitHub, not files, so they are not in a pull request. Do them before the first tag.

1. **Environment `release`**: Settings → Environments → New. Deployment branches and tags: *Selected branches and
   tags* → add a tag rule `v*`. Add the secrets below to this environment, not to the repository.
2. **Tag protection**: two rulesets on tags matching `v*`. One blocks deleting and moving them, with no bypass. The
   other allows creating them only for the repository admin role. A published release tag can then not be changed;
   to fix a failed release, switch the first ruleset off, correct the tag, and switch it on again.
3. **Branch protection on `main`**: require a pull request and the checks of `ci.yml`.
4. **Allowed actions**: Settings → Actions → General. The workflows use the actions of GitHub itself and
   `taiki-e/install-action`, `mikepenz/release-changelog-builder-action` and `ossf/scorecard-action`. Allow them by
   SHA, or by name if you accept that they can then be updated on their own.
5. **Immutable releases** (Settings → General): switch this on once a prerelease has gone through the whole workflow.
   Tag `v0.0.1-rc.1`, check the release as above, delete the test release and tag (before the tag rulesets exist,
   or with the first one switched off), then enable.

| Secret | What |
| --- | --- |
| `MACOS_CERTIFICATE_P12` | the *Developer ID Application* certificate with its private key, `base64 -i cert.p12` |
| `MACOS_CERTIFICATE_PASSWORD` | the password of that p12 |
| `MACOS_SIGNING_IDENTITY` | e.g. `Developer ID Application: Name (6H5PB3KS9X)` |
| `MACOS_HOST_PROFILE` | the *Developer ID* provisioning profile for `com.mikepenz.guardianshield` (system extension install), base64 |
| `MACOS_EXTENSION_PROFILE` | the *Developer ID* provisioning profile for `com.mikepenz.guardianshield.network` (network extension, app proxy provider), base64 |
| `NOTARY_KEY_P8` | the App Store Connect API key for `notarytool` (the text of the `.p8` file) |
| `NOTARY_KEY_ID` | the key id |
| `NOTARY_ISSUER_ID` | the issuer id |
| `TRIGGER_TOKEN` | a fine-grained token for `mikepenz/homebrew-tap` only, with *Contents: write* (what `repository_dispatch` needs). The last job of a stable release uses it to tell the Homebrew tap; the tap then checks the attestation, the hash and the notarization itself before it opens a pull request with the new cask. Prereleases do not use it. |

```sh
base64 -i cert.p12 | gh secret set MACOS_CERTIFICATE_P12 --env release --repo mikepenz/guardian-shield
```

The signing job checks that both profiles are for team `6H5PB3KS9X` and for the two bundle ids, and that the app comes
out signed by that team, before it notarizes anything.

## Cut a release

1. Set the new version everywhere it appears (`Cargo.toml`, `app/src-tauri/Cargo.toml`, `app/src-tauri/tauri.conf.json`,
   `app/package.json`, `MARKETING_VERSION` in the Xcode project) and run `scripts/check-version.sh`.
2. Merge that to `main` through a pull request. Label the pull requests that went into the release
   (`enhancement`, `bug`, `documentation`, `dependencies`; `skip-changelog` hides one).
3. `git tag -s v1.2.0 && git push origin v1.2.0`. Try `v1.2.0-rc.1` first if anything about signing changed.
