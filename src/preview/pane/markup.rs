//! Bounded, passive document previews built from text and native GTK tags.

use std::path::Path;

use gtk::prelude::*;

#[derive(Clone, Copy)]
pub(super) enum Format {
    Markdown,
    Html,
}

impl Format {
    pub(super) fn for_file(path: &Path, content_type: &str) -> Option<Self> {
        match content_type {
            "text/markdown" | "text/x-markdown" => return Some(Self::Markdown),
            "text/html" | "application/xhtml+xml" => return Some(Self::Html),
            "" | "text/plain" | "application/octet-stream" => {}
            _ => return None,
        }
        let extension = path.extension()?;
        if ["md", "markdown"]
            .iter()
            .any(|ext| extension.eq_ignore_ascii_case(ext))
        {
            Some(Self::Markdown)
        } else if ["html", "htm", "xhtml"]
            .iter()
            .any(|ext| extension.eq_ignore_ascii_case(ext))
        {
            Some(Self::Html)
        } else {
            None
        }
    }

    pub(super) fn parse(self, source: &str) -> Option<Vec<Block>> {
        let blocks = match self {
            Self::Markdown => markdown(source),
            Self::Html => html(source)?,
        };
        (!blocks.is_empty()).then_some(blocks)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Heading,
    Paragraph,
    ListItem,
    Code,
}

pub(super) struct Block {
    kind: Kind,
    text: String,
}

fn push(blocks: &mut Vec<Block>, kind: Kind, text: &str) {
    if !text.trim().is_empty() {
        blocks.push(Block {
            kind,
            text: text.to_owned(),
        });
    }
}

fn fence(text: &str) -> Option<(u8, usize)> {
    let marker = *text.as_bytes().first()?;
    if !matches!(marker, b'\x60' | b'~') {
        return None;
    }
    let len = text.bytes().take_while(|byte| *byte == marker).count();
    (len >= 3).then_some((marker, len))
}

fn markdown(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph = String::new();
    let mut code = String::new();
    let mut open_fence = None;
    for line in source.lines() {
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
                let prefix = if matches!(prefix, "-" | "+" | "*") {
                    "•"
                } else {
                    prefix
                };
                push(
                    &mut blocks,
                    Kind::ListItem,
                    &format!("{prefix} {}", item.trim()),
                );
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

struct Html {
    blocks: Vec<Block>,
    kind: Kind,
    text: String,
    lists: Vec<Option<usize>>,
}

impl Html {
    fn flush(&mut self) {
        let text = if self.kind == Kind::Code {
            self.text.trim_matches('\n').to_owned()
        } else {
            self.text.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        push(&mut self.blocks, self.kind, &text);
        self.text.clear();
        self.kind = Kind::Paragraph;
    }

    fn tag(&mut self, name: &str, closing: bool) {
        if self.kind == Kind::Code && name != "pre" {
            return;
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "li" => {
                self.flush();
                if closing {
                    return;
                }
                self.kind = match name {
                    "pre" => Kind::Code,
                    "li" => {
                        if let Some(Some(number)) = self.lists.last_mut() {
                            self.text.push_str(&format!("{number}. "));
                            *number += 1;
                        } else {
                            self.text.push_str("• ");
                        }
                        Kind::ListItem
                    }
                    _ => Kind::Heading,
                };
            }
            "ol" | "ul" => {
                self.flush();
                if closing {
                    self.lists.pop();
                } else {
                    self.lists.push((name == "ol").then_some(1));
                }
            }
            "p" if self.kind == Kind::ListItem && !closing => {}
            "p" | "div" | "section" | "article" | "blockquote" | "br" | "hr" => self.flush(),
            _ => {}
        }
    }
}

fn tag_end(source: &str) -> Option<usize> {
    let mut quote = None;
    source.bytes().position(|byte| {
        match (quote, byte) {
            (Some(open), end) if open == end => quote = None,
            (None, b'\'' | b'"') => quote = Some(byte),
            (None, b'>') => return true,
            _ => {}
        }
        false
    })
}

fn html(source: &str) -> Option<Vec<Block>> {
    let lower = source.to_ascii_lowercase();
    let mut doc = Html {
        blocks: Vec::new(),
        kind: Kind::Paragraph,
        text: String::new(),
        lists: Vec::new(),
    };
    let mut offset = 0;
    while let Some(next) = source[offset..].find('<') {
        let start = offset + next;
        append_entities(&mut doc.text, &source[offset..start]);
        let tail = &source[start + 1..];
        if let Some(comment) = tail.strip_prefix("!--") {
            offset = start + 4 + comment.find("-->")? + 3;
            continue;
        }
        if !tail
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?'))
        {
            doc.text.push('<');
            offset = start + 1;
            continue;
        }
        let end = tag_end(tail)?;
        offset = start + end + 2;
        let tag = tail[..end].trim();
        let (closing, tag) = tag
            .strip_prefix('/')
            .map_or((false, tag), |tag| (true, tag));
        let name = tag
            .split(|c: char| c.is_ascii_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !closing
            && matches!(
                name.as_str(),
                "head" | "script" | "style" | "template" | "iframe" | "object" | "svg"
            )
        {
            let closing_tag = format!("</{name}");
            let (end_start, _) =
                lower[offset..]
                    .match_indices(&closing_tag)
                    .find(|(index, matched)| {
                        lower
                            .as_bytes()
                            .get(offset + index + matched.len())
                            .is_some_and(|byte| {
                                byte.is_ascii_whitespace() || matches!(byte, b'>' | b'/')
                            })
                    })?;
            offset += end_start;
            offset += tag_end(&source[offset..])? + 1;
        } else {
            doc.tag(&name, closing);
        }
    }
    append_entities(&mut doc.text, &source[offset..]);
    doc.flush();
    Some(doc.blocks)
}

fn append_entities(out: &mut String, mut text: &str) {
    while let Some(index) = text.find('&') {
        out.push_str(&text[..index]);
        text = &text[index + 1..];
        if let Some(end) = text.bytes().take(12).position(|byte| byte == b';')
            && let Some(character) = entity(&text[..end])
        {
            out.push(character);
            text = &text[end + 1..];
        } else {
            out.push('&');
        }
    }
    out.push_str(text);
}

fn entity(name: &str) -> Option<char> {
    let character = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        _ => {
            let number = name.strip_prefix('#')?;
            let value = if let Some(hex) = number.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                number.parse().ok()?
            };
            char::from_u32(value)?
        }
    };
    (character != '\0').then_some(character)
}

pub(super) fn fill(buffer: &gtk::TextBuffer, blocks: Vec<Block>) {
    let heading = gtk::TextTag::builder()
        .name("markup-heading")
        .weight(700)
        .scale(1.25)
        .build();
    let code = gtk::TextTag::builder()
        .name("markup-code")
        .family("monospace")
        .build();
    let tags = buffer.tag_table();
    tags.add(&heading);
    tags.add(&code);
    let mut cursor = buffer.end_iter();
    let mut previous = None;
    for block in blocks {
        if let Some(previous) = previous {
            let gap = if previous == Kind::ListItem && block.kind == Kind::ListItem {
                "\n"
            } else {
                "\n\n"
            };
            buffer.insert(&mut cursor, gap);
        }
        match block.kind {
            Kind::Heading => buffer.insert_with_tags(&mut cursor, &block.text, &[&heading]),
            Kind::Code => buffer.insert_with_tags(&mut cursor, &block.text, &[&code]),
            Kind::ListItem | Kind::Paragraph => buffer.insert(&mut cursor, &block.text),
        }
        previous = Some(block.kind);
    }
}
