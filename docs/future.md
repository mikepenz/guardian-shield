# Ideas for later versions

Not planned in detail yet. Each needs its own design before work starts.

## Look up a package by hand
Type a package and version, or paste a link or a lockfile line, and see what is known: advisories, malware, publish date, the fixed version, and which projects use it. Works from the local database, so no name leaves the Mac. In the app, and as `guardian lookup <ecosystem> <package> [version]`.
- Open: should a package that was never downloaded also show its publish date? That needs a request to its registry.

## Offline mode
One switch that prevents every package download, on the Mac and in containers. Tools fail at once with a clear reason, and what is in their own caches keeps working. Useful while investigating an incident.
- Turning it on makes things stricter, so the command line and agents may do it. Turning it off needs Touch ID.
- Open: also a mode that still serves versions checked before? That would need stored package files, which we do not keep today.

## Command line tool for GitHub Actions and other places
One binary without the app, extension or background service: `guardian run -- npm ci` starts the proxy, points the tool at it, applies a policy file and ends with a report.
- Engine, proxy and policy are already separate from macOS parts. To check for Linux: certificates, process lookup and file permissions.
- Needs a way to fail a build, a report for pull requests, and the advisory database kept in the cache of the build service.
- Needs the policy file below.

## Policy export
Save the rules of the app as one file: waiting time, trusted publishers, approvals and denials, mirrors without their tokens. The command line tool and other Macs can use it, and it can be reviewed like code.
- Denials exist for a package or a publisher ("Never allow"), not yet for a single version.
- Approvals that end keep their end date. Malware stays blocked whatever the file says.
- An import that weakens protection shows the differences and needs Touch ID.
- Open: signed files, so a build can tell that nobody changed the policy.

## Certificates in container image builds
`container run` gets the certificate through a wrapper. `container build` does not: commands in a Dockerfile that download packages fail with a certificate error, unless the image already trusts the certificate.
- Scripts are covered once the container command for scripts is installed (Setup, or `guardian command container install`). Apps that are opened from the Dock, and programs that name the full path of Apple's command, still get no certificate.
- Possible: a build secret with the certificate, or a changed copy of the Dockerfile. The certificate must not end up in an image that is published.

## Homebrew
- **Source of formulae:** Homebrew downloads it from the maker when there is no bottle. It could be compared like the files of apps, but that needs a list of about 30 MB (5 MB packed) each day for a rare case, and formulae from taps are not in it.
- **Apps of a project:** a `Brewfile` names apps but no versions, and no download of an app passes through us, so apps belong to the Mac and not to a project.
- **Before the install:** blocking would mean reading the servers of thousands of makers, which we do not do. It would take a step inside Homebrew.

## Swift packages
Versions and known problems are read from `Package.resolved`, and moved versions are noticed (`docs/threat-model.md` says what that covers). Left:
- Hold back new versions. That needs a look into Git traffic, with servers that are not on our list, and is a later question.
- Say on the command line and to agents which versions moved, not only when they ask to explain one.

## Docker and other container apps
- First, packages downloaded inside Docker Desktop, OrbStack and Colima, as is done for Apple's `container`. Each has a network of its own that needs testing.
- Then the images: record where they come from, warn about tags that move, and let new ones wait. Known problems inside an image need a scan of its content.

## Automatic removal after a serious alert
When something already on the Mac turns out to be malware or has a serious vulnerability, remove it: from `node_modules`, the caches of npm, Cargo, Gradle and uv, and virtual environments.
- Malware first, since there the case is clear. Vulnerable versions only if the user chose it, since removing them breaks projects.
- Move to a quarantine folder instead of deleting, with a list of what was moved and a way back.
- Removal does not undo what malware already did. The alert has to say so, and list the secrets that were within reach and should be replaced.

## More protection for secrets
### Checking commits
The check before commits is in place (`docs/threat-model.md` says what it covers). Left:
- Try which apps with their own Git run it: Xcode, Fork, Tower, GitHub Desktop, IDEs.
- Older Git, among them Apple's before 2.54, has no hooks from its settings. Not planned: replacing the hooks folder of every repository would break what projects set up.
- Run the same check on a build server.
- Look at pushes too, so commits from tools without hooks are seen before they leave.

### Pinned versions
The check before commits stops new open versions. Left:
- `pnpm-workspace.yaml`.
- Container images outside Dockerfiles, Compose files and workflows: Kubernetes and Helm files, `devcontainer.json`, commands such as `docker run`.

### Allowed strings
Commits can be let through per file or everywhere, stored as fingerprints. Left:
- Per project, and part of the policy export.
- The same list for the secret scan.

### Mark a secret as at risk
`guardian secret at-risk`, also for agents: "I have seen this", "this was leaked". The app then lists it with the reason, where it is used and how to replace it, until that is done.
- The secret itself is never stored. Kept are its first characters, so people recognise it, and a fingerprint, so it can be found again.
- The fingerprint needs a key from the keychain (HMAC). With a plain hash plus the first characters, short passwords could be guessed.
- Show at most 4 characters, and none for short secrets.
- Read from standard input, never from an argument, since arguments are visible to other programs and stay in the shell history.
- Marking something is always allowed. Clearing the mark is up to the user.

### Remove secrets from agent sessions
Finds secrets in the files agents keep on disk, such as transcripts, logs, shell snapshots and caches, and replaces them with a placeholder. One module per agent, like the ecosystems.
- Shows what it found first. Skips sessions that are still running, since their files are being written.
- The files must stay valid, so a session can still be opened.
- Copies can remain in backups, Time Machine snapshots and with the provider. So the advice is always to replace the secret as well.

## More about known problems
All of this can be matched on the Mac, without sending package names away.
- **Used in attacks right now** (the first of these to build): the list of CISA (about 1,900 entries, 200 KB packed). A problem on it comes first in the open alerts, whatever its score.
- **Likely to be used:** the daily EPSS scores (3 MB for all CVE numbers). They sort what is left, and never hide anything.
- **No longer looked after:** npm marks versions as deprecated, PyPI and crates.io as withdrawn (yanked), and Rust's advisories name abandoned packages. Most of it is in what we already read.
- Not planned: services that must be asked about each package, since they learn what is used. Reports of GitHub that were reviewed are in OSV already.

## Notice bypasses and changes
- **A signature made with Touch ID for each change**, so the service has proof for a fingerprint as it has for the PIN.
- **Straight to an address:** look at the encrypted connections of package managers only, by program instead of by name. To try: finding `node` and `java` reliably, and the cost.
- **What came around us:** compare caches and lockfiles with the downloads we saw, from a first look on. Expect false alarms with private repositories and copied caches.
- **Settings that lead around us:** proxies in the settings of npm, pip and others, and in macOS.
- **A sign of life elsewhere:** the time, the number of entries and the last checksum of the history, sent to a place the person chooses. Root cannot take that back. Silence is an alert.
- **An agent that uses `sudo`:** from the log of macOS, linked to the agent by its process.
- **Endpoint Security** of Apple sees every start of a program and can guard our files. It needs a permission from Apple.
- **Feed the parsers random data**, and split the service into a part without rights and a small one with them.

## Post-quantum certificates
The key exchange is post-quantum already (X25519MLKEM768), so recorded traffic stays private. Our certificates use ECDSA P-384, which is fine until a quantum computer exists that can forge one while we are connecting.
- Tested on 2026-12-24 with an ML-DSA-65 certificate. Accepted by Node 26 and uv 0.14. Refused by Java 17, 21, 25 and 27, Cargo and the curl of macOS, so Gradle and Cargo would stop working.
- Offering both kinds does not help: while a tool also trusts the classic certificate, that is the one an attacker would forge.
- Try again when a new Java or macOS version comes out.
- Changing then is easy, since the certificate belongs to this Mac only. It is made again and trusted again.

## Errors that name the way out
When a version is refused, the error says which version to use instead, so a person or an agent can switch at once: "lodash 4.17.20 has a serious vulnerability. Use 4.17.21: published 5 years ago, no known problems."
- First choice: the closest newer version that passes everything, meaning old enough, no advisory, no malware. A version the user approved before counts as passing the age check.
- Prefer the same major version. If only a new major version is clean, say that it can break things.
- An older version is offered only if nothing newer passes, it has no known problems either, and it is close to the requested one.
- If nothing passes, say so and when the next version becomes old enough, instead of suggesting something weak.
- Needs the setting to refuse vulnerable versions, not only to warn. Critical ones are refused already, and high ones if you choose so.
- The same answer goes to `guardian` and the MCP server in a form that programs can read.
- Built only from our own words and version numbers. Text from a registry could carry instructions for an agent.
- To check: which tools show the text of a refusal. Gradle does. For the others, the agent needs to know to ask `guardian`.

## Virtual machines

Virtual machines that are not containers, such as Tart's, are left alone, and the app says so. Covering them would mean offering the certificate for each one.
