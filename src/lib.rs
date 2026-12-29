//! Wingsuit's parts, apart from its window. Everything outside `win` can be tested without a screen.

pub mod action;
pub mod apps;
pub mod brain;
pub mod prompt;
pub mod risk;
pub mod runner;
pub mod screen;
pub mod settings;
#[cfg(windows)]
pub mod win;
