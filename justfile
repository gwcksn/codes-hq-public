# Codes HQ tasks. `just` lists them.

default:
    @just --list

# Build the app and its hook (they must sit side by side).
build:
    cargo build --release -p codes-hq -p codes-hq-hook

# Unit tests (no herdr-core needed).
test:
    cargo test --workspace

# Tests against a real herdr-core, in its own session.
test-live:
    cargo test -p codes-hq-backend --test hc_live -- --ignored --test-threads=1

lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Everything a milestone must pass.
check: lint test test-live

# M1 trial: start an agent in FOLDER and print its states.
try folder account="claude": build
    ./target/release/codes-hq try {{folder}} --account {{account}}

# The dev window: builds this checkout and (re)starts only the window with
# the class codes-hq-dev: on workspace 12 when an
# external screen is plugged in, else on the laptop's workspace 3, or on
# CODES_HQ_DEV_WS if that is set. It
# has its own office, agents and herdr-core session (CODES_HQ_SESSION), so
# the installed app is never touched. Its agents keep running across
# restarts too. Extra arguments go to the app, e.g. `just dev --demo`.
dev *args:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo build -p codes-hq -p codes-hq-hook
    dev_window() { hyprctl clients -j | jq -r '.[] | select(.class == "codes-hq-dev") | "\(.pid) \(.address)"' | head -1; }
    old=$(dev_window)
    if [ -n "$old" ]; then kill "${old%% *}"; while [ -n "$(dev_window)" ]; do sleep 0.1; done; fi
    export CODES_HQ_HOME="$HOME/.local/share/codes-hq-dev" CODES_HQ_SESSION=codes-hq-dev
    setsid ./target/debug/codes-hq {{args}} > "$CODES_HQ_HOME.log" 2>&1 < /dev/null &
    for _ in $(seq 100); do w=$(dev_window); [ -n "$w" ] && break; sleep 0.1; done
    [ -n "${w:-}" ] || { echo "The dev window didn't open; see $CODES_HQ_HOME.log"; exit 1; }
    ws=${CODES_HQ_DEV_WS:-$(hyprctl monitors -j | jq -r 'if any(.[]; (.name | startswith("eDP")) | not) then 12 else 3 end')}
    hyprctl dispatch "hl.dsp.window.move({ workspace = \"$ws\", follow = false, window = \"address:${w#* }\" })" > /dev/null
    echo "Dev window on workspace $ws. Log: $CODES_HQ_HOME.log"

# Install for this user: ~/.local/bin, the assets, the icon and the launcher
# entry. `install` replaces files rather than writing into them, so it's
# safe while the app runs (agents keep running either way).
install: build
    install -Dm755 target/release/codes-hq ~/.local/bin/codes-hq
    install -Dm755 target/release/codes-hq-hook ~/.local/bin/codes-hq-hook
    rm -rf ~/.local/share/codes-hq/assets
    mkdir -p ~/.local/share/codes-hq
    cp -r assets ~/.local/share/codes-hq/assets
    install -Dm644 packaging/codes-hq.svg ~/.local/share/icons/hicolor/scalable/apps/codes-hq.svg
    install -Dm644 packaging/codes-hq.desktop ~/.local/share/applications/codes-hq.desktop
    -update-desktop-database ~/.local/share/applications 2>/dev/null
    @echo "Installed. Start it from the launcher or run: codes-hq"

# macOS: build target/release/CodesHQ.app.
mac-app:
    ./packaging/macos/make-app.sh

# macOS: build the app and put it in ~/Applications.
mac-install:
    ./packaging/macos/make-app.sh --install

# macOS: remove the app from ~/Applications. Never touches your office, agents or projects.
mac-uninstall:
    rm -rf ~/Applications/CodesHQ.app


# Remove what `install` added. Never touches your office, agents or projects.
uninstall:
    rm -f ~/.local/bin/codes-hq ~/.local/bin/codes-hq-hook
    rm -rf ~/.local/share/codes-hq/assets
    rm -f ~/.local/share/icons/hicolor/scalable/apps/codes-hq.svg ~/.local/share/applications/codes-hq.desktop
