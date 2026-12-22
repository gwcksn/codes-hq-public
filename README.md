# Codes HQ

Your coding agents, at their desks. Codes HQ is a desktop app for Linux and macOS that shows your Claude Code sessions as characters in an office. A project folder is a **desk**, a running Claude Code session is an **agent** sitting at it, and you can see at a glance who is working, who is done and who needs you. The agent's real terminal is right beside the office.

**Website: [gwcksn.github.io/codes-hq-public](https://gwcksn.github.io/codes-hq-public/)**

![The 3D office](docs/screenshots/office-3d.png)
![The pixel office](docs/screenshots/office-pixel.png)

> **Linux (Wayland) and macOS.** Codes HQ is built and used daily on Arch (Hyprland). Other Wayland desktops should work but aren't tested yet. It also builds as a Mac app ([macOS](#macos)), newer and less tried than Linux. There is no X11 or Windows build.

## What it does

- **Live states.** Every agent shows Idle, Working, Needs you or Done, reported by Claude Code's own hooks, never guessed from screen text.
- **Never miss an agent.** A waiting list, counters, desktop notifications and sounds. `Ctrl+Shift+N` jumps to the next agent that needs you.
- **Answer from the office.** Yes or No to a permission question right on the waiting line. A long command is shown in full first.
- **Check the work.** Changes (stage, diff, commit, push, a generated message) and Files (a read-only code browser) sit next to the agent.
- **Floors you name.** Group desks into floors such as Work and Freelance, shown as a little building with a lamp for the most urgent agent.
- **Fold the office away.** A sidebar lists every desk with its agents and their states, grouped by floor if you like, with who's waiting at the bottom. Fold it once more into a narrow rail.
- **A real terminal.** Fast enough for a day's work: colours, mouse, links, scrollback, copy and paste, and every key Claude Code uses.
- **Agents outlive the window.** Sessions run in [herdr-core](https://herdr.dev), so closing Codes HQ never stops an agent. Open it again and everyone is still at their desk. Only **End session** ends one.
- **Two agents at one desk.** The second one can work in its own git worktree, so the two never touch each other's files.
- **Terminals at a desk.** Run a dev server or a shell next to the agent. A desk lamp turns red when the command stops.
- **A living office.** Idle agents get coffee, water the plants, nap and chat, then hurry back when work arrives.
- **Two styles, three themes.** An isometric 3D office or pixel art, light, evening or night (night can follow Omarchy's light/dark mode). Several original avatars.
- **Several accounts.** Start agents with a personal or a work login, or any other command, set in one config file.

## Requirements

On a Mac, see [macOS](#macos) instead.

- Linux with a **Wayland** compositor and **Vulkan** (GPUI draws with the GPU)
- [**herdr-core**](https://herdr.dev) 0.1.23 or newer (`hc`), which keeps the terminals alive
- [**Claude Code**](https://claude.com/claude-code) (`claude` on your PATH)
- Rust (1.99 or newer) to build it
- Optional: `notify-send` (libnotify) for notifications, `canberra-gtk-play` or `pw-play` with a freedesktop sound theme for sounds

On Arch:

```bash
sudo pacman -S --needed rust base-devel git just wayland libxkbcommon vulkan-icd-loader
sudo pacman -S --needed vulkan-intel      # or vulkan-radeon / nvidia-utils for your GPU
sudo pacman -S --needed libnotify libcanberra sound-theme-freedesktop   # optional
curl -fsSL https://releases.herdr.dev/core/install.sh | sh
```

## Install

```bash
git clone https://github.com/gwcksn/codes-hq-public codes-hq
cd codes-hq
just install
```

This builds a release and puts `codes-hq` and its hook `codes-hq-hook` in `~/.local/bin`, the art in `~/.local/share/codes-hq/assets`, and an icon and launcher entry so it shows up in your app launcher. `just uninstall` removes exactly those files. It never touches your office, your agents or your projects.

Without `just`:

```bash
cargo build --release -p codes-hq -p codes-hq-hook   # the app needs its hook next to it
./target/release/codes-hq
```

## macOS

Codes HQ also builds as a Mac app. It has been built and run on Apple Silicon; it is newer and less tried than the Linux app.

You need:

- macOS 13 or newer
- Xcode's command line tools (full Xcode isn't needed)
- [**herdr-core**](https://herdr.dev) 0.1.23 or newer (`hc`)
- [**Claude Code**](https://claude.com/claude-code) (`claude` on your PATH)
- Rust (1.99 or newer) to build it

Get the tools:

```bash
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
curl -fsSL https://releases.herdr.dev/core/install.sh | sh
```

Build and install:

```bash
git clone https://github.com/gwcksn/codes-hq-public codes-hq
cd codes-hq
./packaging/macos/make-app.sh --install   # or: just mac-install
```

This builds `CodesHQ.app`, signed for your own Mac only, and puts it in `~/Applications`, so Spotlight and Launchpad find it as **Codes HQ**. `just mac-uninstall` removes it, and never touches your office, agents or projects.

Opened from Finder or Spotlight, the app takes `PATH` from your login shell, so `claude` and `hc` are found wherever your terminal finds them. On a Mac, notifications and sounds use the system's own, and clicking a notification doesn't open its agent yet.

## First run

Start **Codes HQ** from the launcher, or run `codes-hq [folder]`. Click **Add project** and pick one or more folders to give them desks, then pick a desk and start an agent.

To look around without starting real agents:

```bash
codes-hq --demo        # a small office with fake agents
codes-hq --demo-big    # twelve desks on two floors
```

## Shortcuts

All are `Ctrl+Shift`, so they don't clash with Claude Code or your shell:

| Keys | Does |
|---|---|
| `Ctrl+Shift+N` | Next agent that needs you |
| `Ctrl+Shift+↑` / `↓` | Previous / next desk |
| `Ctrl+Shift+1` / `2` | Agent 1 or 2 at this desk |
| `Ctrl+Shift+T` | New terminal at this desk |
| `Ctrl+Shift+A` | Add project |
| `Ctrl+Shift+O` | Fold the office into a sidebar, or open it again |
| `Ctrl+Shift+,` | Settings |
| `Ctrl+Shift+C` / `V` | Copy / paste in the terminal |

## Configuration

`~/.config/codes-hq/config.toml` is created on first run. Edit it by hand and restart the app.

Each **account** is one way to start Claude Code. With more than one, a new agent asks which to use. For a second login, give it its own config folder:

```toml
[accounts.claude]
label = "Personal account"
command = ["claude"]

[accounts.work]
label = "Work account"
command = ["claude"]
env = { CLAUDE_CONFIG_DIR = "/home/you/.claude-work" }
outfit = "tie"           # "casual" or "tie"; left out, accounts take turns
```

The file also has the terminal font and size, and `motion = "reduced"` to stop the animation. Everything else (office style, theme, avatars, sounds) is in the app's Settings.

## How it works, and what it touches

- Each agent is started through herdr-core with Codes HQ's hooks passed as `--settings`. **Your `~/.claude` folder and its settings are never edited.**
- The hook (`codes-hq-hook`) writes a small state file per agent under `~/.local/state/codes-hq`. The office reads those files and herdr-core's events.
- The office layout is saved in `~/.local/state/codes-hq/office.json`. Removing a desk never touches the project folder, and the app never deletes a git worktree.
- herdr-core sessions can always be opened without the app: `HC_SESSION=codes-hq hc ls`.

## Building and developing

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p codes-hq -- --demo
just check        # lint, tests and live tests against a real herdr-core
```

The design and how it's built are in `docs/`: `SPEC.md` (every screen), `DECISIONS.md` (what was decided and why), `ARCHITECTURE.md`, `RENDERING.md` and `ROADMAP.md`. `design/prototype/` is the clickable design (`python3 -m http.server 8000` there); its previews in `design/previews/` are mockups, while `docs/screenshots/` shows the real app (`codes-hq --demo`). The website is plain HTML in `site/`, published by `.github/workflows/pages.yml`. Built with [GPUI](https://www.gpui.rs) and the terminal emulator from [Sheprd](https://github.com/sheprd-labs/sheprd).

All character art is original. Please don't contribute artwork based on existing characters or logos.

## Licence

Apache-2.0. See `LICENSE` and `NOTICE`. Third-party code and fonts are listed in `THIRD_PARTY.md`.

Codes HQ is an independent project, not made or endorsed by Anthropic.
