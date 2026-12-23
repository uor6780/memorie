//! macOS sends copy, paste, close and quit through the menu bar.

use anyhow::Result;
use muda::{Menu, PredefinedMenuItem as Item, Submenu};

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
