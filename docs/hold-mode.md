# Plan: hold a download until you decide

A plan from 2026-12-27. Step 1 is in a pull request of its own.

## What it does

A new setting, **Ask before refusing**: off (as installed), or 1 to 15 minutes. Switched on, it starts at 1 minute. When it is on, a download that would be
refused, but that you could allow, is kept open instead. You get a notification.

- **Allow:** the download goes on. The install that was running succeeds, without a second run.
- **Keep waiting**, or the time runs out: it is refused, with the same message as today.

## What is held

| Refusal | Held |
|---|---|
| Too new, or no publish date | Yes |
| Not signed | Yes |
| Signed with a new key | No. It can mean a takeover, and deserves a look without a countdown. |
| Known critical problem | No, for the same reason |
| Malware, a changed file, plain http, Never allow | No. Malware can't be allowed at all. |

## No notification, no hold

A download is held only while you can be told about it: the app runs, is connected to the service and may show
notifications. Otherwise it is refused at once, and Settings says why nothing is held. The same while the screen is
locked.

- The menu bar window lists what is held, with the time left, to allow several with one confirmation.
- One notification for each held version, with a sound. From the fourth one on, one that sums up. Today only the first
  three waiting versions get a notification.
- A notification can be silenced by a Focus. Whether we can see that has to be checked.

## How it works

1. The refusal is decided in `guardian-proxy/src/engine.rs` (`hand_over`). A new rule of its own, `hold.rs`, is asked
   before the 403 goes out.
2. The version goes on the list of approvals at once, with its deadline, so that the app can notify.
3. The open answer of the registry is dropped, because it would time out. The request waits for a decision, the
   deadline, or the tool to hang up.
4. After an approval the request runs again from the start, with every check.
5. All requests for one version share one hold. At most 50 requests are held at once; more are refused at once.

The setting is `hold_minutes` (0, or 1 to 15). Changing it needs no confirmation, since nothing comes through without an
approval, which still needs one. A download that was held and then allowed counts as allowed, and the history says how
long it was held.

## The limit: tools give up

Measured on 2026-12-27 in the test VM, with default settings, against a server that answered late. Each tool tries
again after it hangs up, and every try joins the same hold.

| Tool | One wait | Gives up after about |
|---|---|---|
| Gradle 9.9 | 30 seconds | 62 seconds |
| pip 26.3 | 15 seconds | 100 seconds |
| uv 0.13 | 30 seconds | 130 seconds |
| Cargo 1.100 | 30 seconds | 130 seconds |
| npm 11 | 5 minutes | 16 minutes |
| Maven 3.10 | over 15 minutes | not measured, documented as 30 minutes |

So **at 1 minute every tool gets its file** without a change. Gradle has only about 2 seconds to spare. At 5 and 15
minutes, all but npm and Maven give up before the time is over. With their timeout raised to 330 seconds, uv, Cargo and
Gradle got the file after 5 minutes. Maven got it after 15 minutes without a change.

Three ways to deal with it:

- **Raise the tool's own timeout (chosen)** to a little above the hold time. Mirror mode already writes tool settings.
  In certificate mode it is a change to your files, so This Mac offers it and you apply it. Needed above 1 minute, and
  for Gradle to have room at 1 minute.
- **Send the file very slowly to keep the connection open.** Rejected: parts of a package that nobody allowed reach the
  disk, and a refusal could no longer say why.
- **Accept it.** A hold then lasts as long as the tool waits. An approval that comes later counts for the next run.

Coding agents also cut off long commands, often after a few minutes. The approval then counts for their next run.

## Where a hold can't help

A version that is too new is left out of package listings. A tool that reads the listing first never asks for the file,
so there is nothing to hold.

| What you run | Held |
|---|---|
| Gradle or Maven with a fixed version | Yes |
| `npm ci` and other installs from a lockfile, `uv sync` | Yes, to be verified |
| `pip install name==new`, `cargo build` with `Cargo.lock` | Only with step 3 |
| `npm install name@new` | No |
| A version range | No. The tool takes an older version, as today. |

Homebrew, RubyGems and Swift are not looked at yet.

## Steps

0. **Measure**, in the test VM. Done, see above.
1. Hold at the file: the rule, the setting, the notification and the time left in the menu bar window. Each ecosystem
   module says how long its tools wait.
2. Raise the tool timeouts.
3. For PyPI and Cargo, mark a too-new version as withdrawn ("yanked") instead of leaving it out. Both tools still take a
   withdrawn version that is asked for exactly, and then ask for the file.

## Decided on 2026-12-27

- A new signing key and a known critical problem are refused at once.
- Guardian Shield may raise tool timeouts, as a fix that you apply.
- The hold time starts at 1 minute.
