//! The thin bar at the bottom. Nearly everything in it opens a menu.

use gpui_kit::component::RopeExt as _;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::{Anchor, App, ClipboardItem};
use memocho_core::LineEnding;
use memocho_core::encoding::{UTF_16BE, UTF_16LE};

use super::disk::ReadAs;
use super::*;

impl Workspace {
    pub(super) fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let border = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let zoom = self.active().zoom;
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(28.))
            .px_1()
            .gap_2()
            .border_t_1()
            .border_color(border)
            .text_xs()
            .text_color(muted)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .items_center()
                    .children(self.render_on_disk(cx))
                    .children(self.render_modified(cx))
                    .child(self.render_path()),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .child(
                        item("position", self.position(cx))
                            .tooltip(strings().go_to_line)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.on_go_to_line(&GoToLine, window, cx);
                            })),
                    )
                    .child(item("zoom", format!("{zoom} %")).dropdown_menu_with_anchor(
                        Anchor::BottomRight,
                        self.with_focus(cx, |menu| {
                            let s = strings();
                            menu.menu(s.zoom_in, Box::new(ZoomIn))
                                .menu(s.zoom_out, Box::new(ZoomOut))
                                .menu(s.zoom_reset, Box::new(ZoomReset))
                        }),
                    ))
                    .child(self.render_line_ending(cx))
                    .child(self.render_encoding(cx)),
            )
    }

    /// Runs the menu's actions on the active document.
    fn with_focus(
        &self,
        cx: &App,
        build: impl Fn(PopupMenu) -> PopupMenu + 'static,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let focus = self.active().editor.read(cx).focus_handle(cx);
        move |menu, _, _| build(menu.action_context(focus.clone()))
    }

    pub(super) fn position(&self, cx: &App) -> String {
        let s = strings();
        let editor = self.active().editor.read(cx);
        let (text, cursor) = (editor.text(), editor.cursor());
        let row = text.offset_to_point(cursor).row;
        let characters =
            |start: usize, end: usize| text.byte_to_char_idx(end) - text.byte_to_char_idx(start);
        let column = characters(text.line_start_offset(row), cursor);
        let position = fill_in(&fill_in(s.position, row + 1), column + 1);
        let selection = editor.selected_range();
        if selection.is_empty() {
            return position;
        }
        let selected = characters(selection.start, selection.end);
        format!("{position} {}", fill_in(s.selected, selected))
    }

    fn render_on_disk(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let s = strings();
        let (label, changed) = match self.active().on_disk {
            OnDisk::Same(_) => return None,
            OnDisk::Changed => (s.changed_on_disk, true),
            OnDisk::Missing => (s.missing_on_disk, false),
        };
        let menu = self.with_focus(cx, move |menu| {
            if changed {
                menu.menu(s.reload, Box::new(Reload))
            } else {
                menu.menu(s.save, Box::new(Save))
                    .menu(s.save_as, Box::new(SaveAs))
            }
        });
        let warning = cx.theme().warning;
        Some(
            item("on-disk", label)
                .text_color(warning)
                .dropdown_menu_with_anchor(Anchor::BottomLeft, menu),
        )
    }

    fn render_modified(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let document = self.active();
        if !document.dirty {
            return None;
        }
        let compare = self.command(cx, |this, _, window, cx| {
            this.on_toggle_compare(&ToggleCompare, window, cx);
        });
        let revert = self.command(cx, |this, id, window, cx| this.revert(id, window, cx));
        Some(
            item("modified", strings().modified).dropdown_menu_with_anchor(
                Anchor::BottomLeft,
                move |menu, _, _| {
                    let revert = revert.clone();
                    let compare = compare.clone();
                    menu.item(
                        PopupMenuItem::new(strings().compare)
                            .on_click(move |_, window, cx| compare(window, cx)),
                    )
                    .item(
                        PopupMenuItem::new(strings().revert_all)
                            .on_click(move |_, window, cx| revert(window, cx)),
                    )
                },
            ),
        )
    }

    fn render_path(&self) -> AnyElement {
        let document = self.active();
        let Some(path) = document.path.clone() else {
            return div()
                .px_2()
                .truncate()
                .child(document.name())
                .into_any_element();
        };
        let shown = std::env::home_dir()
            .and_then(|home| Some(Path::new("~").join(path.strip_prefix(home).ok()?)))
            .unwrap_or_else(|| path.clone());
        Button::new("path")
            .ghost()
            .xsmall()
            .flex_shrink(1.)
            .min_w_0()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(shown.to_string_lossy().into_owned()),
            )
            .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
                let (copied, shown) = (path.clone(), path.clone());
                menu.item(
                    PopupMenuItem::new(strings().copy_path).on_click(move |_, _, cx| {
                        let path = copied.to_string_lossy().into_owned();
                        cx.write_to_clipboard(ClipboardItem::new_string(path));
                    }),
                )
                .item(
                    PopupMenuItem::new(strings().open_folder)
                        .on_click(move |_, _, cx| cx.reveal_path(&shown)),
                )
            })
            .into_any_element()
    }

    fn render_line_ending(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let s = strings();
        let current = self.active().format.line_ending;
        let label = match current {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
            LineEnding::Cr => "CR",
        };
        let choices = [
            (s.lf, LineEnding::Lf),
            (s.crlf, LineEnding::CrLf),
            (s.cr, LineEnding::Cr),
        ]
        .map(|(label, line_ending)| {
            let set = self.command(cx, move |this, id, _, cx| {
                this.set_line_ending(id, line_ending, cx);
            });
            (label, line_ending == current, set)
        });
        item("line-ending", label)
            .tooltip(s.line_ending)
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                choices.iter().fold(menu, |menu, (label, checked, set)| {
                    let set = set.clone();
                    menu.item(
                        PopupMenuItem::new(*label)
                            .checked(*checked)
                            .on_click(move |_, window, cx| set(window, cx)),
                    )
                })
            })
    }

    pub(super) fn set_line_ending(
        &mut self,
        id: EntityId,
        line_ending: LineEnding,
        cx: &mut Context<Self>,
    ) {
        if let Some(document) = self.document_mut(id) {
            document.format.line_ending = line_ending;
            document.refresh_dirty(cx);
            cx.notify();
        }
    }

    fn render_encoding(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let s = strings();
        let document = self.active();
        let format = document.format;
        let has_file = document.path.is_some();
        let this = cx.weak_entity();
        let id = document.id();
        let reopen = move |read_as: ReadAs| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| {
                    this.focus_active(window, cx);
                    this.reload(id, read_as, window, cx);
                })
                .ok();
            }
        };
        let this = cx.weak_entity();
        let save = move |encoding: &'static Encoding, bom: bool| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| {
                    this.focus_active(window, cx);
                    this.save_with(id, encoding, bom, window, cx);
                })
                .ok();
            }
        };
        item("encoding", encodings::name_of(format))
            .tooltip(s.encoding)
            .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, window, cx| {
                let menu = if has_file {
                    let reopen = reopen.clone();
                    menu.submenu(s.reopen_with, window, cx, move |menu, window, cx| {
                        let detect = reopen(ReadAs::Detect);
                        let menu = menu
                            .item(
                                PopupMenuItem::new(s.detect)
                                    .on_click(move |_, window, cx| detect(window, cx)),
                            )
                            .separator();
                        let unicode = [UTF_8, UTF_16LE, UTF_16BE].map(|encoding| (encoding, false));
                        let reopen = reopen.clone();
                        encoding_items(menu, &unicode, format, false, window, cx, move |e, _| {
                            reopen(ReadAs::Encoding(e))
                        })
                    })
                } else {
                    menu.item(PopupMenuItem::new(s.reopen_with).disabled(true))
                };
                let save = save.clone();
                menu.submenu(s.save_with, window, cx, move |menu, window, cx| {
                    let unicode = [
                        (UTF_8, false),
                        (UTF_8, true),
                        (UTF_16LE, true),
                        (UTF_16BE, true),
                    ];
                    encoding_items(menu, &unicode, format, true, window, cx, save.clone())
                })
            })
    }

    pub(super) fn save_with(
        &mut self,
        id: EntityId,
        encoding: &'static Encoding,
        bom: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(document) = self.document_mut(id) else {
            return;
        };
        let format = Format {
            encoding,
            bom,
            ..document.format
        };
        self.save_in(id, format, window, cx).detach();
    }

    pub(super) fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.active().editor.clone();
        editor.update(cx, |editor, cx| editor.focus(window, cx));
    }

    /// Something to do from a menu to the document that is active now.
    fn command(
        &self,
        cx: &Context<Self>,
        run: impl Fn(&mut Self, EntityId, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
        let (this, id) = (cx.weak_entity(), self.active().id());
        move |window, cx| {
            this.update(cx, |this, cx| {
                this.focus_active(window, cx);
                run(this, id, window, cx);
            })
            .ok();
        }
    }
}

fn item(id: &'static str, label: impl Into<SharedString>) -> Button {
    Button::new(id).ghost().xsmall().flex_none().label(label)
}

/// The Unicode encodings and then a submenu for each writing system.
fn encoding_items<F: Fn(&mut Window, &mut App) + 'static>(
    menu: PopupMenu,
    unicode: &[(&'static Encoding, bool)],
    current: Format,
    with_bom: bool,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
    choose: impl Fn(&'static Encoding, bool) -> F + Clone + 'static,
) -> PopupMenu {
    let add = move |menu: PopupMenu, encoding: &'static Encoding, bom: bool| {
        let chosen = choose(encoding, bom);
        let same_bom = !with_bom || bom == current.bom;
        menu.item(
            PopupMenuItem::new(encodings::name(encoding, bom))
                .checked(encoding == current.encoding && same_bom)
                .on_click(move |_, window, cx| chosen(window, cx)),
        )
    };
    let menu = unicode
        .iter()
        .fold(menu, |menu, (encoding, bom)| add(menu, encoding, *bom))
        .separator();
    let groups = encodings::GROUPS.iter().zip(strings().encoding_groups);
    groups.fold(menu, |menu, (group, name)| {
        let add = add.clone();
        menu.submenu(name, window, cx, move |menu, _, _| {
            group
                .iter()
                .fold(menu, |menu, encoding| add(menu, encoding, false))
        })
    })
}
