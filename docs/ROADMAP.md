# Roadmap

Each milestone ends with something running on the Zenbook in Hyprland. Tick items and add notes as you go.

## M0: the speed test
Prove the risky parts before building anything nice. Throwaway code is fine; the M0 spike is not part of the released code.

- [x] Install herdr-core: `curl -fsSL https://releases.herdr.dev/core/install.sh | sh`, then `HC_SESSION=codes-hq hc run --bg --name test bash` and `hc ls`. (0.1.23 was already installed.)
- [x] A cargo workspace with pinned `gpui-pre` and `gpui-pre-platform`. Write the Arch packages it needs into the README.
- [x] One window: on the left 11 animated 3D agents from `assets/`, on the right one real terminal through herdr-core running `claude`. (In the M0 spike. Gilang ran `claude` in it; herdr-core saw it as `claude-code`, status idle. While using it: keypress to screen 1.8–2.0 ms median, worst 13.7 ms, office steady at 15 fps.)
- [ ] Type in it, resize it, paste into it, scroll it. Close the window, open it again, and the session is still there. (Re-attach after closing works, and typing and Ctrl+C are confirmed by hand. Resize, Ctrl+Shift+V paste and wheel scroll are coded but not tried by hand yet. They get a full test in M2.)
- [x] Check that hooks passed with `--settings` run, and that `CODES_HQ_AGENT` reaches them.
- [x] Run `type cwork` and find out what `cwork` is. (A script that sets `CLAUDE_CONFIG_DIR=~/.claude-work` and runs `claude`; herdr-core finds it on the login PATH.)
- [x] Does Claude Code report its own status to herdr-core? Look at `status` in `hc get` while it works. If it does, note it in `docs/reference/README.md`. The hooks stay the plan. (Yes, through OSC 7501.)
- [x] **Done when:** with `yes` running in the terminal, the agents still animate smoothly and typing feels instant. Write the measured numbers here.
  - Nothing printing (release build, window visible): 11 agents at a steady 15.0 fps (max gap 67 ms) using **2.6% of one core**. Keypress to screen **1.7–2.0 ms median**, worst 13.7 ms. Sprite sheets load in 100–170 ms off the UI thread.
  - With `yes` (2026-12-10): **9–13 MB/s** arriving. The office stayed at **14.5–15.5 fps**, with a max frame gap of 75–85 ms (67 ms is perfect) and no visible stutter. The terminal painted about 26 times/s at under 2 ms per paint. Ctrl+C reached the screen in 5.2 ms and stopped output straight away. Gilang: "stop straight away, and the animation keep smooth."
  - For M2: during a flood the terminal paints only about 26/s, not 60. It's probably the reader holding the emulator lock while feeding big chunks. Feed in smaller slices, or swap buffers, when the real painter is built.
- **Notes:** M0 was a throwaway spike. Learned: `gpui-pre-platform` needs `features = ["wayland"]`, or GPUI runs headless with no error. Sprite pixels must be BGRA with straight alpha. See `docs/reference/README.md`.
- **If it fails:** stop and tell Gilang. Plan B is Electron + PixiJS with the same herdr-core and hooks.

## M1: foundations
- [x] Crates `model`, `backend`, `hook`, `app`. Clippy and tests in a `justfile`. (`just` itself isn't installed: `sudo pacman -S just`. The plain cargo commands work without it.)
- [x] `SessionBackend`, the herdr-core client (framed mode, credit, reconnect) and `FakeBackend`. Live tests against a real core in `crates/backend/tests/hc_live.rs` (`just test-live`): run/attach/type/finish, survive the app closing, reconnect after the core restarts.
- [x] `codes-hq-hook`, the hooks file, the state watcher and `next(state, event)` with a test for every row of the table. The hook takes about 1.2 ms per event, process start included.
- [x] Saving and loading `office.json` and `config.toml`.
- [x] **Done when:** a command-line test starts Claude in a folder and prints idle → working → needs you → working → done while you use it with `hc attach`.
  - 2026-12-10, `codes-hq try ~/Projects/codes-hq`, used by Gilang through `hc attach`: `idle` (0.6 s after start) → `working` → `needs you  AskUserQuestion` → `working` → `done` → `no session (exited 0)`. herdr-core's terminal was removed afterwards, and the desk stayed in `office.json`.
- **Notes:** "needs you" fired for a question Claude asked (AskUserQuestion goes through PermissionRequest), not only for a command. Auto mode approves Bash by itself, so expect fewer "needs you" there. The window comes in M2/M3; `try` is the only way to run things until then.

## M2: the terminal
- [x] Emulator and painter: colours, bold, italic, underline, wide characters, cursor, selection, copy, paste, scrollback, links, mouse.
- [x] Keys: everything Claude Code uses, including Shift+Enter, Ctrl+C, Esc, arrows and Ctrl+R.
- [x] Header, state, account, End session.
- [x] **Done when:** Gilang can do an hour of real work in it without going back to his normal terminal.
- Notes: checked in `--demo`, then in real use with Claude on Hyprland (Gilang: "so far I am happy"). The office side is a desk list until M3.

## M3: the 3D office
- [x] Room, tiles, agents, labels and bubbles per `RENDERING.md`, for every grid size.
- [x] Click, hover and selection. Fit and zoom to desk.
- [x] Live states for the robot avatar.
- [x] **Done when:** the app next to `design/previews/03-small-office.png` looks the same, and states change within half a second.
- Notes: checked with `--demo` (seeded with the desks and states of `03-small-office.png`) and with real Claude on Hyprland (Gilang: "its good"). Floors are drawn (slabs below, the selected desk's floor is shown) but switching floors is M5. The Add project button, settings gear and the dashed "add project" tile come with M4/M7. Missing-folder strike-through moves to M4.

## M4: projects and accounts
- [x] First launch, Add projects with places and Browse, the chooser, last used account, Remove desk.
- [x] The resizable divider and the stacked layout under 900 px.
- [x] Re-attach everything at startup. Missing folders and a missing herdr-core (SPEC §13).
- [x] **Done when:** from an empty office, three real projects run at once, and they come back after closing the app.
- Notes: checked on Hyprland with a fresh test office: first launch, Add projects, three real Claudes (codes-hq and two other projects, one on cwork) came back with their terminals and the divider position after closing and reopening. Not tried by hand: the stacked layout under 900 px, a folder going missing, and the herdr-core-missing screen (testing it means stopping herdr-core and the agents in it). Only terminals with an `account` label are adopted, so test shells in the session are left alone.

## M5: never miss an agent
- [x] Waiting bar, header counters and desktop notifications.
- [x] Floors, with the dots, and jumping across them.
- [x] **Done when:** with 12 desks on 2 floors, every "needs you" is one click away.
- Notes: checked with `--demo-big` (12 desks, 2 floors, waiting agents on both) on Hyprland: the waiting bar, counters and floor list each reach every "needs you" in one click (Gilang: "i think m5 is done"). Notifications go through `notify-send` (mako) only when the window isn't focused, and Open selects the agent; they don't fire in the demo.

## M6: two agents
- [x] Add agent, own copy or same folder, tabs, See both, number badges.
- [x] **Done when:** two agents finish two tasks in one repository without touching each other's files.
- Notes: checked on Hyprland in a real project (Personal + Work): agent 2 started with `--worktree <project>-<id>`, its edit stayed in `.claude/worktrees/<project>-<id>` on branch `worktree-<project>-<id>`, and agent 1's stayed in the main folder. The first try ran both in the main folder: the git check is now repeated just before the start, off the UI thread, and the second agent's command is logged to stderr. The demo seats a second agent at bakery (preview 13). The app never deletes a worktree.

## M7: pixel office, avatars and settings
- [x] The pixel renderer with sharp scaling, columns and scrolling.
- [x] Settings, Change avatar, Use for everyone.
  - Notes (2026-12-11, D33): Settings is now a page on the office side instead of a modal, sized like the office header; the terminal stays in view. The room's clock stops while Settings or Floors covers it.
- [x] **Done when:** switching style in the middle of a task changes nothing in the terminal, and all 13 previews match.
- Notes: checked on Hyprland (Gilang: "done. all good"): switching 3D ↔ pixel while an agent worked left the terminal untouched; Settings, Change avatar and the pixel room compared with previews 05, 07–09 and 11. Pixel art is enlarged by a whole number of device pixels on a background thread (`assets::PixelRoom/PixelSheet/PixelTile`); the room background is one cached picture. The add tile's "Add project" words are drawn by GPUI, as in the prototype (the reference script has the bare tile). Images are cached per scale and never dropped; fine for now, revisit in M8 if memory grows.

## M8: daily driver
- [x] Meet every speed target in `ARCHITECTURE.md`. No work while hidden.
- [x] Keyboard shortcuts. Suggest a set that doesn't clash with Hyprland or Claude Code, and ask Gilang.
- [x] A release build, an icon of our own, a `.desktop` file and `just install`.
- [ ] Memory under 300 MB after a day of use (target added 2026-12-11, after the picture cache fix). Check it near the end of the week.
- [ ] **Done when:** it has been Gilang's main way to run agents for a week.
- Notes: first frame after 94–118 ms (`CODES_HQ_TIMING=1`). With 12 desks in 3D the app uses about 5% of a core; on a workspace that isn't shown it used 0 CPU ticks in 10 s (GPUI's window visibility, from Wayland's `suspended` state, stops the office clock). The clock runs at 15 fps in 3D and 6 fps in pixel. "Key press to screen under 30 ms with 4 agents printing" was not measured with a tool; it felt instant on Hyprland. Shortcuts are D17. `just install` puts the app and hook in `~/.local/bin`, assets in `~/.local/share/codes-hq/assets` (or `CODES_HQ_ASSETS`), plus the icon and `codes-hq.desktop`; `just uninstall` removes them and nothing else. The week of daily use starts when Gilang installs it.


## Later: enhancements Gilang asked for
- [x] Make the terminal panel look like herdr desktop (D18): herdr's colours, panes, tabs and status bar; Lilex 12 and IBM Plex Sans everywhere, at the terminal side's sizes.
- [x] Terminals at a desk (D19): **+ Terminal** (a shell or a command, in the main folder or an agent's copy), the desk lamp and a waiting card when a command stops, **Agent + terminal** side by side.
  - Notes: checked against real herdr-core (`hc_live`: a finished command keeps exit code 3 and stays listed, but can't be attached). Clicked through on Hyprland (2026-12-10): the form, tabs, Agent + terminal split and Close in `--demo-big`; with real herdr-core in the dev window, `sleep 3; exit 3` went Running → Stopped · exit 3 with a red lamp and a waiting-bar line, Run again restarted it, Close cleared all three. No shortcut for terminals yet.
- [x] Fold the office into a rail like herdr's sidebar (D21): desks as numbers with state dots and lamps, the waiting list as faces, a strip on top under 900 px. Ctrl+Shift+O.
  - Notes: checked with `--demo` in the dev window on Hyprland (screenshots of the rail, the 800 px strip, and expanding again; toggled with Hyprland's `send_shortcut`). Clicked through in `--demo-big` (2026-12-10): desks and faces select, tooltips name the desk or say what the agent wants, the desk list scrolls in a short window with the faces and gear pinned. Rail tooltips open right of the rail (below the strip) so they don't cover the next desk. After a wheel scroll a tooltip keeps the old name until the mouse moves (GPUI). The prototype doesn't have the rail.
- [x] Fold in two steps, list then rail (D44): a herdr-like list of desks with their agents nested, a By floor toggle, the waiting lines at the bottom of the list, Ctrl+Shift+O from either fold opens the office.
  - Notes: checked with `--demo-big` in the dev window on Hyprland (2026-12-14): Ctrl+Shift+O office → list → office (screenshots), and at 800 px office ⇄ strip with no list step (read from the saved `office_fold`, since a window on a hidden workspace stops redrawing after a resize). Not clicked by hand yet: the list's narrow and office buttons, the rail's expand to the list, By floor off, an agent row's question card.
- [x] Waiting bar as terminal lines (D22): `> [face] kite Needs you` in Lilex, ring faces matching the rail.
  - Notes: checked with `--demo` in Night and Evening in the dev window (screenshots). The demo's agents have no task line, so cutting long lines short wasn't seen. The office header's counter chips are still the old pastel look.
- [x] No "add project" tile in the pixel office (D23): the header's Add project button (and the rail's +) is the only way in; the 3D room keeps its dashed tile.
- [x] Terminal at an empty desk (D24): **>_ Terminal** on "Who should sit here?", the desk then shows its terminal with a name-only header.
- [x] Alert sounds like herdr (D26): needs you, done and a stopped command, from the system sound theme; Sounds On/Off in Settings.
  - Notes: clippy and tests pass; the three sounds play through `canberra-gtk-play` on the laptop. Not hand-tested with a live agent in the dev window yet.
- [ ] **Open in browser:** when a terminal's program listens on a local port, show "Open localhost:3000". Needs finding the port in the background (the system's list of listening sockets for that program). Gilang, 2026-12-10: save for later.
- [x] A shorter tab row (D47): tabs, one **+** menu, Files and Changes; See both removed.
- [ ] **Free splits** (next, Gilang 2026-12-22): right-click a pane for Rename, Split right, Split down, Zoom and Close pane, as in herdr desktop. A split opens a new shell beside or below, any number of times. Needs a layout tree per desk and a higher limit than three terminals; replaces **Agent + terminal**.
- [ ] **Read replies aloud:** when an agent reaches Done, speak its final answer in one shared voice. The text comes from the Stop hook's `last_assistant_message` (never the screen), stored as `reply` on `AgentRecord` and cleared on the next prompt. Cleaned before speaking: code blocks become "I put some code in the terminal.", markdown cut, about 600 characters at a sentence end. One voice at a time, a new reply replaces the old; typing in that terminal, End session, Ctrl+Shift+. or the setting stops it. **Read replies aloud** On/Off under Alerts, off by default; no sound in the demo. Voice: Piper (`piper-tts` from AUR `piper-tts-bin`, voice `en_US-lessac-medium`; `extra/piper` is a mouse tool, not this), falling back to `espeak-ng`; `say` on macOS. A `crates/app/src/speech.rs` thread like `sound.rs` owns the player process. Needs a D row when built. Gilang, 2026-12-17: save for later.
- [x] Office themes, Evening and Night (D20): Auto follows Omarchy's light/dark mode live, or force one in Settings. Night has stars, a moon and a lit pendant lamp over each desk; Evening is a dusk sky with a light terminal. `--theme=evening|night` opens the window in one.
  - Notes: checked with `--demo` and `--demo-big` in 3D and pixel on Hyprland (screenshots of both looks). Release build with 12 desks: Evening 5 % of a core, Night 6 %. Auto followed a live Omarchy theme change to a light theme on Hyprland (Gilang: "nice!"). The Settings row was clicked through (2026-12-10): Evening and Auto switch live, the whole window included. The dialog shifts when the row's description changes length. Rail tooltips are off while a dialog is open, so none stays over the backdrop. `tools/compose_reference.py` and the prototype still only know the old light look.
