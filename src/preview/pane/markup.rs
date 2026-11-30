//! Bounded, passive document previews built from text and native GTK tags.

use std::path::Path;

use gtk::prelude::*;

mod markdown;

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

    pub(super) fn parse(self, source: &str) -> Option<Document> {
        let blocks = match self {
            Self::Markdown => markdown::parse(source),
            Self::Html => html(source)?,
        };
        (!blocks.is_empty()).then_some(Document {
            blocks,
            markdown: matches!(self, Self::Markdown),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Heading,
    Paragraph,
    ListItem,
    Code,
}

pub(super) struct Document {
    blocks: Vec<Block>,
    markdown: bool,
}

enum Block {
    Text(Kind, String),
    Table(Vec<Vec<String>>),
}

fn push(blocks: &mut Vec<Block>, kind: Kind, text: &str) {
    if !text.trim().is_empty() {
        blocks.push(Block::Text(kind, text.to_owned()));
    }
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

fn fill(buffer: &gtk::TextBuffer, blocks: &[Block], markdown: bool) {
    let heading = gtk::TextTag::builder()
        .name("markup-heading")
        .weight(700)
        .scale(1.25)
        .build();
    let code = gtk::TextTag::builder()
        .name("markup-code")
        .family("monospace")
        .build();
    let strong = gtk::TextTag::builder()
        .name("markup-strong")
        .weight(700)
        .build();
    let tags = buffer.tag_table();
    tags.add(&heading);
    tags.add(&code);
    tags.add(&strong);
    let mut cursor = buffer.end_iter();
    let mut previous = None;
    for block in blocks {
        let Block::Text(kind, text) = block else {
            unreachable!()
        };
        let kind = *kind;
        if let Some(previous) = previous {
            let gap = if previous == Kind::ListItem && kind == Kind::ListItem {
                "\n"
            } else {
                "\n\n"
            };
            buffer.insert(&mut cursor, gap);
        }
        if kind == Kind::Code {
            buffer.insert_with_tags(&mut cursor, text, &[&code]);
        } else {
            let mut insert = |text: &str, style| {
                let mut tags = Vec::with_capacity(2);
                if kind == Kind::Heading {
                    tags.push(&heading);
                }
                match style {
                    Some(markdown::Inline::Code) => tags.push(&code),
                    Some(markdown::Inline::Strong) => tags.push(&strong),
                    None => {}
                }
                buffer.insert_with_tags(&mut cursor, text, &tags);
            };
            if markdown {
                markdown::inline(text, insert);
            } else {
                insert(text, None);
            }
        }
        previous = Some(kind);
    }
}

fn text_preview(blocks: &[Block], markdown: bool) -> gtk::TextView {
    let view = super::text_view(gtk::TextView::new(), false);
    view.set_wrap_mode(gtk::WrapMode::WordChar);
    fill(&view.buffer(), blocks, markdown);
    view
}

fn table_preview(rows: &[Vec<String>]) -> gtk::Widget {
    let grid = gtk::Grid::new();
    grid.add_css_class("fs-markdown-table");
    for (y, row) in rows.iter().enumerate() {
        for x in 0..rows[0].len() {
            let mut formatted = String::new();
            markdown::inline(row.get(x).map_or("", String::as_str), |text, style| {
                let text = gtk::glib::markup_escape_text(text);
                match style {
                    Some(markdown::Inline::Code) => formatted.push_str(&format!("<tt>{text}</tt>")),
                    Some(markdown::Inline::Strong) => formatted.push_str(&format!("<b>{text}</b>")),
                    None => formatted.push_str(&text),
                }
            });
            let label = gtk::Label::builder()
                .label(formatted)
                .use_markup(true)
                .xalign(0.0)
                .yalign(0.0)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .width_chars(5)
                .max_width_chars(32)
                .hexpand(true)
                .selectable(true)
                .build();
            label.add_css_class("fs-markdown-table-cell");
            if y == 0 {
                label.add_css_class("heading");
            }
            grid.attach(&label, x as i32, y as i32, 1, 1);
        }
    }
    if rows[0].len() <= 2 {
        grid.set_margin_start(12);
        grid.set_margin_end(12);
        return grid.upcast();
    }
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .margin_start(12)
        .margin_end(12)
        .child(&grid)
        .build()
        .upcast()
}

pub(super) fn widget(document: Document) -> gtk::Widget {
    let Document { blocks, markdown } = document;
    if blocks.iter().all(|block| matches!(block, Block::Text(..))) {
        return text_preview(&blocks, markdown).upcast();
    }
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("fs-markdown-document");
    let mut start = 0;
    // Keep large previews from constructing an unbounded number of GTK labels.
    let mut remaining_cells = 512usize;
    for (index, block) in blocks.iter().enumerate() {
        let Block::Table(rows) = block else { continue };
        if start < index {
            content.append(&text_preview(&blocks[start..index], markdown));
        }
        let cells = rows[0].len() * rows.len();
        if cells <= remaining_cells {
            remaining_cells -= cells;
            content.append(&table_preview(rows));
        } else {
            let text = rows
                .iter()
                .map(|row| row.join(" | "))
                .collect::<Vec<_>>()
                .join("\n");
            content.append(&text_preview(&[Block::Text(Kind::Code, text)], false));
        }
        start = index + 1;
    }
    if start < blocks.len() {
        content.append(&text_preview(&blocks[start..], markdown));
    }
    content.upcast()
}
