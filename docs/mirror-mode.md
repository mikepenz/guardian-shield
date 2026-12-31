# Plan: a mode without a system certificate

A plan from 2026-12-26. The first version is built, for npm, pip, Cargo, Maven and Gradle. It is turned on from the command line or in the app (Settings, How downloads are checked); [what is still missing](#order-of-work) includes uv and the tamper checks. It was run installed in a VM with npm and pip ([what that showed](#installed-in-a-vm)), and Maven and Gradle were run in a container ([what that showed](#maven-and-gradle-in-a-container)). "Tested" means tried on macOS 27.2 or in a container; everything else comes from reading code or documentation, and [the last section](#not-verified) lists what has to be tried first.

```sh
sudo guardian service mode local         # HTTPS; local-plain for no certificate at all
sudo guardian service mode certificate   # back
guardian service mode                    # which one is on
```

## The idea

Today macOS trusts a root certificate of ours, and the network extension hands registry connections to the service. In mirror mode nothing is added to the keychain. Each tool is told to use a server on this Mac, and the extension is only used to close the ways around it.

```
 npm, pip, cargo, ...  --- configured --->  127.0.0.1:PORT (guardiand)  --- HTTPS --->  registries
        |                                        ^
        +--- registry host directly ---> extension ---> guardiand closes it and says which program tried
```

The extension does not change. It hands the same connections over as today; the service reads the server name and closes them where it now ends TLS. So there is nothing new for macOS to approve. What is let through today stays so: the Android emulator's exception and `ghcr.io` for anything but Homebrew. Both rest on what the extension says about a program, so they stay on that path.

## The one choice that matters: HTTP or HTTPS to 127.0.0.1

Over plain HTTP a tool cannot tell who answers. Whoever gets the port can hand it any package, with matching checksums. Watching can notice that, it cannot prevent it.

| | HTTPS, certificate file per tool | Plain HTTP |
|---|---|---|
| Added to the macOS keychain | Nothing | Nothing |
| Impersonating the server | Prevented: the key is readable by root only | Possible whenever the port is free |
| Settings per tool | Address and certificate file | Address |
| Tokens for private packages | Can be sent to the server | Must not be |

**Proposal:** build both on the same server, make HTTPS the default, and offer plain HTTP as "no certificate at all" behind a confirmation. The certificate code exists: `Authority::open` already makes a root that is thrown away and certificates for IP addresses. Where a tool's certificate file replaces all others (Java, Node, uv), we write the roots of this Mac, company ones included, plus ours, as `java-trust.jks` does today.

The root of the mirror has no name constraints: macOS does not trust it and its key is thrown away. That matters, since Xcode's Python refuses limits on addresses (tested). Switching modes removes the old root, its trust and `leaves.pem`.

## The server

- **launchd holds the port.** The plist declares two sockets, `127.0.0.1:PORT` and `[::1]:PORT`, and the service takes them with `launch_activate_socket`. They stay taken while the service is down or restarting (tested: a kill, and `kickstart -k`).
- **A port that was taken** shows in a way that is easy to miss (tested): `launchd` still hands over two sockets, but the one it could not bind has port 0 and never listens, and only loading the job anew binds it. The service uses the sockets that have a port. If one is missing, `guardian status` warns and the history says so. A notification is still to do.
- **Never `0.0.0.0`.** Tested: beside a listener on `0.0.0.0:P`, a second program could bind `127.0.0.1:P` and got every connection. Beside one on `127.0.0.1:P` it could not, but `[::1]:P` stayed free. Tested with one user; other users have to be tried in a VM.
- **Never `localhost` in settings.** Always `127.0.0.1`.
- **A port that is random once, then fixed.** Setup picks a free one from 20000 to 48999 (above that macOS hands out ports for outgoing connections) and writes it into the plist and the tool settings. Restarts, reboots and updates reuse it, so no setting changes; `install`, which writes the plist anew each time, has to read the port back first. If another program holds the port one day, the service does not move on its own: it raises an alarm naming that program, and you can choose a new port, which rewrites the settings. The port is not a secret: `lsof` shows it. Safety does not rest on it.
- **Only this Mac.** Accept loopback peers only. Require `Host: 127.0.0.1:PORT` (against DNS rebinding), and refuse requests that carry `Origin` or `Sec-Fetch-Site`, so that web pages get nothing. Loopback means anything that can reach loopback: `ssh -R`, a local proxy or a sandboxed program allowed only local connections would get to the registries through us.
- **Reading only.** Accept `GET` and `HEAD`, plus the one `POST` that `npm audit` needs. Today the engine sends any method, body and `Authorization` on to the registry, which must not carry over. Over HTTP, drop `Authorization`.
- **No way out through the path.** Match whole prefix segments of the raw path, require the rest to start with `/`, and build the upstream address from its parts. Today it is one string, `https://{host}{path}`, so a sloppy prefix cut could name another host.
- **Limits.** The server has a cap for all and one for each user, closes connections that are silent or take nothing, and closes old ones with their next answer. The service gets 4,096 files. One program can still use up the places of its own user.
- **Who asks:** the process at the other end of a connection can be found with `proc_pidfdinfo`. That is good enough to name a project in the history, not to permit anything.
- **Paths:** one prefix for each host of a registry that is not npm (`/_pypi/`, `/_pypi-files/`, `/_cargo/`, `/_crates/`, `/_maven/`, `/_repo1/`, `/_google/`, `/_gradle-plugins/`), and npm at the root. Each ecosystem module declares its own prefixes (`Ecosystem::mounts`); a small front turns a prefix into the `Site` that the engine already takes. Below the prefix the path is the one of the host, so Maven Central is `/_maven/maven2/`, Google's repository `/_google/dl/android/maven2/` (also `/_google/android/maven2/`, its second address) and the plugin portal `/_gradle-plugins/m2/`.
- **A host that serves much else** hands out only what is of its ecosystem (`Ecosystem::offers`). `dl.google.com` also has Chrome and Android Studio, and `plugins.gradle.org` is a website: there only Maven paths pass, and none that could be read in two ways (`..`, `%2e`, `//`). Everything else is answered with 404 and never reaches the host.
- **Links in listings** must lead back to us in the first version already, or tools download around the mirror and are refused. Cargo's `config.json` is a constant that names `static.crates.io`, and PyPI listings name `files.pythonhosted.org`. npm is the exception: it wants the public address. Links are written when a listing is handed out, not in the cache that both modes share.

### Two things that would have broken this

1. **Every update would free the port**, since `bootout` also drops launchd's sockets. In mirror mode an update swaps the programs, ends the service and starts it again, and reloads the job only when the plist changed or the port was not held.
2. **Removal would leave settings behind** for everyone but the person who removes, pointing at a port that anyone can then take. Removal and leaving the mode now restore the settings of every user with a home folder, and say where they could not. Root does not rewrite those files itself: our command line tool runs as that user, and is ended if it takes longer than a minute. Switching back restores the settings while the port is still ours. Settings in project files are not ours and are not looked at.

### Also needed from the start

The protection check asks `registry.npmjs.org`, which this mode closes. The service therefore still answers its own `curl`, which is told to trust our certificate, and the check works as before.

## Tool settings

`guardian setup` writes one marked block for each, shows it first, and takes it out again. A setting of the person is never replaced. npm, pip, Cargo, Maven, Gradle and, without HTTPS only, Go (`GOPROXY` in the file of `go env -w`) are built (`crates/guardian-setup/src/local.rs` and its `local/` folder, one file for each of Maven and Gradle), with `NO_PROXY=127.0.0.1` in the shell profile.

| Tool | Setting | Lockfiles | Stage |
|---|---|---|---|
| npm | `~/.npmrc` `registry` | Keep public URLs (tested, 11.21.3) | 1 |
| pip | `pip.conf` `index-url`, `cert` | None | 1 |
| Cargo | source replacement in `~/.cargo/config.toml` | Keep crates.io | 1 |
| uv | `[[proxy-index]]` (preview), `SSL_CERT_FILE` | Public URLs only with this preview setting | 1, to be tried |
| pnpm, Yarn 2+ | registry; listings must link to us | Unchanged for ordinary URLs | 2 |
| Maven | `~/.m2/guardian-shield-settings.xml` with a `<mirror>` for Central, Google and the plugin portal, named with `-gs` from `~/.mavenrc`; the person's `settings.xml` is not touched | No URLs | 1, tried in a container |
| Gradle | init script `~/.gradle/init.d/guardian-shield.gradle` that moves the repositories of Central, Google and the plugin portal | No URLs | 1, tried in a container |
| Bundler, gem | `mirror.https://rubygems.org`; `.gemrc` | Bundler keeps the public source | 2 |
| Homebrew | `HOMEBREW_ARTIFACT_DOMAIN`, no fallback | None | 2 |
| Yarn 1, Bun | registry | Our address can end up in the lockfile | 3, with a warning |
| Poetry | none for all projects | | Not supported |

A tool that is not configured cannot reach the registries. The service has a setting for each ecosystem that lets its tools go there directly, unchecked, which needs the usual confirmation. The app has a switch for each kind, under the choice in Settings.

NuGet, Dart, R, Hex, Hackage and Composer are not served by the server on this Mac: in this mode each needs that setting, and then goes unchecked.

### Maven and Gradle

- **Maven** gets a settings file of ours, `~/.m2/guardian-shield-settings.xml`, with one `<mirror>` for each repository, and `~/.mavenrc` (which the start script of Maven reads) appends `-gs` with that file to the arguments. Nothing in the person's `settings.xml` changes. Their own `-gs` counts first, and so do their own mirrors: with a mirror for `central` in their `settings.xml`, that one served Central and ours still served the other repositories (tried). Before 3.9 no variable can carry options, which is why the arguments are changed in the script instead of `MAVEN_ARGS`.
- A Maven mirror stands in for a repository **by its id**, not its address. Ours answer for `central` and `maven-central`; `google`, `google-maven`, `google-maven-repo` and `maven-google`; `gradle-plugins`, `gradle-plugin-portal`, `gradlePluginPortal` and `plugins.gradle.org`. A repository with another id for the same address is not moved, and its connection is closed.
- **Gradle** gets an init script of ours in `~/.gradle/init.d/`, which every build with that Gradle home reads. It moves the repositories that name Central (both hosts), Google (`dl.google.com` and `maven.google.com`) and the plugin portal, in the build script, in `buildscript`, in `pluginManagement` (also the portal that is used when none is named) and in `dependencyResolutionManagement`, and, since plugins of the settings are resolved before any project exists, before the settings are read. A repository that names another address is left alone. Only the home folder `~/.gradle` is looked at, not a `GRADLE_USER_HOME` elsewhere.
- **Java must trust the server in the HTTPS mode.** The list of certificates that Gradle, Maven and every Java program already read (`java-trust.jks`, set by the rules for certificate mode) holds the root of the server while the server uses HTTPS: the service writes it into that list, not into the list for containers. Without HTTPS nothing is needed: Maven 3.8.1+ blocks `http` mirrors except for `127.0.0.1`, and Gradle needs `allowInsecureProtocol` for `http` in general (the script sets it where the property exists; 8.14.3 also took `http://127.0.0.1` without it).
- **Proxies.** A `<proxy>` in the person's `settings.xml` sends requests for `127.0.0.1` to the proxy unless its `nonProxyHosts` names `127.0.0.1`: Maven then fails (tried). We do not read that file; the person has to add it. A proxy that is given to Java as properties (`https.proxyHost`, Gradle's `systemProp.…`) does not catch requests for this Mac, also not with a `http.nonProxyHosts` that lacks it (tried).
- **Direct connections.** Every connection of any program to Central is closed. `dl.google.com` and `plugins.gradle.org` serve Chrome, Android Studio and a website as well, and a connection says only the name of the host, so only connections of Java programs (a program with `/bin/java` in its path or in the path of one that started it) are closed there; all others are passed on unread, as without the server.
- **The plugin portal sends files elsewhere.** It answers a request for a file with a 303 to `plugins-artifacts.gradle.org`, which is not a host of ours. The request to us is checked as always, but the tool then fetches the file itself, and nothing compares it with a checksum. In certificate mode this is the same.

**What stops working, and is said in the app** (Settings lists the first four; containers are said to be checked as before, which is from reading the code and not tried):

- Publishing to npm, rubygems.org or the Gradle plugin portal: the mirror takes no writes, and going there directly is closed. It needs a short, confirmed pass.
- Private packages on npmjs.com: npm does not send the registry's token to another address. With HTTPS the person can add it for our address.
- Repositories added in Settings: not in the first version. They stay unchecked and are shown as such.
- Containers: they cannot reach a server on this Mac. They keep working as before, checked, with our certificate inside the container only.
- Tokens: npm sends the token of npmjs.com only to npmjs.com. `cargo publish` asks for `--registry crates-io`, and going there is closed.
- Maven repositories with an id that we do not mirror: closed until the person sets a mirror for them. Maven that an IDE brings along or `mvnd` are not known to read `~/.mavenrc` (not tried): the same.

## Making tampering hard, and visible

| Attempt | Prevented by | How it shows |
|---|---|---|
| Take the port while the service is down | launchd holds it; HTTPS | Service checks at start that it got both sockets |
| Take the port after `bootout` (needs root) | HTTPS only | The app sees that the service is gone and who listens |
| Listen beside us | Both addresses held | Service lists listeners on the port every few seconds |
| Redirect our port with the packet filter (needs root) | HTTPS only | Service connects to itself and checks that the same connection arrives |
| Point a tool at the public registry | Extension and service close it | Notification naming the program and project |
| Point a tool at another server in a settings file | Not prevented | App and service watch user and project settings |
| The same with an environment variable or a command line flag | Not prevented | Not seen by the watch |
| Feed changed packages by any route | Not prevented | Lockfile hashes compared with the published ones (to be built) |
| Read the server key from a backup | Exclude it from backups | Not visible |

- **The lockfile comparison** would be the check that does not depend on the route. It does not exist: the import reads only names and versions (`Pin`), so hashes need new parsing for each format. A hash that differs from the registry's for the same version is an alarm. A version that we never served is only a note, since it may come from a tool's cache. It runs after the install, so after any install script.
- **An alarm** is a notification, a red menu bar icon that stays until looked at, a history entry and `guardian status`. The app watches the service as well, so a silent service also shows.
- **Settings are not locked.** Making `~/.npmrc` unchangeable would break `npm login` and does not stop `--registry`.
- **Limit:** a program running as you can change `node_modules` directly. This mode does not change what the [threat model](threat-model.md) says about that.

## Optional: serving other machines

Off by default, turned on with a confirmation and a warning, built last.

- **Home network only:** you confirm the network you are on. We keep the router's hardware address and the subnet, listen on that interface only while both match, and accept that subnet only. This guards against carrying the server into a café by accident. It does not stop an attacker, who can copy a hardware address.
- **HTTPS only.** Over HTTP, any device on the network could swap packages for your other machines.
- A token for each machine, sent in a header and never part of the address.
- Read only: no publishing, **no mirror logins**, no added repositories. Today a mirror login serves everyone on the Mac; it must never serve the network.
- Other machines have no extension of ours, so nothing stops them from going around.

## Impersonation in today's certificate mode

The keys for the ten years are in `leaves.pem`, readable by root only. Someone with root on a running Mac can make macOS trust anything anyway, so what matters is copies of the file.

1. **Done:** the service refuses a server that shows the key of one of our certificates.
2. **Done:** `leaves.pem` is left out of Time Machine. Backups made before still hold it.
3. **A button to make new certificates**, for when a copy may have leaked. The old root's trust is removed.
4. **To try: keys in the Secure Enclave**, which cannot be copied to another Mac. It has P-256 only, so this gives up P-384, and it needs our own TLS signer.

## Order of work

1. **The upstream fix and the backup exclusion.** Done.
2. **First version:** server with its limits, launchd sockets, links that lead back, npm, pip, Cargo, Maven, Gradle, closing direct connections, the protection check, mode switch, update and removal. Built; Maven and Gradle only run in a container so far.
3. **Before it is offered:** Cargo, Maven and Gradle downloading through the installed service in a VM, and uv. **The app is built** (the switch behind the password window of macOS, `local-plain` behind typed words and the warning of the command line, the state of the port, a switch for each kind that may go to the registry directly, and the words in the Overview and Manage that no longer claim a trusted certificate). It is only offered as a secondary choice, "Another way, without a certificate", in the first run, and in Settings; the certificate stays the default until this step is done. What the app cannot show yet: a button for a new port (switching to the certificate and back gives one), and a notification when the port is taken.
4. **Tamper checks:** listeners, self-connection, settings watch, lockfile hashes.
5. **More tools:** stage 2 (all but Maven and Gradle, which are built), then 3.
6. **Optional:** containers, then other machines.

## To decide

1. HTTPS by default and plain HTTP behind a confirmation (proposed), or plain HTTP by default?
2. Is it acceptable that unsupported tools cannot reach the registries until you let them through?
3. Is serving other machines wanted at all, given that it needs HTTPS and a token?

## Tried

On 2026-12-26 with the server run alone, downloading only:

| Tool | HTTPS with a certificate file | Plain HTTP |
|---|---|---|
| npm 11.21.3, `cafile` | works | works |
| pip 21.2.4 of Xcode, `--cert` | works | works |
| uv 0.14.0, `SSL_CERT_FILE` | works | works |
| Cargo 1.100.1, `http.cainfo` | works, `Cargo.lock` keeps crates.io | works |
| Apple's `curl`, `--cacert` | works, and fails without the file | works |

npm, pip, uv and Cargo send requests for `127.0.0.1` to the proxy named in `HTTP_PROXY` or `HTTPS_PROXY`. With `NO_PROXY=127.0.0.1` they work again, so the tool settings have to exclude it.

### Installed, in a VM

On 2026-12-26, in a macOS 27.3 VM with one user, npm and pip:

- Switching on: `launchd` held the port on both addresses, macOS no longer trusted the certificate, the settings were written, and npm and pip downloaded.
- HTTPS straight to npm and PyPI was closed. Other websites and the protection check still worked.
- Plain HTTP straight to npm was answered with the refusal for unencrypted downloads, as without this mode: the extension hands over an address, so only the request names the registry.
- An update started the service again, and a program that kept trying could not bind the port meanwhile.
- Switching back, and removing the service while the mode was on, restored every setting. The first run did not: the old port was passed to the command line tool as a word that it read as a command.
- Without HTTPS, npm downloaded. pip got a 502, so the server did not reach PyPI; the VM's network had trouble during that run. Not repeated.

### Maven and Gradle, in a container

On 2026-12-26 in one Apple container (Debian 13, arm64, OpenJDK 21.0.13, Maven 3.8.8 and 3.9.11, Gradle 8.14.3 and 9.2.1) with its own loopback. In it the example server (`crates/guardian-proxy/examples/local.rs`, built in the container) ran with HTTPS and without, and each run used a new home folder whose settings were written by `crates/guardian-setup/examples/render.rs`, which calls what `guardian setup --apply` calls. Java read a list made by the code of the service (`java::trust_store`) from the roots of Debian and the root of the server, and not the root of the service of the Mac that runs the container, so a connection to Central itself could not succeed. No flag and no variable named the settings: Maven found `-gs` through `~/.mavenrc`, Gradle the init script in its home folder.

| What | HTTPS | Plain HTTP |
|---|---|---|
| Maven 3.9.11 and 3.8.8, `mvn compile`: a dependency from Central, one from Google (`google`), a marker POM from the plugin portal (`gradle-plugins`), and the resources and compiler plugins from Central | works; all 100 downloaded files name our mirrors in `_remote.repositories` (67 Central, 2 Google, 31 portal) | works, the same files |
| Gradle 8.14.3 and 9.2.1, build script with `mavenCentral()` and `google()`, a plugin from the portal and a plugin of the settings (`pluginManagement` names the portal) | works | works |
| The same with no plugin repository at all (the portal that Gradle adds itself), repositories in `dependencyResolutionManagement` | works | works |
| Kotlin DSL, `buildscript` classpath from Central | works | works |
| `maven { url "https://maven.google.com" }`, `https://repo1.maven.org/maven2` and `https://plugins.gradle.org/m2/` as repositories, and one with an unknown address that is not moved | works | works |

Controls and details:

- Without the init script, or with `MAVEN_SKIP_RC=1`, the same builds failed: they went to the registries themselves, which the list of certificates does not trust there. Maven with the HTTPS address and no list of certificates failed as well.
- A mirror for `central` of the person in `~/.m2/settings.xml` won for Central (311 files named it), ours served Google and the portal.
- Maven 3.8.8 and `http://127.0.0.1` worked without more. Gradle 8.14.3 took `http://127.0.0.1` also without `allowInsecureProtocol`.
- A `<proxy>` in `settings.xml` without `127.0.0.1` in `nonProxyHosts` made Maven 3.8.8 and 3.9.11 fail on the first file (HTTPS and plain), with `127.0.0.1` in it they worked. Proxies given to Java as properties, and Gradle's `systemProp.https.proxyHost` and `systemProp.http.nonProxyHosts=*.corp.example`, did not catch requests for the server.
- The server in front of the live registries, with the wait set to 30 days: the listing of `kotlin-stdlib` said `<latest>2.4.21` and the registry's `2.5.0`; the jar of 2.5.0 (24 days old) was answered with 403 and the text that it waits another 5 days; `okhttp` 5.5.1 (65 days) was served. Chrome, Android Studio, `..` and `%2e%2e` paths below `/dl/android/maven2/`, the portal's website and `/index.html` of Central were answered with 404, the Maven paths of Google under both of its addresses with 200. `tests/engine.rs` runs the same through a fake registry, with a known-malware advisory, and checks that cookies are not passed on.
- Builds with the plugin of `maven-dependency-plugin` were stopped with 403 for `commons-collections` 3.1 as having a critical known problem (and, by the error, over `maven-shared-utils` 3.1.0). That answer was given by the Guardian Shield of the Mac that runs the container, which also stands in the way of the server's own connections to Central there. It shows that such an answer reaches the tool, not that the example server found it.
- The portal answered a request for a file with a 303 to `plugins-artifacts.gradle.org`. The tools followed it themselves.

## Not verified

- Cargo downloading through the installed service (only its settings were tried), pip without HTTPS, and a restart of the Mac in this mode.
- The switch from the app: it was tried with sample data and unit tests only (the settings that follow a switch, in a temporary home folder). The window of macOS, the run as administrator and the settings of a real Mac were not.
- Restoring the settings of another user than the one who switches.
- Binding beside our sockets as another user (from XNU source of macOS 26, not of 27).
- Homebrew and Bundler accept a certificate for `127.0.0.1` from a file, without the keychain.
- Maven and Gradle through the service as installed on macOS: the extension closing their own connections to Central, the pass-on of other programs to `dl.google.com` and `plugins.gradle.org` (`Ecosystem::closes_only`, a program with `/bin/java` in its path or its parents' paths; only tested with a stand-in for the process lookup), the mode switch writing and restoring their settings in a real home folder (tested in temporary folders), and the list of certificates for Java made with the root of the server on macOS (`write_trust` is unit tested; the writer of the list itself was read by Java in the container).
- Maven before 3.8, Gradle before 8 and after 9.2, the Maven wrapper, `mvnd`, Maven and Gradle of an IDE, a `GRADLE_USER_HOME` that is not `~/.gradle`, `buildSrc` and included builds, dependency verification, and repositories that need a login.
- That a `.mavenrc` shell snippet works for `mvn` started from other shells than the three that were tried (`sh`, `bash`, `zsh`, in a unit test).
- pnpm and Yarn 2+ lockfiles stay unchanged when listings link to us.
- What a blocked connection looks like to each tool, since no message can be sent inside it.
- A root service can use a Secure Enclave key before anyone has logged in.
