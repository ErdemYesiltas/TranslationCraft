//! ICU MessageFormat as i18next-icu runs it: `intl-messageformat` with `ignoreTag` and
//! `requiresOtherClause`, its parser ported from `@formatjs/icu-messageformat-parser` and its
//! skeletons from `@formatjs/icu-skeleton-parser`. A message that doesn't parse, or a value that
//! can't be formatted, gives the message back as it is, which is what i18next-icu shows.

use crate::engine::Opts;
use crate::intl::{datetime, js_string, locale_of, number, to_number};
use crate::plurals::select;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub enum Style {
    None,
    Named(String),
    /// What follows `::`.
    Skeleton(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Text(String),
    Arg(String),
    Number { name: String, style: Style },
    Date { name: String, style: Style, time: bool },
    Select { name: String, arms: Vec<(String, Vec<Node>)> },
    Plural { name: String, ordinal: bool, offset: i64, arms: Vec<(String, Vec<Node>)> },
    Pound,
}

/// Why a message doesn't parse, named as formatjs names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxError {
    pub kind: &'static str,
    /// The character it was found at.
    pub at: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Parent {
    None,
    Plural,
    Select,
}

struct Parser {
    s: Vec<char>,
    i: usize,
    /// Where each run of plain text is, and each `#`, in chars.
    texts: Vec<(usize, usize)>,
    pounds: Vec<usize>,
}

/// `Pattern_White_Space`, what the parser skips between tokens.
fn is_space(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{85}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}')
}

fn is_white_space(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{85}' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

fn is_pattern_syntax(c: char) -> bool {
    matches!(c,
        '!'..='/' | ':'..='@' | '['..='^' | '`' | '{'..='~' | '\u{a1}'..='\u{a7}' | '\u{a9}' | '\u{ab}' | '\u{ac}' | '\u{ae}' | '\u{b0}' | '\u{b1}'
        | '\u{b6}' | '\u{bb}' | '\u{bf}' | '\u{d7}' | '\u{f7}' | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{203e}' | '\u{2041}'..='\u{2053}'
        | '\u{2055}'..='\u{205e}' | '\u{2190}'..='\u{245f}' | '\u{2500}'..='\u{2775}' | '\u{2794}'..='\u{2bff}' | '\u{2e00}'..='\u{2e7f}'
        | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3020}' | '\u{3030}' | '\u{fd3e}' | '\u{fd3f}' | '\u{fe45}' | '\u{fe46}')
}

type Parsed<T> = Result<T, SyntaxError>;

impl Parser {
    fn char(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i + 1).copied()
    }

    fn eof(&self) -> bool {
        self.i >= self.s.len()
    }

    fn error<T>(&self, kind: &'static str) -> Parsed<T> {
        Err(SyntaxError { kind, at: self.i })
    }

    fn bump_if(&mut self, prefix: &str) -> bool {
        let p: Vec<char> = prefix.chars().collect();
        if self.s.get(self.i..self.i + p.len()) == Some(&p[..]) {
            self.i += p.len();
            true
        } else {
            false
        }
    }

    fn bump_space(&mut self) {
        while self.char().is_some_and(is_space) {
            self.i += 1;
        }
    }

    fn identifier(&mut self) -> String {
        let start = self.i;
        while self.char().is_some_and(|c| !is_white_space(c) && !is_pattern_syntax(c)) {
            self.i += 1;
        }
        self.s[start..self.i].iter().collect()
    }

    fn message(&mut self, nesting: usize, parent: Parent) -> Parsed<Vec<Node>> {
        let mut out: Vec<Node> = Vec::new();
        while let Some(c) = self.char() {
            if c == '{' {
                out.push(self.argument(nesting)?);
            } else if c == '}' && nesting > 0 {
                break;
            } else if c == '#' && parent == Parent::Plural {
                self.pounds.push(self.i);
                self.i += 1;
                out.push(Node::Pound);
            } else {
                let start = self.i;
                let text = self.literal(nesting, parent);
                self.texts.push((start, self.i));
                match out.last_mut() {
                    Some(Node::Text(t)) => t.push_str(&text),
                    _ => out.push(Node::Text(text)),
                }
            }
        }
        Ok(out)
    }

    fn literal(&mut self, nesting: usize, parent: Parent) -> String {
        let mut value = String::new();
        loop {
            if let Some(q) = self.quote(parent) {
                value.push_str(&q);
                continue;
            }
            match self.char() {
                Some('{') | None => break,
                Some('#') if parent == Parent::Plural => break,
                Some('}') if nesting > 0 => break,
                Some(c) => {
                    self.i += 1;
                    value.push(c);
                }
            }
        }
        value
    }

    /// An apostrophe quotes only before a character that needs it: `''` is one, `'{x}'` is text.
    fn quote(&mut self, parent: Parent) -> Option<String> {
        if self.char() != Some('\'') {
            return None;
        }
        match self.peek() {
            Some('\'') => {
                self.i += 2;
                return Some("'".into());
            }
            Some('{' | '<' | '>' | '}') => {}
            Some('#') if parent == Parent::Plural => {}
            _ => return None,
        }
        self.i += 1;
        let mut out = String::new();
        out.extend(self.char());
        self.i += 1;
        while let Some(c) = self.char() {
            if c == '\'' {
                if self.peek() == Some('\'') {
                    out.push('\'');
                    self.i += 1;
                } else {
                    self.i += 1;
                    break;
                }
            } else {
                out.push(c);
            }
            self.i += 1;
        }
        Some(out)
    }

    fn argument(&mut self, nesting: usize) -> Parsed<Node> {
        self.i += 1;
        self.bump_space();
        match self.char() {
            None => return self.error("EXPECT_ARGUMENT_CLOSING_BRACE"),
            Some('}') => {
                self.i += 1;
                return self.error("EMPTY_ARGUMENT");
            }
            _ => {}
        }
        let name = self.identifier();
        if name.is_empty() {
            return self.error("MALFORMED_ARGUMENT");
        }
        self.bump_space();
        match self.char() {
            None => self.error("EXPECT_ARGUMENT_CLOSING_BRACE"),
            Some('}') => {
                self.i += 1;
                Ok(Node::Arg(name))
            }
            Some(',') => {
                self.i += 1;
                self.bump_space();
                if self.eof() {
                    return self.error("EXPECT_ARGUMENT_CLOSING_BRACE");
                }
                self.options(nesting, name)
            }
            _ => self.error("MALFORMED_ARGUMENT"),
        }
    }

    fn close(&mut self) -> Parsed<()> {
        if self.char() != Some('}') {
            return self.error("EXPECT_ARGUMENT_CLOSING_BRACE");
        }
        self.i += 1;
        Ok(())
    }

    fn options(&mut self, nesting: usize, name: String) -> Parsed<Node> {
        let kind = self.identifier();
        match kind.as_str() {
            "" => self.error("EXPECT_ARGUMENT_TYPE"),
            "number" | "date" | "time" => {
                self.bump_space();
                let mut style = Style::None;
                if self.bump_if(",") {
                    self.bump_space();
                    let raw = self.simple_style()?;
                    let raw = raw.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
                    if raw.is_empty() {
                        return self.error("EXPECT_ARGUMENT_STYLE");
                    }
                    style = match raw.strip_prefix("::") {
                        Some(sk) => Style::Skeleton(sk.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}').to_string()),
                        None => Style::Named(raw.to_string()),
                    };
                }
                self.close()?;
                match (&style, kind.as_str()) {
                    (Style::Skeleton(sk), "number") => {
                        if number_options(sk).is_err() {
                            return self.error("INVALID_NUMBER_SKELETON");
                        }
                        Ok(Node::Number { name, style })
                    }
                    (Style::Skeleton(sk), _) => {
                        if sk.is_empty() {
                            return self.error("EXPECT_DATE_TIME_SKELETON");
                        }
                        if date_options(sk).is_err() {
                            return self.error("RangeError");
                        }
                        Ok(Node::Date { name, style, time: kind == "time" })
                    }
                    (_, "number") => Ok(Node::Number { name, style }),
                    _ => Ok(Node::Date { name, style, time: kind == "time" }),
                }
            }
            "plural" | "selectordinal" | "select" => {
                self.bump_space();
                if !self.bump_if(",") {
                    return self.error(if kind == "select" { "EXPECT_SELECT_ARGUMENT_OPTIONS" } else { "EXPECT_PLURAL_ARGUMENT_OPTIONS" });
                }
                self.bump_space();
                let mut first = self.identifier();
                let mut offset = 0;
                if kind != "select" && first == "offset" {
                    if !self.bump_if(":") {
                        return self.error("EXPECT_PLURAL_ARGUMENT_OFFSET_VALUE");
                    }
                    self.bump_space();
                    offset = self.integer("EXPECT_PLURAL_ARGUMENT_OFFSET_VALUE", "INVALID_PLURAL_ARGUMENT_OFFSET_VALUE")?;
                    self.bump_space();
                    first = self.identifier();
                }
                let parent = if kind == "select" { Parent::Select } else { Parent::Plural };
                let arms = self.arms(nesting, parent, first)?;
                self.close()?;
                Ok(if kind == "select" { Node::Select { name, arms } } else { Node::Plural { name, ordinal: kind == "selectordinal", offset, arms } })
            }
            _ => self.error("INVALID_ARGUMENT_TYPE"),
        }
    }

    fn simple_style(&mut self) -> Parsed<String> {
        let start = self.i;
        let mut braces = 0;
        while let Some(c) = self.char() {
            match c {
                '\'' => {
                    self.i += 1;
                    match self.s[self.i..].iter().position(|c| *c == '\'') {
                        Some(at) => self.i += at + 1,
                        None => {
                            self.i = self.s.len();
                            return self.error("UNCLOSED_QUOTE_IN_ARGUMENT_STYLE");
                        }
                    }
                }
                '{' => {
                    braces += 1;
                    self.i += 1;
                }
                '}' if braces == 0 => break,
                '}' => {
                    braces -= 1;
                    self.i += 1;
                }
                _ => self.i += 1,
            }
        }
        Ok(self.s[start..self.i].iter().collect())
    }

    fn integer(&mut self, expect: &'static str, invalid: &'static str) -> Parsed<i64> {
        let mut sign = 1;
        if self.bump_if("+") {
        } else if self.bump_if("-") {
            sign = -1;
        }
        let start = self.i;
        let mut n: f64 = 0.0;
        while let Some(d) = self.char().and_then(|c| c.to_digit(10)) {
            n = n * 10.0 + f64::from(d);
            self.i += 1;
        }
        if self.i == start {
            return self.error(expect);
        }
        if n > 9_007_199_254_740_991.0 {
            return self.error(invalid);
        }
        Ok(sign * n as i64)
    }

    fn arms(&mut self, nesting: usize, parent: Parent, first: String) -> Parsed<Vec<(String, Vec<Node>)>> {
        let select = parent == Parent::Select;
        let mut arms: Vec<(String, Vec<Node>)> = Vec::new();
        let mut selector = first;
        loop {
            if selector.is_empty() {
                let start = self.i;
                if !select && self.bump_if("=") {
                    self.integer("EXPECT_PLURAL_ARGUMENT_SELECTOR", "INVALID_PLURAL_ARGUMENT_SELECTOR")?;
                    selector = self.s[start..self.i].iter().collect();
                } else {
                    break;
                }
            }
            if arms.iter().any(|(k, _)| *k == selector) {
                return self.error(if select { "DUPLICATE_SELECT_ARGUMENT_SELECTOR" } else { "DUPLICATE_PLURAL_ARGUMENT_SELECTOR" });
            }
            self.bump_space();
            if !self.bump_if("{") {
                return self.error(if select { "EXPECT_SELECT_ARGUMENT_SELECTOR_FRAGMENT" } else { "EXPECT_PLURAL_ARGUMENT_SELECTOR_FRAGMENT" });
            }
            let fragment = self.message(nesting + 1, parent)?;
            self.close()?;
            arms.push((selector, fragment));
            self.bump_space();
            selector = self.identifier();
        }
        if arms.is_empty() {
            return self.error(if select { "EXPECT_SELECT_ARGUMENT_SELECTOR" } else { "EXPECT_PLURAL_ARGUMENT_SELECTOR" });
        }
        if !arms.iter().any(|(k, _)| k == "other") {
            return self.error("MISSING_OTHER_CLAUSE");
        }
        Ok(arms)
    }
}

pub fn parse(message: &str) -> Result<Vec<Node>, SyntaxError> {
    Parser { s: message.chars().collect(), i: 0, texts: Vec::new(), pounds: Vec::new() }.message(0, Parent::None)
}

/// Whether a project's texts read as ICU rather than i18next's own: some hold a plural, select,
/// number or date, and none an i18next `{{…}}` (which ICU doesn't parse; `one {{name}…}` it does).
pub fn looks_like<'a>(texts: impl IntoIterator<Item = &'a String>) -> bool {
    let mut seen = false;
    for t in texts {
        let parsed = parse(t);
        if t.contains("{{") && parsed.is_err() {
            return false;
        }
        seen = seen
            || parsed.is_ok_and(|nodes| {
                nodes.iter().any(|n| matches!(n, Node::Plural { .. } | Node::Select { .. } | Node::Number { .. } | Node::Date { .. }))
            });
    }
    seen
}

/// A message cut into its plain text (`false`) and its syntax (`true`): arguments, plural and select
/// cases with their braces, `#`. `None` when it doesn't parse.
pub fn split(message: &str) -> Option<Vec<(String, bool)>> {
    let mut p = Parser { s: message.chars().collect(), i: 0, texts: Vec::new(), pounds: Vec::new() };
    p.message(0, Parent::None).ok()?;
    let mut out: Vec<(String, bool)> = Vec::new();
    let mut push = |mut from: usize, to: usize, syntax: bool| {
        if syntax {
            let inside: Vec<usize> = p.pounds.iter().copied().filter(|at| (from..to).contains(at)).collect();
            for at in inside {
                if from < at {
                    out.push((p.s[from..at].iter().collect(), true));
                }
                out.push(("#".into(), true));
                from = at + 1;
            }
        }
        if from < to {
            out.push((p.s[from..to].iter().collect(), syntax));
        }
    };
    let mut at = 0;
    for &(from, to) in &p.texts {
        push(at, from, true);
        push(from, to, false);
        at = to;
    }
    push(at, p.s.len(), true);
    Some(out)
}

// ── Skeletons ────────────────────────────────────────────────────────────────────────────────

/// `j` in a date skeleton made the locale's own hour (`h` for `en`, `H` for `de`), as `getBestPattern` does.
fn best_pattern(skeleton: &str, hour: char) -> String {
    let chars: Vec<char> = skeleton.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == 'j' {
            let mut extra = 0;
            while i + 1 < chars.len() && chars[i + 1] == 'j' {
                extra += 1;
                i += 1;
            }
            let hours = 1 + (extra & 1);
            let mut periods = if extra < 2 { 1 } else { 3 + (extra >> 1) };
            if hour == 'H' || hour == 'k' {
                periods = 0;
            }
            out.push_str(&"a".repeat(periods));
            out = format!("{}{out}", hour.to_string().repeat(hours));
        } else if c == 'J' {
            out.push('H');
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// The hour a locale writes by default: `h` where its clock has twelve hours.
fn hour_of(lng: &str) -> char {
    let Some(locale) = locale_of(lng) else { return 'h' };
    let mut o = Opts::new();
    o.insert("hour".into(), "numeric".into());
    let thirteen = datetime(&json!(13.0 * 3_600_000.0), &locale, &o).unwrap_or_default();
    if thirteen.contains("13") { 'H' } else { 'h' }
}

/// The letters one field of a date skeleton may mix, and how many it takes at most.
fn field_of(c: char) -> Option<(&'static str, usize)> {
    const GROUPS: [(&str, usize); 16] = [
        ("Eec", 6),
        ("G", 5),
        ("Qq", 5),
        ("yYur", usize::MAX),
        ("U", 5),
        ("ML", 5),
        ("d", 2),
        ("D", 3),
        ("F", 1),
        ("abB", 5),
        ("hkHK", 2),
        ("w", 2),
        ("W", 1),
        ("m", 2),
        ("s", 2),
        ("zZOvVxX", 4),
    ];
    GROUPS.into_iter().find(|(g, _)| g.contains(c))
}

/// A date skeleton's `Intl.DateTimeFormat` options; `Err` for a field formatjs refuses (a `RangeError`).
/// A field counts only outside quotes: where an even number of `'` follow it.
fn date_options(pattern: &str) -> Result<Opts, ()> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut o = Opts::new();
    let mut set = |k: &str, v: &str| {
        o.insert(k.into(), v.into());
    };
    let mut hour12 = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let outside = chars[i..].iter().filter(|x| **x == '\'').count() % 2 == 0;
        let Some((group, limit)) = field_of(c).filter(|_| outside) else {
            i += 1;
            continue;
        };
        let mut len = 1;
        while i + len < chars.len() && len < limit && group.contains(chars[i + len]) {
            len += 1;
        }
        i += len;
        let pick = |names: &[&'static str]| names.get(len - 1).copied().ok_or(());
        match c {
            'G' => set(
                "era",
                if len == 4 {
                    "long"
                } else if len == 5 {
                    "narrow"
                } else {
                    "short"
                },
            ),
            'y' => set("year", if len == 2 { "2-digit" } else { "numeric" }),
            'M' | 'L' => set("month", pick(&["numeric", "2-digit", "short", "long", "narrow"])?),
            'd' => set("day", pick(&["numeric", "2-digit"])?),
            'E' => set(
                "weekday",
                if len == 4 {
                    "long"
                } else if len == 5 {
                    "narrow"
                } else {
                    "short"
                },
            ),
            'e' | 'c' if len >= 4 => set("weekday", ["short", "long", "narrow", "short"][len - 3]),
            'a' => hour12 = true,
            'h' | 'H' | 'K' | 'k' => {
                let cycle = match c {
                    'h' => "h12",
                    'H' => "h23",
                    'K' => "h11",
                    _ => "h24",
                };
                set("hourCycle", cycle);
                set("hour", pick(&["numeric", "2-digit"])?);
            }
            'm' => set("minute", pick(&["numeric", "2-digit"])?),
            's' => set("second", pick(&["numeric", "2-digit"])?),
            'z' => set("timeZoneName", if len < 4 { "short" } else { "long" }),
            _ => return Err(()),
        }
    }
    if hour12 {
        o.insert("hour12".into(), true.into());
    }
    Ok(o)
}

/// A number skeleton's `Intl.NumberFormat` options and its scale; `Err` where formatjs throws.
fn number_options(skeleton: &str) -> Result<(Opts, Option<f64>), ()> {
    let tokens: Vec<&str> = skeleton.split(is_space).filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return Err(());
    }
    let mut o = Opts::new();
    let mut scale = None;
    for token in tokens {
        let mut parts = token.split('/');
        let stem = parts.next().unwrap_or_default();
        let options: Vec<&str> = parts.collect();
        if options.iter().any(|x| x.is_empty()) {
            return Err(());
        }
        let mut set = |k: &str, v: Value| {
            o.insert(k.into(), v);
        };
        match stem {
            "percent" | "%" => set("style", "percent".into()),
            "%x100" => {
                set("style", "percent".into());
                scale = Some(100.0);
            }
            "currency" => match options.first() {
                Some(c) => {
                    set("style", "currency".into());
                    set("currency", (*c).into());
                }
                None => set("style", "currency".into()),
            },
            "group-off" | ",_" => set("useGrouping", false.into()),
            "precision-integer" | "." => set("maximumFractionDigits", 0.into()),
            "measure-unit" | "unit" => {
                set("style", "unit".into());
                match options.first() {
                    Some(unit) if stem == "measure-unit" => set("unit", unit.split_once('-').map_or(*unit, |(_, u)| u).into()),
                    Some(unit) => set("unit", (*unit).into()),
                    None if stem == "measure-unit" => return Err(()),
                    None => {}
                }
            }
            "compact-short" | "K" => {
                set("notation", "compact".into());
                set("compactDisplay", "short".into());
            }
            "compact-long" | "KK" => {
                set("notation", "compact".into());
                set("compactDisplay", "long".into());
            }
            "scientific" | "engineering" => {
                set("notation", stem.into());
                for opt in &options {
                    for (k, v) in sign_of(opt).unwrap_or_default() {
                        set(&k, v);
                    }
                }
            }
            "notation-simple" => set("notation", "standard".into()),
            "unit-width-narrow" => {
                set("currencyDisplay", "narrowSymbol".into());
                set("unitDisplay", "narrow".into());
            }
            "unit-width-short" => {
                set("currencyDisplay", "code".into());
                set("unitDisplay", "short".into());
            }
            "unit-width-full-name" => {
                set("currencyDisplay", "name".into());
                set("unitDisplay", "long".into());
            }
            "unit-width-iso-code" => set("currencyDisplay", "symbol".into()),
            "scale" => scale = Some(options.first().map_or(f64::NAN, |s| parse_float(s))),
            "rounding-mode-floor" => set("roundingMode", "floor".into()),
            "rounding-mode-ceiling" => set("roundingMode", "ceil".into()),
            "rounding-mode-down" => set("roundingMode", "trunc".into()),
            "rounding-mode-up" => set("roundingMode", "expand".into()),
            "rounding-mode-half-even" => set("roundingMode", "halfEven".into()),
            "rounding-mode-half-down" => set("roundingMode", "halfTrunc".into()),
            "rounding-mode-half-up" => set("roundingMode", "halfExpand".into()),
            "integer-width" => {
                if options.len() > 1 {
                    return Err(());
                }
                let w = options.first().ok_or(())?.as_bytes();
                let run = |at: usize, b: u8| w[at..].iter().take_while(|x| **x == b).count();
                let mut at = 0;
                while at < w.len() {
                    let zeros = run(at + 1, b'0');
                    if w[at] == b'*' && zeros > 0 {
                        set("minimumIntegerDigits", zeros.into());
                        at += 1 + zeros;
                    } else if w[at] == b'#' && w.get(at + run(at, b'#')) == Some(&b'0') || w[at] == b'0' {
                        return Err(());
                    } else {
                        at += 1;
                    }
                }
            }
            _ => {
                if !stem.is_empty() && stem.bytes().all(|b| b == b'0') {
                    set("minimumIntegerDigits", stem.len().into());
                } else if let Some(frac) = fraction_of(stem) {
                    if options.len() > 1 {
                        return Err(());
                    }
                    for (k, v) in frac {
                        set(&k, v);
                    }
                    match options.first() {
                        Some(&"w") => set("trailingZeroDisplay", "stripIfInteger".into()),
                        Some(opt) => {
                            for (k, v) in significant_of(opt)? {
                                set(&k, v);
                            }
                        }
                        None => {}
                    }
                } else if is_significant(stem) {
                    for (k, v) in significant_of(stem)? {
                        set(&k, v);
                    }
                } else {
                    for (k, v) in sign_of(stem).unwrap_or_default() {
                        set(&k, v);
                    }
                    for (k, v) in concise_of(stem)? {
                        set(&k, v);
                    }
                }
            }
        }
    }
    Ok((o, scale))
}

/// JavaScript's `parseFloat`: the longest number at the start, `NaN` when there is none.
fn parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let sign = t.strip_prefix(['+', '-']).map_or(0, |_| 1);
    if t[sign..].starts_with("Infinity") {
        return if t.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let ok = |c: u8| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-');
    let end = t.bytes().take_while(|c| ok(*c)).count();
    (1..=end).rev().find_map(|n| t[..n].parse::<f64>().ok()).unwrap_or(f64::NAN)
}

/// `.00`, `.##`, `.0#`, `.0*`: fraction digits.
fn fraction_of(stem: &str) -> Option<Map<String, Value>> {
    let rest = stem.strip_prefix('.')?;
    let zeros = rest.bytes().take_while(|b| *b == b'0').count();
    let tail = &rest[zeros..];
    let mut o = Map::new();
    if zeros > 0 && tail == "*" {
        o.insert("minimumFractionDigits".into(), zeros.into());
    } else if zeros == 0 && !tail.is_empty() && tail.bytes().all(|b| b == b'#') {
        o.insert("maximumFractionDigits".into(), tail.len().into());
    } else if zeros > 0 && !tail.is_empty() && tail.bytes().all(|b| b == b'#') {
        o.insert("minimumFractionDigits".into(), zeros.into());
        o.insert("maximumFractionDigits".into(), (zeros + tail.len()).into());
    } else if zeros > 0 && tail.is_empty() {
        o.insert("minimumFractionDigits".into(), zeros.into());
        o.insert("maximumFractionDigits".into(), zeros.into());
    } else {
        return None;
    }
    Some(o)
}

/// `^(@+)?(\+|#+)?[rs]?$`.
fn is_significant(s: &str) -> bool {
    let s = s.strip_suffix(['r', 's']).unwrap_or(s);
    let at = s.bytes().take_while(|b| *b == b'@').count();
    let tail = &s[at..];
    tail.is_empty() || tail == "+" || tail.bytes().all(|b| b == b'#')
}

/// formatjs reads `g1.length` without a guard, so a stem with no `@` throws.
fn significant_of(s: &str) -> Result<Map<String, Value>, ()> {
    let mut o = Map::new();
    if s.ends_with('r') {
        o.insert("roundingPriority".into(), "morePrecision".into());
    } else if s.ends_with('s') {
        o.insert("roundingPriority".into(), "lessPrecision".into());
    }
    if !is_significant(s) {
        return Ok(o);
    }
    let body = s.strip_suffix(['r', 's']).unwrap_or(s);
    let at = body.bytes().take_while(|b| *b == b'@').count();
    let tail = &body[at..];
    if at == 0 {
        return Err(());
    }
    if tail.is_empty() {
        o.insert("minimumSignificantDigits".into(), at.into());
        o.insert("maximumSignificantDigits".into(), at.into());
    } else if tail == "+" {
        o.insert("minimumSignificantDigits".into(), at.into());
    } else {
        o.insert("minimumSignificantDigits".into(), at.into());
        o.insert("maximumSignificantDigits".into(), (at + tail.len()).into());
    }
    Ok(o)
}

fn sign_of(s: &str) -> Option<Map<String, Value>> {
    let pairs: &[(&str, &str)] = match s {
        "sign-auto" => &[("signDisplay", "auto")],
        "sign-accounting" | "()" => &[("currencySign", "accounting")],
        "sign-always" | "+!" => &[("signDisplay", "always")],
        "sign-accounting-always" | "()!" => &[("signDisplay", "always"), ("currencySign", "accounting")],
        "sign-except-zero" | "+?" => &[("signDisplay", "exceptZero")],
        "sign-accounting-except-zero" | "()?" => &[("signDisplay", "exceptZero"), ("currencySign", "accounting")],
        "sign-never" | "+_" => &[("signDisplay", "never")],
        _ => return None,
    };
    Some(pairs.iter().map(|(k, v)| (k.to_string(), Value::from(*v))).collect())
}

/// `E0`, `EE+!00`: concise scientific and engineering notation.
fn concise_of(stem: &str) -> Result<Map<String, Value>, ()> {
    let mut o = Map::new();
    let rest = if let Some(r) = stem.strip_prefix("EE") {
        o.insert("notation".into(), "engineering".into());
        r
    } else if let Some(r) = stem.strip_prefix('E') {
        o.insert("notation".into(), "scientific".into());
        r
    } else {
        return Ok(o);
    };
    let rest = if let Some(r) = rest.strip_prefix("+!") {
        o.insert("signDisplay".into(), "always".into());
        r
    } else if let Some(r) = rest.strip_prefix("+?") {
        o.insert("signDisplay".into(), "exceptZero".into());
        r
    } else {
        rest
    };
    if rest.is_empty() || !rest.bytes().all(|b| b == b'0') {
        return Err(());
    }
    o.insert("minimumIntegerDigits".into(), rest.len().into());
    Ok(o)
}

// ── Formatting ───────────────────────────────────────────────────────────────────────────────

fn named_number(style: &str) -> Option<Opts> {
    let o = match style {
        "integer" => json!({"maximumFractionDigits": 0}),
        "currency" => json!({"style": "currency"}),
        "percent" => json!({"style": "percent"}),
        _ => return None,
    };
    o.as_object().cloned()
}

fn named_date(style: &str, time: bool) -> Option<Opts> {
    let o = match (time, style) {
        (false, "short") => json!({"month": "numeric", "day": "numeric", "year": "2-digit"}),
        (false, "medium") => json!({"month": "short", "day": "numeric", "year": "numeric"}),
        (false, "long") => json!({"month": "long", "day": "numeric", "year": "numeric"}),
        (false, "full") => json!({"weekday": "long", "month": "long", "day": "numeric", "year": "numeric"}),
        (true, "short") => json!({"hour": "numeric", "minute": "numeric"}),
        (true, "medium") => json!({"hour": "numeric", "minute": "numeric", "second": "numeric"}),
        (true, "long" | "full") => json!({"hour": "numeric", "minute": "numeric", "second": "numeric", "timeZoneName": "short"}),
        _ => return None,
    };
    o.as_object().cloned()
}

struct Ctx<'a> {
    lng: &'a str,
    values: &'a Opts,
}

impl Ctx<'_> {
    fn number(&self, value: &Value, o: &Opts) -> Option<String> {
        number(value, &locale_of(self.lng)?, o, None)
    }

    fn parts(&self, nodes: &[Node], pound: Option<f64>, out: &mut String) -> Option<()> {
        for node in nodes {
            match node {
                Node::Text(t) => out.push_str(t),
                Node::Pound => {
                    if let Some(n) = pound {
                        out.push_str(&self.number(&json!(n), &Opts::new())?);
                    }
                }
                Node::Arg(name) => {
                    let v = self.values.get(name)?;
                    match v {
                        Value::String(s) => out.push_str(s),
                        Value::Number(_) => out.push_str(&js_string(v)),
                        Value::Null | Value::Bool(false) => {}
                        _ => return None,
                    }
                }
                Node::Number { name, style } => {
                    let v = self.values.get(name)?;
                    let (o, scale) = match style {
                        Style::None => (Opts::new(), None),
                        Style::Named(s) => (named_number(s).unwrap_or_default(), None),
                        Style::Skeleton(s) => number_options(s).ok()?,
                    };
                    let v = match scale {
                        Some(k) => json!(to_number(v) * k),
                        None => v.clone(),
                    };
                    out.push_str(&self.number(&v, &o)?);
                }
                Node::Date { name, style, time } => {
                    let v = self.values.get(name)?;
                    let o = match style {
                        Style::None if *time => named_date("medium", true).unwrap_or_default(),
                        Style::None => Opts::new(),
                        Style::Named(s) => named_date(s, *time).unwrap_or_default(),
                        Style::Skeleton(s) => date_options(&best_pattern(s, hour_of(self.lng))).ok()?,
                    };
                    out.push_str(&datetime(v, &locale_of(self.lng)?, &o)?);
                }
                Node::Select { name, arms } => {
                    let key = js_string(self.values.get(name)?);
                    let arm = arms.iter().find(|(k, _)| *k == key).or_else(|| arms.iter().find(|(k, _)| k == "other"))?;
                    self.parts(&arm.1, None, out)?;
                }
                Node::Plural { name, ordinal, offset, arms } => {
                    let v = self.values.get(name)?;
                    let exact = format!("={}", js_string(v));
                    let n = to_number(v) - *offset as f64;
                    let arm = arms.iter().find(|(k, _)| *k == exact).or_else(|| {
                        let category = select(self.lng, n, *ordinal).name();
                        arms.iter().find(|(k, _)| k == category).or_else(|| arms.iter().find(|(k, _)| k == "other"))
                    })?;
                    self.parts(&arm.1, Some(n), out)?;
                }
            }
        }
        Some(())
    }
}

/// The message with `values`, in `lng`; the message itself when it doesn't parse or a value is
/// missing or can't be formatted.
pub fn format(message: &str, lng: &str, values: &Opts) -> String {
    let Ok(nodes) = parse(message) else { return message.to_string() };
    let mut out = String::new();
    match (Ctx { lng, values }).parts(&nodes, None, &mut out) {
        Some(()) => out,
        None => message.to_string(),
    }
}

// ── What a message holds ─────────────────────────────────────────────────────────────────────

fn style_text(style: &Style, number: bool) -> String {
    match style {
        Style::None => String::new(),
        Style::Named(s) => format!(":{s}"),
        Style::Skeleton(s) if number => format!(":::{}", s.split(is_space).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")),
        Style::Skeleton(s) => format!(":::{s}"),
    }
}

/// Every argument, once: `name`, `n:number:percent`, `g:select:female|male|other`, `c:plural`.
/// A translation must hold the source's set: arms differ by language, arguments don't.
pub fn args_of(nodes: &[Node]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    walk(nodes, &mut |n| match n {
        Node::Arg(name) => {
            out.insert(name.clone());
        }
        Node::Number { name, style } => {
            out.insert(format!("{name}:number{}", style_text(style, true)));
        }
        Node::Date { name, style, time } => {
            out.insert(format!("{name}:{}{}", if *time { "time" } else { "date" }, style_text(style, false)));
        }
        Node::Select { name, arms } => {
            let mut keys: Vec<&str> = arms.iter().map(|(k, _)| k.as_str()).collect();
            keys.sort_unstable();
            out.insert(format!("{name}:select:{}", keys.join("|")));
        }
        Node::Plural { name, ordinal, .. } => {
            out.insert(format!("{name}:{}", if *ordinal { "selectordinal" } else { "plural" }));
        }
        Node::Text(_) | Node::Pound => {}
    });
    out
}

fn walk(nodes: &[Node], f: &mut dyn FnMut(&Node)) {
    for n in nodes {
        f(n);
        if let Node::Select { arms, .. } | Node::Plural { arms, .. } = n {
            for (_, inner) in arms {
                walk(inner, f);
            }
        }
    }
}

/// The variables a message reads, in order, each once, with what it is: `""`, `number`, `date`,
/// `time`, `select`, `plural`, `selectordinal`.
pub fn variables_of(nodes: &[Node]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    walk(nodes, &mut |n| {
        let (name, kind) = match n {
            Node::Arg(name) => (name, ""),
            Node::Number { name, .. } => (name, "number"),
            Node::Date { name, time, .. } => (name, if *time { "time" } else { "date" }),
            Node::Select { name, .. } => (name, "select"),
            Node::Plural { name, ordinal, .. } => (name, if *ordinal { "selectordinal" } else { "plural" }),
            Node::Text(_) | Node::Pound => return,
        };
        if !out.iter().any(|(n, _)| n == name) {
            out.push((name.clone(), kind.to_string()));
        }
    });
    out
}

/// A select's keys, for each select variable.
pub fn selects_of(nodes: &[Node]) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    walk(nodes, &mut |n| {
        if let Node::Select { name, arms } = n
            && !out.iter().any(|(x, _)| x == name)
        {
            out.push((name.clone(), arms.iter().map(|(k, _)| k.clone()).collect()));
        }
    });
    out
}

/// Each plural's variable, whether it is ordinal, and the categories its arms name.
pub fn plurals_of(nodes: &[Node]) -> Vec<(String, bool, Vec<String>)> {
    let mut out = Vec::new();
    walk(nodes, &mut |n| {
        if let Node::Plural { name, ordinal, arms, .. } = n {
            out.push((name.clone(), *ordinal, arms.iter().map(|(k, _)| k.clone()).collect()));
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::{Node, best_pattern, format, parse};
    use serde_json::json;

    #[test]
    fn apostrophes_quote_only_where_needed() {
        assert_eq!(parse("It''s '{x}' l'a"), Ok(vec![Node::Text("It's {x} l'a".into())]));
        let values = json!({"count": 3}).as_object().cloned().unwrap_or_default();
        assert_eq!(format("{count, plural, one {'#'} other {# '#'}}", "en", &values), "3 #");
    }

    #[test]
    fn plain_text_is_told_from_syntax() {
        let parts = super::split("Hi {name}, {n, plural, one {# cat} other {# cats}}!").unwrap_or_default();
        let shown: Vec<String> = parts.iter().map(|(t, syntax)| if *syntax { format!("[{t}]") } else { t.clone() }).collect();
        assert_eq!(shown.concat(), "Hi [{name}], [{n, plural, one {][#] cat[} other {][#] cats[}}]!");
        assert_eq!(super::split("{x"), None);
    }

    #[test]
    fn icu_is_told_from_i18next_by_what_parses() {
        let texts = |list: &[&str]| list.iter().map(|t| t.to_string()).collect::<Vec<_>>();
        assert!(super::looks_like(&texts(&["Hi", "{count, plural, offset:1 =0 {nobody} one {{name} and # other} other {{name} and # others}}"])));
        assert!(!super::looks_like(&texts(&["{count, plural, one {# x} other {# xs}}", "Hello {{name}}"])));
        assert!(!super::looks_like(&texts(&["Hello {name}"])));
    }

    #[test]
    fn j_takes_the_locale_hour() {
        assert_eq!(best_pattern("jmm", 'h'), "hamm");
        assert_eq!(best_pattern("jmm", 'H'), "Hmm");
    }
}
