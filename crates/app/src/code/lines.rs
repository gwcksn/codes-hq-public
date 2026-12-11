//! A read-only list of coloured lines (D29), shared by the diff in Changes
//! and the code in Files. Only the lines on screen are drawn (`uniform_list`),
//! so a long file costs no more than a short one.

use super::{Span, highlight};
use crate::theme::{self, FONT_MONO, Look};
use codes_hq_model::git::{self, FileDiff, LineKind, Mark};
use gpui::{
    App, Hsla, IntoElement, ListHorizontalSizingBehavior, ParentElement, SharedString, Styled, StyledText, TextRun, UniformListScrollHandle,
    Window, div, font, px, rgb, uniform_list,
};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// What sits left of the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gutter {
    /// A diff line: its numbers before and after, and whether it was added
    /// or removed.
    Diff { old: Option<u32>, new: Option<u32>, kind: LineKind },
    /// A file line: its number and the bar where it changed.
    File { n: u32, bar: Option<Mark> },
}

#[derive(Clone, Debug)]
pub enum Row {
    /// A hunk's header: the function git names, or "Hidden".
    Section(SharedString),
    Code { gutter: Gutter, text: SharedString, spans: Vec<Span> },
}

/// Lines ready to draw, in one look.
#[derive(Clone, Debug)]
pub struct Doc {
    pub rows: Vec<Row>,
    /// The longest row, which sets how far it scrolls sideways.
    pub widest: usize,
    /// Digits in the biggest line number.
    pub digits: usize,
    pub look: Look,
}

impl Doc {
    fn new(rows: Vec<Row>, look: Look) -> Doc {
        let len = |r: &Row| match r {
            Row::Section(s) => s.len(),
            Row::Code { text, .. } => text.chars().count(),
        };
        let widest = rows.iter().enumerate().max_by_key(|(_, r)| len(r)).map_or(0, |(i, _)| i);
        let biggest = rows
            .iter()
            .filter_map(|r| match r {
                Row::Code { gutter: Gutter::Diff { old, new, .. }, .. } => (*old).max(*new),
                Row::Code { gutter: Gutter::File { n, .. }, .. } => Some(*n),
                Row::Section(_) => None,
            })
            .max()
            .unwrap_or(1);
        Doc { rows, widest, digits: biggest.to_string().len().max(2), look }
    }
}

/// A file's diff, coloured. Secret values turn into dots: all of a secret
/// file's settings, and any line elsewhere that looks like one.
pub fn diff_doc(path: &str, diff: &FileDiff, look: Look) -> Doc {
    let secret_file = git::secret_name(path);
    let mut rows = vec![];
    for (i, h) in diff.hunks.iter().enumerate() {
        let texts: Vec<&str> = h.lines.iter().map(|l| l.text.as_str()).collect();
        let colours = highlight(path, &texts, look);
        let hidden: Vec<bool> = h.lines.iter().map(|l| git::secret_line(&l.text) || (secret_file && !l.text.trim().is_empty())).collect();
        let title = if hidden.iter().any(|h| *h) {
            "Hidden".to_string()
        } else if h.section.is_empty() {
            if i == 0 && h.new_start <= 1 { String::new() } else { format!("Line {}", h.new_start) }
        } else {
            h.section.clone()
        };
        if !title.is_empty() {
            rows.push(Row::Section(title.into()));
        }
        for ((l, spans), hide) in h.lines.iter().zip(colours).zip(hidden) {
            let gutter = Gutter::Diff { old: l.old, new: l.new, kind: l.kind };
            if hide {
                let text = git::mask(&l.text);
                let fg = theme::palette(look).term_fg;
                rows.push(Row::Code { spans: vec![Span { len: text.len(), color: fg, italic: false }], text: text.into(), gutter });
            } else {
                rows.push(Row::Code { gutter, text: l.text.clone().into(), spans });
            }
        }
    }
    Doc::new(rows, look)
}

/// A whole file, coloured, with bars where it changed.
pub fn file_doc(path: &str, text: &str, marks: &HashMap<u32, Mark>, look: Look) -> Doc {
    let lines: Vec<&str> = text.lines().collect();
    let colours = highlight(path, &lines, look);
    let rows = lines
        .iter()
        .zip(colours)
        .enumerate()
        .map(|(i, (line, spans))| {
            let n = i as u32 + 1;
            // Tabs as four spaces: the font has no tab stops.
            let (text, spans) = if line.contains('\t') { untab(line, spans) } else { (line.to_string(), spans) };
            Row::Code { gutter: Gutter::File { n, bar: marks.get(&n).copied() }, text: text.into(), spans }
        })
        .collect();
    Doc::new(rows, look)
}

/// Replaces tabs with spaces and stretches the spans to match.
fn untab(line: &str, spans: Vec<Span>) -> (String, Vec<Span>) {
    let mut out = String::with_capacity(line.len() + 8);
    let mut new_spans = Vec::with_capacity(spans.len());
    let mut at = 0;
    for s in spans {
        let piece = &line[at..at + s.len];
        let start = out.len();
        out.push_str(&piece.replace('\t', "    "));
        new_spans.push(Span { len: out.len() - start, ..s });
        at += s.len;
    }
    (out, new_spans)
}

pub const ROW_H: f32 = 21.;
const TEXT: f32 = 13.;

fn hsla(c: u32) -> Hsla {
    rgb(c).into()
}

/// The runs that colour one line.
fn runs(spans: &[Span], len: usize, fallback: u32) -> Vec<TextRun> {
    let mut out: Vec<TextRun> = spans
        .iter()
        .map(|s| TextRun {
            len: s.len,
            font: if s.italic { font(FONT_MONO).italic() } else { font(FONT_MONO) },
            color: hsla(s.color),
            background_color: None,
            underline: None,
            strikethrough: None,
        })
        .collect();
    let covered: usize = spans.iter().map(|s| s.len).sum();
    if covered < len {
        out.push(TextRun { len: len - covered, font: font(FONT_MONO), color: hsla(fallback), background_color: None, underline: None, strikethrough: None });
    }
    out
}

fn row(doc: &Doc, ix: usize) -> gpui::AnyElement {
    let p = theme::palette(doc.look);
    let c = &p.code;
    let num_w = px(doc.digits as f32 * 8. + 14.);
    let base = div().h(px(ROW_H)).flex().flex_row().items_center().flex_none().whitespace_nowrap().font_family(FONT_MONO).text_size(px(TEXT));
    match &doc.rows[ix] {
        Row::Section(title) => base
            .w_full()
            .px_3()
            .bg(rgb(c.section_bg))
            .font_family(theme::FONT_TERM_UI)
            .text_size(px(12.))
            .text_color(rgb(p.term_muted))
            .child(title.clone())
            .into_any_element(),
        Row::Code { gutter, text, spans } => {
            let text_el = StyledText::new(text.clone()).with_runs(runs(spans, text.len(), p.term_fg));
            let num = |n: Option<u32>, color: u32| {
                div().w(num_w).flex_none().flex().justify_end().pr(px(8.)).text_color(rgb(color)).child(n.map(|n| n.to_string()).unwrap_or_default())
            };
            match gutter {
                Gutter::Diff { old, new, kind } => {
                    let (bg, sign, sign_c) = match kind {
                        LineKind::Add => (Some(c.add_bg), "+", c.add),
                        LineKind::Del => (Some(c.del_bg), "-", c.del),
                        LineKind::Context => (None, " ", p.term_muted),
                    };
                    // One number column, as in the design: the new number, or
                    // the old one for a removed line.
                    let n = if *kind == LineKind::Del { *old } else { *new };
                    base.min_w_full()
                        .when_some(bg, |d, bg| d.bg(rgb(bg)))
                        .child(num(n, if *kind == LineKind::Context { p.term_muted } else { sign_c }))
                        .child(div().w(px(18.)).flex_none().text_color(rgb(sign_c)).child(sign))
                        .child(div().pr_4().child(text_el))
                        .into_any_element()
                }
                Gutter::File { n, bar } => {
                    let bar_c = bar.map(|b| match b {
                        Mark::Added => c.bar_added,
                        Mark::Modified => c.bar_modified,
                        Mark::Removed => c.bar_removed,
                    });
                    base.min_w_full()
                        .child(num(Some(*n), p.term_muted))
                        .child(
                            div().w(px(16.)).h_full().flex_none().flex().justify_center().child(
                                div()
                                    .w(px(3.))
                                    .when(*bar == Some(Mark::Removed), |d| d.h(px(4.)).mt(px(-2.)))
                                    .when(*bar != Some(Mark::Removed), |d| d.h_full())
                                    .when_some(bar_c, |d, c| d.bg(rgb(c))),
                            ),
                        )
                        .child(div().pr_4().child(text_el))
                        .into_any_element()
                }
            }
        }
    }
}

use gpui::prelude::FluentBuilder;

/// The lines, scrolling both ways. `id` keeps each list's scroll apart.
pub fn view(id: impl Into<gpui::ElementId>, doc: Arc<Doc>, scroll: &UniformListScrollHandle) -> impl IntoElement {
    let n = doc.rows.len();
    let widest = doc.widest;
    let bg = theme::palette(doc.look).term_bg;
    div().size_full().bg(rgb(bg)).child(
        uniform_list(id, n, move |range: Range<usize>, _: &mut Window, _: &mut App| range.map(|ix| row(&doc, ix)).collect::<Vec<_>>())
            .size_full()
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            .with_width_from_item(Some(widest))
            .track_scroll(scroll),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diff_gets_sections_and_hides_secrets() {
        let d = git::parse_diff("@@ -1,2 +1,3 @@ fn main() {\n a\n+MAIL_API_KEY=abc\n b\n");
        let doc = diff_doc("src/x.sh", &d, Look::Night);
        assert!(matches!(&doc.rows[0], Row::Section(s) if s == "Hidden"));
        let Row::Code { text, .. } = &doc.rows[2] else { panic!() };
        assert!(text.starts_with("MAIL_API_KEY=•"));
        let d = git::parse_diff("@@ -10,1 +10,1 @@ fn main() {\n-a\n+b\n");
        let doc = diff_doc("x.rs", &d, Look::Evening);
        assert!(matches!(&doc.rows[0], Row::Section(s) if s == "fn main() {"));
        assert_eq!(doc.rows.len(), 3);
    }

    #[test]
    fn a_file_gets_numbers_bars_and_spaces_for_tabs() {
        let marks = HashMap::from([(2, Mark::Added)]);
        let doc = file_doc("m.rs", "fn a() {\n\tlet x = 1;\n}\n", &marks, Look::Night);
        assert_eq!(doc.rows.len(), 3);
        let Row::Code { gutter, text, spans } = &doc.rows[1] else { panic!() };
        assert_eq!(*gutter, Gutter::File { n: 2, bar: Some(Mark::Added) });
        assert!(text.starts_with("    let"));
        assert_eq!(spans.iter().map(|s| s.len).sum::<usize>(), text.len());
        assert_eq!(doc.widest, 1);
    }
}
