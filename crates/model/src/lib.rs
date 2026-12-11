//! Everything about the office that doesn't draw or talk to herdr-core:
//! agent states and their rules, desks, the config and the saved files.

pub mod config;
pub mod files;
pub mod git;
pub mod hooks;
pub mod life;
pub mod office;
pub mod paths;
pub mod projects;
pub mod state;

pub use config::{Account, Config, Outfit};
pub use office::{AgentSlot, Avatar, Desk, Office, Settings, Style, TermSlot};
pub use paths::Paths;
pub use state::{AgentRecord, Event, HookEvent, HookKind, State, next, waiting_line, waiting_title};
