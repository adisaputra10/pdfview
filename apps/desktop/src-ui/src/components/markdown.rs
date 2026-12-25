//! Shows the Markdown that AI answers are written in. Everything becomes text
//! nodes, never HTML, because answers can echo content from untrusted PDFs.

use leptos::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Style {
    Plain,
    Bold,
    Italic,
    Code,
}

#[derive(Debug, PartialEq)]
enum Block {
    Heading(usize, String),
    /// Nesting depth, marker ("•" or "2."), text.
    Item(usize, String, String),
    Table(Vec<Vec<String>>),
    Code(String),
    Rule,
    Paragraph(String),
}

/// Split a line into runs of one style. Unmatched markers stay as written.
fn spans(text: &str) -> Vec<(Style, String)> {
    let mut out = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    'scan: while let Some(first) = rest.chars().next() {
        for (mark, style) in [
            ("**", Style::Bold),
            ("`", Style::Code),
            ("*", Style::Italic),
        ] {
            let Some(after) = rest.strip_prefix(mark) else {
                continue;
            };
            let Some(end) = after.find(mark) else {
                continue;
            };
            let inside = &after[..end];
            // "2 * 3 * 4" is arithmetic, not emphasis.
            if inside.is_empty()
                || (style != Style::Code
                    && (inside.starts_with(char::is_whitespace)
                        || inside.ends_with(char::is_whitespace)))
            {
                continue;
            }
            if !plain.is_empty() {
                out.push((Style::Plain, std::mem::take(&mut plain)));
            }
            out.push((style, inside.to_string()));
            rest = &after[end + mark.len()..];
            continue 'scan;
        }
        plain.push(first);
        rest = &rest[first.len_utf8()..];
    }
    if !plain.is_empty() {
        out.push((Style::Plain, plain));
    }
    out
}

fn list_item(line: &str) -> Option<(String, String)> {
    for bullet in ["- ", "* ", "• "] {
        if let Some(text) = line.strip_prefix(bullet) {
            return Some(("•".to_string(), text.to_string()));
        }
    }
    let (number, text) = line.split_once(". ")?;
    (!number.is_empty() && number.len() <= 3 && number.bytes().all(|b| b.is_ascii_digit()))
        .then(|| (format!("{number}."), text.to_string()))
}

fn table_row(line: &str) -> Vec<String> {
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    line.split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        let hashes = trimmed.len() - trimmed.trim_start_matches('#').len();
        let block = if trimmed.starts_with("```") {
            let code: Vec<&str> = lines
                .by_ref()
                .take_while(|l| !l.trim().starts_with("```"))
                .collect();
            Some(Block::Code(code.join("\n")))
        } else if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
            Some(Block::Heading(hashes, trimmed[hashes..].trim().to_string()))
        } else if trimmed.len() >= 3 && trimmed.chars().all(|c| c == '-') {
            Some(Block::Rule)
        } else if trimmed.starts_with('|') {
            let mut rows = vec![table_row(trimmed)];
            while let Some(next) = lines.next_if(|l| l.trim().starts_with('|')) {
                rows.push(table_row(next.trim()));
            }
            // Drop the "|---|:--:|" line under the header.
            rows.retain(|row| {
                !row.iter()
                    .all(|c| !c.is_empty() && c.chars().all(|c| c == '-' || c == ':'))
            });
            Some(Block::Table(rows))
        } else if let Some((marker, item)) = list_item(trimmed) {
            let depth = (line.len() - line.trim_start().len()) / 2;
            Some(Block::Item(depth.min(3), marker, item))
        } else {
            None
        };
        if (block.is_some() || trimmed.is_empty()) && !paragraph.is_empty() {
            out.push(Block::Paragraph(paragraph.join("\n")));
            paragraph.clear();
        }
        match block {
            Some(block) => out.push(block),
            None if !trimmed.is_empty() => paragraph.push(trimmed),
            None => {}
        }
    }
    if !paragraph.is_empty() {
        out.push(Block::Paragraph(paragraph.join("\n")));
    }
    out
}

fn inline(text: &str) -> impl IntoView + use<> {
    spans(text)
        .into_iter()
        .map(|(style, text)| match style {
            Style::Plain => text.into_any(),
            Style::Bold => view! { <strong style="font-weight:700">{text}</strong> }.into_any(),
            Style::Italic => view! { <em>{text}</em> }.into_any(),
            Style::Code => view! {
                <code style="background:var(--bg-code);border-radius:4px;padding:1px 5px;font-size:0.92em">{text}</code>
            }
            .into_any(),
        })
        .collect_view()
}

fn block_view(block: Block) -> AnyView {
    match block {
        Block::Heading(level, text) => {
            let size = match level {
                1 => "17px",
                2 => "15.5px",
                _ => "14px",
            };
            view! {
                <div data-level=level.to_string() style=format!("font-weight:700;font-size:{size};margin-top:6px")>
                    {inline(&text)}
                </div>
            }
            .into_any()
        }
        Block::Item(depth, marker, text) => view! {
            <div style=format!("display:flex;gap:8px;padding-left:{}px", 4 + depth * 18)>
                <span style="flex-shrink:0;color:var(--text-muted)">{marker}</span>
                <span style="min-width:0">{inline(&text)}</span>
            </div>
        }
        .into_any(),
        Block::Table(rows) => view! {
            <div style="overflow-x:auto">
                <table style="border-collapse:collapse;font-size:12.5px;width:100%">
                    <tbody>
                        {rows
                            .into_iter()
                            .enumerate()
                            .map(|(n, row)| view! {
                                <tr style=if n == 0 { "font-weight:700;background:var(--bg-pill)" } else { "" }>
                                    {row
                                        .into_iter()
                                        .map(|cell| view! {
                                            <td style="border:1px solid var(--border);padding:5px 8px;vertical-align:top">
                                                {inline(&cell)}
                                            </td>
                                        })
                                        .collect_view()}
                                </tr>
                            })
                            .collect_view()}
                    </tbody>
                </table>
            </div>
        }
        .into_any(),
        Block::Code(code) => view! {
            <pre style="background:var(--bg-code);border-radius:8px;padding:10px;overflow-x:auto;margin:0;font-size:12.5px">{code}</pre>
        }
        .into_any(),
        Block::Rule => {
            view! { <hr style="border:none;border-top:1px solid var(--border);width:100%" /> }.into_any()
        }
        Block::Paragraph(text) => {
            view! { <div style="white-space:pre-wrap">{inline(&text)}</div> }.into_any()
        }
    }
}

#[component]
pub fn Markdown(text: String) -> impl IntoView {
    view! {
        <div style="display:flex;flex-direction:column;gap:7px;line-height:1.6;color:var(--text);overflow-wrap:anywhere">
            {blocks(&text).into_iter().map(block_view).collect_view()}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emphasis_is_recognised_and_stray_markers_are_kept() {
        assert_eq!(
            spans("a **b** *c* `d`"),
            [
                (Style::Plain, "a ".to_string()),
                (Style::Bold, "b".to_string()),
                (Style::Plain, " ".to_string()),
                (Style::Italic, "c".to_string()),
                (Style::Plain, " ".to_string()),
                (Style::Code, "d".to_string()),
            ]
        );
        assert_eq!(
            spans("2 * 3 * 4 **x"),
            [(Style::Plain, "2 * 3 * 4 **x".to_string())]
        );
    }

    #[test]
    fn lists_headings_and_tables_become_blocks() {
        let found = blocks("## Judul\nisi\n\n- satu\n  2. dua\n|a|b|\n|---|---|\n|1|2|");
        assert_eq!(
            found,
            [
                Block::Heading(2, "Judul".into()),
                Block::Paragraph("isi".into()),
                Block::Item(0, "•".into(), "satu".into()),
                Block::Item(1, "2.".into(), "dua".into()),
                Block::Table(vec![
                    vec!["a".into(), "b".into()],
                    vec!["1".into(), "2".into()]
                ]),
            ]
        );
    }
}
