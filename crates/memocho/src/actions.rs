//! Commands, their shortcuts and the menus that list them.

use gpui_kit::base::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::{Action, App, KeyBinding, Menu, MenuItem, OsAction, actions};

use crate::strings::strings;

/// Key context of the whole window.
pub const CONTEXT: &str = "Memocho";
/// Same depth as the editor's own bindings, so ours win by coming later.
const IN_EDITOR: &str = "Memocho > Input";

/// Cmd on macOS and Ctrl elsewhere.
macro_rules! main_key {
    ($keys:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $keys)
        } else {
            concat!("ctrl-", $keys)
        }
    };
}

actions!(
    memocho,
    [
        NewTab,
        Open,
        Save,
        SaveAs,
        SaveAll,
        CloseTab,
        NextTab,
        PreviousTab,
        ToggleWrap,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        Reload,
        Quit
    ]
);

#[derive(Action, Clone, Debug, PartialEq)]
#[action(namespace = memocho, no_json)]
pub struct GoToTab(pub usize);

pub fn bind_keys(cx: &mut App) {
    fn bind(cx: &mut App, keys: &'static str, action: impl Action + Clone + 'static) {
        cx.bind_keys([
            KeyBinding::new(keys, action.clone(), Some(CONTEXT)),
            KeyBinding::new(keys, action, Some(IN_EDITOR)),
        ]);
    }
    // Menus show the last binding of each action.
    bind(cx, main_key!("t"), NewTab);
    bind(cx, main_key!("n"), NewTab);
    bind(cx, main_key!("o"), Open);
    bind(cx, main_key!("s"), Save);
    bind(cx, main_key!("shift-s"), SaveAs);
    bind(cx, main_key!("shift-r"), Reload);
    bind(cx, main_key!("w"), CloseTab);
    bind(cx, "ctrl-tab", NextTab);
    bind(cx, "ctrl-shift-tab", PreviousTab);
    bind(cx, main_key!("="), ZoomIn);
    bind(cx, main_key!("+"), ZoomIn);
    bind(cx, main_key!("-"), ZoomOut);
    bind(cx, main_key!("0"), ZoomReset);
    bind(cx, "alt-z", ToggleWrap);
    let tabs = [
        main_key!("1"),
        main_key!("2"),
        main_key!("3"),
        main_key!("4"),
        main_key!("5"),
        main_key!("6"),
        main_key!("7"),
        main_key!("8"),
        main_key!("9"),
    ];
    for (index, keys) in tabs.into_iter().enumerate() {
        bind(cx, keys, GoToTab(index));
    }
    if cfg!(target_os = "macos") {
        bind(cx, "cmd-q", Quit);
    }
}

pub fn hamburger(menu: PopupMenu, wrap: bool) -> PopupMenu {
    let s = strings();
    menu.menu(s.new_tab, Box::new(NewTab))
        .menu(s.open, Box::new(Open))
        .separator()
        .menu(s.save, Box::new(Save))
        .menu(s.save_as, Box::new(SaveAs))
        .menu(s.save_all, Box::new(SaveAll))
        .menu(s.reload, Box::new(Reload))
        .separator()
        .menu_with_check(s.word_wrap, wrap, Box::new(ToggleWrap))
        .menu(s.zoom_in, Box::new(ZoomIn))
        .menu(s.zoom_out, Box::new(ZoomOut))
        .menu(s.zoom_reset, Box::new(ZoomReset))
        .separator()
        .menu(s.close_tab, Box::new(CloseTab))
        .menu(s.quit, Box::new(Quit))
}

/// The system menu bar; only macOS shows it.
pub fn set_menu_bar(cx: &mut App) {
    let s = strings();
    cx.set_menus([
        Menu::new("Memocho").items([MenuItem::action(s.quit, Quit)]),
        Menu::new(s.file).items([
            MenuItem::action(s.new_tab, NewTab),
            MenuItem::action(s.open, Open),
            MenuItem::separator(),
            MenuItem::action(s.save, Save),
            MenuItem::action(s.save_as, SaveAs),
            MenuItem::action(s.save_all, SaveAll),
            MenuItem::action(s.reload, Reload),
            MenuItem::separator(),
            MenuItem::action(s.close_tab, CloseTab),
        ]),
        Menu::new(s.edit).items([
            MenuItem::os_action(s.undo, Undo, OsAction::Undo),
            MenuItem::os_action(s.redo, Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(s.cut, Cut, OsAction::Cut),
            MenuItem::os_action(s.copy, Copy, OsAction::Copy),
            MenuItem::os_action(s.paste, Paste, OsAction::Paste),
            MenuItem::os_action(s.select_all, SelectAll, OsAction::SelectAll),
        ]),
        Menu::new(s.view).items([
            MenuItem::action(s.word_wrap, ToggleWrap),
            MenuItem::separator(),
            MenuItem::action(s.zoom_in, ZoomIn),
            MenuItem::action(s.zoom_out, ZoomOut),
            MenuItem::action(s.zoom_reset, ZoomReset),
        ]),
    ]);
}
