//! アプリのメニュー。

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};

#[cfg(doc)]
use crate::closing;

/// メニューの「Quit aoto」(⌘Q) の ID。
pub const QUIT_MENU: &str = "quit";

/// アプリのメニュー。Tauri の既定のメニューと同じ並びで、Quit だけが違う: 既定の Quit は、何も尋ねずにプロセスを
/// 終える (窓を閉じる知らせも来ない) ので、自前の項目にして、赤いボタンと同じ道 ([`closing::ask_to_close`]) を通す。
pub fn menu(handle: &tauri::AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let quit = MenuItemBuilder::with_id(QUIT_MENU, "Quit aoto")
        .accelerator("CmdOrCtrl+Q")
        .build(handle)?;
    let app = SubmenuBuilder::new(handle, "aoto")
        .about(None)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(handle, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let view = SubmenuBuilder::new(handle, "View").fullscreen().build()?;
    let window = SubmenuBuilder::new(handle, "Window")
        .minimize()
        .maximize()
        .separator()
        .close_window()
        .build()?;
    MenuBuilder::new(handle)
        .items(&[&app, &edit, &view, &window])
        .build()
}
