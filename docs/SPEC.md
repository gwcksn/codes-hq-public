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

## 1b. Folded office (D21)

- The sidebar button left of "Codes HQ", or **Ctrl+Shift+O**, folds the office away. The same button (or shortcut) opens it again. It is remembered.
- Folded, the terminal takes the window and a **rail** (56 px, terminal chrome colour) sits on the left, top to bottom:
  - expand, **+** (Add project);
  - the desks as **1, 2, 3…** in office order (floors ignored). A dot shows the most urgent agent's state colour (§6) and a small square the lamp (§8a). The selected desk is highlighted. Hover: the project name and how it's doing. Click selects it (§7 focus).
  - the waiting list (§9, up to six): each face has a ring, orange (pulsing) for needs you, green for done, red `>_` for a stopped command. Hover gives the card's title and line; click opens it. With nobody waiting, a muted dot.
  - the settings gear.
- Under 900 px wide the rail is a **44 px strip on top** with the same parts in a row.
- Folded, the room isn't drawn and its clock stops. Notifications are unchanged.

## 2. Office header

- Title "Codes HQ", and under it "5 projects" ("1 project", "No projects yet").
- Counters: needs you, done, working, idle. Counters at zero are hidden. Clicking one jumps to the next agent in that state.
- **Add project** button and a settings gear.

## 3. First launch (`01-first-launch.png`)

An empty room with a coffee corner. A card says "Your office is empty" / "Add a project to give it a desk." with **Add project**. The terminal side says "Terminals open here once you add a project." The waiting bar is hidden.

## 4. Add projects (`02-add-projects.png`)

- A dialog listing the folders inside a place. The places are remembered parent folders, such as `~/Codes` and `~/Projects`, from `config.toml` or, when it names none, the usual ones that exist (D25). **Browse…** adds another place; **×** on a place forgets it.
- Tick one or more. Folders that already have a desk are ticked, disabled and say "Has a desk".
- The button reads "Add desk" or "Add 3 desks", and is disabled with nothing ticked.
- Hidden folders are left out. A place itself can't be ticked.
- Afterwards the first new desk is selected and its floor is shown.

## 5. Desks

- An empty desk shows its chair, a dark screen and a round **+**.
- **+** starts the desk's last account straight away. If it never had one, it opens the chooser.
- Clicking the desk anywhere else selects it and shows the chooser.
- The label shows the project name and one dot per agent. The selected desk has a yellow label and a dark outline on the floor.
- The floor and screen colour follow the most urgent agent: needs you > done > working > idle > no session.

### Chooser (right side, no session)

"Who should sit here?", the folder path, and a card per account in `config.toml` (`claude` first), e.g. `claude` (Personal account) and `cwork` (Work account). The last used one says "last used". Below them: "Only need a terminal? Run your shell or a command here, no agent needed." with **>_ Terminal** (D24, §8a). Last: "Done with this project? Your files stay where they are." with **Remove desk**.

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
- Tab strip: one tab per agent with its number and state, then **Add agent** (one agent), then terminal tabs and **+ Terminal** (§8a). **See both** (two agents) and **Agent + terminal** sit on the right.
- Below it: the **real terminal**. Claude Code draws its own prompt and permission questions there. The prototype's fake prompt box and "Run this command?" card only stand in for that. Do not build them.
- **End session** ends the program and keeps the desk. If agent 1 leaves while agent 2 is there, agent 2 becomes agent 1.
- Focus: clicking the terminal, or selecting a desk, puts the keyboard in the terminal.

## 8. Two agents, one project (`13-two-agents.png`)

- **Add agent** shows "Who should join bakery?" and asks where it should work:
  - **In its own copy** (default): a git worktree with its own branch.
  - **In the same folder**: both edit the same files.
- Then picking an account starts it.
- If the folder isn't a git repository, "In its own copy" is disabled and says why.
- The two agents sit side by side with number badges. The badge of the agent whose terminal is open is yellow.
- **See both** stacks both terminals (side by side when the terminal is below the office).
- Two is the limit.

## 8a. Terminals at a desk (D19)

- **+ Terminal** in the tab strip opens "New terminal at bakery". A desk with no agent has it too, on its "Who should sit here?" screen (D24). It asks:
  - **Where**, only when an agent works in its own copy: the main folder (default) or that agent's copy.
  - **Run**: empty opens your shell (`$SHELL`); a command, such as `flutter run`, runs through your login shell.
- **Enter** or **Open** starts it; **Esc** or **Cancel** goes back.
- Each terminal gets a tab after the agents': `>_`, the command (or "Terminal"), how it's doing, and **×**. At most three per desk; they never take an agent's seat.
- A terminal isn't an agent: no character, no hooks, no agent states. What it shows comes only from herdr-core: running, or ended with an exit code.
  - A command shows **Running**, **Finished** (exit 0) or **Stopped · exit N** (anything else).
  - A shell you leave with `exit` closes its tab.
- The pane's title row shows the command, its folder, its state, **Run again** (a command that ended) and **Close**.
- **Close** or **×** ends the program and closes the tab. Nothing else ends a terminal: closing the app keeps it running.
- **The desk lamp:** a light on the desk's label. Green while a command runs there, red once one stopped. Shells don't light it.
- A stopped command also gets a red card in the waiting bar ("orbit: flutter run stopped", "Exit code 1."), and a desktop notification when the window isn't focused. It stays until you **Run again** or **Close** it.
- **Agent + terminal** (when a desk has both) shows the open agent and the open terminal together: agent on top, terminal below (side by side when the terminal is below the office). It replaces See both while on.
- Running commands stay attached in the background, even when their tab isn't open: herdr-core can't show a terminal once it has ended, so this keeps the last output readable.
- **A desk with terminals and no agent** (D24) shows its tabs (**+ Add agent** first, then the terminals) and the open terminal. The header is only the desk's name and "No agent · 1 terminal". The character stays away and the desk looks empty in the office; only the lamp shows what runs. Closing the last terminal brings back "Who should sit here?". Adding an agent later doesn't touch the terminals.
- **Remove desk** asks you to close the desk's terminals first.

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

A row lights up on hover. Clicking an item selects that agent, switches floor and scrolls to it. With nothing waiting it shows one row, `> Nobody is waiting for you` with a block cursor. Notifications keep the long title ("bakery agent 2 needs you").

## 10. Office size

**3D:** an isometric room gets wider whichever way it grows, so the room stays close to square and then a new floor opens.

| Desks on the floor | Grid (one cell is the coffee corner) |
|---|---|
| up to 3 | 2×2 |
| 4–5 | 3×2 |
| 6–8 | 3×3 |
| 9–11 | 4×3 |

- Setting **Desks per floor**: 5, 8 (default) or 11.
- With more than one floor, a floor list appears top left, highest floor on top, with orange and green dots for agents that need you or are done.
- Two round buttons: zoom to this desk, show the whole office.

**Pixel:** setting **Columns**: Auto (default), 2, 3, 4 or 5. The room grows downward and scrolls. Auto picks the number of columns that shows the desks biggest.

Where there is a free cell, a dashed tile with **+** adds a project.

## 11. Settings (`07-settings-3d.png`, `08-settings-pixel.png`)

1. **Office style:** 3D or pixel art. Switches at once and never touches sessions.
2. **Office theme (D20):** **Auto** (follows Omarchy's light or dark theme and switches with it), **Evening** or **Night**. The whole window changes, terminal included; sessions and the terminal's contents don't.
3. **Avatar:** the default for agents without their own.
4. **Desks per floor** in 3D, or **Columns** in pixel.
5. **Sounds (D26):** On or Off.

All settings are saved.

## 12. Avatars (`09-change-avatar.png`)

- **Robot**, **Ginger cat** and **Pink owl**.
- The face in the terminal header opens "Change avatar" for that agent. **Use for everyone** makes it the default and clears individual choices.
- A desk remembers its avatars after a session ends.

## 13. Not in the prototype, but needed

- A desktop notification when an agent needs you or is done and the window isn't focused. Clicking it opens that agent.
- A sound (D26), only when a state changes: a message sound when an agent needs you or an error sound when a command stops (unless that pane is on screen in the focused window), and a "complete" chime when an agent is done (only when the window isn't focused). Several at once make one sound, the most urgent. None in the demo.
- If a project folder is gone: the desk stays, its label is struck through, and the only action is **Remove desk**.
- If herdr-core isn't installed or can't start: a full-window message with the install command and **Try again**.
- If an agent's program crashes or exits by itself, the desk goes back to "No session".

## 14. Later, not now

Agents talking to each other, **Open in browser** for a terminal that serves a local port, choosing a floor per project, moving desks by hand, more than two agents, other agents such as Codex and OpenCode, remote machines.
