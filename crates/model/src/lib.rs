//! Everything about the office that doesn't draw or talk to herdr-core:
//! agent states and their rules, desks, the config and the saved files.

pub mod config;
pub mod files;
pub mod git;
pub mod hooks;
pub mod life;
pub mod office;
pub mod opencode;
pub mod paths;
pub mod reconcile;
pub mod state;

pub use config::{Account, Config, Outfit, Program};
pub use office::{AgentSlot, Avatar, Desk, Fold, Office, Settings, Style, TermSlot};
pub use paths::Paths;
pub use state::{AgentRecord, Answer, Ask, Event, HookEvent, HookKind, State, next, reread, waiting_line, waiting_title};
