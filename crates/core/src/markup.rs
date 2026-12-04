//! The markup a rendered text carries, read the three ways apps write it: HTML and `<Trans>` (`<b>`,
//! `<1>`, `<br/>`), BBCode (`[b]`, `[color=red]`) and braces (`{b}`). A tag counts only with its closing
//! tag in the same style (`br` stands alone); anything else stays text as it is written.

use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Text(String),
    Tag(Tag),
}

/// A tag with what it wraps: `tag` and `end` as written (`end` empty for one that stands alone).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub value: Option<String>,
    pub tag: String,
    pub end: String,
    pub children: Vec<Node>,
}

static TOKEN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"<(/?)([A-Za-z][A-Za-z0-9_-]*|[0-9]+)((?:\s[^<>]*?)?)\s*(/?)>|\[(/?)([A-Za-z][A-Za-z0-9_-]*)(?:=([^\]]*))?\]|\{(/?)([A-Za-z][A-Za-z0-9_-]*)\}").ok()
});

struct Token {
    at: usize,
    end: usize,
    raw: String,
    style: u8,
    name: String,
    value: Option<String>,
    close: bool,
    alone: bool,
}

fn tokens_of(text: &str) -> Vec<Token> {
    let Some(re) = TOKEN.as_ref() else { return Vec::new() };
    re.captures_iter(text)
        .filter_map(|m| {
            let whole = m.get(0)?;
            let raw = whole.as_str().to_string();
            let style = raw.as_bytes()[0];
            let group = |i: usize| m.get(i).map(|g| g.as_str());
            let name = group(2).or(group(6)).or(group(9)).unwrap_or_default().to_lowercase();
            let close = group(1).or(group(5)).or(group(8)) == Some("/");
            let alone = style == b'<' && (group(4) == Some("/") || name == "br" || name == "hr");
            Some(Token { at: whole.start(), end: whole.end(), raw, style, name, value: group(7).map(str::to_string), close, alone })
        })
        .collect()
}

fn push_text(out: &mut Vec<Node>, s: &str) {
    if s.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(Node::Text(t)) => t.push_str(s),
        _ => out.push(Node::Text(s.to_string())),
    }
}

fn build(text: &str, tokens: &[Token], pairs: &HashMap<usize, usize>, from: usize, to: usize, start: usize, end: usize) -> Vec<Node> {
    let mut out = Vec::new();
    let mut at = start;
    let mut i = from;
    while i < to {
        let t = &tokens[i];
        if t.alone {
            push_text(&mut out, &text[at..t.at]);
            out.push(Node::Tag(Tag { name: t.name.clone(), value: None, tag: t.raw.clone(), end: String::new(), children: Vec::new() }));
            at = t.end;
        } else if let Some(&closing) = pairs.get(&i).filter(|c| **c < to) {
            push_text(&mut out, &text[at..t.at]);
            let c = &tokens[closing];
            let children = build(text, tokens, pairs, i + 1, closing, t.end, c.at);
            out.push(Node::Tag(Tag { name: t.name.clone(), value: t.value.clone(), tag: t.raw.clone(), end: c.raw.clone(), children }));
            at = c.end;
            i = closing;
        }
        i += 1;
    }
    push_text(&mut out, &text[at..end]);
    out
}

pub fn parse_markup(text: &str) -> Vec<Node> {
    let tokens = tokens_of(text);
    let mut pairs = HashMap::new();
    let mut open: Vec<usize> = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        if t.alone {
            continue;
        }
        if !t.close {
            open.push(i);
            continue;
        }
        if let Some(k) = open.iter().rposition(|&o| tokens[o].style == t.style && tokens[o].name == t.name) {
            pairs.insert(open[k], i);
            open.truncate(k);
        }
    }
    build(text, &tokens, &pairs, 0, tokens.len(), 0, text.len())
}

/// The BBCode and brace tags a text holds, each opening and closing as written (`{b}`, `{/b}`): only
/// those with their closing, so `{amount}` or `[beta]` alone stay text. A style the interpolation is
/// written with (`prefix: '{'`) is left to the interpolations.
pub fn paired_tags_of(text: &str, interpolation_prefix: &str) -> Vec<String> {
    fn walk(nodes: &[Node], prefix: &str, out: &mut Vec<String>) {
        for n in nodes {
            let Node::Tag(t) = n else { continue };
            let style = &t.tag[..1];
            if style != "<" && style != prefix && !t.end.is_empty() {
                out.push(t.tag.clone());
                out.push(t.end.clone());
            }
            walk(&t.children, prefix, out);
        }
    }
    let mut out = Vec::new();
    walk(&parse_markup(text), interpolation_prefix, &mut out);
    out
}

/// Whether a text has any markup the preview would draw.
pub fn has_markup(text: &str) -> bool {
    parse_markup(text).iter().any(|n| matches!(n, Node::Tag(_)))
}
