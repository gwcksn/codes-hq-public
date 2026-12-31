# Architecture

```
┌──────────────────────── codes-hq (GPUI) ────────────────────────┐
│  office view            terminal view            dialogs        │
│      │                        │                                 │
│      └──────── model: desks, agents, states ────────┘           │
│                  │                          │                   │
│           SessionBackend trait        state watcher             │
└──────────────────┼──────────────────────────┼───────────────────┘
                   │ unix socket              │ reads files
             herdr-core (hc)          ~/.local/state/codes-hq/agents/*.json
                   │ runs                      ▲ writes
              claude / cwork ── hooks ── codes-hq-hook
```

## Crates

| Crate | Job | May depend on |
|---|---|---|
| `crates/model` | Desks, agents, states, layout maths, saving. Pure Rust, no GPUI, no I/O except the save file | – |
| `crates/backend` | `SessionBackend`, the herdr-core client, a `FakeBackend` for `--demo` and tests | `model`, `sheprd-terminal` |
| `crates/hook` | The tiny `codes-hq-hook` program that Claude Code runs | `model` |
| `crates/app` | Binary `codes-hq`: window, office, terminal painter, dialogs | all |

Keep `model` heavily tested. It holds all the rules that are easy to get wrong.

## SessionBackend

```rust
pub trait SessionBackend: Send + Sync {
    fn start(&self, spec: StartSpec) -> Result<TerminalId>;   // cwd, argv, env, labels, size
    fn list(&self) -> Result<Vec<TerminalInfo>>;              // used at startup to re-attach
    fn attach(&self, id: &TerminalId, size: Size) -> Result<Attachment>; // bytes out, input + resize in
    fn end(&self, id: &TerminalId) -> Result<()>;
    fn events(&self) -> Receiver<BackendEvent>;               // Finished, Lost, Reconnected
}
```

A sketch, not a contract: adjust it in M1. Calls may block, so call them from a background thread and send results to the UI over a channel.

## herdr-core

The protocol is in `docs/reference/herdr-core-api.upstream.md`, and every method is in `herdr-core.openrpc.json`.

- **Socket:** `$XDG_RUNTIME_DIR/herdr-core/codes-hq.sock` (session `codes-hq`). `HC_SOCKET` overrides it.
- **Start it** if the socket doesn't answer: run `herdr-core server start --json` with `HC_SESSION=codes-hq`. It returns once the core is listening. Don't ship our own copy yet.
- **Connect:** newline JSON-RPC, then `hello {"framed": true}`. After the reply, every message is a frame: `[channel u32 LE][kind u8][len u32 LE][payload]`.
- **Start an agent:** `terminal.run`:

```json
{
  "argv": ["claude", "--settings", "/home/you/.local/state/codes-hq/hooks.json"],
  "cwd": "/home/you/Codes/bakery",
  "env": {"CODES_HQ_AGENT": "a7f3c2"},
  "labels": {"app": "codes-hq", "agent": "a7f3c2"},
  "no_parent": true,
  "size": {"cols": 100, "rows": 40}
}
```

- **Show it:** `terminal.attach {terminal, cols, rows, history: 2000}` returns a channel. DATA frames carry the program's raw output. Give CREDIT back as you consume it (a stream starts with 256 KiB). Send keys as DATA and size changes as RESIZE.
- **Only attach what is on screen.** Other agents keep running without a viewer. Detach with CLOSE.
- **Watch it:** `events.subscribe {labels: {"app": "codes-hq"}}`. Use `finished` and `lost`. After a `missed` notification or a reconnect, take the new snapshot and drop older events by `seq`.
- **End it:** `terminal.kill`, then `terminal.rm`.

`crates/sheprd-core-client` in Sheprd is a complete client of this protocol. It pulls in many other Sheprd crates, so write a small one of our own and use theirs as the reference.

## Terminal emulation and painting

- `sheprd-terminal` and `sheprd-protocol` as git dependencies pinned to revision `bcd4f446fd1afcf82475cf7637496d1f8570b908` of `github.com/sheprd-labs/sheprd`.
- One `Emulator` per attached agent: `feed(bytes)`, then `take_damage()` gives full frames or changed rows. `encode()` turns key, mouse and paste events into bytes.
- The painter draws cells with GPUI. Study `crates/sheprd-gpui/src/terminal_painter/` first: batch background runs, cache shaped glyph runs and repaint only changed rows.
- Feed emulators on a background thread. Wake the UI at most once per frame, however much output arrives.

## Agent states

### Who reports what

`crates/hook` builds `codes-hq-hook`. Claude Code runs it with the event JSON on stdin. It reads `CODES_HQ_AGENT` from the environment, and then writes `agents/<id>.json` through a temporary file and a rename, so readers never see half a file. It must finish in a few milliseconds, print nothing and always exit 0: a broken hook must never disturb Claude. One exception (E3, D37): for a yes/no `PermissionRequest` it records the question (`ask`, with a key of its start time and process id), lets go of the lock, then checks every 150 ms for `answers/<id>.json` with that key, prints the decision and exits. It gives up silently when the record's `ask` changes (answered in the terminal, a newer question, the agent ended) or after 590 s (its hook `timeout` is 600 s). The app writes the answer file off the UI thread.

The app watches the `agents/` folder (`notify` crate) and also reads it at startup. That is how states stay right after the app was closed.

herdr-core starts programs from the **login** environment, not the app's. So the app also passes `CODES_HQ_STATE_DIR` to every agent, and the hook writes there. Otherwise a different `XDG_STATE_HOME` or `CODES_HQ_HOME` would split the two.

`hooks.json` is written by the app at startup and passed with `--settings`, so the user's own Claude settings stay untouched. A template is in `docs/reference/hooks.template.json`.

**Check in M0:** that hooks inside a `--settings` file really run. The hooks docs show `--settings` only for turning hooks off. If it doesn't work, package the hooks as a local Claude Code plugin instead. Don't edit `~/.claude/settings.json`.

### Rules

| Event | New state |
|---|---|
| `SessionStart` | idle, unless already working (it also fires after a compaction) |
| `UserPromptSubmit` | working; keep the first line of the prompt as the task |
| `PostToolUse`, `PostToolUseFailure` | working, if it was "needs you" and this is the tool it asked about (or the event names no tool). Tools can run side by side |
| `PermissionRequest` | needs you; keep the tool name and command for the waiting bar |
| `Notification`: `permission_prompt`, `agent_needs_input`, `elicitation_dialog` | needs you |
| `Notification`: `idle_prompt` | idle, only if it was working. This cleans up after you interrupt Claude, when no `Stop` arrives |
| `Stop` | done |
| `StopFailure` | needs you, with the error as the text |
| `SessionEnd`, except reason `clear` or `resume` | no session (added in M1: the program is leaving, a moment before herdr-core's `finished`) |
| herdr-core `finished` | no session |
| You viewed a done agent and moved on | idle |
| You type in the terminal while it "needs you" | working for now; a new `PermissionRequest` sets it back |

- A hook that gives up waiting for the office removes its question from the record, so Yes and No disappear. One that passes on the office's answer sets the record to working: after a "no" no tool event would.
- The record keeps which question it waits on (`asking`: time, tool and what it touches). No hook reports a "no" typed in the terminal, so the app remembers the question it saw answered and doesn't show it again (`reread`).
- Ignore events with an `agent_id`: they come from a subagent. The exceptions are `PermissionRequest`, which still needs you, and the `PostToolUse` of the tool it asked about.
- Every write carries a timestamp. An older one never replaces a newer one.
- "Seen" and "typed" are decided by the app, so they're kept in the app's own state, not in the hook file.

Write this as one pure function, `fn next(state, event) -> state`, in `model`, with a test per row.

### OpenCode (E6, D38)

The plugin is `crates/model/opencode/index.js`. At every start the app writes it, with this build's hook path filled in, to `opencode-plugin/` in the state folder (`index.js` and `package.json`: OpenCode 2.5 only loads a folder). An OpenCode account starts as `<command> --standalone` with `OPENCODE_CONFIG_CONTENT={"plugin":["file://…/opencode-plugin"]}`, which OpenCode adds on top of the user's own config. The plugin uses OpenCode's v2 plugin shape (`export default {id, setup}`) and pipes Claude-shaped JSON to `codes-hq-hook`, stamped with `codes_hq_ms` (the time it saw the event) so events sent together still apply in order:

| OpenCode | Sent as |
|---|---|
| plugin start | `SessionStart` |
| `prompt` hook, `session.execution.started` | `UserPromptSubmit` (the prompt's first line; empty keeps the task) |
| `permission.asked` (`action`, `resources`) | `PermissionRequest`; `shell` → `Bash` with the command, `edit` / `write` → the file |
| `question.asked` | `Notification` `elicitation_dialog` |
| `permission.replied`, `question.replied`, `question.rejected` | `PostToolUse` |
| `session.execution.succeeded` | `Stop` |
| `session.execution.failed` | `StopFailure` with the error |
| `session.execution.interrupted` | `Notification` `idle_prompt` |

Only top-level sessions count (`ctx.session.get` has no `parentID`), except permission questions, like Claude's subagents. For a permission question the plugin keeps the hook running; when the hook prints the office's answer (D37), the plugin calls `ctx.permission.reply({sessionID, requestID, decision: "once" | "reject"})`. OpenCode's own prompt stays usable, and answering there sends `permission.replied`, which ends the hook's wait as for Claude.

An `opencode` that the agent itself runs (`opencode run …` in its shell, or the background service that starts) inherits `CODES_HQ_AGENT` and the plugin. The plugin does nothing there, or that run's turns would replace the agent's state: OpenCode sets `OPENCODE_SESSION_ID` for commands and `OPENCODE_TERMINAL` for shells it opens, and the app starts the agent with both empty.

An `other` account gets no hooks and no plugin. Its record stays idle from the start until herdr-core says `finished`.

## A second agent in its own copy

Add `--worktree <name>` to Claude's arguments, with a short unique name such as `bakery-2`. Claude Code creates the worktree and the branch itself. For a program without such a flag (OpenCode, D39) the app runs `git worktree add -b <name> .claude/worktrees/<name>` in the background and starts the program there, with the same `worktree` label. Only offer it when `git -C <folder> rev-parse` succeeds. Never delete a worktree from this app.

## A dev copy beside the installed app

`CODES_HQ_SESSION` names the herdr-core session (default `codes-hq`). `just dev` sets it to `codes-hq-dev` and `CODES_HQ_HOME` to `~/.local/share/codes-hq-dev`, and the window's app id becomes `codes-hq-dev` ("Codes HQ (dev)"). The dev copy then has its own office, agents, states and hooks file, and can't see or end the installed app's agents. Both apps can run at once. The app reads its folders with `Paths::for_app`, which ignores `CODES_HQ_STATE_DIR`: every agent's terminal has that variable (for the hook), so a dev copy or `codes-hq try` started from an agent's terminal used to write to the main app's state. Only the hook uses `Paths::from_env`.

## Terminals at a desk (D19)

Started by `agents::terminal_spec`: `[$SHELL]` for a shell, `[$SHELL, "-lc", command]` for a command, so the exit code herdr-core reports is the command's own. Labels: `app`, `terminal: <id>`, and `command` / `worktree` when set. No `account` label, so they are never taken for agents. Saved in `office.json` as the desk's `terminals`; at startup they are matched by the `terminal` label, and an unknown one gets its desk from its folder (a worktree belongs to the desk that holds it). Finished terminals stay listed with their exit code until **Close** ends them, but herdr-core refuses to attach one (`finished`), so the UI keeps every running command attached in the background (`Root::kept`). A terminal whose 7501 status says `claude-code` (`TerminalInfo::claude`, `BackendEvent::Claude`) gets a seat at its desk with that state (D36); `Shell::claude` holds it.

## Changes and Files (E1, E2)

Git runs as the `git` program (`app::git`), always off the UI thread, with `GIT_TERMINAL_PROMPT=0` so it never waits for a password. Its output is read by pure functions in `model::git` (status, numstat, diffs, the secret check), which are where the tests are. The app never passes `--no-verify` and never deletes a worktree. The status of the open desk's folder is read when Changes or Files opens, after each action, when an agent there finishes, and every 3 s while the desk's tabs are on screen and the window is shown. An open diff or file is read again when git's hashes, or the file's time or size, change. Lines are counted for the first 500 untracked files only. **Generate message** runs the account's own command through the login shell (`$SHELL -lc`) with `-p` and the staged diff on stdin, so it uses that account's login and never touches its config folder. Coloured code is D29: syntect + two-face, highlighted in the background and kept per file and look.

## Accounts

`~/.config/codes-hq/config.toml`, created on first run:

```toml
[accounts.claude]
label = "Personal account"
command = ["claude"]

# A second login (commented out in a new file). Gilang's is `cwork`, a
# script that sets CLAUDE_CONFIG_DIR; this works without the script:
# [accounts.work]
# label = "Work account"
# command = ["claude"]
# env = { CLAUDE_CONFIG_DIR = "/home/you/.claude-work" }
# outfit = "tie"      # "casual" or "tie" (D27); left out, accounts take turns

# Another program (D38). `program` is "claude" (left out), "opencode" or
# "other"; `enabled = false` hides it from new agents. Settings › Agents
# writes these with toml_edit, keeping comments (D40).
# [accounts.opencode]
# label = "OpenCode"
# program = "opencode"
# command = ["opencode"]

[terminal]
font = "Lilex"
size = 12
```

## What is saved

| File | Content |
|---|---|
| `~/.config/codes-hq/config.toml` | Accounts, terminal font, motion. Edited by hand, and by Settings › Agents (D40) |
| `~/.local/state/codes-hq/office.json` | Desks in order, last account, avatars, settings, divider position |
| `~/.local/state/codes-hq/agents/<id>.json` | Last reported state of each agent |
| `~/.local/state/codes-hq/hooks.json` | Generated |
| `~/.local/state/codes-hq/opencode-plugin/` | Generated: our OpenCode plugin (E6) |

At startup: load `office.json`, call `list()` for terminals with our label, match them to desks by agent id, then read the state files. A terminal without a desk gets its desk back from its folder (an agent in its own copy goes to the desk that holds the copy). `office.json` is written by its own thread (`app::saver`), in order; quitting waits for the last save.

## Speed targets

Measured on the Zenbook with a release build:

| What | Target |
|---|---|
| Start to first frame | under 300 ms |
| 11 animated agents, nothing printing | under 5% of one CPU core |
| 4 agents printing at full speed | no dropped frames in the office, key press to screen under 30 ms |
| Window hidden or on another workspace | no animation work at all |
| Memory after a day of use | under 300 MB resident (`ps -o rss= -C codes-hq`); GPU memory not counted |

Animations run at 15 fps in 3D and 2–6 fps in pixel, from one shared timer that repaints only the office. Don't call `request_animation_frame` all the time: it would redraw at the screen's full rate.
