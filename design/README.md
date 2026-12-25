# Guardian Shield design

The app itself is the design reference: run the preview (`npm run dev -- --mode preview` in `app/`) to see every screen with made-up data.

## Decisions

| Decision | Reason |
|---|---|
| Overview shows one lane per ecosystem for the last 24 hours | The first question is "what is happening?" |
| The menu bar window asks about one package at a time | One quick decision is easier than a list |
| The age line (just published to 7 days) appears wherever a package waits | It explains the wait without text |
| "Allow this version" is the primary action | The narrowest exception should be the easiest |
| Malware can never be approved | Shown with what to do instead |
| "Keep waiting" ends the reminder, not the wait | The package stays listed under Approvals |
| Trusting and allowing everything ask twice | They have no end or cover everything, so a warning comes before the confirmation |
| Filters are lists, not rows of buttons | They still fit with twenty ecosystems or a hundred projects |
| Pause stops only the age wait, for 15 minutes | Known malware stays blocked, and critical problems too if you block those |
| Turning off all protection is in Settings, under Danger | Needs typed words and a confirmation, and shows everywhere while off |
| A registry mirror is set once per registry in Settings | Applies to every project and container, without changing them |
| Agents can ask for approval, never give it | Same limit in the CLI and MCP |

## Screens

Overview, Approvals, Packages (filter by project, ecosystem and state, search, details at the side), Advisories (search in all stored reports), Projects, Statistics (7 days, 30 days, year), This Mac, Secrets, Agents, Settings. Also the menu bar window, first run and notifications.

## Rules

- Accent means primary action, current place, or now. Waiting uses the warning colour, malware the error colour. Everything that simply works stays neutral.
- Serif only for titles and large figures. Monospace only for commands and file contents.
- Frosted glass only on what floats above content (menu bar window, dialogs, the details panel, filter lists, chart hints) and behind the sidebar. Never behind text that people read for long. Solid when macOS is set to reduce transparency.
- Light, dark or like macOS, chosen in Settings.
- Motion: 120, 220 and 360 ms. Reduced motion is respected.
- Say what happened and what to do next, in plain words. "Waiting", not "quarantined".
- Every file change is previewed first.

## Icons

A shield with a tower inside. The tower stands for the guard: it is there only while everything is checked and waits as usual.

| Menu bar | Means |
|---|---|
| Shield with tower | On |
| Shield with tower and a dot | A package waits for an answer. The icon in the Dock shows how many |
| Shield with pause bars | The wait is paused. Known malware is still blocked |
| Empty shield, struck through | Protection is off, or the service is not running |

- Off wins over waiting, waiting over paused.
- Menu bar icons are one colour, so macOS adapts them to the menu bar, which follows the wallpaper and not only the theme. States differ by shape, never by colour alone.
- The app icon is `app/src-tauri/icons/AppIcon.icon`. Edit it with Icon Composer. macOS draws the light, dark, clear and tinted looks from it.
- After changing a drawing, run `swift scripts/icons.swift`. It also fills `design/icons`: the six looks at 1024 px, and `GuardianShield.icns` with all sizes from 16 to 1024 px for disk images
- The website and the banner use the same icon, at 128 px, as `site/icon-light.png` and `site/icon-dark.png` (and 180 px as `site/apple-touch-icon.png`). After a new icon: `sips -Z 128 design/icons/app-icon-light.png --out site/icon-light.png`, the same for dark, then `python3 -I scripts/hero.py`.
- The app icon has three layers, from back to front: shield with tower, battlements, shade. The shield and the tower are one, as Icon Composer stretches a gradient over each layer and an edge would show between them. The shade makes the soft fold at the top of the shield and fades out below

## Before release

- Test with VoiceOver and large text in the real app.

## Motion and accent

- Motion says where you went, what you chose or where a thing came from. It never loops, never has to finish before something can be read, and there is none with reduced motion.
- A highlight glides to the chosen item in the sidebar, in every segmented control (`lib/Seg.svelte`) and between the accent colors. It shows what is set, not what was clicked: a choice that was cancelled stays where it was. When only the layout changes, it jumps.
- A new screen fades up and starts at the top. New data on the same screen never moves it.
- The details panel and dialogs slide or scale in, and leave faster than they came. Chart bars grow the first time they are shown.
- Only transform and opacity move. The two exceptions cost next to nothing: the highlight also changes its width, and the dimming behind a panel fades its color.
- In every drop-down list you can just type. The list filters at once, names that start with the text come first, and Enter takes the marked one. Escape clears the text, then closes.
- Accent color is chosen in Settings: Orange (default), Teal, Blue, Violet, Plum or Graphite. Each has its own light and dark values, with button and accent text at 4.5:1 or more. No green, amber or red, as those carry a meaning.
- Paused has its own icon, a shield with pause bars in the waiting color. Offline shows an empty shield in that color, never the check.

## Closing and quitting

- ⌘W and ⌘Q close the windows and leave the menu bar icon, so questions and notifications still arrive. ⌥⌘Q, "Quit" behind a right click on the icon, and quitting from the Dock end the app.
- The service and the network extension are not part of the app. They go on protecting without it, and the menu says so.
- A left click on the icon opens the small window. A right click opens a plain menu: how things are, open, what waits, pause or resume, a few screens, quit.

## Severity and "not relevant"

- Six levels, worst first: malware, critical, high, medium, low, not rated. `lib/text.ts` holds the order, `lib/Level.svelte` draws the tag.
- Malware and critical are solid red with a sign (stop, warning triangle). High is soft red, medium amber, low green, not rated grey. The word always stays, so green never reads as "all fine". The accent is never used.
- "3 to fix" takes the look of its worst problem. Tooltip and screen reader say the split, and the project shows it in words above the list.
- Projects sort by "Last active" or "Most severe": the number of each level is compared from the worst down, then the last activity. A project sorts by its worst folder. The choice is remembered.
- One advisory of a package can be marked "not relevant" for a project, with a reason. It covers every version, and the project's worktrees and scratch folders. It leaves the list and the counts, can be taken back, and is never offered for malware.
- It is marked in the details panel only. A row of "Known problems" is one button with its tag at the right edge, and no action of its own.
- Opened from a project, the panel knows the project and the report: the report is tinted and scrolled to, "Not relevant…" asks why right there, and "Undo" takes it back. The summary counts what is left, and says so calmly when nothing is. The prompt for an agent leaves marked reports out.
- Opened from elsewhere, it uses the one project that has the version, asks which one if there are several, and offers nothing if none is known.
- Escape closes the question first, then the panel.
- A long project list scrolls past the chosen project, which stays in place. In a narrow window the list scrolls by itself above it.

## Repositories

- A section in Settings, only there when the app found repositories besides the public ones. One row each: address, where it is used, state and one action.
- "Not checked" is neutral, since it is a fine decision. "Refused, no https" is red, one that was allowed without https is amber.
- A server that this Mac doesn't trust can't be checked. That is said before macOS asks for a password, and nothing changes.
- The Overview names unchecked ones until the person has seen the list. After that it stays quiet.
- Checking more never asks for a fingerprint, but macOS asks before it trusts the certificate. Stopping, allowing http and skipping the wait do ask.
- "Require https" is on by default, under Packages. Turning it off takes a typed confirmation.

## Signatures and the list of what is never allowed

- "Only signed packages" is one switch for all kinds, with a list behind it for exceptions. It stays off until someone turns it on.
- A version without a signature says "Not signed", one with an unknown key "New key". Both are amber, since a person decides. A wrong signature is red and can't be allowed.
- "Allow without a signature" and "Always trust" are separate: the first keeps the wait.
- "Never allow" in Settings has a name or everything below a scope or group. Adding needs no confirmation, removing does. It wins over everything else. Approvals and the details panel offer it for one package.

## Mirrors

- A section in Settings. While no mirror is set it is one line that says packages come from the public registries, and opens the list of registries. Most people never need it.
- One form per registry, inline. The address has to be HTTPS. Sign-in is none, a token, or user name and password.
- A saved token or password is never shown. It is kept by default, but only for the same server and user name.
- Going back to the public registry warns first: a private package's name could be taken there by anyone.
- A mirror that doesn't work is still saved, with a warning at its row. Downloads fail until it works, and never fall back to the public registry.

## First run

- On a Mac without the service, the whole window is a short sequence, one decision per step: what it does, background service and certificate, network extension, tools, extras, done. Later the Setup screen does repairs, updates and tools.
- The step comes from the real state, so closing the app or a visit to System Settings goes on at the right place. Only the fact that the first run began is remembered.
- "Not now" is offered for everything that protection does not need. The corner says "Not protected yet" until it is.
- A failed or cancelled prompt keeps the step and says what to do.
- Each step is a component in `app/src/lib/start/` that says when it is done and whether it can be left. Each extra decides whether it is offered. `screens/Start.svelte` only knows the list.
- In the preview, `?start=welcome|service|extension|tools|extras|done` opens a step and `&fail=…` a failure, see `lib/start/sample.ts`.

## This Mac

- The title is one sentence for the worst finding: easy to get, could be safer, could not be checked, or set up well. "Set up well" also says what was looked at.
- Findings, worst first. Weak and bad ones say why it matters and what to do. Good ones are one quiet line. What could not be checked has a grey question mark and never counts as good.
- For one setting of a package manager, **Apply fix** shows the lines, changes them and checks again. It is offered only where the check is known to be good afterwards. The wait before new versions is the one from Settings. After a person allows a version early, a sheet shows the command or lines for each tool that has a wait of its own. Nothing is recommended for uv, since its limit changes every lockfile. Everything else the person changes, and can copy the command or line. The settings of sudo are only edited with `sudo visudo`, which checks them first.
- Agents never see the results about administrator rights. Those about macOS and the package managers they can ask for.
- Only the first finding and those that are not safe are open. The others open with a click. Good ones are grouped by area.
- It checks again when the window gets the focus, so coming back from Terminal shows the result.
- A new check needs nothing here. Steps for its fix go in `lib/mac/guides.ts`, the title sentences of a new group in `lib/mac/areas.ts`.

## Secrets

- Nothing is read before someone asks once. Only that fact, the chosen password manager and the ids marked as not a secret are remembered. Findings are dropped with the screen.
- The title counts the secrets that any program can read. "Nothing found" never covers files that could not be read.
- Findings are listed by file, `.env` files by project folder, worst first. The steps stand beside the list, as in Projects.
- The person does every step. The app changes nothing and does not look again on its own when the window gets the focus, so steps don't vanish while they are followed.
- What a new look no longer finds stays until removed by hand, since replacing the old secret comes last.
- Never the secret itself on screen, and no prompt for an agent. Agents can't ask for this list.
- A source that is listed in its own way has a rule in `lib/secrets/list.ts`.

## Removing the app

- In Settings under Danger, and in the setup screen if the service doesn't run. Needs a typed word, a confirmation, and an administrator.
- Until the administrator agrees, cancelling puts everything back. After that it never stops halfway.
- The last page names what macOS did not let go of, and how to remove it by hand. It never says that all is gone if it isn't.
- In the preview, type "remove" in Settings. `?state=left` shows what can be left.
