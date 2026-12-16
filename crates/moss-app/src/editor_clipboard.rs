use crate::state::{EditableBlock, State};
use crate::ui::editor_layout::{MAX_LIST_DEPTH, is_list_kind};
use moss_core::{Block, BlockKind, Page};
use rune::{
    ClipboardContent, TextEdit, Tx,
    edit::{Block as Paragraph, Mark, MarkRange},
};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedBlock {
    pub kind: BlockKind,
    pub depth: u32,
    pub checked: bool,
    pub text: String,
    pub marks: Vec<MarkRange>,
    /// True when the source had explicit block syntax (list marker, heading, HTML block tag).
    pub explicit_kind: bool,
}

impl ParsedBlock {
    fn plain(text: String, marks: Vec<MarkRange>, depth: u32) -> Self {
        Self {
            kind: BlockKind::Paragraph,
            depth,
            checked: false,
            text,
            marks,
            explicit_kind: false,
        }
    }
}

pub fn parse_clipboard(content: &ClipboardContent) -> Vec<ParsedBlock> {
    if let Some(html) = content.html()
        && !html.trim().is_empty()
        && should_parse_html(html, content.text())
    {
        let blocks = parse_html_blocks(html);
        if !blocks.is_empty() {
            return normalize_parsed_depths(blocks);
        }
    }
    let text = content.text();
    if text.is_empty() {
        return Vec::new();
    }
    normalize_parsed_depths(parse_markdown_or_text(text))
}

pub fn parse_plain_lines(text: &str) -> Vec<ParsedBlock> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.is_empty() {
        return Vec::new();
    }
    if !normalized.contains('\n') {
        return vec![ParsedBlock::plain(normalized, Vec::new(), 0)];
    }
    let lines: Vec<ParsedBlock> = normalized
        .split('\n')
        .filter(|line| !line.trim().is_empty())
        .map(|line| ParsedBlock::plain(line.to_owned(), Vec::new(), 0))
        .collect();
    if lines.is_empty() {
        vec![ParsedBlock::plain(normalized, Vec::new(), 0)]
    } else {
        lines
    }
}

fn should_parse_html(html: &str, plain: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    if lower.contains("data-moss-kind") {
        return true;
    }
    let has_semantic_structure = [
        "<li",
        "<ul",
        "<ol",
        "<h1",
        "<h2",
        "<h3",
        "<h4",
        "<h5",
        "<h6",
        "<blockquote",
        "<pre",
        "<hr",
        "<strong",
        "<b>",
        "<b ",
        "<em",
        "<i>",
        "<i ",
        "<u>",
        "<u ",
        "<s>",
        "<s ",
        "<del",
        "<strike",
        "<code",
        "<a ",
        "<input",
        "font-weight:bold",
        "font-weight: bold",
        "font-weight:700",
        "font-weight: 700",
        "font-weight:600",
        "font-weight: 600",
        "font-style:italic",
        "font-style: italic",
        "line-through",
        "underline",
    ]
    .iter()
    .any(|needle| lower.contains(needle));
    if has_semantic_structure {
        return true;
    }
    // If HTML is only unstyled <div>/<p>/<span> wrappers (e.g. copied raw Markdown from an editor),
    // prefer the Markdown parser when the plain text looks like Markdown.
    if looks_like_markdown(plain) {
        return false;
    }
    lower.contains("<p") || lower.contains("<div") || lower.contains("<br")
}

fn looks_like_markdown(text: &str) -> bool {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    normalized.lines().any(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with("- ")
            || trimmed.starts_with("* ")
            || trimmed.starts_with("+ ")
            || trimmed.starts_with("• ")
            || trimmed.starts_with("[] ")
            || trimmed.starts_with("[ ] ")
            || trimmed.starts_with("[x] ")
            || trimmed.starts_with("[X] ")
            || trimmed.starts_with("# ")
            || trimmed.starts_with("## ")
            || trimmed.starts_with("### ")
            || trimmed.starts_with("> ")
            || trimmed.starts_with("```")
            || parse_numbered_prefix(trimmed).is_some()
            || trimmed.contains("**")
            || (trimmed.contains("](") && trimmed.contains('['))
    })
}

fn normalize_parsed_depths(mut blocks: Vec<ParsedBlock>) -> Vec<ParsedBlock> {
    let min_depth = blocks.iter().map(|b| b.depth).min().unwrap_or(0);
    if min_depth > 0 {
        for b in &mut blocks {
            b.depth -= min_depth;
        }
    }
    let mut prev_depth = 0u32;
    for (idx, b) in blocks.iter_mut().enumerate() {
        let max_allowed = if idx == 0 {
            0
        } else {
            (prev_depth + 1).min(MAX_LIST_DEPTH)
        };
        if b.depth > max_allowed {
            b.depth = max_allowed;
        }
        prev_depth = b.depth;
    }
    blocks
}

// ---------------------------------------------------------------------------
// Markdown + multi-line plain text parser
// ---------------------------------------------------------------------------

fn parse_numbered_prefix(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 || i > 6 || i + 1 >= bytes.len() {
        return None;
    }
    if (bytes[i] == b'.' || bytes[i] == b')') && bytes[i + 1] == b' ' {
        Some(i + 2)
    } else {
        None
    }
}

fn parse_nested_alpha_or_roman_prefix(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let dot = bytes.iter().position(|&b| b == b'.')?;
    if dot == 0 || dot > 4 || dot + 1 >= bytes.len() || bytes[dot + 1] != b' ' {
        return None;
    }
    let token = &s[..dot];
    let is_single_lower = token.len() == 1 && token.bytes().all(|b| b.is_ascii_lowercase());
    let is_roman = matches!(
        token,
        "i" | "ii" | "iii" | "iv" | "v" | "vi" | "vii" | "viii" | "ix" | "x"
    );
    (is_single_lower || is_roman).then_some(dot + 2)
}

fn is_divider_line(trimmed: &str) -> bool {
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.len() < 3 {
        return false;
    }
    let first = compact.as_bytes()[0];
    matches!(first, b'-' | b'*' | b'_') && compact.bytes().all(|b| b == first)
}

fn detect_indent_unit(lines: &[&str]) -> usize {
    let mut min_spaces: Option<usize> = None;
    for line in lines {
        if line.trim().is_empty() || line.starts_with('\t') {
            continue;
        }
        let spaces = line.bytes().take_while(|&b| b == b' ').count();
        if spaces >= 2 {
            min_spaces = Some(min_spaces.map_or(spaces, |cur| cur.min(spaces)));
        }
    }
    min_spaces.unwrap_or(2).clamp(2, 4)
}

fn measure_indent(line: &str, indent_unit: usize) -> (u32, &str) {
    let mut spaces = 0usize;
    let mut byte_idx = 0usize;
    for (idx, ch) in line.char_indices() {
        match ch {
            ' ' => {
                spaces += 1;
                byte_idx = idx + 1;
            }
            '\t' => {
                spaces += indent_unit;
                byte_idx = idx + 1;
            }
            _ => break,
        }
    }
    let depth = (spaces / indent_unit).min(MAX_LIST_DEPTH as usize) as u32;
    (depth, &line[byte_idx..])
}

pub fn parse_markdown_or_text(text: &str) -> Vec<ParsedBlock> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    if lines.len() == 1 {
        let line = lines[0];
        if line.is_empty() {
            return Vec::new();
        }
        let parsed = parse_markdown_line(line, 0);
        return vec![parsed];
    }

    let indent_unit = detect_indent_unit(&lines);
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        let (depth, rest) = measure_indent(line, indent_unit);
        let trimmed = rest.trim_end();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fence = &trimmed[..3];
            let mut code_lines = Vec::new();
            i += 1;
            while i < lines.len() {
                if lines[i].trim().starts_with(fence) {
                    i += 1;
                    break;
                }
                code_lines.push(lines[i]);
                i += 1;
            }
            out.push(ParsedBlock {
                kind: BlockKind::Code,
                depth,
                checked: false,
                text: code_lines.join("\n"),
                marks: Vec::new(),
                explicit_kind: true,
            });
            continue;
        }
        out.push(parse_markdown_line(trimmed, depth));
        i += 1;
    }
    out
}

fn parse_markdown_line(rest: &str, depth: u32) -> ParsedBlock {
    if is_divider_line(rest) {
        return ParsedBlock {
            kind: BlockKind::Divider,
            depth: 0,
            checked: false,
            text: String::new(),
            marks: Vec::new(),
            explicit_kind: true,
        };
    }

    // Check task list prefixes first (before bullet prefixes).
    for (prefix, checked) in [
        ("- [ ] ", false),
        ("* [ ] ", false),
        ("+ [ ] ", false),
        ("[ ] ", false),
        ("[] ", false),
        ("- [x] ", true),
        ("- [X] ", true),
        ("* [x] ", true),
        ("* [X] ", true),
        ("+ [x] ", true),
        ("+ [X] ", true),
        ("[x] ", true),
        ("[X] ", true),
        ("☐ ", false),
        ("☑ ", true),
        ("✓ ", true),
    ] {
        if let Some(body) = rest.strip_prefix(prefix) {
            let (text, marks) = parse_inline_markdown(body);
            return ParsedBlock {
                kind: BlockKind::Todo,
                depth,
                checked,
                text,
                marks,
                explicit_kind: true,
            };
        }
    }

    // Headings
    for (prefix, kind) in [
        ("### ", BlockKind::Heading3),
        ("## ", BlockKind::Heading2),
        ("# ", BlockKind::Heading1),
    ] {
        if let Some(body) = rest.strip_prefix(prefix) {
            let (text, marks) = parse_inline_markdown(body);
            return ParsedBlock {
                kind,
                depth: 0,
                checked: false,
                text,
                marks,
                explicit_kind: true,
            };
        }
    }

    // Quote
    if let Some(body) = rest.strip_prefix("> ") {
        let (text, marks) = parse_inline_markdown(body);
        return ParsedBlock {
            kind: BlockKind::Quote,
            depth,
            checked: false,
            text,
            marks,
            explicit_kind: true,
        };
    }

    // Bulleted list
    for prefix in ["- ", "* ", "+ ", "• ", "◦ ", "▪ "] {
        if let Some(body) = rest.strip_prefix(prefix) {
            let (text, marks) = parse_inline_markdown(body);
            return ParsedBlock {
                kind: BlockKind::BulletedList,
                depth,
                checked: false,
                text,
                marks,
                explicit_kind: true,
            };
        }
    }

    // Numbered list
    if let Some(offset) = parse_numbered_prefix(rest).or_else(|| {
        (depth > 0)
            .then(|| parse_nested_alpha_or_roman_prefix(rest))
            .flatten()
    }) {
        let (text, marks) = parse_inline_markdown(&rest[offset..]);
        return ParsedBlock {
            kind: BlockKind::NumberedList,
            depth,
            checked: false,
            text,
            marks,
            explicit_kind: true,
        };
    }

    let (text, marks) = parse_inline_markdown(rest);
    ParsedBlock::plain(text, marks, depth)
}

fn is_safe_url(url: &str) -> bool {
    url.starts_with("https://")
        || url.starts_with("http://")
        || url.starts_with("mailto:")
        || url.starts_with("moss-page:")
}

pub fn parse_inline_markdown(input: &str) -> (String, Vec<MarkRange>) {
    let mut out = String::with_capacity(input.len());
    let mut marks = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        // Inline code: `code`
        if bytes[i] == b'`'
            && let Some(rel_end) = input[i + 1..].find('`')
            && rel_end > 0
        {
            let start = out.len();
            let content = &input[i + 1..i + 1 + rel_end];
            out.push_str(content);
            marks.push(MarkRange::new(start..out.len(), Mark::Code));
            i = i + 1 + rel_end + 1;
            continue;
        }

        // Markdown link: [label](url)
        if bytes[i] == b'['
            && let Some(close_bracket) = input[i + 1..].find("](")
        {
            let label_start = i + 1;
            let label_end = label_start + close_bracket;
            let url_start = label_end + 2;
            if let Some(close_paren) = input[url_start..].find(')') {
                let label = &input[label_start..label_end];
                let url = input[url_start..url_start + close_paren].trim();
                if !label.is_empty() && is_safe_url(url) {
                    let start = out.len();
                    out.push_str(label);
                    marks.push(MarkRange::new(start..out.len(), Mark::Link(url.to_owned())));
                    i = url_start + close_paren + 1;
                    continue;
                }
            }
        }

        // Bold: **text**
        if input[i..].starts_with("**")
            && let Some(rel_end) = input[i + 2..].find("**")
            && rel_end > 0
        {
            let inner = &input[i + 2..i + 2 + rel_end];
            if !inner.starts_with(' ') && !inner.ends_with(' ') {
                let start = out.len();
                let (inner_text, inner_marks) = parse_inline_markdown(inner);
                out.push_str(&inner_text);
                let end = out.len();
                if end > start {
                    marks.push(MarkRange::new(start..end, Mark::Bold));
                    for m in inner_marks {
                        marks.push(MarkRange::new(m.start + start..m.end + start, m.mark));
                    }
                }
                i = i + 2 + rel_end + 2;
                continue;
            }
        }

        // Strikethrough: ~~text~~
        if input[i..].starts_with("~~")
            && let Some(rel_end) = input[i + 2..].find("~~")
            && rel_end > 0
        {
            let inner = &input[i + 2..i + 2 + rel_end];
            if !inner.starts_with(' ') && !inner.ends_with(' ') {
                let start = out.len();
                let (inner_text, inner_marks) = parse_inline_markdown(inner);
                out.push_str(&inner_text);
                let end = out.len();
                if end > start {
                    marks.push(MarkRange::new(start..end, Mark::Strike));
                    for m in inner_marks {
                        marks.push(MarkRange::new(m.start + start..m.end + start, m.mark));
                    }
                }
                i = i + 2 + rel_end + 2;
                continue;
            }
        }

        // Italic: *text*
        if bytes[i] == b'*'
            && !input[i..].starts_with("**")
            && let Some(rel_end) = input[i + 1..].find('*')
            && rel_end > 0
        {
            let inner = &input[i + 1..i + 1 + rel_end];
            if !inner.starts_with(' ') && !inner.ends_with(' ') {
                let start = out.len();
                let (inner_text, inner_marks) = parse_inline_markdown(inner);
                out.push_str(&inner_text);
                let end = out.len();
                if end > start {
                    marks.push(MarkRange::new(start..end, Mark::Italic));
                    for m in inner_marks {
                        marks.push(MarkRange::new(m.start + start..m.end + start, m.mark));
                    }
                }
                i = i + 1 + rel_end + 1;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    (out, marks)
}

// ---------------------------------------------------------------------------
// HTML clipboard parser
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum HtmlListKind {
    Bulleted,
    Numbered,
    Todo,
}

#[derive(Default)]
struct ActiveBlock {
    kind: BlockKind,
    depth: u32,
    checked: bool,
    explicit_kind: bool,
    text: String,
    marks: Vec<MarkRange>,
    in_pre: bool,
    has_content: bool,
}

impl ActiveBlock {
    fn push_text(&mut self, raw: &str, active_marks: &[Mark]) {
        if raw.is_empty() {
            return;
        }
        let start = self.text.len();
        if self.in_pre {
            self.text.push_str(raw);
        } else {
            let mut prev_space = self.text.is_empty()
                || self
                    .text
                    .chars()
                    .last()
                    .is_some_and(|c| c == ' ' || c == '\n');
            for ch in raw.chars() {
                if ch == '\u{00A0}' {
                    self.text.push(' ');
                    prev_space = true;
                } else if ch.is_whitespace() {
                    if !prev_space {
                        self.text.push(' ');
                        prev_space = true;
                    }
                } else {
                    self.text.push(ch);
                    prev_space = false;
                }
            }
        }
        let end = self.text.len();
        if end > start {
            self.has_content = true;
            for mark in active_marks {
                push_or_extend_mark(&mut self.marks, start, end, mark.clone());
            }
        }
    }

    fn push_newline(&mut self) {
        self.text.push('\n');
        self.has_content = true;
    }

    fn finish(mut self) -> Option<ParsedBlock> {
        if !self.in_pre {
            let leading = self.text.len() - self.text.trim_start_matches(' ').len();
            if leading > 0 {
                self.text.drain(..leading);
                for m in &mut self.marks {
                    m.start = m.start.saturating_sub(leading);
                    m.end = m.end.saturating_sub(leading);
                }
            }
            let trimmed_len = self.text.trim_end_matches(' ').len();
            if trimmed_len < self.text.len() {
                self.text.truncate(trimmed_len);
                for m in &mut self.marks {
                    m.end = m.end.min(trimmed_len);
                }
            }
            self.marks.retain(|m| m.start < m.end);
        }
        if self.kind == BlockKind::Divider {
            return Some(ParsedBlock {
                kind: BlockKind::Divider,
                depth: 0,
                checked: false,
                text: String::new(),
                marks: Vec::new(),
                explicit_kind: true,
            });
        }
        if self.text.is_empty() && !self.explicit_kind {
            return None;
        }
        if self.text.is_empty() && self.kind == BlockKind::Paragraph {
            return None;
        }
        Some(ParsedBlock {
            kind: self.kind,
            depth: self.depth,
            checked: self.checked,
            text: self.text,
            marks: self.marks,
            explicit_kind: self.explicit_kind,
        })
    }
}

fn push_or_extend_mark(marks: &mut Vec<MarkRange>, start: usize, end: usize, mark: Mark) {
    if let Some(prev) = marks
        .iter_mut()
        .rev()
        .find(|m| m.mark == mark && m.end == start)
    {
        prev.end = end;
    } else {
        marks.push(MarkRange::new(start..end, mark));
    }
}

fn decode_html_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(semi) = s[i..].find(';').filter(|&pos| pos <= 12)
        {
            let entity = &s[i + 1..i + semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" | "#x27" | "#X27" => Some('\''),
                "nbsp" => Some('\u{00A0}'),
                "ndash" => Some('–'),
                "mdash" => Some('—'),
                "hellip" => Some('…'),
                "bull" => Some('•'),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                i += semi + 1;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn attr_value(attrs: &str, name: &str) -> Option<String> {
    let lower = attrs.to_ascii_lowercase();
    let needle = format!("{name}=");
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find(&needle) {
        let pos = search_from + rel;
        let boundary_ok = pos == 0
            || !attrs.as_bytes()[pos - 1].is_ascii_alphanumeric()
                && attrs.as_bytes()[pos - 1] != b'-';
        if !boundary_ok {
            search_from = pos + needle.len();
            continue;
        }
        let rest = attrs[pos + needle.len()..].trim_start();
        if let Some(stripped) = rest.strip_prefix('"') {
            let end = stripped.find('"').unwrap_or(stripped.len());
            return Some(decode_html_entities(&stripped[..end]));
        }
        if let Some(stripped) = rest.strip_prefix('\'') {
            let end = stripped.find('\'').unwrap_or(stripped.len());
            return Some(decode_html_entities(&stripped[..end]));
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        return Some(decode_html_entities(&rest[..end]));
    }
    None
}

fn has_bool_attr(attrs: &str, name: &str) -> bool {
    let lower = attrs.to_ascii_lowercase();
    lower
        .split(|c: char| c.is_whitespace() || c == '=' || c == '/')
        .any(|tok| tok == name)
}

fn moss_kind_from_attr(value: &str) -> Option<BlockKind> {
    match value {
        "paragraph" => Some(BlockKind::Paragraph),
        "heading_1" | "h1" => Some(BlockKind::Heading1),
        "heading_2" | "h2" => Some(BlockKind::Heading2),
        "heading_3" | "h3" => Some(BlockKind::Heading3),
        "bulleted_list" | "bullet" => Some(BlockKind::BulletedList),
        "numbered_list" | "numbered" => Some(BlockKind::NumberedList),
        "todo" => Some(BlockKind::Todo),
        "toggle" => Some(BlockKind::Toggle),
        "quote" => Some(BlockKind::Quote),
        "callout" => Some(BlockKind::Callout),
        "code" => Some(BlockKind::Code),
        "divider" => Some(BlockKind::Divider),
        _ => None,
    }
}

fn style_marks(attrs: &str) -> Vec<Mark> {
    let Some(style) = attr_value(attrs, "style") else {
        return Vec::new();
    };
    let lower = style.to_ascii_lowercase();
    let mut out = Vec::new();
    for decl in lower.split(';') {
        let Some((prop, val)) = decl.split_once(':') else {
            continue;
        };
        let prop = prop.trim();
        let val = val.trim();
        match prop {
            "font-weight" => {
                if val == "bold" || val == "bolder" || val.parse::<u32>().is_ok_and(|w| w >= 600) {
                    out.push(Mark::Bold);
                }
            }
            "font-style" => {
                if val == "italic" || val == "oblique" {
                    out.push(Mark::Italic);
                }
            }
            "text-decoration" | "text-decoration-line" => {
                if val.contains("underline") {
                    out.push(Mark::Underline);
                }
                if val.contains("line-through") {
                    out.push(Mark::Strike);
                }
            }
            _ => {}
        }
    }
    out
}

pub fn parse_html_blocks(html: &str) -> Vec<ParsedBlock> {
    let mut out: Vec<ParsedBlock> = Vec::new();
    let mut current: Option<ActiveBlock> = None;
    let mut list_stack: Vec<HtmlListKind> = Vec::new();
    let mut li_depth_stack: Vec<u32> = Vec::new();
    let mut mark_stack: Vec<(String, Vec<Mark>)> = Vec::new();
    let mut skip_depth: usize = 0;
    let mut in_pre_depth: usize = 0;

    let flush = |current: &mut Option<ActiveBlock>, out: &mut Vec<ParsedBlock>| {
        if let Some(block) = current.take()
            && let Some(parsed) = block.finish()
        {
            out.push(parsed);
        }
    };

    let active_marks = |mark_stack: &[(String, Vec<Mark>)]| -> Vec<Mark> {
        let mut marks = Vec::new();
        for (_, list) in mark_stack {
            for m in list {
                if !marks.contains(m) {
                    marks.push(m.clone());
                }
            }
        }
        marks
    };

    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            // HTML comment <!-- ... -->
            if html[i..].starts_with("<!--") {
                if let Some(end) = html[i + 4..].find("-->") {
                    i = i + 4 + end + 3;
                } else {
                    break;
                }
                continue;
            }
            let Some(close_rel) = html[i + 1..].find('>') else {
                break;
            };
            let raw_tag = html[i + 1..i + 1 + close_rel].trim();
            i = i + 1 + close_rel + 1;
            if raw_tag.is_empty() || raw_tag.starts_with('!') || raw_tag.starts_with('?') {
                continue;
            }
            let is_closing = raw_tag.starts_with('/');
            let self_closing = raw_tag.ends_with('/');
            let body = raw_tag.trim_start_matches('/').trim_end_matches('/').trim();
            let (tag_name_raw, attrs) = match body.find(|c: char| c.is_whitespace()) {
                Some(pos) => (&body[..pos], &body[pos..]),
                None => (body, ""),
            };
            let tag = tag_name_raw.to_ascii_lowercase();

            if matches!(
                tag.as_str(),
                "style" | "script" | "head" | "title" | "noscript"
            ) {
                if is_closing {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if !self_closing {
                    skip_depth += 1;
                }
                continue;
            }
            if skip_depth > 0 {
                continue;
            }

            if is_closing {
                match tag.as_str() {
                    "ul" | "ol" => {
                        flush(&mut current, &mut out);
                        list_stack.pop();
                    }
                    "li" => {
                        flush(&mut current, &mut out);
                        li_depth_stack.pop();
                    }
                    "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "blockquote" | "tr" => {
                        flush(&mut current, &mut out);
                    }
                    "pre" => {
                        flush(&mut current, &mut out);
                        in_pre_depth = in_pre_depth.saturating_sub(1);
                    }
                    _ => {
                        if let Some(pos) = mark_stack.iter().rposition(|(t, _)| t == &tag) {
                            mark_stack.remove(pos);
                        }
                    }
                }
                continue;
            }

            // Opening tag
            match tag.as_str() {
                "br" => {
                    if let Some(block) = current.as_mut() {
                        block.push_newline();
                    }
                }
                "hr" => {
                    flush(&mut current, &mut out);
                    out.push(ParsedBlock {
                        kind: BlockKind::Divider,
                        depth: 0,
                        checked: false,
                        text: String::new(),
                        marks: Vec::new(),
                        explicit_kind: true,
                    });
                }
                "ul" => {
                    flush(&mut current, &mut out);
                    let list_kind =
                        if attr_value(attrs, "data-moss-list").as_deref() == Some("todo") {
                            HtmlListKind::Todo
                        } else {
                            HtmlListKind::Bulleted
                        };
                    if !self_closing {
                        list_stack.push(list_kind);
                    }
                }
                "ol" => {
                    flush(&mut current, &mut out);
                    if !self_closing {
                        list_stack.push(HtmlListKind::Numbered);
                    }
                }
                "li" => {
                    flush(&mut current, &mut out);
                    let list_kind = list_stack.last().copied().unwrap_or(HtmlListKind::Bulleted);
                    let mut depth = list_stack.len().saturating_sub(1) as u32;
                    if let Some(aria) = attr_value(attrs, "aria-level")
                        .and_then(|v| v.parse::<u32>().ok())
                        .filter(|&v| v > 0)
                    {
                        depth = depth.max(aria - 1);
                    }
                    if let Some(moss_depth) =
                        attr_value(attrs, "data-moss-depth").and_then(|v| v.parse::<u32>().ok())
                    {
                        depth = moss_depth;
                    }
                    depth = depth.min(MAX_LIST_DEPTH);
                    let kind = attr_value(attrs, "data-moss-kind")
                        .and_then(|v| moss_kind_from_attr(&v))
                        .unwrap_or(match list_kind {
                            HtmlListKind::Bulleted => BlockKind::BulletedList,
                            HtmlListKind::Numbered => BlockKind::NumberedList,
                            HtmlListKind::Todo => BlockKind::Todo,
                        });
                    let checked = attr_value(attrs, "data-moss-checked").as_deref() == Some("true")
                        || attr_value(attrs, "data-checked").as_deref() == Some("true");
                    if !self_closing {
                        li_depth_stack.push(depth);
                    }
                    current = Some(ActiveBlock {
                        kind,
                        depth,
                        checked,
                        explicit_kind: true,
                        ..Default::default()
                    });
                }
                "input" => {
                    if attr_value(attrs, "type").as_deref() == Some("checkbox") {
                        let checked = has_bool_attr(attrs, "checked");
                        if let Some(block) = current.as_mut() {
                            block.kind = BlockKind::Todo;
                            block.checked = checked;
                            block.explicit_kind = true;
                        }
                    }
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    flush(&mut current, &mut out);
                    let kind = match tag.as_str() {
                        "h1" => BlockKind::Heading1,
                        "h2" => BlockKind::Heading2,
                        _ => BlockKind::Heading3,
                    };
                    let depth = attr_value(attrs, "data-moss-depth")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(0)
                        .min(MAX_LIST_DEPTH);
                    current = Some(ActiveBlock {
                        kind,
                        depth,
                        explicit_kind: true,
                        ..Default::default()
                    });
                }
                "blockquote" => {
                    flush(&mut current, &mut out);
                    let depth = attr_value(attrs, "data-moss-depth")
                        .and_then(|v| v.parse::<u32>().ok())
                        .or_else(|| li_depth_stack.last().map(|&d| d + 1))
                        .unwrap_or(0)
                        .min(MAX_LIST_DEPTH);
                    current = Some(ActiveBlock {
                        kind: BlockKind::Quote,
                        depth,
                        explicit_kind: true,
                        ..Default::default()
                    });
                }
                "pre" => {
                    flush(&mut current, &mut out);
                    let depth = attr_value(attrs, "data-moss-depth")
                        .and_then(|v| v.parse::<u32>().ok())
                        .or_else(|| li_depth_stack.last().map(|&d| d + 1))
                        .unwrap_or(0)
                        .min(MAX_LIST_DEPTH);
                    if !self_closing {
                        in_pre_depth += 1;
                    }
                    current = Some(ActiveBlock {
                        kind: BlockKind::Code,
                        depth,
                        explicit_kind: true,
                        in_pre: true,
                        ..Default::default()
                    });
                }
                "p" | "div" => {
                    // If inside an <li> that hasn't emitted text yet and this <p>/<div> has no
                    // explicit Moss kind override, reuse the active <li> block.
                    let moss_kind =
                        attr_value(attrs, "data-moss-kind").and_then(|v| moss_kind_from_attr(&v));
                    let moss_depth =
                        attr_value(attrs, "data-moss-depth").and_then(|v| v.parse::<u32>().ok());
                    let moss_checked =
                        attr_value(attrs, "data-moss-checked").as_deref() == Some("true");
                    let reuse_li = moss_kind.is_none()
                        && current.as_ref().is_some_and(|b| {
                            is_list_kind(b.kind) && !b.has_content && b.text.is_empty()
                        });
                    if !reuse_li {
                        flush(&mut current, &mut out);
                        let depth = moss_depth
                            .or_else(|| li_depth_stack.last().map(|&d| d + 1))
                            .unwrap_or(0)
                            .min(MAX_LIST_DEPTH);
                        current = Some(ActiveBlock {
                            kind: moss_kind.unwrap_or(BlockKind::Paragraph),
                            depth,
                            checked: moss_checked,
                            explicit_kind: moss_kind.is_some(),
                            ..Default::default()
                        });
                    }
                }
                _ => {
                    if !self_closing {
                        let mut added = style_marks(attrs);
                        match tag.as_str() {
                            "b" | "strong" => added.push(Mark::Bold),
                            "i" | "em" => added.push(Mark::Italic),
                            "u" => added.push(Mark::Underline),
                            "s" | "del" | "strike" => added.push(Mark::Strike),
                            "code" if in_pre_depth == 0 => added.push(Mark::Code),
                            "a" => {
                                if let Some(href) = attr_value(attrs, "href")
                                    && is_safe_url(href.trim())
                                {
                                    added.push(Mark::Link(href.trim().to_owned()));
                                }
                            }
                            _ => {}
                        }
                        if !added.is_empty() {
                            mark_stack.push((tag, added));
                        }
                    }
                }
            }
        } else {
            let next_tag = html[i..].find('<').map_or(html.len(), |rel| i + rel);
            let raw_text = decode_html_entities(&html[i..next_tag]);
            i = next_tag;
            if skip_depth > 0 {
                continue;
            }
            let meaningful = in_pre_depth > 0 || !raw_text.trim().is_empty() || current.is_some();
            if meaningful {
                let block = current.get_or_insert_with(|| ActiveBlock {
                    kind: BlockKind::Paragraph,
                    depth: li_depth_stack
                        .last()
                        .map_or(0, |&d| (d + 1).min(MAX_LIST_DEPTH)),
                    in_pre: in_pre_depth > 0,
                    ..Default::default()
                });
                let marks = active_marks(&mark_stack);
                block.push_text(&raw_text, &marks);
            }
        }
    }
    flush(&mut current, &mut out);
    out
}

// ---------------------------------------------------------------------------
// Copy serializer (Markdown plain text + semantic Moss HTML)
// ---------------------------------------------------------------------------

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn kind_attr(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Paragraph => "paragraph",
        BlockKind::Heading1 => "heading_1",
        BlockKind::Heading2 => "heading_2",
        BlockKind::Heading3 => "heading_3",
        BlockKind::BulletedList => "bulleted_list",
        BlockKind::NumberedList => "numbered_list",
        BlockKind::Todo => "todo",
        BlockKind::Toggle => "toggle",
        BlockKind::Quote => "quote",
        BlockKind::Callout => "callout",
        BlockKind::Code => "code",
        BlockKind::Divider => "divider",
        _ => "paragraph",
    }
}

fn render_inline_html(text: &str, marks: &[MarkRange]) -> String {
    if marks.is_empty() {
        return escape_html(text).replace('\n', "<br>");
    }
    let mut cuts = vec![0usize, text.len()];
    for m in marks {
        if m.start <= text.len() && text.is_char_boundary(m.start) {
            cuts.push(m.start);
        }
        if m.end <= text.len() && text.is_char_boundary(m.end) {
            cuts.push(m.end);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();

    let mut out = String::new();
    for pair in cuts.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        if start >= end {
            continue;
        }
        let slice = &text[start..end];
        let mut active: Vec<&Mark> = marks
            .iter()
            .filter(|m| m.start <= start && m.end >= end)
            .map(|m| &m.mark)
            .collect();
        // Open tags
        for mark in &active {
            match mark {
                Mark::Link(url) => {
                    out.push_str("<a href=\"");
                    out.push_str(&escape_html(url));
                    out.push_str("\">");
                }
                Mark::Bold => out.push_str("<strong>"),
                Mark::Italic => out.push_str("<em>"),
                Mark::Underline => out.push_str("<u>"),
                Mark::Strike => out.push_str("<s>"),
                Mark::Code => out.push_str("<code>"),
                _ => {}
            }
        }
        out.push_str(&escape_html(slice).replace('\n', "<br>"));
        active.reverse();
        for mark in &active {
            match mark {
                Mark::Link(_) => out.push_str("</a>"),
                Mark::Bold => out.push_str("</strong>"),
                Mark::Italic => out.push_str("</em>"),
                Mark::Underline => out.push_str("</u>"),
                Mark::Strike => out.push_str("</s>"),
                Mark::Code => out.push_str("</code>"),
                _ => {}
            }
        }
    }
    out
}

pub fn serialize_blocks(
    blocks: &[&EditableBlock],
    links: &BTreeMap<String, Page>,
) -> ClipboardContent {
    let min_depth = blocks.iter().map(|b| b.block.depth).min().unwrap_or(0);
    let mut plain_lines = Vec::with_capacity(blocks.len());
    let mut html_parts = Vec::with_capacity(blocks.len());
    let mut num_counts: Vec<usize> = Vec::new();

    for b in blocks {
        let depth = b.block.depth.saturating_sub(min_depth);
        let indent = "  ".repeat(depth as usize);
        match b.block.kind {
            BlockKind::NumberedList => {
                let d = depth as usize;
                if num_counts.len() <= d {
                    num_counts.resize(d + 1, 0);
                } else {
                    num_counts.truncate(d + 1);
                }
                num_counts[d] += 1;
                let n = num_counts[d];
                plain_lines.push(format!("{indent}{n}. {}", b.edit.text));
                html_parts.push(format!(
                    "<ol><li data-moss-kind=\"numbered_list\" data-moss-depth=\"{depth}\">{}</li></ol>",
                    render_inline_html(&b.edit.text, b.edit.marks())
                ));
            }
            BlockKind::BulletedList => {
                num_counts.truncate(depth as usize);
                plain_lines.push(format!("{indent}- {}", b.edit.text));
                html_parts.push(format!(
                    "<ul><li data-moss-kind=\"bulleted_list\" data-moss-depth=\"{depth}\">{}</li></ul>",
                    render_inline_html(&b.edit.text, b.edit.marks())
                ));
            }
            BlockKind::Todo => {
                num_counts.truncate(depth as usize);
                let box_str = if b.block.checked { "[x]" } else { "[ ]" };
                let checked = if b.block.checked { "true" } else { "false" };
                let input_checked = if b.block.checked { " checked" } else { "" };
                plain_lines.push(format!("{indent}- {box_str} {}", b.edit.text));
                html_parts.push(format!(
                    "<ul data-moss-list=\"todo\"><li data-moss-kind=\"todo\" data-moss-depth=\"{depth}\" data-moss-checked=\"{checked}\"><input type=\"checkbox\"{input_checked}>{}</li></ul>",
                    render_inline_html(&b.edit.text, b.edit.marks())
                ));
            }
            BlockKind::Heading1 => {
                num_counts.clear();
                plain_lines.push(format!("# {}", b.edit.text));
                html_parts.push(format!(
                    "<h1 data-moss-kind=\"heading_1\" data-moss-depth=\"{depth}\">{}</h1>",
                    render_inline_html(&b.edit.text, b.edit.marks())
                ));
            }
            BlockKind::Heading2 => {
                num_counts.clear();
                plain_lines.push(format!("## {}", b.edit.text));
                html_parts.push(format!(
                    "<h2 data-moss-kind=\"heading_2\" data-moss-depth=\"{depth}\">{}</h2>",
                    render_inline_html(&b.edit.text, b.edit.marks())
                ));
            }
            BlockKind::Heading3 => {
                num_counts.clear();
                plain_lines.push(format!("### {}", b.edit.text));
                html_parts.push(format!(
                    "<h3 data-moss-kind=\"heading_3\" data-moss-depth=\"{depth}\">{}</h3>",
                    render_inline_html(&b.edit.text, b.edit.marks())
                ));
            }
            BlockKind::Quote => {
                if depth == 0 {
                    num_counts.clear();
                } else {
                    num_counts.truncate(depth as usize);
                }
                plain_lines.push(format!("{indent}> {}", b.edit.text));
                html_parts.push(format!(
                    "<blockquote data-moss-kind=\"quote\" data-moss-depth=\"{depth}\">{}</blockquote>",
                    render_inline_html(&b.edit.text, b.edit.marks())
                ));
            }
            BlockKind::Code => {
                if depth == 0 {
                    num_counts.clear();
                } else {
                    num_counts.truncate(depth as usize);
                }
                plain_lines.push(format!("```\n{}\n```", b.edit.text));
                html_parts.push(format!(
                    "<pre data-moss-kind=\"code\" data-moss-depth=\"{depth}\"><code>{}</code></pre>",
                    escape_html(&b.edit.text)
                ));
            }
            BlockKind::Divider => {
                num_counts.clear();
                plain_lines.push("---".into());
                html_parts.push("<hr>".into());
            }
            BlockKind::Toggle | BlockKind::Callout => {
                if depth == 0 {
                    num_counts.clear();
                } else {
                    num_counts.truncate(depth as usize);
                }
                plain_lines.push(format!("{indent}{}", b.edit.text));
                html_parts.push(format!(
                    "<p data-moss-kind=\"{}\" data-moss-depth=\"{depth}\">{}</p>",
                    kind_attr(b.block.kind),
                    render_inline_html(&b.edit.text, b.edit.marks())
                ));
            }
            BlockKind::ChildPage => {
                num_counts.clear();
                let title = b.block.config["page_id"]
                    .as_str()
                    .and_then(|id| links.get(id))
                    .map(|p| p.title.clone())
                    .unwrap_or_default();
                plain_lines.push(title.clone());
                html_parts.push(format!("<p>{}</p>", escape_html(&title)));
            }
            BlockKind::Bookmark => {
                num_counts.clear();
                let url = b.block.config["url"].as_str().unwrap_or("");
                plain_lines.push(url.to_owned());
                html_parts.push(format!("<p><a href=\"{0}\">{0}</a></p>", escape_html(url)));
            }
            BlockKind::Audio => {
                num_counts.clear();
                let dur = b.block.config["duration_ms"].as_u64().unwrap_or(0);
                let label = format!(
                    "{} ({})",
                    if b.block.text.trim().is_empty() {
                        "Transcript"
                    } else {
                        b.block.text.trim()
                    },
                    crate::recorder::format_duration_ms(dur)
                );
                plain_lines.push(label.clone());
                html_parts.push(format!("<p>{}</p>", escape_html(&label)));
            }
            _ => {
                if depth == 0 {
                    num_counts.clear();
                } else {
                    num_counts.truncate(depth as usize);
                }
                plain_lines.push(format!("{indent}{}", b.edit.text));
                html_parts.push(format!(
                    "<p data-moss-kind=\"paragraph\" data-moss-depth=\"{depth}\">{}</p>",
                    render_inline_html(&b.edit.text, b.edit.marks())
                ));
            }
        }
    }

    ClipboardContent::new(plain_lines.join("\n")).with_html(html_parts.join(""))
}

// ---------------------------------------------------------------------------
// Applying parsed blocks into the editor
// ---------------------------------------------------------------------------

fn build_text_edit(text: &str, marks: Vec<MarkRange>) -> TextEdit {
    let line_count = text.bytes().filter(|&b| b == b'\n').count() + 1;
    let paragraphs = vec![Paragraph::Paragraph; line_count];
    TextEdit::from_parts(text, marks, paragraphs)
}

fn splice_inline(edit: &mut TextEdit, insert_text: &str, insert_marks: &[MarkRange]) {
    let (start, end) = edit.range();
    let old_len = edit.text.len();
    let mut combined = String::with_capacity(old_len - (end - start) + insert_text.len());
    combined.push_str(&edit.text[..start]);
    combined.push_str(insert_text);
    combined.push_str(&edit.text[end..]);

    let delta = insert_text.len() as isize - (end - start) as isize;
    let mut marks = Vec::new();
    for m in edit.marks() {
        if m.end <= start {
            marks.push(m.clone());
        } else if m.start >= end {
            let ns = (m.start as isize + delta) as usize;
            let ne = (m.end as isize + delta) as usize;
            if ns < ne {
                marks.push(MarkRange::new(ns..ne, m.mark.clone()));
            }
        } else {
            if m.start < start {
                marks.push(MarkRange::new(m.start..start, m.mark.clone()));
            }
            if m.end > end {
                let ns = start + insert_text.len();
                let ne = (m.end as isize + delta) as usize;
                if ns < ne {
                    marks.push(MarkRange::new(ns..ne, m.mark.clone()));
                }
            }
        }
    }
    for m in insert_marks {
        if m.start < m.end && m.end <= insert_text.len() {
            marks.push(MarkRange::new(
                m.start + start..m.end + start,
                m.mark.clone(),
            ));
        }
    }
    let line_count = combined.bytes().filter(|&b| b == b'\n').count() + 1;
    let paragraphs = vec![Paragraph::Paragraph; line_count];
    let mut rebuilt = TextEdit::from_parts(&combined, marks, paragraphs);
    rebuilt.set_caret(start + insert_text.len());
    rebuilt.focused = true;
    *edit = rebuilt;
}

fn append_suffix_edit(target: &mut EditableBlock, suffix: &TextEdit, suffix_block: &Block) {
    if suffix.text.is_empty() {
        return;
    }
    let join_offset = target.edit.text.len();
    let combined = format!("{}{}", target.edit.text, suffix.text);
    let mut marks = target.edit.marks().to_vec();
    for m in suffix.marks() {
        marks.push(MarkRange::new(
            m.start + join_offset..m.end + join_offset,
            m.mark.clone(),
        ));
    }
    let line_count = combined.bytes().filter(|&b| b == b'\n').count() + 1;
    let paragraphs = vec![Paragraph::Paragraph; line_count];
    let mut merged = TextEdit::from_parts(&combined, marks, paragraphs);
    merged.set_caret(join_offset);
    merged.focused = true;
    target.edit = merged;
    target.block.text = combined;
    crate::text_colors::append_runs(&mut target.block, suffix_block, join_offset);
}

impl State {
    pub fn paste_editor_blocks_in(
        &mut self,
        block_id: &str,
        peek: bool,
        content: &ClipboardContent,
        plain_only: bool,
        tx: Option<&mut Tx>,
    ) -> bool {
        let Some((page_id, target_kind, target_depth)) =
            self.editor_surface(peek)
                .and_then(|(page_id, _, blocks, _)| {
                    let block = blocks.iter().find(|b| b.block.id == block_id)?;
                    Some((page_id.to_owned(), block.block.kind, block.block.depth))
                })
        else {
            return false;
        };

        // Never split or parse formatting inside a Code block.
        if target_kind == BlockKind::Code {
            let raw = content.text();
            if raw.is_empty() {
                return false;
            }
            self.push_editor_undo(peek);
            if let Some(blocks) = self.editor_blocks_mut(peek)
                && let Some(block) = blocks.iter_mut().find(|b| b.block.id == block_id)
            {
                block.edit.insert(raw);
            }
            self.save_editor_blocks(peek);
            return true;
        }

        let items = if plain_only {
            parse_plain_lines(content.text())
        } else {
            parse_clipboard(content)
        };
        if items.is_empty() {
            return false;
        }

        self.push_editor_undo(peek);

        let Some(blocks) = self.editor_blocks_mut(peek) else {
            return false;
        };
        let Some(index) = blocks.iter().position(|b| b.block.id == block_id) else {
            return false;
        };

        let (sel_start, sel_end) = blocks[index].edit.range();
        let text_len = blocks[index].edit.text.len();

        // Single-item paste: keep inline unless pasting an explicit block type into an empty/selected paragraph.
        if items.len() == 1 {
            let item = &items[0];
            let replaces_whole_block = sel_start == 0 && sel_end == text_len;
            if item.explicit_kind
                && replaces_whole_block
                && (blocks[index].block.kind == BlockKind::Paragraph || text_len == 0)
            {
                let base_depth = if is_list_kind(target_kind) || target_depth > 0 {
                    target_depth
                } else {
                    0
                };
                blocks[index].block.kind = item.kind;
                blocks[index].block.depth = (item.depth + base_depth).min(MAX_LIST_DEPTH);
                blocks[index].block.checked = item.checked;
                let mut edit = build_text_edit(&item.text, item.marks.clone());
                edit.set_caret(edit.text.len());
                edit.focused = crate::editor_commands::is_text_block(item.kind);
                blocks[index].edit = edit;
                if item.kind == BlockKind::Divider {
                    self.add_block_in(index, peek);
                } else {
                    self.save_editor_blocks(peek);
                }
                return true;
            }
            splice_inline(&mut blocks[index].edit, &item.text, &item.marks);
            self.save_editor_blocks(peek);
            return true;
        }

        // Multi-block paste.
        {
            let target = &mut blocks[index];
            crate::text_colors::sync(&mut target.block, &target.edit);
        }
        let mut suffix_edit = blocks[index].edit.clone();
        suffix_edit.set_selection(0, sel_end);
        suffix_edit.insert("");
        suffix_edit.clear_history();
        let mut suffix_block = Block::paragraph(&page_id, &suffix_edit.text, 0);
        crate::text_colors::copy_suffix(&blocks[index].block, &mut suffix_block, sel_end);

        let prefix_empty = sel_start == 0;
        let target_is_list = is_list_kind(target_kind);
        let any_explicit = items.iter().any(|item| item.explicit_kind);
        let base_depth = if target_is_list || target_depth > 0 {
            target_depth
        } else {
            0
        };
        let template_block = blocks[index].block.clone();

        let resolve_item = |item: &ParsedBlock| -> (BlockKind, u32, bool) {
            if item.explicit_kind {
                let d = if matches!(
                    item.kind,
                    BlockKind::Heading1
                        | BlockKind::Heading2
                        | BlockKind::Heading3
                        | BlockKind::Divider
                ) {
                    0
                } else {
                    (item.depth + base_depth).min(MAX_LIST_DEPTH)
                };
                (item.kind, d, item.checked)
            } else if target_is_list && !any_explicit {
                (
                    target_kind,
                    (item.depth + base_depth).min(MAX_LIST_DEPTH),
                    false,
                )
            } else {
                (
                    BlockKind::Paragraph,
                    (item.depth + base_depth).min(MAX_LIST_DEPTH),
                    false,
                )
            }
        };

        // Handle item 0 in blocks[index]
        {
            let first = &items[0];
            let (kind0, depth0, checked0) = resolve_item(first);
            if prefix_empty {
                blocks[index].block.kind = kind0;
                blocks[index].block.depth = depth0;
                blocks[index].block.checked = checked0;
                let mut edit = build_text_edit(&first.text, first.marks.clone());
                edit.focused = false;
                blocks[index].edit = edit;
                blocks[index].block.text = first.text.clone();
            } else {
                blocks[index].edit.set_selection(sel_start, text_len);
                blocks[index].edit.insert("");
                splice_inline(&mut blocks[index].edit, &first.text, &first.marks);
                blocks[index].edit.focused = false;
            }
        }

        // Insert items 1..n as new blocks right after index
        let mut inserted = Vec::with_capacity(items.len() - 1);
        for item in &items[1..] {
            let (kind, depth, checked) = resolve_item(item);
            let mut block = Block::paragraph(&page_id, &item.text, 0);
            block.kind = kind;
            block.depth = depth;
            block.checked = checked;
            crate::editor_drag::copy_column(&template_block, &mut block);
            let mut edit = build_text_edit(&item.text, item.marks.clone());
            edit.focused = false;
            inserted.push(EditableBlock { block, edit });
        }
        let insert_at = index + 1;
        let last_index = index + inserted.len();
        blocks.splice(insert_at..insert_at, inserted);

        // Attach trailing suffix onto the last inserted block and focus caret before suffix.
        let caret_pos = blocks[last_index].edit.text.len();
        append_suffix_edit(&mut blocks[last_index], &suffix_edit, &suffix_block);
        let focus_id = if crate::editor_commands::is_text_block(blocks[last_index].block.kind) {
            blocks[last_index].edit.set_caret(caret_pos);
            blocks[last_index].edit.focused = true;
            Some(blocks[last_index].block.id.clone())
        } else {
            // If last pasted block was a Divider, ensure an editable paragraph follows it.
            let mut block = Block::paragraph(&page_id, &suffix_edit.text, 0);
            crate::editor_drag::copy_column(&template_block, &mut block);
            let mut edit = suffix_edit;
            edit.set_caret(0);
            edit.focused = true;
            let id = block.id.clone();
            blocks.insert(last_index + 1, EditableBlock { block, edit });
            Some(id)
        };
        crate::editor_drag::normalize(blocks);
        self.editor_selection = None;
        self.save_editor_blocks(peek);
        if let (Some(tx), Some(id)) = (tx, focus_id) {
            tx.scroll_into_view(crate::editor_commands::input_key(&id, peek));
        }
        true
    }

    pub fn paste_into_editor_selection(
        &mut self,
        peek: bool,
        content: &ClipboardContent,
        tx: Option<&mut Tx>,
    ) -> bool {
        let Some(selection) = self
            .editor_selection
            .as_ref()
            .filter(|s| s.peek == peek && !s.ids.is_empty())
            .cloned()
        else {
            return false;
        };
        let items = parse_clipboard(content);
        if items.is_empty() {
            return false;
        }
        self.push_editor_undo(peek);
        let Some((page_id, _, blocks, _)) = self.editor_surface_mut(peek) else {
            return false;
        };
        if page_id != selection.page_id {
            return false;
        }
        let Some(first) = blocks
            .iter()
            .position(|b| selection.ids.contains(&b.block.id))
        else {
            return false;
        };
        let template_block = blocks[first].block.clone();
        blocks.retain(|b| !selection.ids.contains(&b.block.id));
        let mut new_blocks = Vec::with_capacity(items.len());
        for item in items {
            let mut block = Block::paragraph(&page_id, &item.text, 0);
            block.kind = item.kind;
            block.depth = item.depth.min(MAX_LIST_DEPTH);
            block.checked = item.checked;
            crate::editor_drag::copy_column(&template_block, &mut block);
            let mut edit = build_text_edit(&item.text, item.marks);
            edit.focused = false;
            new_blocks.push(EditableBlock { block, edit });
        }
        let insert_at = first.min(blocks.len());
        let last_index = insert_at + new_blocks.len() - 1;
        blocks.splice(insert_at..insert_at, new_blocks);
        let focus_id = if crate::editor_commands::is_text_block(blocks[last_index].block.kind) {
            let end = blocks[last_index].edit.text.len();
            blocks[last_index].edit.set_caret(end);
            blocks[last_index].edit.focused = true;
            Some(blocks[last_index].block.id.clone())
        } else {
            None
        };
        crate::editor_drag::normalize(blocks);
        self.editor_selection = None;
        self.save_editor_blocks(peek);
        if let (Some(tx), Some(id)) = (tx, focus_id) {
            tx.scroll_into_view(crate::editor_commands::input_key(&id, peek));
        }
        true
    }
}
