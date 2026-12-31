# Noticing attacks by watching secret files and agent settings

The first part is built: watching who opens secret files. It is off until a person turns it on, and it refuses nothing. The rest of this page is still a plan.

## Goal

Tell the person when a program does something that looks like an attack: reading secrets it has no reason to read, starting an AI agent with its safety checks off, or changing what an agent or shell runs next.

## Signals

| Signal | Needs | State |
|---|---|---|
| A read or change of a secret file by a program that has no reason to | Endpoint Security | Built, watching only |
| A change to agent settings or shell profiles | Endpoint Security | Built as far as they are in the watch list; LaunchAgents and hooks are not yet |
| A read of a decoy secret | A decoy file of ours | Planned |
| An AI agent started by an install script, with permission checks off | Endpoint Security | Planned |
| Refusing the read | Endpoint Security, `AUTH_OPEN` | Planned |

## Parts

- **The watcher** (`macos/Watch`) is the only part that uses Endpoint Security. It is a bundle of its own, `Guardian Watch.app`, since only a bundle can carry the provisioning profile with Apple's permission. It inverts muting for target paths, so it receives opens of the watched places only. It also hears of each program start and exit, to know the parents of a process that is gone before it can be asked. It prints one line of JSON for each open and decides nothing.
- **The service** (`crates/guardiand/src/watch.rs`) starts it as root while watching is on, and stops it otherwise. The watcher ends when the service does.
- **The watch list** is the files and folders that the secret scan knows (`guardian_secrets::places()`), in each person's home folder. Project files such as `.env` are not in it.
- **The sorting** (`crates/guardian-watch`) is pure and tested on its own.

The installer copies the watcher next to the service and checks its signature like the other programs.

## Releases don't have it yet

The permission is granted for development only. A build signed for development has the watcher and runs on registered Macs. The release build leaves it out, and the app says so. Distribution with Developer ID has to be granted by Apple, and then needs a provisioning profile for `com.mikepenz.guardianshield.security` in the release workflow.

## Who may read what

A name proves nothing: any program can be called `op`, and can write any developer into its signature. So the watcher checks the certificate (`macos/Watch/Proof.swift`): Apple has to vouch for the team and identifier over exactly the code that runs. It counts as sealed only if, on top, no code can be put into it: hardened runtime, no leave to be debugged, and no entitlement to load libraries named in the environment. The `node` of nodejs.org fails that last part.

Each open gets one of three levels (`judge` in `crates/guardian-watch`):

| Level | When | What happens |
|---|---|---|
| Expected | The program is one that uses this kind of file (`readers.rs`), or macOS indexing, a backup or Guardian Shield itself | Nothing is listed |
| Not usual | Any other program | Listed. The model may be asked |
| Alert | A secret opened by a program in a temporary, download or package folder, from inside an installed package or with a library loaded into it. Or another program in the place of an accepted one | Listed and notified |

### Accepting a program

Two buttons on an entry, both with a confirmation (`accept.rs`):

- "This is fine" stops listing that program for that file, for reading or for writing.
- "Approve program" stops listing it for every file with secrets, reading and writing.

Either holds on to what the program is, not to its name. Another program at the same place is an alert.

| Program | Held by | So |
|---|---|---|
| Sealed and signed by a developer | Team and identifier | Updates stay accepted |
| Anything else | The fingerprint of its code | A changed file in its place is an alert, so your own build is told again after each rebuild |
| Part of macOS, a shell, interpreter or download tool | Not offered | Anything can run it |
| Run from inside an installed package, or with a library loaded into it | Not offered | It is not the program as it was meant |

A program that is not sealed can have code slipped into it. The watcher notices the usual way, `DYLD_INSERT_LIBRARIES` at the start, but not every way, and not libraries that the program loads from folders others can write to. Proof also says which program ran, not why: an attacker can run the real `op` or `gh auth token`.

A few folders are built in as a program's own, for a proven program only, such as the one 1Password keeps in `~/.ssh`.

The list of readers only keeps the list quiet. A program that names itself like a known tool and lies in a normal folder passes, so it must not become the basis for refusing or allowing anything.

## A second opinion from a model

Off until a person turns it on and enters their own OpenRouter key. The model is Guardian 1 Decider (`perplexity/guardian-1-decider`), in `decider.rs`.

- It is asked once about each new program and file at the level "not usual", at most 200 times a day.
- It can raise that to an alert, from a probability of 0.7. It can never lower a level or silence an alert, since an attacker controls much of what it reads.
- It returns a probability and no reason. The app shows our own facts, and the probability.
- The request asks OpenRouter to use only providers that don't keep or train on the data (`data_collection: deny`).

Sent:

| Field | Example |
|---|---|
| Kind of secret | `AWS` |
| Access | `read` |
| Program's file name | `node` |
| Kind of folder it is in | `installed software` |
| Who signed it, as a category | `a registered developer` |
| File names of the programs that started it | `sh`, `npm` |
| Whether it works inside an installed package | `true` |

Never file contents, paths, the team or signing id. A program or script that you built yourself can have a name that says what you work on.

## Limits

- A program with administrator rights can turn this off.
- A program that reads through an allowed tool (`aws configure export-credentials`, `ssh-add -L`) is only seen by the start of that tool.
- Interpreters are judged by their own name. Any `node` script may read `.npmrc` unnoticed, unless it runs inside an installed package or from a temporary folder. Tools written in Python, such as the AWS and Azure tools from Homebrew, show as "not usual".
- Secrets in memory, the environment or the keychain are not files and are not seen.
- macOS can drop events when too many arrive.

## To find out

1. How many opens of watched files happen in a normal day, and by which programs. The list of readers and the levels are a first guess until then.
2. Whether macOS asks for Full Disk Access for the watcher on a Mac with System Integrity Protection on. The test VM has it off. The app has a button to the setting for this case.
3. How well the model separates labelled examples, what threshold fits, and how long it takes to answer. No request with a real key has been made yet.
