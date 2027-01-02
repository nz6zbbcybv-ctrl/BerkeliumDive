//! Starts and stops the helper processes.

pub mod brain;
pub mod models;
pub mod online;
#[cfg(target_os = "macos")]
pub mod serve;

use std::path::PathBuf;

/// Helpers live next to the main program.
pub fn helper(name: &str) -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(name))).unwrap_or_else(|| name.into())
}
