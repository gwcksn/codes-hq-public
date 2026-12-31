//! Codes HQ: your coding agents at their desks.
//!
//!   codes-hq [folder]            the window; a folder gets a desk and is selected
//!   codes-hq --demo              a fake backend: no herdr-core, no Claude
//!   codes-hq --demo-big          the same with 12 desks on two floors
//!   codes-hq --theme=night       also auto or evening: sets the office theme (D20)
//!   codes-hq try <folder> [--account cwork]   print an agent's states (no window)

mod add;
mod agents;
mod assets;
mod code;
mod demo_repo;
mod git;
mod hq;
#[cfg(target_os = "macos")]
mod macos;
mod notify;
mod office;
mod omarchy;
mod saver;
mod sound;
mod term;
mod theme;
mod trial;
mod ui;
mod watcher;

use codes_hq_model::office::Theme;
use codes_hq_model::{Config, Office, Paths};
use gpui::{App, Bounds, SharedString, WindowBounds, WindowOptions, prelude::*, px, size};
use std::path::PathBuf;

/// When the process started, for the "start to first frame" target.
pub static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn main() {
    STARTED.get_or_init(std::time::Instant::now);
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    #[cfg(target_os = "macos")]
    macos::take_shell_path();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("try") {
        if let Err(e) = trial::run(&args[1..]) {
            eprintln!("codes-hq: {e}");
            std::process::exit(1);
        }
        return;
    }
    let big = args.iter().any(|a| a == "--demo-big");
    let demo = big || args.iter().any(|a| a == "--demo");
    let folder = args.iter().find(|a| !a.starts_with("--")).map(PathBuf::from);
    let theme = match args.iter().find_map(|a| a.strip_prefix("--theme=")) {
        None => None,
        Some("auto") => Some(Theme::Auto),
        Some("evening") => Some(Theme::Evening),
        Some("night") => Some(Theme::Night),
        Some(other) => {
            eprintln!("codes-hq: --theme={other}: use auto, evening or night");
            std::process::exit(2);
        }
    };
    if let Err(e) = run_window(folder, demo, big, theme) {
        eprintln!("codes-hq: {e}");
        // From the launcher there is no terminal to read it in.
        notify::error(&e);
        std::process::exit(1);
    }
}

/// Only one copy per office: two would save over each other. The lock is let
/// go when the returned file is dropped, or the process ends.
fn only_copy(paths: &Paths) -> Result<std::fs::File, String> {
    let file = paths.state_dir.join("app.lock");
    let err = |e: std::io::Error| format!("{}: {e}", file.display());
    std::fs::create_dir_all(&paths.state_dir).map_err(err)?;
    let lock = std::fs::File::create(&file).map_err(err)?;
    match lock.try_lock() {
        Ok(()) => Ok(lock),
        Err(std::fs::TryLockError::WouldBlock) => Err("Codes HQ is already open.".into()),
        Err(std::fs::TryLockError::Error(e)) => Err(err(e)),
    }
}

fn run_window(folder: Option<PathBuf>, demo: bool, big: bool, theme: Option<Theme>) -> Result<(), String> {
    let folder = match folder {
        Some(f) => Some(f.canonicalize().map_err(|e| format!("{}: {e}", f.display()))?),
        None => None,
    };
    let paths = if demo {
        // The demo never touches your real office.
        Paths::under(&std::env::temp_dir().join(format!("codes-hq-demo-{}", std::process::id())))
    } else {
        Paths::for_app()
    };
    // Held until the app quits. Each demo has its own folder already.
    let _lock = if demo { None } else { Some(only_copy(&paths)?) };
    let mut config = Config::load_or_create(&paths.config_file())?;
    if demo {
        // The previews show a second account in a tie; a new config has one.
        config.accounts.entry("cwork".into()).or_insert(codes_hq_model::Account {
            label: "Work account".into(),
            command: vec!["claude".into()],
            outfit: Some(codes_hq_model::Outfit::Tie),
            ..Default::default()
        });
    }
    let mut office = Office::load(&paths.office_file()).map_err(|e| format!("{}: {e}", paths.office_file().display()))?;
    if demo && office.desks.is_empty() {
        // Named floors (D31): Work, and with --demo-big a second one.
        office.rename_floor(0, "Work");
        for (name, _, _) in hq::DEMO.iter() {
            // bakery gets a real (throwaway) repository, for Changes and Files.
            let real = (*name == "bakery").then(|| demo_repo::seed(&paths.state_dir.join("bakery"))).flatten();
            office.add_desk_to(real.unwrap_or_else(|| PathBuf::from("/home/demo/Codes").join(name)), 0);
        }
        if big {
            let f = office.add_floor("Freelance");
            for (name, _, _) in hq::DEMO_MORE.iter() {
                office.add_desk_to(PathBuf::from("/home/demo/Codes").join(name), f);
            }
        }
    }
    if let Some(t) = theme {
        office.settings.theme = t;
    }

    gpui_platform::application().run(move |cx: &mut App| {
        #[cfg(target_os = "macos")]
        macos::set_menus(cx);
        assets::load_fonts(cx);
        let term_font = terminal_font(&config, cx);
        let term_size = config.terminal.size;
        let hq = cx.new(|cx| hq::Hq::new(paths, config, office, folder, demo, cx));
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // A dev copy (`just dev`) gets its own name, so Hyprland and
                // you can tell the two windows apart.
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some(if agents::is_dev() { "Codes HQ (dev)" } else { "Codes HQ" }.into()),
                    // macOS: no title bar; the office header takes its place.
                    appears_transparent: true,
                    traffic_light_position: Some(ui::TRAFFIC_LIGHTS),
                }),
                app_id: Some(if agents::is_dev() { "codes-hq-dev" } else { "codes-hq" }.into()),
                focus: true,
                ..Default::default()
            },
            |window, cx| cx.new(|cx| ui::Root::new(hq, term_font, term_size, window, cx)),
        );
        if let Err(e) = opened {
            eprintln!("codes-hq: can't open a window: {e}");
            cx.quit();
        }
        // Closing the window quits the app. Agents keep running in herdr-core.
        cx.on_window_closed(|cx, _| cx.quit()).detach();
    });
    Ok(())
}

/// The system's Nerd Font build of the configured font when there is one
/// (icons and box drawing), else the configured font (RENDERING.md).
fn terminal_font(config: &Config, cx: &App) -> SharedString {
    let names = cx.text_system().all_font_names();
    let wanted = &config.terminal.font;
    let nerd = format!("{} Nerd Font", wanted.replace(' ', ""));
    if names.contains(&nerd) {
        nerd.into()
    } else {
        wanted.clone().into()
    }
}
