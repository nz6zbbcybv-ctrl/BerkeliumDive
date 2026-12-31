//! Reads and operates Mac apps through Accessibility. It sees names and roles
//! of controls. Only if the person turns it on does it take a picture, of one
//! window, when an app names almost nothing itself.
#![cfg(target_os = "macos")]

mod ax;
mod desktop;
pub mod eyes;
mod input;

pub use desktop::MacDesktop;

/// Whether the person has allowed Accessibility. With `prompt`, macOS asks them.
pub fn allowed(prompt: bool) -> bool {
    ax::trusted(prompt)
}
