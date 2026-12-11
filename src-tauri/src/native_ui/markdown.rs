//! Teilt eine Antwort in Fließtext (Markdown für Slints `StyledText`) und Codeblöcke.
//! `StyledText` kennt keine Überschriften, Zitate, Trennlinien und Codeblöcke: Überschriften
//! werden fett, Zitate kursiv, Trennlinien entfallen, Codeblöcke bekommen ein eigenes Feld.

#[derive(Debug, PartialEq, Eq)]
pub enum Part {
    Text(String),
    Code(String),
}

pub fn split(markdown: &str) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut code: Option<(char, usize, Vec<&str>)> = None;
    for line in markdown.lines() {
        let fence = fence(line);
        if let Some((marker, width, lines)) = code.as_mut() {
            if fence.is_some_and(|(ch, length, rest)| {
                ch == *marker && length >= *width && rest.trim().is_empty()
            }) {
                parts.push(Part::Code(lines.join("\n")));
                code = None;
            } else {
                lines.push(line);
            }
        } else if let Some((marker, width, rest)) = fence {
            if marker == '~' || !rest.contains('`') {
                flush(&mut parts, &mut text);
                code = Some((marker, width, Vec::new()));
            } else {
                text.push_str(line);
                text.push('\n');
            }
        } else {
            text.push_str(&rewrite_line(line));
            text.push('\n');
        }
    }
    // Ein Codeblock, der noch gestreamt wird, ist schon sichtbar.
    if let Some((_, _, lines)) = code {
        parts.push(Part::Code(lines.join("\n")));
    }
    flush(&mut parts, &mut text);
    parts
}

fn fence(line: &str) -> Option<(char, usize, &str)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let marker = trimmed.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let width = trimmed
        .bytes()
        .take_while(|byte| *byte == marker as u8)
        .count();
    (width >= 3).then_some((marker, width, &trimmed[width..]))
}

fn flush(parts: &mut Vec<Part>, text: &mut String) {
    let block = text.trim_matches('\n');
    if !block.trim().is_empty() {
        parts.push(Part::Text(block.to_string()));
    }
    text.clear();
}

fn rewrite_line(line: &str) -> String {
    let trimmed = line.trim();
    if is_rule(trimmed) {
        return String::new();
    }
    let hashes = trimmed.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) && trimmed[hashes..].starts_with(' ') {
        let title = trimmed[hashes..].trim();
        let without_hashes = title.trim_end_matches('#');
        let title = if without_hashes.ends_with(' ') {
            without_hashes.trim_end()
        } else {
            title
        };
        return format!("**{title}**");
    }
    if let Some(quote) = trimmed.strip_prefix('>') {
        let quote = quote.trim();
        return if quote.is_empty() {
            String::new()
        } else {
            format!("*{quote}*")
        };
    }
    line.to_string()
}

fn is_rule(line: &str) -> bool {
    let mut markers = line.chars().filter(|ch| !matches!(ch, ' ' | '\t'));
    let Some(marker @ ('-' | '*' | '_')) = markers.next() else {
        return false;
    };
    markers.clone().count() >= 2 && markers.all(|ch| ch == marker)
}

/// Text ohne Steuerzeichen, die Slints Markdown-Leser als HTML liest.
pub fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_code_blocks_and_rewrites_headings() {
        let parts = split("# Titel\nText\n\n```rust\nfn main() {}\n```\n> Zitat\n---\nEnde");
        assert_eq!(
            parts,
            vec![
                Part::Text("**Titel**\nText".into()),
                Part::Code("fn main() {}".into()),
                Part::Text("*Zitat*\n\nEnde".into()),
            ]
        );
    }

    #[test]
    fn open_code_block_while_streaming_is_shown() {
        assert_eq!(
            split("Hier:\n```\nlet x = 1;"),
            vec![Part::Text("Hier:".into()), Part::Code("let x = 1;".into())]
        );
    }

    #[test]
    fn list_items_are_not_rules() {
        assert_eq!(
            split("- eins\n- zwei"),
            vec![Part::Text("- eins\n- zwei".into())]
        );
        assert_eq!(split("- -"), vec![Part::Text("- -".into())]);
    }

    #[test]
    fn fences_close_only_with_matching_markers_and_enough_of_them() {
        assert_eq!(
            split("````md\n```rust\nfn main() {}\n~~~\n```` trailing\n\n`````\n# C#\n# Titel ##"),
            vec![
                Part::Code("```rust\nfn main() {}\n~~~\n```` trailing\n".into()),
                Part::Text("**C#**\n**Titel**".into()),
            ]
        );
    }
}
