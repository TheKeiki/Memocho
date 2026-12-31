//! The saved text and the current one, side by side.

use std::fmt::Write as _;
use std::time::Duration;

use gpui_kit::component::diff::{Diff, DiffFile, DiffHunkSeparator, DiffMode, DiffState};
use gpui_kit::{Entity, FocusHandle};
use similar::{Algorithm, ChangeTag, TextDiff};

use super::*;

/// After this, the differences are still right but not the smallest ones.
const TIME_LIMIT: Duration = Duration::from_secs(2);

pub(super) struct Compare {
    id: EntityId,
    /// Of the saved text and the current one.
    keys: (u64, u64),
    state: Entity<DiffState>,
    focus: FocusHandle,
}

impl Workspace {
    pub(super) fn on_toggle_compare(
        &mut self,
        _: &ToggleCompare,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare.is_some() {
            self.close_compare(window, cx);
            return;
        }
        let document = self.active();
        let (id, keys) = (document.id(), (document.saved_key, document.text_key));
        let before = document.saved.clone();
        let after = document.editor.read(cx).text().clone();
        let files = cx.background_spawn(async move {
            if before == after {
                return None;
            }
            DiffFile::parse(&patch(&before.to_string(), &after.to_string())).ok()
        });
        cx.spawn_in(window, async move |this, cx| {
            let files = files.await;
            this.update_in(cx, |this, window, cx| {
                if this.active().id() != id {
                    return;
                }
                let Some(files) = files else {
                    window.push_notification(strings().no_changes, cx);
                    return;
                };
                let state = cx.new(|cx| {
                    DiffState::new(files, cx)
                        .with_mode(DiffMode::Split)
                        .with_context_lines(Some(3))
                });
                let focus = cx.focus_handle();
                focus.focus(window, cx);
                this.go_to_line = None;
                this.settings = None;
                this.compare = Some(Compare {
                    id,
                    keys,
                    state,
                    focus,
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn close_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compare = None;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Saving, undoing or reloading makes what is on show old.
    pub(super) fn close_old_compare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let document = self.active();
        let current = (document.id(), (document.saved_key, document.text_key));
        if self
            .compare
            .as_ref()
            .is_some_and(|c| (c.id, c.keys) != current)
        {
            self.close_compare(window, cx);
        }
    }

    pub(super) fn render_compare(&self, compare: &Compare, cx: &Context<Self>) -> AnyElement {
        let s = strings();
        let theme = cx.theme();
        let (previous, next) = (compare.state.clone(), compare.state.clone());
        let button = |id, icon, label| Button::new(id).ghost().xsmall().icon(icon).tooltip(label);
        div()
            .track_focus(&compare.focus)
            .on_key_down(
                cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.close_compare(window, cx);
                    }
                }),
            )
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(32.))
                    .border_b_1()
                    .border_color(theme.border)
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(div().w_1_2().px_3().truncate().child(s.before))
                    .child(div().w_1_2().pl_3().pr(px(96.)).truncate().child(s.after))
                    .child(
                        div()
                            .absolute()
                            .right_2()
                            .flex()
                            .items_center()
                            .child(
                                button("previous-change", IconName::ChevronUp, s.previous_change)
                                    .on_click(move |_, _, cx| {
                                        previous.update(cx, |diff, cx| diff.previous_change(cx));
                                    }),
                            )
                            .child(
                                button("next-change", IconName::ChevronDown, s.next_change)
                                    .on_click(move |_, _, cx| {
                                        next.update(cx, |diff, cx| diff.next_change(cx));
                                    }),
                            )
                            .child(button("close-compare", IconName::Close, s.close).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.close_compare(window, cx);
                                }),
                            )),
                    ),
            )
            .child(
                div().flex_1().min_h_0().child(
                    Diff::new(&compare.state)
                        .header_visible(false)
                        .syntax_highlight(false)
                        .soft_wrap(true)
                        .hunk_separator(DiffHunkSeparator::Metadata)
                        .bg(transparent_black())
                        .text_size(self.text_size(cx))
                        .size_full(),
                ),
            )
            .into_any_element()
    }
}

/// A unified diff with every line, so that all of the text can be unfolded.
fn patch(before: &str, after: &str) -> String {
    // Not `diff_lines`, for which a lone CR also ends a line.
    let before: Vec<_> = before.split_inclusive('\n').collect();
    let after: Vec<_> = after.split_inclusive('\n').collect();
    let diff = TextDiff::configure()
        .algorithm(Algorithm::Patience)
        .timeout(TIME_LIMIT)
        .diff_slices(&before, &after);
    // The name is never shown; without an extension there is no language.
    let mut patch = String::from("--- a/text\n+++ b/text\n");
    let (old, new) = (before.len(), after.len());
    let (old_start, new_start) = (usize::from(old > 0), usize::from(new > 0));
    writeln!(patch, "@@ -{old_start},{old} +{new_start},{new} @@").ok();
    for change in diff.iter_all_changes() {
        patch.push(match change.tag() {
            ChangeTag::Equal => ' ',
            ChangeTag::Delete => '-',
            ChangeTag::Insert => '+',
        });
        patch.push_str(change.value());
        if !change.value().ends_with('\n') {
            patch.push_str("\n\\ No newline at end of file\n");
        }
    }
    patch
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(before: &str, after: &str) -> (usize, usize) {
        let files = DiffFile::parse(&patch(before, after)).unwrap();
        (files[0].additions(), files[0].deletions())
    }

    #[test]
    fn any_two_texts_can_be_compared() {
        assert_eq!(counts("a\nb\nc\n", "a\nx\ny\nc\n"), (2, 1));
        assert_eq!(counts("", "a\nb"), (2, 0));
        assert_eq!(counts("a", ""), (0, 1));
        assert_eq!(counts("a\n", "a"), (1, 1));
        assert_eq!(counts("--- a\n+++ b\n", "@@ -1 +1 @@\n\\ x\n"), (2, 2));
        assert_eq!(counts("10%\r20%\n", "10%\r30%\n"), (1, 1));
        assert_eq!(counts("a\r\nb", "a\nb"), (1, 1));
    }

    #[test]
    fn large_texts_take_a_bounded_time() {
        let text = |salt: usize| -> String {
            (0..150_000)
                .map(|n| {
                    format!(
                        "línea {} con algo de texto {}\n",
                        n % 977,
                        (n * salt) % 7919
                    )
                })
                .collect()
        };
        let (before, after) = (text(31), text(37));
        let start = std::time::Instant::now();
        let files = DiffFile::parse(&patch(&before, &after)).unwrap();
        assert!(files[0].has_changes());
        let elapsed = start.elapsed();
        assert!(elapsed < Duration::from_secs(12), "{elapsed:?}");
    }
}
