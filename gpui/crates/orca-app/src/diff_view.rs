use std::rc::Rc;

use gpui::{
    App, Context, FocusHandle, Focusable, Hsla, InteractiveElement, IntoElement, ListHorizontalSizingBehavior,
    ParentElement, Render, SharedString, Styled, UniformListScrollHandle, Window, div, hsla, px, uniform_list,
};
use gpui::prelude::FluentBuilder;
use gpui_component::{ActiveTheme, h_flex, scroll::Scrollbar, v_flex};

use crate::theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    FileHeader,
    Hunk,
    Context,
    Added,
    Removed,
    NoNewline,
    Binary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffRow {
    pub kind: RowKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct ParsedDiff {
    pub rows: Vec<DiffRow>,
    pub added: usize,
    pub removed: usize,
}

fn row(kind: RowKind, old: Option<u32>, new: Option<u32>, text: &str) -> DiffRow {
    DiffRow { kind, old, new, text: text.replace('\t', "    ") }
}

/// Parses `@@ -a[,b] +c[,d] @@` into (a, b, c, d); a missing count means 1.
fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let mut parts = line.strip_prefix("@@ ")?.split_whitespace();
    let range = |s: &str, sign: char| -> Option<(u32, u32)> {
        let s = s.strip_prefix(sign)?;
        match s.split_once(',') {
            Some((start, len)) => Some((start.parse().ok()?, len.parse().ok()?)),
            None => Some((s.parse().ok()?, 1)),
        }
    };
    let (a, b) = range(parts.next()?, '-')?;
    let (c, d) = range(parts.next()?, '+')?;
    Some((a, b, c, d))
}

fn strip_path_prefix(path: &str) -> Option<&str> {
    let path = path.trim_end();
    if path == "/dev/null" {
        return None;
    }
    Some(path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")).unwrap_or(path))
}

pub fn parse_unified_diff(text: &str) -> ParsedDiff {
    let mut out = ParsedDiff::default();
    let (mut old_no, mut new_no) = (0u32, 0u32);
    let (mut old_left, mut new_left) = (0u32, 0u32);
    let mut header_ix: Option<usize> = None;
    let mut minus_path: Option<String> = None;

    for line in text.lines() {
        let in_hunk = old_left > 0 || new_left > 0;
        if in_hunk {
            match line.as_bytes().first() {
                Some(b'+') => {
                    out.rows.push(row(RowKind::Added, None, Some(new_no), &line[1..]));
                    out.added += 1;
                    new_no += 1;
                    new_left = new_left.saturating_sub(1);
                    continue;
                }
                Some(b'-') => {
                    out.rows.push(row(RowKind::Removed, Some(old_no), None, &line[1..]));
                    out.removed += 1;
                    old_no += 1;
                    old_left = old_left.saturating_sub(1);
                    continue;
                }
                Some(b' ') | None => {
                    out.rows.push(row(RowKind::Context, Some(old_no), Some(new_no), line.get(1..).unwrap_or("")));
                    old_no += 1;
                    new_no += 1;
                    old_left = old_left.saturating_sub(1);
                    new_left = new_left.saturating_sub(1);
                    continue;
                }
                Some(b'\\') => {
                    out.rows.push(row(RowKind::NoNewline, None, None, line));
                    continue;
                }
                _ => {
                    old_left = 0;
                    new_left = 0;
                }
            }
        }

        if line.starts_with('\\') {
            out.rows.push(row(RowKind::NoNewline, None, None, line));
        } else if let Some(rest) = line.strip_prefix("diff --git ") {
            header_ix = Some(out.rows.len());
            minus_path = None;
            let label = rest.rsplit_once(" b/").map(|(_, b)| b).unwrap_or(rest);
            out.rows.push(row(RowKind::FileHeader, None, None, label));
        } else if line.starts_with("@@") {
            if let Some((a, b, c, d)) = parse_hunk_header(line) {
                old_no = a;
                new_no = c;
                old_left = b;
                new_left = d;
            }
            out.rows.push(row(RowKind::Hunk, None, None, line));
        } else if let Some(path) = line.strip_prefix("--- ") {
            minus_path = strip_path_prefix(path).map(str::to_string);
        } else if let Some(path) = line.strip_prefix("+++ ") {
            let label = strip_path_prefix(path).map(str::to_string).or(minus_path.take());
            match (header_ix, label) {
                (Some(ix), Some(label)) => out.rows[ix].text = label,
                (None, Some(label)) => {
                    header_ix = Some(out.rows.len());
                    out.rows.push(row(RowKind::FileHeader, None, None, &label));
                }
                _ => {}
            }
        } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
            out.rows.push(row(RowKind::Binary, None, None, line));
        }
        // Remaining metadata (index, mode, rename, similarity) is hidden.
    }
    out
}

const ROW_HEIGHT: f32 = 20.;
const GUTTER_WIDTH: f32 = 48.;

pub struct DiffView {
    focus: FocusHandle,
    title: SharedString,
    rows: Rc<[DiffRow]>,
    added: usize,
    removed: usize,
    widest_row: usize,
    scroll: UniformListScrollHandle,
}

impl DiffView {
    pub fn new(title: String, diff_text: String, cx: &mut Context<Self>) -> Self {
        let parsed = parse_unified_diff(&diff_text);
        let widest_row = parsed
            .rows
            .iter()
            .enumerate()
            .max_by_key(|(_, r)| r.text.chars().count())
            .map(|(ix, _)| ix)
            .unwrap_or(0);
        Self {
            focus: cx.focus_handle(),
            title: title.into(),
            rows: parsed.rows.into(),
            added: parsed.added,
            removed: parsed.removed,
            widest_row,
            scroll: UniformListScrollHandle::new(),
        }
    }
}

fn added_bg() -> Hsla {
    hsla(142. / 360., 0.6, 0.45, 0.14)
}

fn removed_bg() -> Hsla {
    hsla(0., 0.75, 0.55, 0.14)
}

fn added_fg() -> Hsla {
    hsla(142. / 360., 0.55, 0.55, 1.)
}

fn removed_fg() -> Hsla {
    hsla(0., 0.75, 0.65, 1.)
}

fn render_row(r: &DiffRow, cx: &App) -> gpui::AnyElement {
    let t = theme::tokens(cx);
    let num = |n: Option<u32>| {
        div()
            .w(px(GUTTER_WIDTH))
            .flex_none()
            .pr_2()
            .text_right()
            .text_color(t.muted_foreground)
            .child(n.map(|n| n.to_string()).unwrap_or_default())
    };
    let base = h_flex().h(px(ROW_HEIGHT)).min_w_full().flex_none().whitespace_nowrap();
    match r.kind {
        RowKind::Context | RowKind::Added | RowKind::Removed => {
            let (bg, marker, marker_fg) = match r.kind {
                RowKind::Added => (Some(added_bg()), "+", added_fg()),
                RowKind::Removed => (Some(removed_bg()), "-", removed_fg()),
                _ => (None, " ", t.muted_foreground.into()),
            };
            base.when_some(bg, |this, bg| this.bg(bg))
                .child(num(r.old))
                .child(num(r.new))
                .child(div().w(px(16.)).flex_none().text_center().text_color(marker_fg).child(marker))
                .child(div().pr_4().text_color(t.foreground).child(r.text.clone()))
                .into_any_element()
        }
        RowKind::Hunk => base
            .bg(t.muted)
            .text_color(t.muted_foreground)
            .child(div().w(px(GUTTER_WIDTH * 2. + 16.)).flex_none())
            .child(div().pr_4().child(r.text.clone()))
            .into_any_element(),
        RowKind::FileHeader => base
            .px_2()
            .border_b_1()
            .border_color(t.border)
            .text_color(t.muted_foreground)
            .child(r.text.clone())
            .into_any_element(),
        RowKind::NoNewline | RowKind::Binary => base
            .text_color(t.muted_foreground)
            .italic()
            .child(div().w(px(GUTTER_WIDTH * 2. + 16.)).flex_none())
            .child(div().pr_4().child(r.text.clone()))
            .into_any_element(),
    }
}

impl Focusable for DiffView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DiffView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx);
        let mono = cx.theme().mono_font_family.clone();
        let header = h_flex()
            .flex_none()
            .h(px(32.))
            .px_3()
            .gap_3()
            .border_b_1()
            .border_color(t.border)
            .text_size(px(13.))
            .child(div().flex_1().min_w_0().text_ellipsis().text_color(t.foreground).child(self.title.clone()))
            .child(
                h_flex()
                    .gap_2()
                    .font_family(mono.clone())
                    .text_size(px(12.))
                    .child(div().text_color(added_fg()).child(format!("+{}", self.added)))
                    .child(div().text_color(removed_fg()).child(format!("-{}", self.removed))),
            );

        let body = if self.rows.is_empty() {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(t.muted_foreground)
                .child("No changes")
                .into_any_element()
        } else {
            let rows = self.rows.clone();
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .font_family(mono)
                .text_size(px(12.))
                .child(
                    uniform_list("diff-rows", rows.len(), move |range, _, cx| {
                        range.map(|ix| render_row(&rows[ix], cx)).collect::<Vec<_>>()
                    })
                    .size_full()
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .with_width_from_item(Some(self.widest_row))
                    .track_scroll(self.scroll.clone()),
                )
                .child(Scrollbar::new(&self.scroll))
                .into_any_element()
        };

        v_flex()
            .id("diff-view")
            .track_focus(&self.focus)
            .size_full()
            .bg(t.editor_surface)
            .child(header)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_two_hunks_with_line_numbers() {
        let diff = concat!(
            "diff --git a/src/lib.rs b/src/lib.rs\n",
            "index 1111111..2222222 100644\n",
            "--- a/src/lib.rs\n",
            "+++ b/src/lib.rs\n",
            "@@ -1,3 +1,3 @@\n",
            " one\n",
            "-two\n",
            "+TWO\n",
            " three\n",
            "@@ -10,2 +10,3 @@ fn tail() {\n",
            " ten\n",
            "+-- not a header\n",
            " eleven\n",
            "\\ No newline at end of file\n",
        );
        let parsed = parse_unified_diff(diff);
        let got: Vec<(RowKind, Option<u32>, Option<u32>)> =
            parsed.rows.iter().map(|r| (r.kind, r.old, r.new)).collect();
        use RowKind::*;
        assert_eq!(
            got,
            vec![
                (FileHeader, None, None),
                (Hunk, None, None),
                (Context, Some(1), Some(1)),
                (Removed, Some(2), None),
                (Added, None, Some(2)),
                (Context, Some(3), Some(3)),
                (Hunk, None, None),
                (Context, Some(10), Some(10)),
                (Added, None, Some(11)),
                (Context, Some(11), Some(12)),
                (NoNewline, None, None),
            ]
        );
        assert_eq!(parsed.rows[0].text, "src/lib.rs");
        assert_eq!(parsed.rows[8].text, "-- not a header");
        assert_eq!((parsed.added, parsed.removed), (2, 1));
    }
}
