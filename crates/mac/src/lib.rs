//! Reads and operates Mac apps through Accessibility. It sees names and roles
//! of controls. It cannot take pictures of the screen.
#![cfg(target_os = "macos")]

mod ax;
mod desktop;
mod input;

pub use desktop::MacDesktop;

/// Whether the person has allowed Accessibility. With `prompt`, macOS asks them.
pub fn allowed(prompt: bool) -> bool {
    ax::trusted(prompt)
}
