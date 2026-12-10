# References

Checked on 2026-12-10 by reading the source and docs. Nothing here was compiled or run on Gilang's laptop yet. That is M0.

| What | Version checked | Where |
|---|---|---|
| herdr-core | 0.1.23, commit `659a754703124dea701df9d4a2b9b3852006723f` | https://github.com/herdrdev/herdr-core |
| Sheprd (was herdr-gpui) | commit `bcd4f446fd1afcf82475cf7637496d1f8570b908` | https://github.com/sheprd-labs/sheprd |
| GPUI | `gpui-pre` 0.3.12 and `gpui-pre-platform` 0.3.12, the versions Sheprd pins | crates.io |
| Claude Code hooks | docs page | https://code.claude.com/docs/en/hooks |
| Claude Code worktrees | docs page | https://code.claude.com/docs/en/worktrees |
| OSC 7501 program status | docs page | https://www.superlogical.com/rex/docs/build/program-status |

## Files here

- `herdr-core-api.upstream.md`: the protocol, copied from upstream `schema/README.md` (Apache-2.0)
- `herdr-core.openrpc.json`: every method, copied from upstream (Apache-2.0)
- `hooks.template.json`: the hooks this app passes to Claude Code

## Verified facts worth knowing

- herdr-core calls its API a **preview**, version 0.x, and says it only grows: a test fails on changes that would break a client.
- herdr-core never works out a status by itself. It only stores what a program reports with OSC 7501.
- `hc update --version X` means "at least X", not exactly X. `HC_VERSION` picks a version in the install script.
- Since 0.1.23, terminals start from your login environment, not from whatever started the core.
- Sheprd's `sheprd-terminal` does no I/O and has no GPUI in it. `sheprd-core-client` blocks on every call and depends on several other Sheprd crates.
- `gpui-pre` 0.3.12: `Window::paint_image(bounds, image_bounds, corner_radii, Arc<RenderImage>, frame_index, grayscale)`, `paint_path`, `paint_quad`, `request_animation_frame`, `scale_factor`. Wayland is on by default. It ships examples: `painting.rs`, `animation.rs`, `gif_viewer.rs` and `paths_bench.rs`.
- Claude Code hooks get `session_id`, `cwd` and `hook_event_name` on stdin, and `agent_id` inside a subagent. They inherit the parent environment.
- Sheprd's Ubuntu package list is in its `scripts/install-linux-deps.sh`. The Arch names are in the top-level `README.md` (checked in M0).

## Verified on the Zenbook in M0 (2026-12-10)

- **GPUI builds with Arch's Rust 1.100.1.** No rustup and no 1.99.0 toolchain needed so far.
- **`gpui-pre-platform` needs `features = ["wayland"]`.** It turns off `gpui-pre-linux`'s default features. Without the feature, GPUI starts **headless with no error**: the app runs and no window appears. Sheprd enables `wayland` and `x11` explicitly. The claim above that "Wayland is on by default" holds for `gpui-pre-linux` alone, not through the platform crate.
- **`RenderImage` is BGRA with straight (not premultiplied) alpha.** That's what GPUI's own PNG decoder produces (`platform.rs`, it swaps R and B). The tint formula in `RENDERING.md` is premultiplied, so divide the RGB by alpha afterwards.
- **Hooks inside a `--settings` file run.** With `hooks.template.json` (including its `"args": []`), the hook got `SessionStart`, `UserPromptSubmit`, `Stop` and `SessionEnd`, and `CODES_HQ_AGENT` from `terminal.run`'s `env` reached it. No plugin fallback needed.
- **Claude Code reports its own status to herdr-core** through OSC 7501: `hc get` shows `status: {app: "claude-code", state: "idle" | "working" | "done"}`, and `turn` goes up after each answer. The hooks stay the plan (D11): they also give "needs you" details and work while the core is down. The 7501 status is a free cross-check.
- **herdr-core starts programs with the login PATH**: `cwork` (`~/.local/bin/cwork`) and `claude` both resolve inside it.
- The first time Claude runs in a new folder it asks whether to trust it. That shows up in the terminal like any other prompt, before any hook fires.
- Hyprland stops frame callbacks for a window on a hidden workspace, and GPUI then paints nothing (0 fps measured). The 15 fps timer still runs, so M8's "no work while hidden" still has to stop the timer.
