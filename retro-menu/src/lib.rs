//! retro-menu: game-agnostic replacement menus for retro game ports (interface v1, agreed by both ports 2026-12-18).
//! The game adapter fills the model and executes events through the game's own functions; this crate never touches game
//! memory. Parts: events (executor-level menu events and their text form), more to come with phase A.
pub mod events;
pub mod state;
pub use events::{feed_runs, read_events, write_events, MenuEvent, Stamped};
pub use state::{compare, Diff, MapSnapshot, Snapshot, StateSpec};
