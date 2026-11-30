use super::{Block, Kind, push};

fn fence(text: &str) -> Option<(u8, usize)> {
    let marker = *text.as_bytes().first()?;
    if !matches!(marker, b'\x60' | b'~') {
        return None;
    }
    let len = text.bytes().take_while(|byte| *byte == marker).count();
    (len >= 3).then_some((marker, len))
}

pub(super) fn parse(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph = String::new();
    let mut code = String::new();
    let mut open_fence = None;
    let mut lines = source.lines().peekable();
    while let Some(line) = lines.next() {
        let text = line.trim();
        if let Some((marker, len)) = open_fence {
            if fence(text).is_some_and(|(end, width)| {
                end == marker && width >= len && text[width..].trim().is_empty()
            }) {
                push(&mut blocks, Kind::Code, code.trim_end_matches('\n'));
                code.clear();
                open_fence = None;
            } else {
                code.push_str(line);
                code.push('\n');
            }
            continue;
        }

        let heading_marks = text.bytes().take_while(|byte| *byte == b'#').count();
        let heading = (1..=6).contains(&heading_marks)
            && text[heading_marks..].starts_with(char::is_whitespace);
        let setext = !paragraph.is_empty()
            && !text.is_empty()
            && (text.bytes().all(|byte| byte == b'=') || text.bytes().all(|byte| byte == b'-'));
        let item = text.split_once(char::is_whitespace).filter(|(prefix, _)| {
            matches!(*prefix, "-" | "+" | "*")
                || prefix.strip_suffix(['.', ')']).is_some_and(|digits| {
                    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
                })
        });
        open_fence = fence(text);
        if open_fence.is_none()
            && !heading
            && item.is_none()
            && let Some(header) = table_row(text).filter(|row| !row.is_empty())
            && let Some(divider) = lines.peek().and_then(|line| table_row(line))
            && divider.len() == header.len()
            && divider.iter().all(|cell| table_divider(cell))
        {
            push(&mut blocks, Kind::Paragraph, &paragraph);
            paragraph.clear();
            lines.next();
            let mut table = vec![header];
            while let Some(row) = lines.peek().and_then(|line| table_row(line)) {
                table.push(row);
                lines.next();
            }
            blocks.push(Block::Table(table));
            continue;
        }
        if text.is_empty() || heading || setext || item.is_some() || open_fence.is_some() {
            push(
                &mut blocks,
                if setext {
                    Kind::Heading
                } else {
                    Kind::Paragraph
                },
                &paragraph,
            );
            paragraph.clear();
            if heading {
                push(&mut blocks, Kind::Heading, text[heading_marks..].trim());
            } else if let Some((prefix, item)) = item {
                push(&mut blocks, Kind::ListItem, &list_item(prefix, item.trim()));
            }
        } else {
            if !paragraph.is_empty() {
                paragraph.push(' ');
            }
            paragraph.push_str(text);
        }
    }
    push(&mut blocks, Kind::Paragraph, &paragraph);
    push(&mut blocks, Kind::Code, code.trim_end_matches('\n'));
    blocks
}

fn list_item(prefix: &str, text: &str) -> String {
    for (mark, checkbox) in [("[ ]", "☐"), ("[x]", "☑"), ("[X]", "☑")] {
        if let Some(rest) = text.strip_prefix(mark)
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            return format!("{checkbox} {}", rest.trim_start());
        }
    }
    let prefix = if matches!(prefix, "-" | "+" | "*") {
        "•"
    } else {
        prefix
    };
    format!("{prefix} {text}")
}

fn table_row(line: &str) -> Option<Vec<String>> {
    if !line.contains('|') {
        return None;
    }
    let mut chars = line.trim().chars().peekable();
    let mut has_pipe = chars.next_if_eq(&'|').is_some();
    let mut cells = Vec::new();
    let mut cell = String::new();
    while let Some(ch) = chars.next() {
        match ch {
            '|' => {
                cells.push(cell.trim().to_owned());
                cell.clear();
                has_pipe = true;
            }
            '\\' if chars.peek().is_some_and(|next| matches!(next, '|' | '\\')) => {
                cell.push(chars.next().unwrap());
            }
            _ => cell.push(ch),
        }
    }
    if !cell.is_empty() {
        cells.push(cell.trim().to_owned());
    }
    has_pipe.then_some(cells)
}

fn table_divider(cell: &str) -> bool {
    let cell = cell.strip_prefix(':').unwrap_or(cell);
    let cell = cell.strip_suffix(':').unwrap_or(cell);
    !cell.is_empty() && cell.bytes().all(|byte| byte == b'-')
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Inline {
    Code,
    Strong,
}

pub(super) fn inline(text: &str, mut emit: impl FnMut(&str, Option<Inline>)) {
    let mut plain_start = 0;
    let mut offset = 0;
    while let Some(relative) = text[offset..].find(['\x60', '*', '_']) {
        let start = offset + relative;
        let marker = text.as_bytes()[start];
        let len = text[start..]
            .bytes()
            .take_while(|&byte| byte == marker)
            .count();
        offset = start + len;
        let style = match (marker, len) {
            (b'\x60', _) => Inline::Code,
            (b'*' | b'_', 2) => Inline::Strong,
            _ => continue,
        };
        if text[..start]
            .bytes()
            .rev()
            .take_while(|&byte| byte == b'\\')
            .count()
            % 2
            != 0
        {
            continue;
        }
        let delimiter = &text[start..offset];
        let Some((end, _)) = text[offset..].match_indices(delimiter).find(|(index, _)| {
            *index > 0
                && text.as_bytes()[offset + *index - 1] != marker
                && text.as_bytes().get(offset + *index + len) != Some(&marker)
        }) else {
            continue;
        };
        let inner = &text[offset..offset + end];
        if inner.trim().is_empty()
            || (style == Inline::Strong
                && (inner.starts_with(char::is_whitespace) || inner.ends_with(char::is_whitespace)))
        {
            continue;
        }
        let inner = if style == Inline::Code && inner.starts_with(' ') && inner.ends_with(' ') {
            &inner[1..inner.len() - 1]
        } else {
            inner
        };
        emit(&text[plain_start..start], None);
        emit(inner, Some(style));
        offset += end + len;
        plain_start = offset;
    }
    emit(&text[plain_start..], None);
}
