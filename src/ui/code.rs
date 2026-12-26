//! Python as it is shown in the window: a line for each of its lines, with colours for what
//! the words are.
//!
//! It is the engine that writes this code, a statement or an argument to a line, so it is read
//! a line at a time and without the strings that go over several.

use std::ops::Range;

use gpui::{div, prelude::*, px, HighlightStyle, Hsla, Stateful, StyledText};

use crate::theme;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Word {
    Comment,
    Text,
    Number,
    Keyword,
    /// What is called.
    Call,
    /// The name of an argument.
    Argument,
}

impl Word {
    fn color(self) -> Hsla {
        match self {
            Word::Comment => theme::faint(),
            Word::Text => theme::code_text(),
            Word::Number => theme::code_number(),
            Word::Keyword => theme::code_keyword(),
            Word::Call => theme::code_call(),
            Word::Argument => theme::code_argument(),
        }
    }
}

const KEYWORDS: [&str; 17] = [
    "and", "as", "False", "for", "from", "if", "import", "in", "is", "lambda", "None", "not", "or",
    "return", "True", "with", "else",
];

/// The words of a line that have a colour, in order.
fn words(line: &str) -> Vec<(Range<usize>, Word)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(first) = line[at..].chars().next() {
        let rest = &line[at..];
        let run = |keep: fn(char) -> bool| rest.find(|c| !keep(c)).unwrap_or(rest.len());
        let (long, word) = match first {
            '#' => (rest.len(), Some(Word::Comment)),
            '"' | '\'' => {
                let mut escaped = false;
                let end = rest.char_indices().skip(1).find(|(_, c)| {
                    let ends = *c == first && !escaped;
                    escaped = *c == '\\' && !escaped;
                    ends
                });
                (end.map_or(rest.len(), |(i, _)| i + 1), Some(Word::Text))
            }
            '0'..='9' => (
                run(|c| c.is_alphanumeric() || c == '.' || c == '_'),
                Some(Word::Number),
            ),
            c if c.is_alphabetic() || c == '_' => {
                let long = run(|c| c.is_alphanumeric() || c == '_');
                let next = &rest[long..];
                let word = if KEYWORDS.contains(&&rest[..long]) {
                    Some(Word::Keyword)
                } else if next.starts_with('(') {
                    Some(Word::Call)
                } else if next.starts_with('=') && !next.starts_with("==") {
                    Some(Word::Argument)
                } else {
                    None
                };
                (long, word)
            }
            c => (c.len_utf8(), None),
        };
        if let Some(word) = word {
            out.push((at..at + long, word));
        }
        at += long;
    }
    out
}

/// A block of code, its text this large, with or without the numbers of its lines. Long lines
/// are scrolled to sideways, which leaves the wheel to what the block is in.
pub fn block(id: &'static str, code: &str, size: f32, numbered: bool) -> Stateful<gpui::Div> {
    let lines = code.lines().map(|line| {
        let colors = words(line).into_iter().map(|(range, word)| {
            let style = HighlightStyle {
                color: Some(word.color()),
                ..Default::default()
            };
            (range, style)
        });
        div()
            .h(px(size * 1.65))
            .child(StyledText::new(line.to_string()).with_highlights(colors))
    });
    let mut text = div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_1()
        .min_w_0()
        .overflow_x_scroll()
        .whitespace_nowrap()
        .children(lines);
    text.style().restrict_scroll_to_axis = Some(true);
    let numbers = numbered.then(|| {
        div()
            .flex_none()
            .pr(px(18.))
            .text_right()
            .text_color(theme::faint())
            .children(
                (1..=code.lines().count()).map(|n| div().h(px(size * 1.65)).child(n.to_string())),
            )
    });
    div()
        .id((id, 0usize))
        .w_full()
        .flex()
        .font_family(theme::MONO)
        .text_size(px(size))
        .line_height(px(size * 1.65))
        .text_color(theme::text())
        .children(numbers)
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_a_line_are_told_apart() {
        let told = |line: &str| -> Vec<(String, Word)> {
            let words = words(line).into_iter();
            words.map(|(at, word)| (line[at].into(), word)).collect()
        };
        assert_eq!(
            told(r#"    .pca(layer="log1p", n_components=50, seed=1e-4)  # it's "µ""#),
            [
                ("pca".into(), Word::Call),
                ("layer".into(), Word::Argument),
                (r#""log1p""#.into(), Word::Text),
                ("n_components".into(), Word::Argument),
                ("50".into(), Word::Number),
                ("seed".into(), Word::Argument),
                ("1e".into(), Word::Number),
                ("4".into(), Word::Number),
                (r#"# it's "µ""#.into(), Word::Comment),
            ]
        );
        assert_eq!(
            told(r#"x == 'a\'b' and µ"#),
            [
                (r"'a\'b'".into(), Word::Text),
                ("and".into(), Word::Keyword),
            ]
        );
        // One that does not end is a string to the end of the line.
        assert_eq!(told(r#""open"#), [(r#""open"#.into(), Word::Text)]);
    }
}
