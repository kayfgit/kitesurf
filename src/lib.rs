//! Kitesurf's parts, apart from its window. Everything outside `win` can be tested without a screen.

pub mod action;
pub mod apps;
pub mod brain;
pub mod commands;
pub mod film;
pub mod held;
pub mod history;
pub mod ink;
pub mod log;
pub mod memory;
pub mod notes;
pub mod prompt;
pub mod risk;
pub mod runner;
pub mod screen;
pub mod settings;
pub mod steady;
pub mod trail;
pub mod watch;
#[cfg(windows)]
pub mod win;
