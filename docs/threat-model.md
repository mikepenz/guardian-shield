# Threat model

This describes what the code of Guardian Shield did on 2026-12-24. It is for people who decide whether to install it, and for people who review it. It is not the result of an independent audit.

Guardian Shield installs a background service that runs as root and a certificate that your Mac trusts. Downloads from known package registries pass through it, and it decides which versions get through.

## What it protects

It protects package downloads from npm, PyPI, crates.io, Maven repositories and the Go module mirror on these hosts:

`registry.npmjs.org`, `registry.yarnpkg.com`, `registry.npmjs.com`, `pypi.org`, `files.pythonhosted.org`, `index.crates.io`, `static.crates.io`, `repo.maven.apache.org`, `repo1.maven.org`, `dl.google.com`, `plugins.gradle.org`, `proxy.golang.org`, `api.nuget.org`, `globalcdn.nuget.org`, `pub.dev`, `pub.dartlang.org`, `cloud.r-project.org`, `cran.r-project.org`, `cran.rstudio.com`, `repo.hex.pm`, `hackage.haskell.org`, `hackage-content.haskell.org`, `casa.stackage.org`, `repo.packagist.org`

Repositories you add in Settings are checked too. The app finds candidates in your settings, projects and lockfiles, but checks none until you agree.

- A version that is younger than the waiting time (7 days by default) is refused.
- A version that a public advisory lists as malware is refused. So is a version with a critical vulnerability, unless you turn that off, and one with a high vulnerability if you turn that on.
- A package asked for over `http://` is refused, unless you turn that off or allow one server. For Haskell, whose tools start that way, it is sent on to `https://` and checked there.
- Checksums and signatures are compared where the registry publishes them (with the exceptions below).

It does not:

- Check other hosts, such as private registries, until you add them.
- Read package code, sandbox install scripts, or find malware that no advisory names yet.
- Check what a tool already has in its cache, or gets from Git, a plain URL, or through an HTTP proxy.
- Defend against someone with administrator rights, or against a broken macOS.

## Parts and trust boundaries

```
 package managers          app (you)            guardian CLI and MCP server
       | registry hosts        |                        (you or an agent)
       v                       | app.sock:                     | control.sock:
 network extension             | admin group and               | admin group
       | extension.sock        | code signature                |
       | (root only)           v                               v
       +------------------> guardiand (root) <-----------------+
 containers -- pf redirect ------^  |
                                    v HTTPS
                 registries or your mirrors, OSV advisory data
```

- `guardiand` is the service. It runs as root, keeps the rules and history, and holds the certificate key (`crates/guardiand`, `crates/guardian-proxy`).
- The network extension hands connections for the registry hosts (TCP ports 443 and 80) and for the repositories you added to the service. The service tells it which ones, and it keeps the last list. It skips the service's own connections after checking its code signature (`macos/Extension/ProxyProvider.swift`).
- The app talks to `app.sock`. Only this socket accepts changes to what is allowed. The service requires the connecting program to be in the `admin` group and to pass a code signature check for this app. It then tells the app a random word that must come back with every command, and checks each time that macOS names the same running program as the last one that used the connection. So a program cannot write a command and then turn itself into the app, or use the app's connection (`crates/guardiand/src/peer.rs`).
- **The app asks you to confirm, with Touch ID, your password, or a separate PIN. With a PIN, the service checks it together with each change that loosens protection.** Without the right one it refuses, whoever asks. For a fingerprint or the password there is no proof that the service could check. There it relies on knowing that the app itself sent the command. Both decide with the same rules what needs a person (`crates/guardian-consent`). One confirmation can cover several versions that you marked in the menu bar window. The question names each of them, and it covers no other kind of change.
- With **Ask before refusing** (off as installed), a download that you could allow is kept open for up to 15 minutes. It holds only while the app says that it can show a notification. After your answer it is checked again from the start, so holding lets nothing through (`crates/guardian-proxy/src/hold.rs`). A program that runs as you can cause notifications this way, as it can by asking for any new version.
- The service accepts only our app as macOS runs it with the hardened runtime, with no debugger let in, and not older than a build it knows to be safe (`crates/guardiand/src/peer.rs`). So an old copy of the app with a known gap is of no use.
- The CLI and MCP server use `control.sock`. It can read, and it can put a request in front of you: to allow a version, or to let through something that stopped a commit. It cannot approve, trust or turn protection off. The one change it offers, resetting the confirmation method, needs root (`crates/guardiand/src/control.rs`).
- The app window is a web view with a restrictive content security policy (`app/src-tauri/tauri.conf.json`). It cannot read the PIN, which is typed into a macOS window (`app/src-tauri/bridge.swift`).
- Installing and removing run `guardian` with administrator rights. From the app, both programs are first copied to a folder that only root can change, their signatures are checked there, and only then do they run. The installer checks both again before it replaces the old ones (`crates/guardian-setup/src/service.rs`).

If the extension runs and the service is down, registry connections are refused. If the extension is off, downloads go to the registries unchecked. The extension keeps a connection to the service. When it ends for more than 5 seconds, the service tests with the npm registry whether downloads still come through, and the app warns you. It also tests every 5 minutes, in case the extension is there and does nothing (`crates/guardiand/src/health.rs`).

While containers run, the service compares the packet filter with its rules every 5 seconds. Rules that something removed are put back, with a line in the history. If that does not work, the app warns you (`crates/guardiand/src/containers.rs`).

## Attackers

### A malicious new package version

- **Stops it:** the waiting time, and refusal of versions listed as malware, which no approval overrides (`crates/guardian-core/src/policy.rs`, `advisory.rs`). A version without a known date is refused.
- **Remains:** malware that stays unreported longer than the wait passes. Packages you trust skip the wait. A pause skips the wait for all packages. An approval of a package skips both the wait and the vulnerability block. Approvals apply to all projects. One that was given because a version was too new is removed once the version is old enough, unless another check would then stop it.

### A changed or replaced file

- **Stops it:** npm, PyPI and crates.io files are compared with the published checksum. The end of the file is held back until it matches. npm signatures are checked against keys built into the service, for the package that was asked for (`crates/guardian-proxy/src/engine.rs`, `body.rs`, `digest.rs`).
- **Only signed packages** is a setting for npm and Maven, off by default. For Maven the service fetches the publisher's signature next to each file and the key from two public key servers, and checks the file against it while it passes (`crates/guardian-proxy/src/signers.rs`, `crates/guardian-pgp`). Anyone can publish a key under any name, so the first key seen for a package is remembered. Another one waits for your decision, unless it is the first key we saw for the whole group. A new package may bring a key of its own, which then counts only for that package.
- **What that does not cover:** the first key of a package is taken on trust. A key that was stolen still counts until its owner revokes it. Signatures with SHA-1, or with an RSA or DSA key below 2048 bits, do not count unless you turn on "Accept old signatures", which many Maven libraries would need: in the test with real artifacts, 12 of 37 popular ones have nothing stronger. A key may still sign its own parts with SHA-1, as older keys do. A file that was checked before stays known by its checksum, also after you turn the switch off. Repositories you added need no signatures.
- **Remains:** without that setting, Maven files have no check by the service. Partial downloads, redirects to a place without HTTPS and side files such as metadata are not checked. An npm listing without a signature is accepted, unless you allow only signed packages in Settings. Trusting a publisher, approving a version or allowing a publisher without signatures is enough to use one that is unsigned, never one with a wrong signature. Your package manager's own checks and lockfile still matter.

### A compromised registry or mirror

- **Stops it:** advisories come from a different source. A registry cannot forge an npm signature without npm's signing key, though it can leave the signature out.
- **Remains:** publish dates and checksums come from the registry, so a dishonest one can give false ones. **A mirror you set up is fully trusted** for content, dates and checksums. The public registry is asked for a date only in some cases. A login for a mirror is used for every user, program and container on the Mac (`crates/guardiand/src/mirrors.rs`, `crates/guardian-proxy/src/mirror.rs`).

### A repository you added

- **Stops it:** malware refusal and the waiting time apply, unless you turn the wait off for it. Its files and dates are never taken for those of the public registry, or the other way round (`crates/guardian-proxy/src/site.rs`). The login of your tool goes to that server and is not stored.
- **Remains:** the repository is trusted for its content, dates and checksums. An advisory names public packages, so malware known only to that repository's owner is not recognized. Signatures are checked only when made with a key the service knows. Other pages of the same server are passed on. A server used by its IP address can be added, except for link-local IPv6 and multicast addresses. If another device gets that address later, downloads fail unless your Mac also trusts that device's certificate for the address.

### A network attacker

- **Stops it:** the service connects to registries, mirrors and advisory data over HTTPS only and verifies certificates against the macOS trust store (`crates/guardian-proxy/src/upstream.rs`, `mirror.rs`).
- **Remains:** an attacker who holds a certificate that your Mac trusts, for example through a company inspection certificate, is not detected. Blocking the network delays advisory updates, and saved listings are used while a registry cannot be reached.
- **Without encryption:** requests for packages over `http://` are refused for the registry hosts and for repositories the app found (`crates/guardiand/src/plain.rs`). A request to Hackage is answered with a redirect to `https://` instead, since `cabal` writes an `http://` address into its own settings. Only the first request of a connection is looked at. Inside containers this covers port 80 and the ports of repositories the app found. Repositories the app did not find on other ports, and proxies, are not covered.

### A malicious install script or program running as you

- **Stops it:** it cannot write the service's files or use `extension.sock`, which are for root. To change rules through the service it would have to make the signed app send the command.
- **Remains:** **do not rely on Guardian Shield to contain malware that already runs as you.** The confirmation is asked by the app, not enforced by the service. Such a program can also avoid the checks altogether, for example by pointing your tools at another registry. It can edit your tool settings and files. In an `admin` account it can read the history through `control.sock` and send you approval requests.

### A coding agent running as you, also one that controls the screen

- **Stops it:** the MCP server and CLI offer no way to approve or loosen anything. Loosening in the app asks for confirmation. Touch ID cannot be given by controlling the screen (`crates/guardian-cli/src/mcp.rs`, `app/src-tauri/src/service.rs`).
- **Remains:** everything in the section above. A program that knows your password or PIN and may control the Mac (Accessibility) can enter it. In our test it turned protection off that way, so "fingerprint only" is the strictest choice. Actions that only tighten rules, and some setup actions, do not ask. The agent sees project paths, package names, history, log lines and the results of the Mac and package manager checks. A reason it writes in an approval request is shown to you; treat it as untrusted.

### Another user of the Mac

- **Stops it:** users outside the `admin` group cannot connect to the app or control sockets. Keys, database and service log are readable by root only.
- **Remains:** rules apply to the whole Mac. **Any other administrator can read the history of all users and change the rules** with their own confirmation.

### Someone with administrator rights

- **Stops it:** nothing. They can change the files, stop the service, or turn off the extension.
- **What helps you notice:** each history entry includes a hash of the one before it, and a checksum covers the rules. The service reports changes that it did not make (`crates/guardian-core/src/store.rs`). Neither uses a secret key, so someone who knows the format can rewrite both, and removal of the newest entries is not detected.

### A stolen certificate key

- See the next section. Stealing it needs root access or a copy of the disk.

### A compromised advisory feed

- **Stops it:** the feed cannot shorten the waiting time or add approvals.
- **Remains:** it can block good packages with false malware entries, and unblock bad ones by withdrawing entries. The data is protected by HTTPS only; it is not signed (`crates/guardian-proxy/src/sync.rs`).

### A container

- **Stops it:** for networks of Apple's `container` tool, the service redirects IPv4 TCP port 443 to itself and applies the same rules to the registry hosts (`crates/guardiand/src/containers.rs`). While https is required, port 80 and the ports of refused repositories are redirected too, and requests for packages there are refused. `extension.sock` is not reachable from the network.
- **Remains:** other traffic is not redirected. Other HTTPS connections from containers are relayed, unread, by the root service. It connects to the server a container names only if that is on the internet, and otherwise to the address the container was calling, so a name cannot lead to services of this Mac. A container that does not trust the certificate cannot download from the registry hosts. When the service is stopped normally, containers reach registries directly. Do not assume other container tools or virtual machines are covered.
- **Other virtual machines**, such as those of Tart, are not covered: their downloads are not checked, and the app says so while one runs. Their networks look like those of containers, so the service asks Apple's `container` which networks are its own and leaves the others alone (`crates/guardiand/src/machines.rs`). In doubt a network counts as one of containers: at first when it appears, when `container` does not answer though its programs run, and when another person on this Mac has containers. The list comes from programs that belong to you, so a program running as you could fake it, just as it could start a virtual machine of its own. A virtual machine that uses the same addresses as a container network is treated like a container.

### A malicious project folder or lockfile

- **Stops it:** parsers are written in Rust. Lockfile import runs as you, not as root, does not follow links, and limits file size and depth (`crates/guardian-import/src/lib.rs`).
- **Remains:** anyone who can write a lockfile can cause a false warning about a Swift version, or be the one seen first. It cannot take a warning away. The root service reads small files in project folders to name projects (`crates/guardiand/src/process.rs`). Package names and paths come from untrusted input and appear in the app, in terminal output and to agents. Parser bugs are possible; this code has not been fuzz tested as far as the repository shows.

### A compromised build or update of Guardian Shield

- **Stops it:** there is no automatic updater. Lockfiles pin dependencies, and the UI dependencies are installed in a container with install scripts off (`scripts/bundle.sh`). Where the service, the extension and the installer verify a program, they require the signature of one developer team.
- **Remains:** whoever holds that team's signing key can make programs that are accepted. Rust dependencies run build scripts on the build machine. Releases are built, notarized and attested by a public workflow ([releasing.md](releasing.md)), but the build cannot be repeated byte for byte. The team ID is written into the code, so building with your own certificate means changing it.

## The local certificate

- The certificates stand for package registries, and nothing else. The service makes a root on your Mac, which signs ten certificates, one for each year ahead, for exactly the registry hosts. macOS is told to trust the root for TLS, for all users (`crates/guardian-proxy/src/ca.rs`).
- **No key that could sign another certificate is ever written to disk.** The root's key exists only in memory while the ten are made. So whoever has all of our files, root included, still cannot make a certificate for a bank, a mail server or any other site.
- The keys of the ten are in `/Library/GuardianShield/leaves.pem`, readable by root only. Whoever gets them can impersonate the registry hosts to your Mac, and only those. Other computers do not trust them unless someone adds the root there.
- The service refuses any server outside that shows one of these keys, although macOS trusts it, so a copy of them does not let someone pose as a registry towards the service (`crates/guardian-proxy/src/upstream.rs`). It remembers the keys of certificates it has replaced since. Keys that were replaced before this was added are not on that list. While downloads are not checked, tools connect to registries themselves, and such a copy could still fool them.
- The files with these keys are left out of Time Machine (`crates/guardian-proxy/src/backup.rs`). Backups made before still hold them, as can local snapshots and copies of the disk.
- As a second lock, the root carries a name constraint with the same hosts. It is not enough on its own, which is why the key goes: in a test on macOS 27, the `curl` of macOS and Apple's Python accepted a certificate that names its site only in the old "common name" field, and that `curl` took `evilghcr.io` for a part of `ghcr.io`. Earlier versions relied on it and kept a signing key; the update deletes that key and takes back the trust in the old certificates.
- Repositories you added have a root and certificates of their own, for exactly their names and IP addresses. Some old TLS libraries, such as the one of the Python that comes with Xcode, cannot read limits on addresses and refuse such a server. macOS asks you before it is trusted. When you add another server, a new one replaces it.
- Someone who is root can make macOS trust any certificate of their own. No app can prevent that, with or without Guardian Shield.
- Removal takes back the trust, deletes the certificate from the keychain and deletes the folder with the key. Some steps can fail or need your consent in a macOS window; check in Keychain Access that no "Guardian Shield" certificate is left.

## The check before commits

Off until you turn it on. It then adds a marked block to your own Git settings, which Git 2.54 or newer runs before each commit, next to the hooks of a repository (`crates/guardian-setup/src/git_hook.rs`). It looks at the lines a commit adds for tokens with a known form and private keys (`crates/guardian-commit`, `crates/guardian-secrets`). It reads none of your settings to learn your passwords, so it does not know one that looks like any other text. It stops the commit and says where and what, never the secret.

Only a form with a start of its own and a known length or set of characters stops a commit, or one with a checksum that can be worked out here. A wrong checksum, a looser form, a password inside a connection address and a signed web token only warn. Keys that are meant to be public are left alone. Each service declares its forms in a file of its own (`crates/guardian-secrets/src/forms`).

A third switch, off by default, also warns about values that only their name gives away, such as `password = "…"` (`crates/guardian-secrets/src/named`). It guesses, so it never stops a commit, and it shows the name and the place, never a part of the value. A value counts in quotes, or without them in files of settings; lock files, built files, tests, examples and translations are passed over, and so is what reads like a word, a name, a path or an address. So it raises false alarms and misses plain passwords. Turning it off needs your confirmation, as the other switches do.

The same check stops a commit that adds a definition which does not pin one version (`require_pinned`, on unless you turned it off with your confirmation, and published in `commits.json` with what you allowed). It reads each manifest the commit changes whole, as it is and as it was, and reports what is open now and was not before. Every ecosystem module says what is open in its own files (`crates/guardian-registry`); workflows, commands and container images have rules of their own (`crates/guardian-commit/src/pins`). It keeps a version from drifting without anyone deciding, not a program from choosing another one: it reads files as text and does not run them, so a version built from variables, a flow-style YAML step or an unusual spelling passes, as do an image that is only a variable, images that commands name (`docker run`), those in Kubernetes and Helm files, `devcontainer.json` and the `# syntax=` line of a Dockerfile, commands that name no version, and what `node_modules`, `vendor`, `Pods` and `.build` hold. A lockfile is what says which code is really fetched. With the stricter check, a cherry-pick that brings over an open version can be stopped.

**It prevents accidents, not intent.**

- A program running as you can get around it: `--no-verify`, one setting that switches the hook off, other Git settings, or removing our lines. The stricter check, a second switch, also catches `--no-verify`, rebase and cherry-pick, but it is switched off the same way. Turning either off in the app needs your confirmation and is in the history, but that does not cover a program that edits the file.
- It lets the commit through, with a warning where it can, when it cannot work: the program is missing or crashes, the service is down, or the list of what you allowed cannot be read. So it never locks you out of committing.
- **Not covered:** Git older than 2.54. Apps that bring their own Git may not run it; Xcode, Fork and others were not tried. Commits made on a server, such as on the web. Secrets that are in the history already, in files over 2 MB, inside archives or binary files, or added to a file that Git takes for binary, also by a setting of the repository (new files of that kind are looked at). Encoded or split secrets (a private key in base64 is found), secrets with no form of their own, such as a password in a setting (only guessed at with the third switch), and forms it does not know.
- The stricter check looks only at commits that the branch you are on gets, that exist nowhere else, carry your address and are from the last ten minutes. A commit dated by hand passes. So does everything when Git moves branches in ways it cannot tell apart. A rebase that moves a secret, which was committed unchecked, into a renamed file can be stopped.
- A token is told by its form, and no provider is asked whether it is real. Expect to miss some and to be stopped by a made-up one now and then.
- **Only you can let something through**, in the app, with the same confirmation as other loosening. The service keeps fingerprints with a key made on this Mac, never the text, and publishes them in a file that only root can write (`commits.json`, readable by the `admin` group). Whoever can read it could test guesses of an allowed string against it, so allow strings only if they are harmless.
- Any program of an `admin` account can add entries to the list of what was stopped, and reasons written by agents are shown to you. Treat both as untrusted.

## What runs by itself

`guardian autorun [folder]` lists what starts without being asked (`crates/guardian-autorun`): with a folder, in the projects in and below it; without one, in your usual folders of code, in the projects that the service knows outside them (not those below Downloads or Desktop), and on this Mac. It runs only when you run it, as you, and only reads. The only programs it runs are `crontab -l` and `plutil`, which macOS brings. The service is only asked for its projects, and nothing is stored or sent.

- **What it lists:** tasks of VS Code, and of the editors made from it, that run when a folder is opened, with the tasks they need, also in `*.code-workspace` files; hooks, helper commands and environment variables in the settings of Claude Code, and the hooks of its agents and skills; the MCP servers of `.mcp.json` and `.vscode/mcp.json`; the hooks and MCP servers of Codex, Cursor, Gemini CLI and GitHub Copilot in a project; the command a dev container runs on the Mac before it starts; Zed tasks that run when a worktree is made; startup tasks and file watchers of JetBrains IDEs; the settings of Git that run a command, with included files, and the hook files, also of Husky, of a repository, its worktrees and repositories inside it.
- **What it warns about:** something downloaded or decoded and then run; characters or long gaps that hide a part; an editor running a file from an agent's folder or the other way round; a script under the name of a font or picture, or one that is very large; a file run from a temporary, download or cache folder; a settings file that cannot be read here but names hooks or tasks; settings of a repository that have Git run a command of several parts or a program from outside it, and anything that a repository inside another one has Git run; settings of a project that send Claude Code's or Gemini CLI's requests to a server that is neither the maker's nor this Mac, load code into their programs or turn off certificate checks.
- **A warning is a guess, and no warning is not safety.** A harmful command can look like any other, such as `npm run build` with the harm in a dependency or in a file that a script imports. The rules are public, and someone who knows them can write around them.
- **It looks at what is written already.** It refuses nothing. Opening a folder before running it, or something that runs once and removes itself, is not caught.
- **Git is never run on a folder that is looked at**, since its settings can make it run a program. The files are read here instead. Included files outside the repository are not read, and settings that only apply on some branch or folder are listed whether they apply or not.
- **Without a folder, it looks at this Mac:** the person's settings of the same agents and editors, the global Git settings with their hooks folder, launch items of the person and of the Mac, the crontab of the person, and shell profiles with what they read in. Of the shell profiles only lines that a rule warns about are listed. A launch item is warned about when it calls itself Apple's without running only programs of macOS, or runs a script from a hidden folder or a cache. Guardian Shield's own commit check is marked by the exact text of its line.
- **It reads what your commands run.** The files that a command of yours runs are read for the rules and the fingerprint, wherever they are. Other files that it only names, such as a key, are not read.
- **Formats change.** They were written after each tool's documentation, and for JetBrains IDEs after the shape of their files, which is not documented. A `.env` file at the root of a project, which Gemini CLI also reads, is not looked at.
- **Not covered:** editors and agents not named above, editor extensions and plugins, and branches that are not checked out. Folders of dependencies and build results are skipped. On the Mac: the settings of the system for shells and Git, Git settings that `GIT_CONFIG_GLOBAL` or `XDG_CONFIG_HOME` move, profiles that `ZDOTDIR` moves, what a profile reads in by a variable or runs from a folder of plugins, login items that apps register with macOS, and the crontab of other users and of the system.
- **Reading what others wrote:** settings are read up to 1 MiB, scripts up to 4 MiB, and the first 200 entries of a file. A link that leads out of the repository is not followed. Shown commands are shortened, control characters are written out, and what reads as a secret is masked. Masking goes by forms and names, so a secret that looks like any other text is shown.
- **Treat what it shows as untrusted.** It is text that whoever wrote the folder chose. An agent that runs the command reads it too.

## The audit of GitHub repositories

Nothing is asked until you ask for it, in the app or with `guardian github`. It runs as you, never in the background service, and agents cannot ask the service for it. It uses your own `gh` sign-in (`crates/guardian-github`).

- **That sign-in can usually write.** Guardian Shield does not read the token. One function talks to GitHub, through `gh`, and it sends `GET` requests only (`crates/guardian-github/src/gh.rs`).
- The `gh` that is used is the first one found on your `PATH` and the usual folders, as for other tools. A program running as you that replaces it gets nothing it did not have already.
- **It never changes anything.** It shows commands that do, which you run yourself. Read them first. A name taken from a workflow only goes into a command if it holds nothing a shell would read.
- Workflow files are text that anyone who can push may have written. `zizmor`, if installed, gets copies of them in a temporary folder, without network, without the settings of the repository and without your sign-in.
- What is found says where your repositories are weak. It is kept in memory until the app quits, but for what you send to Claude. The app stores the list of your repositories, private ones too, and which of them you picked. A program running as you, an agent with a shell included, can run the command and can ask `gh` itself.
- What it does not see: settings of the organization, your account's second factor, who is trusted by your cloud's OIDC rules, and the limit of branches and tags per push, which GitHub does not show to programs.

## Send to Claude

Next to some findings a button hands the finding to Claude Code (`app/src-tauri/src/claude.rs`). It writes the task as a markdown file into a folder `guardian-shield-claude` in your temporary folder, readable only by you, and starts Claude Code with one line that names the file. The line is not sent until you press Return. By default a `claude-cli://` link does that. With Rex chosen on the Agents screen, `rex` opens a tab that runs `claude --prefill`, in your clone of the repository, which is found by the address in its `.git/config`.

- **You do not see the task in the prompt box.** Parts of it were written by others, such as the summary of an advisory or a name in a repository. Hidden characters are taken out, but the words are not judged, so open the file first if you do not trust the source.
- The file says where something is weak. It stays until the app starts again or macOS clears the folder. A program running as you can read it, or change it before Claude does.
- Secrets found in files have no such button.

## Data

| Stored | Where | Who can read it |
|---|---|---|
| Rules, approvals, history, downloads with package, version, project path, tool and time, advisories | `/Library/GuardianShield` | root; `admin` group programs through the sockets, in part |
| Service log, which names packages and projects | `/Library/GuardianShield` | root; `admin` group programs through `control.sock` |
| Mirror logins | System keychain | the service and administrators |
| App log and app settings | your home folder | you and root |

- Download events are pruned after 365 days. The record of which packages your projects used is not pruned by age. Logs rotate.
- The secret scan runs only when you ask, as you. It shows where secrets are, not their values, and sends nothing (`crates/guardian-secrets`). It reads a fixed list of settings files, shell profiles and the files they `source`, command histories, SSH keys and some files of your projects (`crates/guardian-secrets/src/sources`). It does not read the environment of running programs, the keychain or files under other names, so an empty list does not mean that no secret lies anywhere.
- Of what stopped a commit, the repository, file, line, kind, a masked hint and fingerprints are kept for 30 days.
- The problem report is text for you to read and copy. It filters log lines, and is not sent (`app/src-tauri/src/report.rs`). Read it before you post it.
- Removal deletes `/Library/GuardianShield`, including the history, and the mirror logins. It restores tool settings only for the user who removes it, except those of the mode below, which it restores for everyone.
- **The mode without a certificate that macOS trusts** (`guardian service mode local`, see [the plan](mirror-mode.md)) sends npm, pip, Cargo, Maven and Gradle to a server of the service on `127.0.0.1`, and with `local-plain` also Go. Go on macOS takes no list of certificates of its own, so over HTTPS it cannot use that server and is closed until a person lets it go to the registry directly. Over HTTPS they can tell that it is the service. With `local-plain` they cannot: whatever gets the port while the service is gone can hand them any package. Anything that reaches loopback on this Mac reaches the registries through the server. Repositories added in Settings are not checked in this mode.

### What leaves your Mac

The code contains no telemetry, crash reporting or update check. These are the connections it makes:

| Host | When | What it learns |
|---|---|---|
| The registry hosts | Your tools download; the service also fetches listings to find dates and checksums | Your IP address and the packages asked for, as without Guardian Shield |
| Your mirrors | In place of a public registry, for listings and files | The same, plus the mirror login |
| `keys.openpgp.org` and `keyserver.ubuntu.com` | Only with "Only signed packages" on for Maven: once a week for each key | Your IP address and the keys, which tell whose libraries you use |
| `osv-vulnerabilities.storage.googleapis.com` | On a schedule, hourly by default | Your IP address and that you fetch the public advisory data; no package names of yours |
| `www.cisa.gov` | Once a day | Your IP address and that you fetch the public list of exploited problems |
| `pwn.watch` | Only with its feed turned on: hourly | Your IP address and that you fetch its public list of incidents |
| `haveibeenpwned.com` | Only with its feed turned on: once a day | Your IP address and that you fetch its public list of breaches; no account or address of yours |
| `formulae.brew.sh` | Once a day, only on a Mac that uses Homebrew | Your IP address and that you fetch Homebrew's public lists of known problems and of its apps, which Homebrew itself also reads there. The list of apps is asked for only once one is on your Mac |
| `api.github.com` | Only when you ask for the audit of your repositories, through your `gh` | Who you are, as with any use of `gh`, and which of your repositories are looked at |
| `registry.npmjs.org/-/guardian-shield` | The protection test | Normally answered on your Mac. If protection is off, npm sees the request |

**With a mirror, private package names can still reach the public registry:** the service may ask it for publish dates, and some requests, among them publishing, go there with what your tool sent. The relayed connections of containers go wherever the container asked. The app opens web pages in your browser when you click a link.

## Known limits and accepted risks

- Only the listed hosts and the repositories you added are checked. Requests to them that the service does not recognize as a listing or package file may be passed on unchecked. For Maven that includes paths outside the repository folders it knows. `maven.google.com` only redirects to a host that is checked.
- The confirmation is enforced by the app, not by the service.
- Rules are global to the Mac. Approvals of a package also lift the vulnerability block.
- Maven downloads are not verified unless you allow only signed ones, and their dates rest on file dates that the server reports.
- One exception is built in: the Android emulator, identified by its code signature, reaches `dl.google.com` unchecked (`crates/guardiand/src/exceptions`). Google signs it in a way that lets other programs of the same user load code into it, so such a program can use this exception too. It leads to Google's server only.
- A connection to a registry that names another server in its greeting, or none, is refused. If macOS tells us only an address, that is not possible, since other sites can share it with a registry. HTTP/3 to a registry is refused, so tools go on with TCP. Containers can still use it.
- Connections are recognized by the name a program asks macOS for. A program that connects straight to an address that it found in another way can reach a registry unchecked. Package managers ask macOS. Watching the addresses as well would put unrelated sites that share them behind the service, and refuse them while it is not running.
- When the extension ends unexpectedly, macOS starts it again. In our test, connections were refused for about a second meanwhile, and none got past.
- When the service ends in an orderly way, such as during an update, containers reach registries directly until it runs again. After a crash they reach nothing until then.
- A configured mirror is trusted completely.
- **Homebrew:** its ready-made packages (bottles) are compared with their checksum, dated and recorded. New versions do not wait unless you turn that on, since Homebrew cannot install an older one. Known problems come from Homebrew's own list. It is new, it has no malware, and it covers only Homebrew's own formulae. It is protected by the connection alone, not signed. Packages that are built from source come from other servers and are not checked.
- **Homebrew's apps (casks)** come from their makers' servers. Those are not on our list of hosts and will not be, so nothing of these downloads passes through Guardian Shield, and **nothing is blocked or made to wait**. Afterwards the app reads, as you, the names of the downloads that Homebrew keeps (`~/Library/Caches/Homebrew/Cask`) and computes their checksums, and the service compares them with Homebrew's public list. A file that differs is a warning, not a verdict: the maker may have replaced it. Homebrew compares the file itself before it installs, so this mostly shows which apps cannot be checked and notices a kept file that changed later. About a third of the apps in the list have no checksum and are shown as "Not checkable". A version that the list no longer names, or whose file Homebrew has removed, is "Not compared". The list names no release date, and no reports of known problems cover apps. A program that runs as you can remove or replace what is in that folder. The few apps that come from a registry host, such as Google's, pass through the service but are compared the same way.
- **Go:** only what `go` takes from `proxy.golang.org` is checked. It goes straight to the server of a module for `GOPRIVATE` and `GONOPROXY`, with `GOPROXY=direct`, and, with the usual setting, for a module that the mirror answers with 404 or 410 (our refusals are 403, which `go` takes as final). `|` in `GOPROXY` makes it try the next source after a refusal too. Another proxy is not checked. The setup checks tell of these, as far as `go env -w` wrote them; variables of a terminal are not looked at. The age is when the mirror first had a version, told by the `Last-Modified` of its `go.mod` file, which the mirror does not promise; a version that nobody asked for before therefore counts as new. Versions of Go itself that `go` downloads (`golang.org/toolchain`) wait like any module. Known problems of the standard library are not matched with projects.
- **NuGet:** packages from `api.nuget.org` and `globalcdn.nuget.org` are checked. A download is dated by the `Last-Modified` of the file, which nuget.org does not promise and which is later than the publication; the registration's `published`, which the list of versions shows, is a few minutes earlier. The old feed at `www.nuget.org/api/v2` is not read, only what it sends on to. In a `/packages/` path the version starts at the first part that is a number, so a package with such a part in its name would be matched with known problems under a shorter name. Other feeds are not checked.
- **Dart:** archives from `pub.dev` and `pub.dartlang.org` are checked, under both paths that serve them, and versions are left out of the package listing. Dates and checksums are pub.dev's own `published` and `archive_sha256`. Packages from git, from a path or from another hosted server are not checked.
- **R:** package files from `cloud.r-project.org`, `cran.r-project.org` and `cran.rstudio.com` are checked for malware and known problems. CRAN's index lists only the current version of a package, so nothing is left out of it and new versions wait only if the person turns that on: a waiting version has nothing to fall back to. A download is dated by the file's `Last-Modified`, which CRAN does not document; a built package is dated when it was built, which can be days after the release. Other mirrors, Bioconductor, R-universe, Posit's package manager and git packages are not checked. In the plain local mode these hosts are closed to every program, a browser too, unless R may go there directly.
- **Elixir and Erlang:** archives from `repo.hex.pm` are checked for the waiting period, malware and known problems, under both paths that serve them. Hex signs its package lists, so nothing is left out of them: a build that resolves to a waiting version fails instead of taking an older one. A download is dated by the archive's `Last-Modified`, which Hex does not document. Organization repositories, git packages, other mirrors and what `mix local.hex` and `mix local.rebar` fetch from `builds.hex.pm` are not checked. `mix` uses its own list of certificates and `rebar3` before Erlang 28 sees only Apple's, so both need their setting from setup.
- **Haskell:** archives from `hackage.haskell.org` and `hackage-content.haskell.org` are checked for the waiting period, malware and known problems. Hackage signs its index, so nothing is left out of it: a build that resolves to a waiting version fails instead of taking an older one. `cabal` asks with `http://` as it comes. With HTTPS required, which is the default, such a request for a package is sent on to `https://` and checked there; with that setting off it passes unchecked. When a download fails, a refusal too, `cabal` tries the mirrors in Hackage's signed list over `http://`, which are not intercepted: today neither of the two gives out packages, and if one did, a refused version could be taken from it. `stack` takes the files of snapshot packages from Casa by checksum, which tells nothing about the package, so `casa.stackage.org` is refused and `stack` takes the archive from Hackage instead. A download is dated by the archive's `Last-Modified`, which Hackage does not document. Git packages and other repositories are not checked.
- **PHP:** only the package lists of `repo.packagist.org` come through Guardian Shield. Versions that may not be used are left out, so `composer update` and `require` take another one. **An install from a `composer.lock` that already names such a version is not held back**: Composer downloads it from where its code is kept, mostly GitHub, which is not read. The lockfile is checked afterwards. Dates are Packagist's `published-time`. Branches (`dev-…`), other repositories and Composer's own cache are not checked. Composer refuses versions with known advisories on its own, so while the version that fixes one is still waiting it may find nothing to take, until you approve that version. PHP does not read the keychain, so Composer needs `COMPOSER_CAFILE` from setup, and with it no longer sees certificates that a company added to the keychain.
- **Ruby:** gems are compared with the checksum in the index and wait like other packages. The full list of versions is not changed, so `gem install` may fail on a new version instead of taking an older one. Bundler reads the index of each gem, where new versions are left out.
- **Swift packages** are only checked afterwards, see below. **Container images** are not checked, nor are packages that are downloaded inside Docker Desktop, OrbStack or Colima; only Apple's `container` is covered.
- **Swift packages** come straight from Git servers. Those are not on our list of hosts and will not be, so **nothing is held back, blocked or made to wait**. The import reads `Package.resolved` in your project folders, also the ones Xcode keeps inside projects and workspaces, and the service matches the versions with OSV's few reports for Swift. A branch or a single commit matches no report. A package is known by host and path, so a mirror or a fork under another address is another package.
- **Moved Swift versions:** the service remembers which commit each version stood for, and warns once another lockfile names another commit for it. It asks no server, so it cannot tell which commit is right, and it sees nothing until two lockfiles differ or one changes after the first look. If the only lockfile you have was resolved after a tag was moved, there is no warning. A person can accept a commit in the app, without further confirmation, as with a report that is not relevant. A false alarm is possible where a repository has two tags for one version, on a server that tells `Lib` and `lib` apart, or with a tool that pins the tag object instead of its commit. SwiftPM in Swift 6.4 pins the commit.
- `ghcr.io` also serves container images. Only connections of Homebrew's own Ruby, and what it starts, are read there; all others are passed on unread. A program can avoid that check by not being Homebrew (`Ecosystem::only_for`). While the service is not running, all connections of this Mac to `ghcr.io` are refused.
- The history detects careless changes, not a determined administrator.
- The service handles untrusted data as root, without a sandbox of its own.
- How the extension matches connections, and what happens when it or the service is killed, was tried in a virtual machine with macOS 27 and System Integrity Protection off, and so was turning protection off, cancelling the removal halfway, and removing the app. That our certificates count for registries only was tried there with the `curl` and Python of macOS. A test that finds nothing does not prove that there is nothing.

## How to report a vulnerability

Report it privately on GitHub, as [SECURITY.md](../SECURITY.md) says. Do not report vulnerabilities in public issues.
