//! Commands, their shortcuts and the menus that list them.

use std::path::{Path, PathBuf};

use gpui_kit::base::input::{
    Copy, Cut, MoveLineDown, MoveLineUp, Paste, Redo, Replace, Search, SelectAll, Undo,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::EditorState;
use gpui_kit::component::menu::PopupMenu;
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::prelude::*;
use gpui_kit::{
    Action, App, Context, KeyBinding, Menu, MenuItem, OsAction, SharedString, Window, actions, div,
    px,
};

use crate::strings::strings;
use crate::{platform, recent};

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
        NewWindow,
        Rename,
        ToggleFullScreen,
        Open,
        ClearRecent,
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

#[derive(Action, Clone, Debug, PartialEq)]
#[action(namespace = memocho, no_json)]
pub struct OpenRecent(pub PathBuf);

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
    bind(cx, main_key!("shift-n"), NewWindow);
    bind(cx, "f2", Rename);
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
        bind(cx, "ctrl-cmd-f", ToggleFullScreen);
        bind(cx, "cmd-alt-f", Replace);
        bind(cx, "cmd-g", FindNext);
        bind(cx, "cmd-shift-g", FindPrevious);
        bind(cx, "cmd-l", GoToLine);
        bind(cx, "cmd-shift-e", SearchWeb);
        bind(cx, "cmd-,", ToggleSettings);
    } else {
        bind(cx, "f11", ToggleFullScreen);
        bind(cx, "ctrl-shift-f", Replace);
        bind(cx, "f3", FindNext);
        bind(cx, "shift-f3", FindPrevious);
        bind(cx, "ctrl-g", GoToLine);
        bind(cx, "ctrl-e", SearchWeb);
        // The menus show the last one, which was Shift+Insert.
        bind(cx, "ctrl-v", Paste);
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
    pub full_screen: bool,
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
    let menu = menu
        .menu(s.new_item, Box::new(NewTab))
        .menu(s.new_window, Box::new(NewWindow))
        .menu(s.open, Box::new(Open));
    recent_files(menu, window, cx)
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
                .separator()
                .menu_with_check(s.full_screen, state.full_screen, Box::new(ToggleFullScreen))
        })
        .separator()
        .menu(s.settings_item, Box::new(ToggleSettings))
}

/// What a right click on the text shows.
pub fn text_menu(menu: NativeMenu, editor: &EditorState) -> NativeMenu {
    let s = strings();
    let can = editor.context_menu_capabilities();
    let editable = !can.is_disabled() && !can.is_readonly();
    // Not the kit's own menu, which has things for programming.
    let menu = menu
        .menu_with_disabled(s.cut, !(editable && can.is_copyable()), Box::new(Cut))
        .menu_with_disabled(s.copy, !can.is_copyable(), Box::new(Copy))
        .menu_with_disabled(s.paste, !editable, Box::new(Paste))
        .separator()
        .menu(s.select_all, Box::new(SelectAll));
    if editor.selected_text().to_string().trim().is_empty() {
        return menu;
    }
    menu.separator().menu(s.search_web, Box::new(SearchWeb))
}

fn recent_files(menu: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    let s = strings();
    let paths = recent::paths(cx).to_vec();
    if paths.is_empty() {
        return menu.menu_with_disabled(s.open_recent, Box::new(ClearRecent), true);
    }
    menu.submenu(s.open_recent, window, cx, move |menu, _, _| {
        paths
            .iter()
            .fold(menu.max_w(px(460.)), |menu, path| {
                let name = file_name(path);
                let folder = path.parent().map(platform::short_path);
                let folder: SharedString = folder.unwrap_or_default().display().to_string().into();
                menu.menu_element(Box::new(OpenRecent(path.clone())), move |_, cx| {
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .min_w_0()
                        .child(
                            div()
                                .flex_none()
                                .max_w(px(260.))
                                .truncate()
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(folder.clone()),
                        )
                })
            })
            .separator()
            .menu(s.clear_recent, Box::new(ClearRecent))
    })
}

fn file_name(path: &Path) -> SharedString {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned().into()
}

/// The system menu bar; only macOS shows it.
pub fn set_menu_bar(cx: &mut App) {
    let s = strings();
    let mut recent: Vec<_> = recent::paths(cx)
        .iter()
        .map(|path| MenuItem::action(file_name(path), OpenRecent(path.clone())))
        .collect();
    if !recent.is_empty() {
        recent.push(MenuItem::separator());
        recent.push(MenuItem::action(s.clear_recent, ClearRecent));
    }
    cx.set_menus([
        Menu::new("Memocho").items([
            MenuItem::action(s.settings_item, ToggleSettings),
            MenuItem::separator(),
            MenuItem::action(s.quit, Quit),
        ]),
        Menu::new(s.file).items([
            MenuItem::action(s.new_item, NewTab),
            MenuItem::action(s.new_window, NewWindow),
            MenuItem::action(s.open, Open),
            MenuItem::submenu(Menu::new(s.open_recent).items(recent)),
            MenuItem::separator(),
            MenuItem::action(s.save, Save),
            MenuItem::action(s.save_as, SaveAs),
            MenuItem::action(s.save_all, SaveAll),
            MenuItem::action(s.reload, Reload),
            MenuItem::action(s.rename_item, Rename),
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
            MenuItem::separator(),
            MenuItem::action(s.full_screen, ToggleFullScreen),
        ]),
    ]);
}
