# Guardian Shield design

Open `spike/index.html` in a browser. It needs no build or server. All data is made up.

## Decisions

| Decision | Reason |
|---|---|
| Overview shows one lane per ecosystem for the last 24 hours | The first question is "what is happening?" |
| The menu bar window asks about one package at a time | One quick decision is easier than a list |
| The age line (just published to 7 days) appears wherever a package waits | It explains the wait without text |
| "Allow this version" is the primary action | The narrowest exception should be the easiest |
| Malware can never be approved | Shown with what to do instead |
| "Keep waiting" ends the reminder, not the wait | The package stays listed under Approvals |
| Trusting and allowing everything ask twice | They have no end or cover everything, so a warning comes before Touch ID |
| Filters are lists, not rows of buttons | They still fit with twenty ecosystems or a hundred projects |
| Pause stops only the age wait, for 15 minutes | Known malware stays blocked |
| Turning off all protection is in Settings, under Danger | Needs typed words and Touch ID, and shows everywhere while off |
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
- The app icon has three layers, from back to front: shield with tower, battlements, shade. The shield and the tower are one, as Icon Composer stretches a gradient over each layer and an edge would show between them. The shade makes the soft fold at the top of the shield and fades out below

## Before release

- Add the licence texts for the Inter and Playfair Display fonts (SIL Open Font License).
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
- A long project list scrolls past the chosen project, which stays in place. In a narrow window the list scrolls by itself above it.
