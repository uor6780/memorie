//! macOS sends copy, paste, close and quit through the menu bar.

use anyhow::Result;
use muda::{Menu, PredefinedMenuItem as Item, Submenu};
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;
use objc2_foundation::NSString;
use tao::{platform::macos::WindowExtMacOS, window::Window};

/// Opens the window where and as large as it was left. macOS keeps it inside a screen that is there now.
pub fn remember_place(window: &Window) {
    // SAFETY: tao keeps this window alive for as long as `window`, and this is the main thread.
    if let Some(window) = unsafe { Retained::retain(window.ns_window().cast::<NSWindow>()) } {
        let name = NSString::from_str("Memorie");
        window.setFrameUsingName(&name);
        window.setFrameAutosaveName(&name);
    }
}

pub fn install() -> Result<Menu> {
    let menu = Menu::with_items(&[
        &Submenu::with_items(
            "Memorie",
            true,
            &[
                &Item::about(None, None),
                &Item::separator(),
                &Item::hide(None),
                &Item::hide_others(None),
                &Item::show_all(None),
                &Item::separator(),
                &Item::quit(None),
            ],
        )?,
        &Submenu::with_items(
            "Edit",
            true,
            &[
                &Item::undo(None),
                &Item::redo(None),
                &Item::separator(),
                &Item::cut(None),
                &Item::copy(None),
                &Item::paste(None),
                &Item::select_all(None),
            ],
        )?,
        &Submenu::with_items(
            "Window",
            true,
            &[
                &Item::minimize(None),
                &Item::fullscreen(None),
                &Item::close_window(None),
            ],
        )?,
    ])?;
    menu.init_for_nsapp();
    Ok(menu)
}
