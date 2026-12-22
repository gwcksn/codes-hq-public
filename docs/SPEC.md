# Spec

Sizes are logical pixels at 1440×900 unless noted. Exact values live in `design/prototype/project/Hq.dc.html`. Pictures are in `design/previews/`.

## Words

| Word | Meaning |
|---|---|
| Project | A folder on disk |
| Desk | A project that was added to the office |
| Agent | One Claude Code session at a desk. A desk has 0, 1 or 2 |
| Account | How an agent is started, from `config.toml`: a new config has `claude`; Gilang's also has `cwork` (work) |
| Floor | A page of desks in the 3D office |

## 1. Window

- Two parts: **office** left, **terminal** right. A 10 px divider resizes them. The terminal starts at 38% and can go from 26% to 64%.
- Under 900 px wide, the terminal moves **below** the office (`06-half-tile.png`). This is the normal case for a half-screen Hyprland tile.
- No custom title bar and no window buttons. Hyprland owns the frame.

## 1b. Folded office (D21, D44)

- The office folds in two steps: **office → list → rail**. The sidebar button left of "Codes HQ", or **Ctrl+Shift+O**, folds the open office into the list. In the list or the rail, Ctrl+Shift+O opens the office again. The step you're on is remembered.
- The **list** (240 px, terminal chrome colour) sits on the left, top to bottom:
  - the sidebar button (narrow to the rail), "Codes HQ", **+** (Add project), and the office button (show the office);
  - "Desks" and, with more than one floor, a **By floor** toggle. On, each floor's name heads its desks; off, the desks are one list in office order. It is remembered.
  - each desk: its number, name, lamp (§8a) and the most urgent state's dot (§6). The selected desk is highlighted; click selects it (§7 focus). Under it, a step in, its agents and any Claude started in its terminals (D36): face in a ring of its state's colour (needs you pulses), "1 claude" / "2 cwork", and its state word. The agent on screen is highlighted. Click opens it; a yes/no question opens its card (E3) to the right of the list.
  - the settings gear.
- At the list's bottom, above the gear, the waiting lines (§9, D22) stay in sight, in the terminal's colours. Each wraps to fit: face, name and state, then the question and its buttons (Yes / No, Open, Show all) under it.
- Folded to the **rail** (the list's sidebar button), the terminal takes the window and a **rail** (56 px, terminal chrome colour) sits on the left, top to bottom:
  - expand (back to the list), **+** (Add project);
  - the desks as **1, 2, 3…** in office order (floors ignored). A dot shows the most urgent agent's state colour (§6) and a small square the lamp (§8a). The selected desk is highlighted. Hover: the project name and how it's doing. Click selects it (§7 focus).
  - the waiting list (§9, up to six): each face has a ring, orange (pulsing) for needs you, green for done, red `>_` for a stopped command. Hover gives the card's title and line; click opens it. With nobody waiting, a muted dot.
  - the settings gear.
- Under 900 px wide there's no room for the list: the sidebar button and Ctrl+Shift+O fold the office straight into the rail, shown as a **44 px strip on top** with the same parts in a row. Its expand button opens the office.
- Folded either way, the room isn't drawn and its clock stops. Notifications are unchanged.

## 2. Office header

- Title "Codes HQ", and under it "5 projects" ("1 project", "No projects yet").
- Counters: needs you, done, working, idle. Counters at zero are hidden. Clicking one jumps to the next agent in that state.
- **Add project** button and a settings gear.

## 3. First launch (`01-first-launch.png`)

An empty room with a coffee corner. A card says "Your office is empty" / "Add a project to give it a desk." with **Add project**. The terminal side says "Terminals open here once you add a project." The waiting bar is hidden.

## 4. Add project (D35)

- **Add project** (or Ctrl+Shift+A) opens the desktop's folder picker, like "Open Folder" in VS Code. One or more folders can be picked; there is no dialog of our own (`02-add-projects.png` shows the old one).
- Each folder picked gets an empty desk on the open floor, or the next floor with room, or a new floor (D31).
- A folder that already has a desk gets no second one; its desk is selected.
- Afterwards the first new desk is selected and its floor is shown. Cancelling changes nothing.
- If the picker can't open (no xdg portal), a notice says so.

## 5. Desks

- An empty desk shows its chair, a dark screen and a round **+**.
- **+** starts the desk's last account straight away. If it never had one, it opens the chooser.
- Clicking the desk anywhere else selects it and shows the chooser.
- The label shows the project name and one dot per agent. The selected desk has a yellow label and a dark outline on the floor.
- The floor and screen colour follow the most urgent agent: needs you > done > working > idle > no session.

### Chooser (right side, no session)

"Who should sit here?", the folder path, and a card per account in `config.toml` (`claude` first), e.g. `claude` (Personal account) and `cwork` (Work account). The last used one says "last used". Below them: "Only need a terminal? Run your shell or a command here, no agent needed." with **>_ Terminal** (D24, §8a). Last: "Done with this project? Your files stay where they are." with **Change folder** and **Remove desk**. Change folder opens the folder picker for one folder; the desk keeps its place, avatars and last account, and neither folder is touched. A folder that already has a desk is refused.

## 6. Agent states

| State | Character | Floor (3D and pixel) | Screen | Bubble |
|---|---|---|---|---|
| No session | nobody | `#CBE0DB` | `#2A2440` | – |
| Idle | drinks coffee | `#A6DFD3` | `#B9AEDB` | – |
| Working | types, code symbols float up | `#A9CBFF` | `#4E90FF` | – |
| Needs you | waves | `#FFC48A` | `#FFA04D` | "Needs you" |
| Done | jumps with confetti | `#C5EB92` | `#B7E86A` | "Done!" |

- **Done** stays until you have seen it: you select the agent, then move to another one. Then it becomes idle.
- Account look (D27): each account's `outfit` in `config.toml`. **Tie** wears a collar and tie (the robot also has a purple visor); **casual** wears teal (the robot also has a blue visor). Left out, accounts take turns in name order, so `claude` is casual and `cwork` wears the tie. The header chip and agent badges use the same teal or purple.

## 7. Terminal (right side)

- Header: the agent's face with a pencil badge, project name, state, account, **End session**.
- Tab row (D47): one tab per agent with its number, account and state dot, then the terminal tabs (§8a), and a muted **Starting…** while an agent starts. On the right: **+**, the **Agent + terminal** icon (a desk with both), **Files** and **Changes** (§8b).
- **+** opens a menu: **Terminal** (Ctrl+Shift+T), then **Start an agent** with every account turned on, numbered. A click or its number starts it at once; Esc or a click outside closes the menu, and no key typed while it is open reaches the terminal. At nine agents (D41) or three terminals those rows are muted and give the limit. A desk whose folder is gone has no **+**.
- Below it: the **real terminal**. Claude Code draws its own prompt and permission questions there. The prototype's fake prompt box and "Run this command?" card only stand in for that. Do not build them.
- **End session** ends the program and keeps the desk. If agent 1 leaves while agent 2 is there, agent 2 becomes agent 1.
- Focus: clicking the terminal, or selecting a desk, puts the keyboard in the terminal.

## 8. Two agents, one project (`13-two-agents.png`)

- **+** in the tab row starts another agent (§7). The menu's **New worktree** switch says where it works; it shows once the desk has an agent:
  - **On** (default): a git worktree with its own branch.
  - **Off**: the same folder, so both edit the same files.
- If the folder isn't a git repository, the switch is replaced by "not a git repository", and the agent works in the same folder.
- When it has started, its tab opens, also if Files, Changes or a terminal was open.
- The two agents sit side by side with number badges. The badge of the agent whose terminal is open is yellow. From a third agent on, a **+N** badge follows agent 2's number; clicking it opens agent 3, and it turns yellow while agent 3 or later is open (D41).
- One agent's terminal shows at a time; switch with the tabs or Ctrl+Shift+1…9 (D47).
- Two is the limit.

## 8a. Terminals at a desk (D19)

- **+ › Terminal** in the tab row, or Ctrl+Shift+T, opens your shell (`$SHELL`) at once in a new tab, with nothing to fill in (D43). A desk with no agent has it too, on its "Who should sit here?" screen (D24). It opens in the open agent's own copy if that agent has one, else in the desk folder.
- Terminals that run a command only come from **Open in editor** (Files), and from command terminals saved before D43. Only they light the lamp, get the stopped card and offer **Run again** (below).
- Each terminal gets a tab after the agents': `>_`, the command (or "Terminal"), how it's doing, and **×**. At most three per desk; they never take an agent's seat.
- A terminal isn't an agent: no hooks, no agent states. What it shows comes only from herdr-core: running, or ended with an exit code.
- **Claude started by hand in a terminal (D36):** while Claude Code runs in one of a desk's terminals (you typed `claude` in the shell), a character sits at the desk for it, after the desk's agents (two at most), with the default avatar in the casual outfit. Its state is Claude's own status report through herdr-core: working, idle, done, or "blocked" as needs you. It counts in the header, the desk's colour, the waiting bar and the alerts like an agent; done becomes idle once you've looked, and clicking it opens that terminal's tab. Meanwhile the tab and the pane's title row say `>_ claude Done ●` (its state and dot, like an agent tab) instead of "Terminal", and the waiting bar says "bakery · claude". When Claude exits (or is killed) the character leaves and the shell stays. Without hooks there is no "needs you" detail line.
  - A command shows **Running**, **Finished** (exit 0) or **Stopped · exit N** (anything else).
  - A shell you leave with `exit` closes its tab.
- The pane's title row shows the command, its folder, its state, **Run again** (a command that ended) and **Close**.
- **Close** or **×** ends the program and closes the tab. Nothing else ends a terminal: closing the app keeps it running.
- **The desk lamp:** a light on the desk's label. Green while a command runs there, red once one stopped. Shells don't light it.
- A stopped command also gets a red card in the waiting bar ("orbit: flutter run stopped", "Exit code 1."), and a desktop notification when the window isn't focused. It stays until you **Run again** or **Close** it.
- **Agent + terminal** (when a desk has both) shows the open agent and the open terminal together: agent on top, terminal below (side by side when the terminal is below the office).
- Running commands stay attached in the background, even when their tab isn't open: herdr-core can't show a terminal once it has ended, so this keeps the last output readable.
- **A desk with terminals and no agent** (D24) shows its terminal tabs, **+** and the open terminal. The header is only the desk's name and "No agent · 1 terminal". The character stays away and the desk looks empty in the office; only the lamp shows what runs. Closing the last terminal brings back "Who should sit here?". Adding an agent later doesn't touch the terminals.
- **Remove desk** and **Change folder** ask you to close the desk's terminals first.

## 8b. Changes and Files (E1, E2; D28, D29)

- The desk's tab row gets **Changes N** (the number of changed files, then **↑N** while N commits aren't pushed) and **Files**, at the right end. Changes shows only for a git repository; Files for any folder. Picking one replaces the terminal panel; picking an agent or terminal tab brings it back.
- Both show the folder of the agent tab picked last: its own copy if it has one, else the desk folder. In the desk folder, `.claude/worktrees/` is left out.
- **Changes** (`E1Changes`, `E1Diff`):
  - At the top: **Commit to <branch>**, **Generate message**, the message field (Enter is a new line, Ctrl+Enter commits), then **Commit N files** and **Push**. Commit needs a message and something staged; Push needs commits that aren't pushed yet.
  - **Staged** and **Changes** lists: name, dim folder, `+added −removed`, the letter (M, A, D, R, ?) and **−** / **+**. **Unstage all** and **Stage all** on the headers. Clicking a file shows its diff.
  - **Not pushed N**, below them: each commit's message, short id and age, newest first (the first 50, then "and N more"), and the remote branch it goes to. A branch that was never pushed lists the commits no remote has. It's what git last knew of the remote; the app never fetches. Nothing shows without a remote or on a detached HEAD.
  - The diff: a header per hunk (the function git names), old and new line numbers, green and red lines, coloured code. Below the lists in a narrow panel, beside them in a wide one.
  - **Secrets** (`E1Secret`): a staged file that looks like it holds secrets (`.env`, keys, `PASSWORD=` …) gets a red card, "<file> looks like it holds secrets", with **Unstage <file>** and **Commit anyway**. Commit waits for one of them. Its values show as dots in the diff.
  - **Generate message** asks the account that works at the desk (the picked agent's; for a desk with no agent, the first account) to write a message from the staged diff. It shows "Writing…" and fills the field; it never commits by itself.
  - Git runs in the background with "Committing…" / "Pushing…". If it fails, the notice bar shows git's message. Git's own hooks run as usual.
- **Files** (`E2Files`, `E2Wide`, `E2Evening`):
  - A folder tree on the left (git's files, ignored ones left out until **Show ignored** above the tree is on; they are dimmed, and an ignored folder is read when you open it); changed files are coloured with their letter.
  - On the right: tabs for open files (up to 8), the code with line numbers and coloured bars where it changed, and a footer: language, number of lines, **Read only**, **Open in editor**.
  - **Open in editor** opens a terminal tab at the desk running `$EDITOR` (or `nvim`) on the file.
  - A file over 2 MB says "Too big to show"; a binary one says "Binary file".
- Colours follow Evening and Night (D20).

## 9. Waiting bar

Under the office (D22): agents that need you first, then commands that stopped, then agents that are done, at most four. It reads like terminal output in the terminal's font (Lilex 13), written straight on the sky's lowest band so it blends with the office (no edge, no box), one row per item:

```
> [face] kite Needs you · Run npm test?
> [face] recipes Done
```

- `>` in muted text, then the face in a ring of its state colour, the same as the rail (§1b): orange and pulsing for needs you, green for done, a red `>_` for a stopped command;
- who, bold: "kite", "bakery · agent 2", "orbit · flutter run";
- a state word in its colour: **Needs you**, **Done** or **Stopped** (darker in Evening so it reads on the peach sky);
- after "·", in muted text, what it wants to run or the task, cut short.

- **Answer from the office (E3, D37):** a permission question with a yes/no answer (a command, a file edit, a fetch) gets buttons after its line. A short one (one line, at most 60 characters) reads `· Run npm test?` with **Yes** (orange) and **No**. A longer one gets **Show all** first: the line becomes `· Run this?` and the whole command shows in a dark card under it, with **Yes, run it** and **No**; Yes is never offered for a command you haven't seen whole. Yes allows it this once; No tells Claude "Declined from Codes HQ." Any other question (Claude asking you something, a plan to approve, an error) gets **Open**, which opens the desk. Answering in the terminal still works and wins if it comes first.
- In the folded rail, a face with such a question opens a card beside it (320 px): "kite needs you", "Run this command?", the whole command, **Yes, run it**, **No** and **Open desk**. A click outside closes it. Other faces open the desk as before.

A row lights up on hover. Clicking an item selects that agent, switches floor and scrolls to it. With nothing waiting it shows one row, `> Nobody is waiting for you` with a block cursor. Notifications keep the long title ("bakery agent 2 needs you").

## 10. Office size

**3D:** an isometric room gets wider whichever way it grows, so the room stays close to square. Each floor (§10a) is its own room, at most 11 desks.

| Desks on the floor | Grid (one cell is the coffee corner) |
|---|---|
| up to 3 | 2×2 |
| 4–5 | 3×2 |
| 6–8 | 3×3 |
| 9–11 | 4×3 |

- Two round buttons: zoom to this desk, show the whole office.

**Pixel:** each floor is its own room. Setting **Columns**: Auto (default), 2, 3, 4 or 5. The room grows downward and scrolls. Auto picks the number of columns that shows the desks biggest.

## 10a. Floors (E11, D31; `E11Floors` … `E11Pixel`)

- Floors are yours to name and order, for example Work, Freelance, Personal. A new office has one, "Floor 1"; an office from before keeps its floors as "Floor 1", "Floor 2", … the way they were filled.
- **The building** (D34), always there once you have a desk: a little building in the office's wall and trim colours, one storey per floor, floor 1 at the bottom above a lobby with a door. Each storey shows the floor's name, one window per desk (lit while an agent runs there) and a lamp for the most urgent agent there (orange needs you, green done, blue working). The open floor has a lighter wall and a yellow bar on the left. Clicking a storey shows that floor; the gear on the roof opens Manage floors. In 3D it stands over the room's top-left corner; in pixel art it stands above the room, with square edges and Jersey 10 names. The E11 previews show the older list and tabs.
- **Manage floors** (also from Settings) is a page in place of the office, like Settings, drawn as the building cut open. On top, a dashed storey: **+ Build a floor**, **New floor name** and **Build**; an empty name makes "Floor N". Under the roof, one storey per floor, last floor first: its number, its name (renamed in place), its number of desks, ↑ ↓ to move it up or down the building, × to remove it, and its desks as doors. "A floor has room for 11 desks." **←** or Esc closes it, back to Settings if it was opened from there.
  - Clicking a desk asks where it goes: the other floors, a full one greyed out.
  - **Removing a floor never removes a desk.** An empty floor goes at once. One with desks asks "Remove Freelance? Move its 2 desks to:" the other floors (one without room greyed out) or **Keep floor**. The last floor can't be removed.
- **Under the desk's name,** after its state: its floor with ▾. The menu "Move this desk to" lists the floors (✓ on its own, full ones greyed out) and Manage floors.
- **Add project** puts new desks on the open floor, or the first with room (D35); folders that don't fit go to the next floor with room, or a new floor. Move a desk from its header afterwards.
- **An empty floor** shows "Work is empty", "Add a project here, or move a desk from another floor.", with **Add project** and **Move a desk** (which opens Manage floors).
- **The folded rail** (D21) lists each floor's desks under its name, numbered straight through.
- Moving or renaming never touches a session or a folder.

Where there is a free cell, a dashed tile with **+** adds a project.

## 11. Settings (`07-settings-3d.png`, `08-settings-pixel.png`)

A page in place of the office (D33); the terminal stays on the right. The gear, the rail's gear or **Ctrl+Shift+,** opens it; **←** or **Esc** closes it. If the office is folded, the page shows while it is open and the rail comes back after. The previews show the old modal; the options are the same, grouped as **Office** (style, theme, avatar, floors, life, columns) and **Alerts** (sounds), and sized like the office header.

1. **Office style:** 3D or pixel art. Switches at once and never touches sessions.
2. **Office theme (D20):** **Auto** (follows Omarchy's light or dark theme and switches with it), **Evening** or **Night**. The whole window changes, terminal included; sessions and the terminal's contents don't.
3. **Avatar:** the default for agents without their own.
4. **Floors:** how many, and **Manage floors** (§10a).
5. **Life (E9):** On or Off. On, idle agents leave their desks (D32); Off keeps everyone seated. With `motion = "reduced"` in `config.toml` they stay seated either way, and the note says so. In pixel art **Columns** comes after it.
6. **Sounds (D26):** On or Off.

All settings are saved.

## 12. Avatars (`09-change-avatar.png`)

- **Robot**, **Ginger cat**, **Pink owl** and **Grey raccoon** (D42). Agents on an OpenCode account get the raccoon unless they have their own.
- The face in the terminal header opens "Change avatar" for that agent. **Use for everyone** makes it the default and clears individual choices.
- A desk remembers its avatars after a session ends.

## 13. Not in the prototype, but needed

- A desktop notification when an agent needs you or is done and the window isn't focused. Clicking it opens that agent.
- A sound (D26), only when a state changes: a message sound when an agent needs you or an error sound when a command stops (unless that pane is on screen in the focused window), and a "complete" chime when an agent is done (only when the window isn't focused). Several at once make one sound, the most urgent. None in the demo.
- If a project folder is gone: the desk stays, its label is struck through, and the only actions are **Change folder** and **Remove desk**.
- If herdr-core isn't installed or can't start: a full-window message with the install command and **Try again**.
- If an agent's program crashes or exits by itself, the desk goes back to "No session".

## 14. Later, not now

Agents talking to each other, **Open in browser** for a terminal that serves a local port, choosing a floor per project, moving desks by hand, other agents such as Codex and OpenCode, remote machines.
