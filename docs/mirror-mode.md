# Plan: a mode without a system certificate

A proposal from 2026-12-26. The server itself exists (`crates/guardian-proxy/src/local.rs`), for npm, PyPI and Cargo, with HTTPS or plain HTTP. The service does not start it yet, so the mode cannot be turned on. "Tested" means tried on macOS 27.2 or in a container; everything else comes from reading code or documentation, and [the last section](#not-verified) lists what has to be tried first.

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

- **launchd holds the port.** The plist declares two sockets, `127.0.0.1:PORT` and `[::1]:PORT`, and the service takes them with `launch_activate_socket`. They stay taken while the service is down or restarting.
- **Never `0.0.0.0`.** Tested: beside a listener on `0.0.0.0:P`, a second program could bind `127.0.0.1:P` and got every connection. Beside one on `127.0.0.1:P` it could not, but `[::1]:P` stayed free. Tested with one user; other users have to be tried in a VM.
- **Never `localhost` in settings.** Always `127.0.0.1`.
- **A port that is random once, then fixed.** Setup picks a free one from 20000 to 48999 (above that macOS hands out ports for outgoing connections) and writes it into the plist and the tool settings. Restarts, reboots and updates reuse it, so no setting changes; `install`, which writes the plist anew each time, has to read the port back first. If another program holds the port one day, the service does not move on its own: it raises an alarm naming that program, and you can choose a new port, which rewrites the settings. The port is not a secret: `lsof` shows it. Safety does not rest on it.
- **Only this Mac.** Accept loopback peers only. Require `Host: 127.0.0.1:PORT` (against DNS rebinding), and refuse requests that carry `Origin` or `Sec-Fetch-Site`, so that web pages get nothing. Loopback means anything that can reach loopback: `ssh -R`, a local proxy or a sandboxed program allowed only local connections would get to the registries through us.
- **Reading only.** Accept `GET` and `HEAD`, plus the one `POST` that `npm audit` needs. Today the engine sends any method, body and `Authorization` on to the registry, which must not carry over. Over HTTP, drop `Authorization`.
- **No way out through the path.** Match whole prefix segments of the raw path, require the rest to start with `/`, and build the upstream address from its parts. Today it is one string, `https://{host}{path}`, so a sloppy prefix cut could name another host.
- **Limits.** Today only root's extension connects, and there are no caps. The server has a cap for all, closes connections that are silent or take nothing, and closes old ones with their next answer. Still to do with the service: a cap for each user, without which one program can take most places, and a higher file limit (macOS gives it 256).
- **Who asks:** the process at the other end of a connection can be found with `proc_pidfdinfo`. That is good enough to name a project in the history, not to permit anything.
- **Paths:** one prefix for each registry (`/npm/`, `/pypi/`, `/cargo/`, `/maven/central/`, ...). Each ecosystem module declares its own prefixes; a small front turns a prefix into the `Site` that the engine already takes.
- **Links in listings** must lead back to us in the first version already, or tools download around the mirror and are refused. Cargo's `config.json` is a constant that names `static.crates.io`, and PyPI listings name `files.pythonhosted.org`. npm is the exception: it wants the public address. Links are written when a listing is handed out, not in the cache that both modes share.

### Two things in today's code that would break this

1. **Every update frees the port.** `install` in `crates/guardian-setup/src/service.rs` calls `bootout`, which also drops launchd's sockets. In mirror mode an update has to swap the programs and run `launchctl kickstart -k`, and reload the plist only when the plist changed.
2. **Removal leaves settings behind.** It takes back its changes only for the person who removes. Another user, or a project file, would keep pointing at a port that anyone can then take. Removal and leaving the mode must restore what we changed for every user, and say what they could not. Root must not rewrite files in users' folders itself: restore in a process that runs as that user, follow no links, record only the setting we changed (never file contents, which hold tokens), and do not trust the record.

### Also needed from the start

The protection check asks `registry.npmjs.org`, which this mode closes. `curl` would then look offline, the state would never change, and a disabled extension would go unreported. The check counts as passed when the service sees its own `curl` arrive through the extension, and closes it.

## Tool settings

One module for each tool declares the file and setting, the certificate setting, what happens to lockfiles, and how to verify it. `guardian-posture`'s `Edit` already changes one setting in one file, for the person, with a preview. It needs XML for Maven and an init script for Gradle, and a record of what was changed so it can be put back.

| Tool | Setting | Lockfiles | Stage |
|---|---|---|---|
| npm | `~/.npmrc` `registry` | Keep public URLs (tested, 11.21.3) | 1 |
| pip | `pip.conf` `index-url`, `cert` | None | 1 |
| Cargo | source replacement in `~/.cargo/config.toml` | Keep crates.io | 1 |
| uv | `[[proxy-index]]` (preview) | Public URLs only with this preview setting | 1, if it works |
| pnpm, Yarn 2+ | registry; listings must link to us | Unchanged for ordinary URLs | 2 |
| Maven, Gradle | `settings.xml` mirror; init script | No URLs | 2 |
| Bundler, gem | `mirror.https://rubygems.org`; `.gemrc` | Bundler keeps the public source | 2 |
| Homebrew | `HOMEBREW_ARTIFACT_DOMAIN`, no fallback | None | 2 |
| Yarn 1, Bun | registry | Our address can end up in the lockfile | 3, with a warning |
| Poetry | none for all projects | | Not supported |

A tool that is not configured cannot reach the registries, so the app needs a per-tool "let this one go directly, unchecked" switch, with the usual confirmation.

**What stops working, and has to be said in the app:**

- Publishing to npm, rubygems.org or the Gradle plugin portal: the mirror takes no writes, and going there directly is closed. It needs a short, confirmed pass.
- Private packages on npmjs.com: npm does not send the registry's token to another address. With HTTPS the person can add it for our address.
- Repositories added in Settings: not in the first version. They stay unchecked and are shown as such.
- Containers: refused in the first version, because the server is for this Mac only.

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
2. **Try the unknowns** (below), before any design is final.
3. **First version:** server with its limits, launchd sockets, links that lead back, npm, pip, Cargo, closing direct connections, the protection check, mode switch, update and removal. Each tool gets an end-to-end test.
4. **Tamper checks:** listeners, self-connection, settings watch, lockfile hashes.
5. **More tools:** stage 2, then 3.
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

## Not verified

- launchd keeps the sockets through a crash and `kickstart -k`; what it does if the port is taken when the job loads.
- Binding beside our sockets as another user (from XNU source of macOS 26, not of 27).
- Homebrew, Bundler, Maven and Gradle accept a certificate for `127.0.0.1` from a file, without the keychain.
- pnpm and Yarn 2+ lockfiles stay unchanged when listings link to us.
- What a blocked connection looks like to each tool, since no message can be sent inside it.
- A root service can use a Secure Enclave key before anyone has logged in.
