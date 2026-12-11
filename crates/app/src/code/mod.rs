//! Coloured code for Changes and Files (D29): syntect with two-face's
//! syntaxes, in our own Evening and Night colours. `lines` draws it.

pub mod lines;

use crate::theme::{self, CodeColors, Look};
use std::str::FromStr;
use std::sync::OnceLock;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Color, FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings};
use syntect::parsing::{SyntaxReference, SyntaxSet};

/// A coloured piece of a line, `len` bytes long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub len: usize,
    pub color: u32,
    pub italic: bool,
}

/// Loaded once, on the first file shown (off the UI thread).
fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(two_face::syntax::extra_newlines)
}

fn themes() -> &'static [Theme; 2] {
    static THEMES: OnceLock<[Theme; 2]> = OnceLock::new();
    THEMES.get_or_init(|| [build_theme(Look::Evening), build_theme(Look::Night)])
}

fn color(c: u32) -> Color {
    Color { r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8, a: 0xff }
}

/// Our colours as a syntect theme. The scope names are TextMate's, which
/// every two-face syntax uses.
fn build_theme(look: Look) -> Theme {
    let p = theme::palette(look);
    let c: &CodeColors = &p.code;
    let rules: [(&str, u32, bool); 13] = [
        ("comment, punctuation.definition.comment", c.comment, true),
        ("string, punctuation.definition.string, constant.character.escape", c.string, false),
        ("constant.numeric, constant.language, constant.other, variable.language.this", c.number, false),
        ("keyword, storage, keyword.operator.new, keyword.operator.expression, keyword.control", c.keyword, false),
        ("keyword.operator, punctuation.separator.key-value", c.punctuation, false),
        ("entity.name.type, entity.name.class, entity.name.struct, entity.name.enum, entity.name.trait, support.type, support.class, entity.other.inherited-class, storage.type.primitive", c.kind, false),
        ("entity.name.function, support.function, meta.function-call entity.name.function, variable.function", c.function, false),
        ("entity.name.tag, punctuation.definition.tag", c.tag, false),
        ("entity.other.attribute-name", c.attribute, false),
        ("punctuation, meta.brace", c.punctuation, false),
        ("markup.heading, entity.name.section", c.function, false),
        ("markup.bold, markup.italic, markup.raw", c.string, false),
        ("entity.name.namespace, entity.name.module, support.module", c.kind, false),
    ];
    Theme {
        name: Some(format!("codes-hq {look:?}")),
        author: None,
        settings: ThemeSettings { foreground: Some(color(p.term_fg)), ..Default::default() },
        scopes: rules
            .iter()
            .filter_map(|(sel, col, italic)| {
                Some(ThemeItem {
                    scope: ScopeSelectors::from_str(sel).ok()?,
                    style: StyleModifier {
                        foreground: Some(color(*col)),
                        background: None,
                        font_style: italic.then_some(FontStyle::ITALIC),
                    },
                })
            })
            .collect(),
    }
}

/// The syntax for a file: by name (Makefile, Dockerfile), then extension,
/// then its first line (`#!/bin/bash`). Plain text if nothing fits.
fn syntax_for(path: &str, first_line: &str) -> &'static SyntaxReference {
    let set = syntaxes();
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or(name);
    // `.jsx` needs a syntax the pure-Rust engine can't load; JavaScript is close.
    let ext = match ext {
        "jsx" | "mjs" | "cjs" => "js",
        "mts" | "cts" => "ts",
        e => e,
    };
    set.find_syntax_by_token(name)
        .or_else(|| set.find_syntax_by_extension(name))
        .or_else(|| set.find_syntax_by_extension(ext))
        .or_else(|| set.find_syntax_by_first_line(first_line))
        .unwrap_or_else(|| set.find_syntax_plain_text())
}

/// The language name for the Files footer: "TypeScript", "Rust".
pub fn language(path: &str, first_line: &str) -> String {
    let n = &syntax_for(path, first_line).name;
    match n.as_str() {
        "TypeScriptReact" => "TypeScript JSX".into(),
        "Plain Text" => "Text".into(),
        _ => n.clone(),
    }
}

/// Colours every line of `text` (one entry per line, without the line
/// end). Slow for big files: call it off the UI thread.
pub fn highlight(path: &str, lines: &[&str], look: Look) -> Vec<Vec<Span>> {
    let syntax = syntax_for(path, lines.first().copied().unwrap_or(""));
    let theme = &themes()[matches!(look, Look::Night) as usize];
    let fg = theme::palette(look).term_fg;
    let mut h = HighlightLines::new(syntax, theme);
    let set = syntaxes();
    let mut buf = String::new();
    lines
        .iter()
        .map(|line| {
            buf.clear();
            buf.push_str(line);
            buf.push('\n');
            match h.highlight_line(&buf, set) {
                Ok(parts) => {
                    let mut spans: Vec<Span> = vec![];
                    let mut left = line.len();
                    for (style, piece) in parts {
                        let len = piece.len().min(left);
                        if len == 0 {
                            continue;
                        }
                        left -= len;
                        let c = style.foreground;
                        let span = Span {
                            len,
                            color: (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b),
                            italic: style.font_style.contains(FontStyle::ITALIC),
                        };
                        // Join neighbours of the same colour: fewer runs to shape.
                        match spans.last_mut() {
                            Some(last) if last.color == span.color && last.italic == span.italic => last.len += len,
                            _ => spans.push(span),
                        }
                    }
                    spans
                }
                // A syntax that fails on a line: show the rest uncoloured.
                Err(_) => vec![Span { len: line.len(), color: fg, italic: false }],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_by_name_and_extension() {
        assert_eq!(language("src/main.rs", ""), "Rust");
        assert_eq!(language("a/CompanyForm.tsx", ""), "TypeScript JSX");
        assert_eq!(language("x.ts", ""), "TypeScript");
        assert_eq!(language("Cargo.toml", ""), "TOML");
        assert_eq!(language("run", "#!/bin/bash"), "Bourne Again Shell (bash)");
        assert_eq!(language("notes.unknown", "hello"), "Text");
    }

    #[test]
    fn spans_cover_each_line_and_use_our_colours() {
        let src = ["// note", "fn main() { let s = \"hi\"; }", ""];
        for look in [Look::Evening, Look::Night] {
            let out = highlight("m.rs", &src, look);
            assert_eq!(out.len(), 3);
            for (line, spans) in src.iter().zip(&out) {
                assert_eq!(spans.iter().map(|s| s.len).sum::<usize>(), line.len());
            }
            let c = &theme::palette(look).code;
            assert_eq!(out[0][0].color, c.comment);
            assert!(out[0][0].italic);
            assert!(out[1].iter().any(|s| s.color == c.keyword));
            assert!(out[1].iter().any(|s| s.color == c.string));
        }
    }
}
