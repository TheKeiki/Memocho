//! Commands, their shortcuts and the menus that list them.

use gpui_kit::base::input::{
    Copy, Cut, MoveLineDown, MoveLineUp, Paste, Redo, Replace, Search, SelectAll, Undo,
};
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::{Action, App, Context, KeyBinding, Menu, MenuItem, OsAction, Window, actions};

use crate::strings::strings;

/// Key context of the whole window.
pub const CONTEXT: &str = "Memocho";
/// Key context of the bar to find and replace.
pub const FIND: &str = "Find";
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
        FindNext,
        FindPrevious,
        ToggleExtended,
        ToggleRegex,
        GoToLine,
        Duplicate,
        Join,
        MoveWordsLeft,
        MoveWordsRight,
        InsertDateTime,
        ToggleCompare,
        TogglePreview,
        SearchWeb,
        ToggleSettings,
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
    bind(cx, main_key!("d"), Duplicate);
    bind(cx, main_key!("j"), Join);
    bind(cx, "alt-up", MoveLineUp);
    bind(cx, "alt-down", MoveLineDown);
    bind(cx, "f5", InsertDateTime);
    bind(cx, "alt-d", ToggleCompare);
    bind(cx, "alt-p", TogglePreview);
    // Option with a letter types a character on macOS.
    let (extended, regex) = if cfg!(target_os = "macos") {
        ("cmd-alt-x", "cmd-alt-r")
    } else {
        ("alt-x", "alt-r")
    };
    cx.bind_keys([
        KeyBinding::new(extended, ToggleExtended, Some(FIND)),
        KeyBinding::new(regex, ToggleRegex, Some(FIND)),
    ]);
    // The kit already has Ctrl+F and Ctrl+H, or Cmd+F.
    if cfg!(target_os = "macos") {
        bind(cx, "cmd-alt-f", Replace);
        bind(cx, "cmd-g", FindNext);
        bind(cx, "cmd-shift-g", FindPrevious);
        bind(cx, "cmd-l", GoToLine);
        bind(cx, "cmd-shift-e", SearchWeb);
        bind(cx, "cmd-,", ToggleSettings);
    } else {
        bind(cx, "ctrl-shift-f", Replace);
        bind(cx, "f3", FindNext);
        bind(cx, "shift-f3", FindPrevious);
        bind(cx, "ctrl-g", GoToLine);
        bind(cx, "ctrl-e", SearchWeb);
        bind(cx, "f1", ToggleSettings);
        bind(cx, "ctrl-,", ToggleSettings);
        // On macOS these keys move the cursor by words.
        bind(cx, "alt-left", MoveWordsLeft);
        bind(cx, "alt-right", MoveWordsRight);
    }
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

/// What the menu needs to know about the active document.
#[derive(Clone, Copy)]
pub struct MenuState {
    pub wrap: bool,
    pub changed: bool,
    pub selected: bool,
    /// `None` if it is not Markdown.
    pub preview: Option<bool>,
}

/// Short enough to fit whole in a small window, hence the submenus.
pub fn hamburger(
    menu: PopupMenu,
    state: MenuState,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let s = strings();
    menu.menu(s.new_tab, Box::new(NewTab))
        .menu(s.open, Box::new(Open))
        .separator()
        .menu(s.save, Box::new(Save))
        .menu(s.save_as, Box::new(SaveAs))
        .menu(s.save_all, Box::new(SaveAll))
        .menu(s.reload, Box::new(Reload))
        .separator()
        .submenu(s.find_menu, window, cx, move |menu, _, _| {
            menu.menu(s.find, Box::new(Search))
                .menu(s.replace, Box::new(Replace))
                .menu(s.find_next, Box::new(FindNext))
                .menu(s.find_previous, Box::new(FindPrevious))
                .separator()
                .menu(s.go_to_line, Box::new(GoToLine))
                .menu_with_enable(s.search_web, Box::new(SearchWeb), state.selected)
        })
        .submenu(s.view, window, cx, move |menu, _, _| {
            menu.menu_with_enable(s.compare, Box::new(ToggleCompare), state.changed)
                .menu_with_check_and_disabled(
                    s.preview,
                    state.preview == Some(true),
                    Box::new(TogglePreview),
                    state.preview.is_none(),
                )
                .menu_with_check(s.word_wrap, state.wrap, Box::new(ToggleWrap))
                .separator()
                .menu(s.zoom_in, Box::new(ZoomIn))
                .menu(s.zoom_out, Box::new(ZoomOut))
                .menu(s.zoom_reset, Box::new(ZoomReset))
        })
        .separator()
        .menu(s.settings_item, Box::new(ToggleSettings))
        .separator()
        .menu(s.close_tab, Box::new(CloseTab))
        .menu(s.quit, Box::new(Quit))
}

/// The system menu bar; only macOS shows it.
pub fn set_menu_bar(cx: &mut App) {
    let s = strings();
    cx.set_menus([
        Menu::new("Memocho").items([
            MenuItem::action(s.settings_item, ToggleSettings),
            MenuItem::separator(),
            MenuItem::action(s.quit, Quit),
        ]),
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
            MenuItem::separator(),
            MenuItem::action(s.find, Search),
            MenuItem::action(s.replace, Replace),
            MenuItem::action(s.find_next, FindNext),
            MenuItem::action(s.find_previous, FindPrevious),
            MenuItem::action(s.go_to_line, GoToLine),
            MenuItem::action(s.search_web, SearchWeb),
            MenuItem::separator(),
            MenuItem::action(s.duplicate, Duplicate),
            MenuItem::action(s.join, Join),
            MenuItem::action(s.move_up, MoveLineUp),
            MenuItem::action(s.move_down, MoveLineDown),
            MenuItem::action(s.date_time, InsertDateTime),
        ]),
        Menu::new(s.view).items([
            MenuItem::action(s.compare, ToggleCompare),
            MenuItem::action(s.preview, TogglePreview),
            MenuItem::action(s.word_wrap, ToggleWrap),
            MenuItem::separator(),
            MenuItem::action(s.zoom_in, ZoomIn),
            MenuItem::action(s.zoom_out, ZoomOut),
            MenuItem::action(s.zoom_reset, ZoomReset),
        ]),
    ]);
}
