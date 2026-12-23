//! Edits to a document which keep its layout: the lines of its sections and
//! the items of its inline arrays and tables.

use alloc::boxed::Box;
use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::toml::body::{above, trim_blank_lines};
use crate::toml::data::{ArrayItem, Data, Id, InlineItem, Item, Raw, StringKind, TableKind};
use crate::toml::{datetime, Datetime};

/// An item of an inline array or table, separated from its neighbours.
trait Separated {
    fn prefix(&mut self) -> &mut Box<str>;
    fn suffix(&mut self) -> &mut Box<str>;
    fn comma(&mut self) -> &mut bool;
}

impl Separated for ArrayItem {
    fn prefix(&mut self) -> &mut Box<str> {
        &mut self.prefix
    }

    fn suffix(&mut self) -> &mut Box<str> {
        &mut self.suffix
    }

    fn comma(&mut self) -> &mut bool {
        &mut self.comma
    }
}

impl Separated for InlineItem {
    fn prefix(&mut self) -> &mut Box<str> {
        &mut self.prefix
    }

    fn suffix(&mut self) -> &mut Box<str> {
        &mut self.suffix
    }

    fn comma(&mut self) -> &mut bool {
        &mut self.comma
    }
}

/// Test if trivia ends in a comment, which goes on until a line ending.
fn ends_in_comment(s: &str) -> bool {
    s.rsplit('\n').next().is_some_and(|line| line.contains('#'))
}

/// The indentation of the last comment on a line of its own.
fn comment_indent(s: &str) -> &str {
    after_line(s)
        .lines()
        .rfind(|line| line.contains('#'))
        .and_then(|line| line.split_once('#'))
        .map_or("", |(lead, _)| lead)
}

/// Insert `item` at `index`, or push it if `index` is past the end, spaced
/// like its neighbours. The first item of an empty list without any trivia
/// is surrounded with `pad`.
///
/// The comments directly above an item and the one after it on its line stay
/// with it.
fn insert_separated<T>(
    items: &mut Vec<T>,
    trailing: &mut Box<str>,
    index: usize,
    mut item: T,
    pad: &str,
) where
    T: Separated,
{
    let Some(at) = items.get_mut(index) else {
        push_separated(items, trailing, item, pad);
        return;
    };

    let prefix = core::mem::take(at.prefix());
    let (tail, rest) = split_line(&prefix);

    if rest.is_empty() {
        *at.prefix() = " ".into();
        *item.prefix() = prefix;
    } else {
        let nl = newline_of(rest);
        let lines = after_line(&prefix);

        // Comments at the top which are set apart from the first item stay
        // there.
        let keep = if index == 0 { above(lines) } else { 0 };

        let mut before = String::from(tail);
        before.push_str(nl);
        before.push_str(lines.get(..keep).unwrap_or_default());
        before.push_str(indent(rest));

        let mut after = String::from(nl);
        after.push_str(lines.get(keep..).unwrap_or_default());

        *at.prefix() = after.into();
        *item.prefix() = before.into();
    }

    *item.comma() = true;
    items.insert(index, item);
}

/// Insert `item` at the end, see [`insert_separated`].
fn push_separated<T>(items: &mut Vec<T>, trailing: &mut Box<str>, mut item: T, pad: &str)
where
    T: Separated,
{
    // The line ending and indentation of the last item to start a line.
    let mut line = String::new();

    for item in items.iter_mut().rev() {
        let (_, rest) = split_line(item.prefix());

        if !rest.is_empty() {
            line.push_str(newline_of(rest));
            line.push_str(indent(rest));
            break;
        }
    }

    let Some(last) = items.last_mut() else {
        *item.comma() = false;

        if trailing.is_empty() {
            *item.prefix() = pad.into();
            *item.suffix() = pad.into();
        } else if trailing.contains('#') {
            // The comments stay before the item.
            let at = trailing.rfind('\n').map_or(0, |n| n.saturating_add(1));

            let mut before = String::from(trailing.get(..at).unwrap_or_default());
            before.push_str(comment_indent(trailing));

            let mut after = String::from(newline_of(split_line(trailing).1));
            after.push_str(trailing.get(at..).unwrap_or_default());

            *item.prefix() = before.into();
            *trailing = after.into();
        } else if trailing.contains('\n') {
            *item.prefix() = pad.into();
        } else {
            *item.prefix() = trailing.clone();
        }

        items.push(item);
        return;
    };

    let last_prefix = last.prefix().clone();
    *item.comma() = *last.comma();

    let next = if core::mem::replace(last.comma(), true) {
        trailing
    } else {
        last.suffix()
    };

    let (tail, rest) = split_line(next);

    if rest.is_empty() {
        *item.prefix() = if last_prefix.contains('\n') {
            line.into()
        } else if last_prefix.is_empty() {
            " ".into()
        } else {
            last_prefix
        };

        if !*item.comma() {
            *item.suffix() = core::mem::take(next);
        }
    } else {
        let mut prefix = String::from(tail);

        if line.is_empty() {
            prefix.push_str(newline_of(rest));
        } else {
            prefix.push_str(&line);
        }

        *item.prefix() = prefix.into();
        let rest: Box<str> = rest.into();

        if *item.comma() {
            *next = rest;
        } else {
            *item.suffix() = rest;
            *next = Box::default();
        }
    }

    items.push(item);
}

/// Remove the item at `index` with the comments directly above it and the
/// one after it on its line. Comments set apart from it by a blank line, and
/// those of its neighbours, stay.
fn remove_separated<T>(items: &mut Vec<T>, trailing: &mut Box<str>, index: usize) -> bool
where
    T: Separated,
{
    if index >= items.len() {
        return false;
    }

    let mut removed = items.remove(index);
    let prefix = core::mem::take(removed.prefix());
    let (head, rest) = split_line(&prefix);

    // The rest of the line before the item, unless the item is on it too.
    let head = if rest.is_empty() { "" } else { head };
    let lines = after_line(&prefix);

    let kept = lines
        .get(..above(lines))
        .filter(|kept| kept.contains('#'))
        .unwrap_or_default();

    let Some(next) = items.get_mut(index) else {
        remove_last(items, trailing, removed, (head, rest, kept));
        return true;
    };

    let next = next.prefix();
    let (_, next_rest) = split_line(next);

    // An item on the same line as the removed one takes its place, and so
    // does the next one if it was the first.
    if rest.is_empty() && (next_rest.is_empty() || index == 0 && !next_rest.contains('#')) {
        *next = prefix;
        return true;
    }

    let mut out = String::from(head);

    if next_rest.is_empty() {
        out.push_str(newline_of(rest));
        out.push_str(kept);
        out.push_str(indent(rest));
    } else if index == 0 || !kept.is_empty() {
        out.push_str(newline_of(next_rest));
        out.push_str(kept);
        out.push_str(trim_blank_lines(after_line(next)));
    } else {
        out.push_str(next_rest);
    }

    *next = out.into();
    true
}

/// Hand the trivia around the last item, which has been taken out of `items`,
/// to the item before it, or to the list if there is none. `before` is the
/// trivia before it: the rest of the line before, the lines after that, and
/// the comments among them which stay.
fn remove_last<T>(
    items: &mut [T],
    trailing: &mut Box<str>,
    mut removed: T,
    before: (&str, &str, &str),
) where
    T: Separated,
{
    let (head, rest, kept) = before;
    let comma = *removed.comma();

    let end = if comma {
        core::mem::take(trailing)
    } else {
        core::mem::take(removed.suffix())
    };

    let (_, end_rest) = split_line(&end);
    let mut prev = items.last_mut();

    // A comment between the item before and its comma, which goes away.
    let between = prev
        .as_mut()
        .filter(|_| !comma)
        .map(|prev| core::mem::take(prev.suffix()))
        .filter(|suffix| suffix.contains('#'))
        .unwrap_or_default();

    let nl = [rest, end_rest, split_line(&between).1]
        .into_iter()
        .find(|s| !s.is_empty())
        .map_or("\n", newline_of);

    let mut out = String::from(between.trim_end());

    if !out.is_empty() && head.contains('#') {
        out.push_str(nl);
    }

    out.push_str(head);

    if !kept.is_empty() {
        out.push_str(nl);
        out.push_str(kept);
        out.push_str(trim_blank_lines(after_line(&end)));
    } else if !end_rest.is_empty() {
        out.push_str(end_rest);
    } else if ends_in_comment(&out) {
        out.push_str(nl);
    } else {
        out = String::from(end);
    }

    match prev {
        Some(prev) if !comma => {
            *prev.comma() = false;
            *prev.suffix() = out.into();
        }
        None if !out.contains('#') => *trailing = Box::default(),
        _ => *trailing = out.into(),
    }
}

/// Split trivia at its first line ending, into the rest of the line before
/// it and the line ending with everything after it.
pub(crate) fn split_line(s: &str) -> (&str, &str) {
    let Some(n) = s.find('\n') else {
        return (s, "");
    };

    let n = match n.checked_sub(1) {
        Some(m) if s.as_bytes().get(m) == Some(&b'\r') => m,
        _ => n,
    };

    s.split_at_checked(n).unwrap_or((s, ""))
}

/// The line ending trivia starts with.
fn newline_of(s: &str) -> &'static str {
    if s.starts_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// The text after the first line ending of trivia.
pub(crate) fn after_line(s: &str) -> &str {
    let (_, rest) = split_line(s);
    rest.strip_prefix("\r\n")
        .or_else(|| rest.strip_prefix('\n'))
        .unwrap_or(rest)
}

/// The indentation of a line, given the trivia before it.
fn indent(prefix: &str) -> &str {
    prefix.rsplit_once('\n').map_or("", |(_, lead)| lead)
}

/// The trivia before an item without the indentation of its own line.
pub(crate) fn whole_lines(prefix: &str) -> &str {
    let end = prefix.rfind('\n').map_or(0, |n| n.saturating_add(1));
    prefix.get(..end).unwrap_or_default()
}

/// Test if a key segment can be written bare.
pub(crate) fn is_bare(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .bytes()
            .all(|b| matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// Format a key segment, bare if possible.
fn format_segment(out: &mut String, segment: &str) {
    if is_bare(segment) {
        out.push_str(segment);
    } else {
        basic_string(out, segment);
    }
}

/// The byte ranges of the segments of a key, or of the key in a `[header]`
/// or `[[header]]`.
pub(crate) fn segment_spans(s: &str) -> Vec<(usize, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();

    let skip_ws = |i: &mut usize| {
        while matches!(b.get(*i), Some(b' ' | b'\t')) {
            *i = i.saturating_add(1);
        }
    };

    while b.get(i) == Some(&b'[') {
        i = i.saturating_add(1);
    }

    loop {
        skip_ws(&mut i);
        let start = i;

        match b.get(i) {
            Some(b'"') => {
                i = i.saturating_add(1);

                while let Some(&c) = b.get(i) {
                    i = i.saturating_add(1);

                    match c {
                        b'\\' => i = i.saturating_add(1),
                        b'"' => break,
                        _ => {}
                    }
                }
            }
            Some(b'\'') => {
                i = i.saturating_add(1);

                while let Some(&c) = b.get(i) {
                    i = i.saturating_add(1);

                    if c == b'\'' {
                        break;
                    }
                }
            }
            _ => {
                while let Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-') = b.get(i) {
                    i = i.saturating_add(1);
                }
            }
        }

        out.push((start, i.min(s.len())));
        skip_ws(&mut i);

        if b.get(i) != Some(&b'.') {
            break;
        }

        i = i.saturating_add(1);
    }

    out
}

/// Rewrite segment `n` of a key or header as `to`, keeping the rest of its
/// text.
fn rewrite_segment(text: &mut Box<str>, n: usize, to: &str) {
    let Some(&(start, end)) = segment_spans(text).get(n) else {
        return;
    };

    let (Some(head), Some(tail)) = (text.get(..start), text.get(end..)) else {
        return;
    };

    let mut out = String::from(head);
    format_segment(&mut out, to);
    out.push_str(tail);
    *text = out.into();
}

/// Set segment `n` of a decoded path to `to`.
fn rename_segment(path: &mut [Box<str>], n: usize, to: &str) {
    if let Some(segment) = path.get_mut(n) {
        *segment = to.into();
    }
}

pub(crate) fn format_path(path: &[Box<str>]) -> Box<str> {
    let mut out = String::new();

    for (n, segment) in path.iter().enumerate() {
        if n > 0 {
            out.push('.');
        }

        format_segment(&mut out, segment);
    }

    out.into()
}

/// Write `s` as a basic string with its quotes.
pub(crate) fn basic_string(out: &mut String, s: &str) {
    out.push('"');

    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\x0c' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '\0'..='\x1f' | '\x7f' => {
                use core::fmt::Write;
                _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }
    }

    out.push('"');
}

fn is_control(c: char) -> bool {
    matches!(c, '\0'..='\x08' | '\x0a'..='\x1f' | '\x7f')
}

/// Write `s` as a literal string with its quotes, if it can be one.
pub(crate) fn literal_string(out: &mut String, s: &str) -> bool {
    if s.chars().any(|c| c == '\'' || is_control(c)) {
        return false;
    }

    out.push('\'');
    out.push_str(s);
    out.push('\'');
    true
}

/// The newline written right after the opening quotes of a multi-line
/// string: `lead`, or `nl` if `s` starts with a newline the opening one
/// would otherwise swallow.
pub(crate) fn multiline_lead<'a>(s: &str, lead: Option<&'a str>, nl: &'a str) -> &'a str {
    match lead {
        Some(lead) => lead,
        None if s.starts_with('\n') || s.starts_with("\r\n") => nl,
        None => "",
    }
}

/// Write `s` as a multi-line literal string with its quotes, if it can be
/// one.
pub(crate) fn multiline_literal_string(out: &mut String, s: &str, lead: &str) -> bool {
    if s.contains("'''") {
        return false;
    }

    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        let ok = match c {
            '\n' => true,
            '\r' => chars.peek() == Some(&'\n'),
            c => !is_control(c),
        };

        if !ok {
            return false;
        }
    }

    // Up to two quotes before the closing ones are read as content.
    out.push_str("'''");
    out.push_str(lead);
    out.push_str(s);
    out.push_str("'''");
    true
}

/// Write `s` as a multi-line basic string with its quotes.
pub(crate) fn multiline_basic_string(out: &mut String, s: &str, lead: &str) {
    out.push_str("\"\"\"");
    out.push_str(lead);

    // Every third quote in a row is escaped, so no run of quotes closes the
    // string early and at most two come before the closing ones.
    let mut quotes = 0u8;
    let mut chars = s.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' if quotes < 2 => {
                quotes = quotes.saturating_add(1);
                out.push('"');
                continue;
            }
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push('\n'),
            '\r' if chars.peek() == Some(&'\n') => out.push('\r'),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if is_control(c) => {
                use core::fmt::Write;
                _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }

        quotes = 0;
    }

    out.push_str("\"\"\"");
}

/// A string written as `kind`, or as the nearest kind which can hold it: a
/// basic string for a literal one and a multi-line basic string for a
/// multi-line literal one. A multi-line string opens with the newline
/// `lead`, as [`multiline_lead`] picks it.
pub(crate) fn new_string_kind(value: &str, kind: StringKind, lead: Option<&str>, nl: &str) -> Raw {
    let mut raw = String::new();

    let kind = match kind {
        StringKind::Literal if literal_string(&mut raw, value) => StringKind::Literal,
        StringKind::MultilineLiteral
            if multiline_literal_string(&mut raw, value, multiline_lead(value, lead, nl)) =>
        {
            StringKind::MultilineLiteral
        }
        StringKind::MultilineBasic | StringKind::MultilineLiteral => {
            multiline_basic_string(&mut raw, value, multiline_lead(value, lead, nl));
            StringKind::MultilineBasic
        }
        StringKind::Basic | StringKind::Literal => {
            basic_string(&mut raw, value);
            StringKind::Basic
        }
    };

    Raw::String {
        kind,
        raw: raw.into(),
        value: value.into(),
    }
}

pub(crate) fn new_string(value: &str) -> Raw {
    let mut raw = String::new();
    basic_string(&mut raw, value);

    Raw::String {
        kind: StringKind::Basic,
        raw: raw.into(),
        value: value.into(),
    }
}

pub(crate) fn new_integer(value: i64) -> Raw {
    Raw::Integer {
        raw: value.to_string().into(),
        value,
    }
}

/// An integer of any type that converts losslessly into TOML's `i64`.
pub(crate) fn new_int<T>(value: T) -> Raw
where
    T: Into<i64>,
{
    new_integer(value.into())
}

/// A float written with the shortest text that reads back as the same
/// `f32`, holding the `f64` that text parses to.
pub(crate) fn new_f32(value: f32) -> Raw {
    if !value.is_finite() {
        return new_float(f64::from(value));
    }

    let raw: Box<str> = ryu::Buffer::new().format_finite(value).into();
    let value = raw.parse::<f64>().unwrap_or(f64::from(value));
    Raw::Float { raw, value }
}

pub(crate) fn new_float(value: f64) -> Raw {
    let raw: Box<str> = if value.is_nan() {
        "nan".into()
    } else if value.is_infinite() {
        if value < 0.0 { "-inf" } else { "inf" }.into()
    } else {
        ryu::Buffer::new().format_finite(value).into()
    };

    Raw::Float { raw, value }
}

/// A date-time, if it is one of the four kinds TOML has and all of its parts
/// are in range.
pub(crate) fn new_datetime(value: Datetime) -> Option<Raw> {
    let raw: Box<str> = value.to_string().into();
    // The text of a part which is out of range can read as another value.
    let value = datetime::parse(&raw).filter(|parsed| *parsed == value)?;
    Some(Raw::Datetime { raw, value })
}

pub(crate) fn new_array() -> Raw {
    Raw::Array {
        items: Vec::new(),
        trailing: Box::default(),
    }
}

impl Data {
    pub(crate) fn newline(&self) -> &'static str {
        let prefixes = self
            .items
            .iter()
            .map(|item| match item {
                Item::Table { prefix, .. } | Item::KeyValue { prefix, .. } => prefix,
            })
            .chain([&self.suffix]);

        for prefix in prefixes {
            let (_, rest) = split_line(prefix);

            if rest.starts_with("\r\n") {
                return "\r\n";
            }

            if !rest.is_empty() {
                return "\n";
            }
        }

        "\n"
    }

    pub(crate) fn kind(&self, table: Id) -> Option<&TableKind> {
        match self.get(table)? {
            Raw::Table { kind, .. } => Some(kind),
            _ => None,
        }
    }

    fn entries_mut(&mut self, table: Id) -> Option<&mut Vec<(Box<str>, Id)>> {
        match self.get_mut(table)? {
            Raw::Table { entries, .. } => Some(entries),
            _ => None,
        }
    }

    pub(crate) fn entry(&self, table: Id, key: &str) -> Option<Id> {
        match self.get(table)? {
            Raw::Table { entries, .. } => entries.iter().find(|(k, _)| **k == *key).map(|e| e.1),
            _ => None,
        }
    }

    /// Test if a value is written as text, rather than through headers or
    /// dotted keys.
    fn has_text(&self, id: Id) -> bool {
        !matches!(
            self.get(id),
            None | Some(Raw::Table { .. } | Raw::TableArray(..))
        )
    }

    /// A string to put where `existing` is, with the kind it is written as,
    /// see [`new_string_kind`]. A multi-line string keeps the newline after
    /// its opening quotes if the existing one has it.
    pub(crate) fn new_string_kind(
        &self,
        existing: Option<Id>,
        value: &str,
        kind: StringKind,
    ) -> (Raw, StringKind) {
        let lead = match existing.and_then(|id| self.get(id)) {
            Some(Raw::String {
                kind: StringKind::MultilineBasic | StringKind::MultilineLiteral,
                raw,
                ..
            }) => match raw.get(3..) {
                Some(rest) if rest.starts_with('\n') => Some("\n"),
                Some(rest) if rest.starts_with("\r\n") => Some("\r\n"),
                _ => None,
            },
            _ => None,
        };

        let raw = new_string_kind(value, kind, lead, self.newline());

        let kind = match &raw {
            Raw::String { kind, .. } => *kind,
            _ => StringKind::Basic,
        };

        (raw, kind)
    }

    /// Store `raw` at `id`.
    pub(crate) fn replace(&mut self, id: Id, raw: Raw) {
        let table = match &raw {
            Raw::InlineTable { table, .. } => Some(*table),
            _ => None,
        };

        if let Some(slot) = self.get_mut(id) {
            *slot = raw;
        }

        if let Some(Raw::Table { kind, .. }) = table.and_then(|t| self.get_mut(t)) {
            *kind = TableKind::Inline { owner: id };
        }
    }

    pub(crate) fn alloc(&mut self, raw: Raw) -> Id {
        let id = self.insert(Raw::Bool(false));
        self.replace(id, raw);
        id
    }

    /// An empty inline table, whose logical table is pointed to it once it
    /// is stored.
    pub(crate) fn new_inline_table(&mut self) -> Raw {
        let table = self.insert(Raw::Bool(false));

        self.replace(
            table,
            Raw::Table {
                entries: Vec::new(),
                kind: TableKind::Inline { owner: table },
            },
        );

        Raw::InlineTable {
            items: Vec::new(),
            trailing: Box::default(),
            table,
        }
    }

    /// The table whose section the keys of `table` are written in.
    fn section(&self, table: Id) -> Id {
        let mut section = table;

        while let Some(TableKind::Dotted { parent, .. }) = self.kind(section) {
            section = *parent;
        }

        section
    }

    /// The table whose section the keys of `table` are written in, and the
    /// path they are prefixed with there.
    pub(crate) fn section_of(&self, table: Id) -> Option<(Id, Vec<Box<str>>)> {
        self.kind(table)?;

        let mut section = table;
        let mut path = Vec::new();

        while let Some(TableKind::Dotted { parent, key, .. }) = self.kind(section) {
            path.push(key.clone());
            section = *parent;
        }

        path.reverse();
        Some((section, path))
    }

    /// Test if the keys of `table` are written as `path.key` in `section`.
    fn is_at(&self, table: Id, section: Id, path: &[Box<str>]) -> bool {
        let mut current = table;

        for segment in path.iter().rev() {
            match self.kind(current) {
                Some(TableKind::Dotted { parent, key, .. }) if key == segment => current = *parent,
                _ => return false,
            }
        }

        current == section
    }

    /// Every dotted table at `path` in `section`. Next to the one in the
    /// document these are tables removed from there for being empty.
    fn tables_at(&self, section: Id, path: &[Box<str>]) -> BTreeSet<Id> {
        self.iter()
            .map(|(id, _)| id)
            .filter(|id| self.is_at(*id, section, path))
            .collect()
    }

    /// Move what is below emptied tables which were where the dotted table
    /// `table` is now to `table`, so that it follows further edits to it.
    fn adopt(&mut self, table: Id) {
        let Some((section, path)) = self.section_of(table) else {
            return;
        };

        let mut emptied = self.tables_at(section, &path);
        emptied.remove(&table);

        if emptied.is_empty() {
            return;
        }

        for raw in self.values_mut() {
            if let Raw::Table {
                kind: TableKind::Dotted { parent, .. },
                ..
            } = raw
            {
                if emptied.contains(parent) {
                    *parent = table;
                }
            }
        }
    }

    /// The index of the first line of the section of a root or header table.
    fn section_start(&self, section: Id) -> Option<usize> {
        match self.kind(section)? {
            TableKind::Root => Some(0),
            TableKind::Header => self
                .items
                .iter()
                .position(|item| matches!(item, Item::Table { table, .. } if *table == section))?
                .checked_add(1),
            _ => None,
        }
    }

    /// Test if the section the keys of `table` are written in is still in
    /// the document. It is not once the table or one it is in was removed or
    /// replaced, while a dotted table removed for being empty still has it.
    pub(crate) fn has_section(&self, table: Id) -> bool {
        let section = self.section(table);

        match self.kind(section) {
            Some(TableKind::Root) => true,
            Some(TableKind::Header) => self.section_start(section).is_some(),
            Some(TableKind::Inline { .. }) => self.value_of(section) != section,
            _ => false,
        }
    }

    /// The value which holds `table`: the inline table for the logical table
    /// of one, else the table itself.
    pub(crate) fn value_of(&self, table: Id) -> Id {
        let Some(&TableKind::Inline { owner }) = self.kind(table) else {
            return table;
        };

        match self.get(owner) {
            Some(Raw::InlineTable { table: t, .. }) if *t == table => owner,
            _ => table,
        }
    }

    /// Every value inside of `id`, including itself.
    pub(crate) fn subtree(&self, id: Id) -> BTreeSet<Id> {
        let mut out = BTreeSet::new();
        let mut stack = alloc::vec![id];

        while let Some(id) = stack.pop() {
            if !out.insert(id) {
                continue;
            }

            match self.get(id) {
                Some(Raw::Table { entries, .. }) => stack.extend(entries.iter().map(|e| e.1)),
                Some(Raw::TableArray(tables)) => stack.extend(tables.iter().copied()),
                Some(Raw::InlineTable { table, .. }) => stack.push(*table),
                Some(Raw::Array { items, .. }) => stack.extend(items.iter().map(|i| i.value)),
                _ => {}
            }
        }

        out
    }

    /// The index of the last line belonging to any table in `tables`.
    fn region_end(&self, tables: &BTreeSet<Id>) -> Option<usize> {
        self.items.iter().rposition(|item| match item {
            Item::Table { table, .. } | Item::KeyValue { table, .. } => tables.contains(table),
        })
    }

    /// The path of keys from the root to a table or array of tables, which
    /// must not be inside of an inline value.
    pub(crate) fn path_of(&self, target: Id) -> Option<Vec<Box<str>>> {
        let root = Id::ROOT;

        if target == root {
            return Some(Vec::new());
        }

        let mut stack = alloc::vec![(root, Vec::<Box<str>>::new())];

        while let Some((id, path)) = stack.pop() {
            let Some(Raw::Table { entries, .. }) = self.get(id) else {
                continue;
            };

            for (key, value) in entries {
                let mut path = path.clone();
                path.push(key.clone());

                if *value == target {
                    return Some(path);
                }

                match self.get(*value) {
                    Some(Raw::Table { .. }) => stack.push((*value, path)),
                    Some(Raw::TableArray(tables)) => {
                        if tables.contains(&target) {
                            return Some(path);
                        }

                        stack.extend(tables.iter().map(|t| (*t, path.clone())));
                    }
                    _ => {}
                }
            }
        }

        None
    }

    /// The table and key holding `id`, searched for from the root.
    fn parent_of(&self, id: Id) -> Option<(Id, Box<str>)> {
        let mut stack = alloc::vec![Id::ROOT];

        while let Some(current) = stack.pop() {
            match self.get(current) {
                Some(Raw::Table { entries, .. }) => {
                    for (key, value) in entries {
                        if *value == id {
                            return Some((current, key.clone()));
                        }

                        stack.push(*value);
                    }
                }
                Some(Raw::TableArray(tables)) => stack.extend(tables.iter().copied()),
                Some(Raw::InlineTable { table, .. }) => stack.push(*table),
                Some(Raw::Array { items, .. }) => stack.extend(items.iter().map(|i| i.value)),
                _ => {}
            }
        }

        None
    }

    /// The number of tables and arrays `id` is inside of, not counting the
    /// root, or 0 if it is not in the document.
    pub(crate) fn depth_of(&self, id: Id) -> usize {
        // Tables and arrays, with the depth of the values in them.
        let mut stack = alloc::vec![(Id::ROOT, 0usize)];

        while let Some((current, depth)) = stack.pop() {
            let below = depth.saturating_add(1);
            let start = stack.len();

            match self.get(current) {
                Some(Raw::Table { entries, .. }) => {
                    stack.extend(entries.iter().map(|e| (e.1, below)));
                }
                Some(Raw::TableArray(tables)) => stack.extend(tables.iter().map(|t| (*t, below))),
                Some(Raw::Array { items, .. }) => {
                    stack.extend(items.iter().map(|i| (i.value, below)));
                }
                // The logical table of an inline table is the same level.
                Some(Raw::InlineTable { table, .. }) => stack.push((*table, depth)),
                _ => {}
            }

            if stack.iter().skip(start).any(|(child, _)| *child == id) {
                return depth;
            }
        }

        0
    }

    /// Attach a dotted table to the tables along its path again, after it
    /// was removed for being empty. Fails without changing anything if
    /// something else has taken its place, or if any table is no longer in
    /// the document.
    pub(crate) fn attach(&mut self, table: Id) -> bool {
        if !self.has_section(table) {
            return false;
        }

        let Some(&TableKind::Dotted { implicit, .. }) = self.kind(table) else {
            return true;
        };

        if self.parent_of(table).is_some() {
            return true;
        }

        let Some((section, path)) = self.section_of(table) else {
            return false;
        };

        let mut current = section;
        let mut parents = Vec::new();

        for (n, segment) in path.iter().enumerate() {
            let last = n.checked_add(1) == Some(path.len());

            if let Some(id) = self.entry(current, segment) {
                // Dotted keys can only go through tables which are written
                // in the same section.
                if last || !matches!(self.kind(id), Some(TableKind::Dotted { .. })) {
                    return false;
                }

                parents.push(id);
                current = id;
                continue;
            }

            // The parent it has may be another table at the same path.
            let kind = TableKind::Dotted {
                parent: current,
                key: segment.clone(),
                implicit,
            };

            let emptied = if last {
                Some(table)
            } else {
                self.emptied_at(section, path.get(..=n).unwrap_or_default())
            };

            let id = if let Some(id) = emptied {
                if let Some(Raw::Table { kind: k, .. }) = self.get_mut(id) {
                    *k = kind;
                }

                id
            } else {
                self.insert(Raw::Table {
                    entries: Vec::new(),
                    kind,
                })
            };

            let Some(entries) = self.entries_mut(current) else {
                return false;
            };

            entries.push((segment.clone(), id));
            current = id;
        }

        if !implicit {
            // They are now defined by dotted keys too.
            for id in parents {
                if let Some(Raw::Table {
                    kind: TableKind::Dotted { implicit, .. },
                    ..
                }) = self.get_mut(id)
                {
                    *implicit = false;
                }
            }
        }

        true
    }

    /// The dotted table last removed from `path` in `section` for being
    /// empty. Attaching it again keeps its identifier valid.
    fn emptied_at(&self, section: Id, path: &[Box<str>]) -> Option<Id> {
        let (id, _) = self.iter().rev().find(|(id, raw)| {
            matches!(raw, Raw::Table { entries, .. } if entries.is_empty())
                && self.is_at(*id, section, path)
        })?;

        Some(id)
    }

    /// Insert a top-level item at `at`, so that it starts a line of its own.
    /// `blank` puts an empty line before it.
    fn insert_item(&mut self, at: usize, mut item: Item, indent: &str, blank: bool) {
        let nl = self.newline();
        let at = at.min(self.items.len());

        if at == 0 {
            if let Some(next) = self.items.first_mut() {
                let mut after = String::from(nl);

                if matches!(next, Item::Table { .. }) {
                    after.push_str(nl);
                }

                // Comments set apart from the first item stay at the top.
                let next = next.prefix_mut();
                let keep = above(next);

                let mut before = String::from(next.get(..keep).unwrap_or_default());
                before.push_str(indent);
                after.push_str(next.get(keep..).unwrap_or_default());

                *item.prefix_mut() = before.into();
                *next = after.into();
            } else {
                // Trivia of a document without items stays before the
                // new line; a trailing blank partial line is dropped.
                let suffix = core::mem::take(&mut self.suffix);

                let kept = match suffix.rsplit_once('\n') {
                    Some((head, tail)) if tail.trim_start_matches([' ', '\t']).is_empty() => {
                        head.len().checked_add(1).and_then(|n| suffix.get(..n))
                    }
                    None if suffix.trim_start_matches([' ', '\t']).is_empty() => Some(""),
                    _ => None,
                };

                let mut prefix = String::from(kept.unwrap_or(&suffix));

                if !prefix.is_empty() && !prefix.ends_with('\n') {
                    prefix.push_str(nl);
                }

                *item.prefix_mut() = prefix.into();
                self.suffix = nl.into();
            }
        } else {
            let next = match self.items.get_mut(at) {
                Some(next) => next.prefix_mut(),
                None => &mut self.suffix,
            };

            let (tail, rest) = split_line(next);

            let mut prefix = String::from(tail);
            prefix.push_str(nl);

            if blank {
                prefix.push_str(nl);
            }

            prefix.push_str(indent);

            *next = rest.into();
            *item.prefix_mut() = prefix.into();
        }

        self.items.insert(at, item);
    }

    /// Remove the top-level item at `at` with its line, the trivia before it
    /// and its trailing comment. The comments before the first item stay.
    fn remove_item(&mut self, at: usize) {
        if at >= self.items.len() {
            return;
        }

        let mut removed = self.items.remove(at);
        let removed = core::mem::take(removed.prefix_mut());

        let next = match self.items.get_mut(at) {
            Some(next) => next.prefix_mut(),
            None => &mut self.suffix,
        };

        let mut prefix = String::new();

        if at == 0 {
            prefix.push_str(whole_lines(&removed));
            prefix.push_str(trim_blank_lines(after_line(next)));
        } else {
            prefix.push_str(split_line(&removed).0);
            prefix.push_str(split_line(next).1);
        }

        *next = prefix.into();
    }

    /// Remove every top-level item matching `f`.
    fn remove_items(&mut self, f: impl Fn(&Item) -> bool) {
        let mut at = self.items.len();

        while let Some(n) = at.checked_sub(1) {
            at = n;

            if self.items.get(n).is_some_and(&f) {
                self.remove_item(n);
            }
        }
    }

    /// Write `key = value` in the section of `table`, before the first line
    /// written for the key `next` of the table if there is one, else after
    /// the keys already written with the same dotted prefix.
    fn add_line(&mut self, table: Id, key: &str, value: Id, next: Option<&str>) -> Option<()> {
        let (section, mut path) = self.section_of(table)?;
        let parent_len = path.len();

        let next = next.map(|next| {
            let mut next_path = path.clone();
            next_path.push(next.into());
            next_path
        });

        let is_next = |p: &[Box<str>]| next.as_ref().is_some_and(|next| p.starts_with(next));

        path.push(key.into());
        let key = format_path(&path);

        let in_parent = |p: &[Box<str>]| {
            parent_len > 0
                && p.len() > parent_len
                && path
                    .get(..parent_len)
                    .is_some_and(|parent| p.starts_with(parent))
        };

        match *self.kind(section)? {
            TableKind::Inline { owner } => {
                let Some(Raw::InlineTable {
                    items, trailing, ..
                }) = self.get_mut(owner)
                else {
                    return None;
                };

                let before = items.iter().position(|i| is_next(&i.path));

                let index = before.unwrap_or_else(|| {
                    items
                        .iter()
                        .rposition(|i| in_parent(&i.path))
                        .and_then(|i| i.checked_add(1))
                        .unwrap_or(items.len())
                });

                let eq = before
                    .and_then(|n| items.get(n))
                    .or(items.last())
                    .map_or_else(|| " = ".into(), |item| item.eq.clone());

                let item = InlineItem {
                    prefix: Box::default(),
                    key,
                    path,
                    eq,
                    value,
                    suffix: Box::default(),
                    comma: false,
                };

                insert_separated(items, trailing, index, item, " ");
            }
            TableKind::Root | TableKind::Header => {
                let start = self.section_start(section)?;

                let end = self
                    .items
                    .iter()
                    .skip(start)
                    .position(|item| matches!(item, Item::Table { .. }))
                    .and_then(|n| n.checked_add(start))
                    .unwrap_or(self.items.len());

                let mut before = None;
                let mut after = None;
                let mut last = None;

                for (n, item) in self.items.iter().enumerate().take(end).skip(start) {
                    if let Item::KeyValue { path, .. } = item {
                        last = Some(n);

                        if before.is_none() && is_next(path) {
                            before = Some(n);
                        }

                        if in_parent(path) {
                            after = Some(n);
                        }
                    }
                }

                let after = after.or(last);

                let (indent, eq) = match before.or(after).and_then(|n| self.items.get(n)) {
                    Some(Item::KeyValue { prefix, eq, .. }) => (indent(prefix), eq.clone()),
                    _ => ("", " = ".into()),
                };

                let indent = String::from(indent);

                let at =
                    before.unwrap_or_else(|| after.and_then(|n| n.checked_add(1)).unwrap_or(start));

                let item = Item::KeyValue {
                    prefix: Box::default(),
                    key,
                    path,
                    eq,
                    value,
                    table: section,
                };

                self.insert_item(at, item, &indent, false);
            }
            TableKind::Dotted { .. } => return None,
        }

        Some(())
    }

    /// The key of `table` at `index`, and `index` clamped to its length.
    fn entry_at(&self, table: Id, index: usize) -> Option<(Option<Box<str>>, usize)> {
        let Raw::Table { entries, .. } = self.get(table)? else {
            return None;
        };

        let next = entries.get(index).map(|e| e.0.clone());
        Some((next, index.min(entries.len())))
    }

    /// Add `key` with `value` to the entries of `table` at `index`, or at
    /// the end if `index` is past it.
    fn insert_key(&mut self, table: Id, index: usize, key: &str, value: Id) -> Option<()> {
        let entries = self.entries_mut(table)?;
        entries.insert(index.min(entries.len()), (key.into(), value));
        Some(())
    }

    /// Write `value` over the first line written for `key` of a dotted
    /// table, if the table has no lines for other keys which show where its
    /// lines belong. The lines after the first are left as they are.
    fn write_over(&mut self, table: Id, key: &str, value: Id) -> bool {
        let Some((section, mut path)) = self.section_of(table) else {
            return false;
        };

        if path.is_empty() {
            return false;
        }

        let parent = path.clone();
        path.push(key.into());

        let is_other = |p: &[Box<str>]| p.starts_with(&parent) && !p.starts_with(&path);

        let (key, line_path, line_value) = match self.kind(section) {
            Some(&TableKind::Inline { owner }) => {
                let Some(Raw::InlineTable { items, .. }) = self.get_mut(owner) else {
                    return false;
                };

                if items.iter().any(|i| is_other(&i.path)) {
                    return false;
                }

                let Some(item) = items.iter_mut().find(|i| i.path.starts_with(&path)) else {
                    return false;
                };

                (&mut item.key, &mut item.path, &mut item.value)
            }
            Some(TableKind::Root | TableKind::Header) => {
                let mut lines = self.items.iter_mut().filter_map(|item| match item {
                    Item::KeyValue {
                        key,
                        path: p,
                        value,
                        table,
                        ..
                    } if *table == section && p.starts_with(&parent) => Some((key, p, value)),
                    _ => None,
                });

                let Some(first) = lines.next() else {
                    return false;
                };

                if is_other(first.1) || lines.any(|(_, p, _)| is_other(p)) {
                    return false;
                }

                first
            }
            _ => return false,
        };

        let end = segment_spans(key).get(parent.len()).map(|s| s.1);

        let Some(short) = end.and_then(|end| key.get(..end)) else {
            return false;
        };

        *key = short.into();
        *line_path = path;
        *line_value = value;
        true
    }

    /// Insert `key` with the value `raw` into `table` at `index`, or at the
    /// end if `index` is past it. An existing value written as text is
    /// replaced where it is, anything else is removed first.
    pub(crate) fn insert_value(
        &mut self,
        table: Id,
        index: usize,
        key: &str,
        raw: Raw,
    ) -> Option<Id> {
        self.kind(table)?;

        if !self.attach(table) {
            return None;
        }

        self.promote(table);

        let existing = self.entry(table, key);

        if let Some(existing) = existing.filter(|id| self.has_text(*id)) {
            self.replace(existing, raw);
            return Some(existing);
        }

        let value = self.alloc(raw);
        self.write_value(table, index, key, value)?;
        Some(value)
    }

    /// Write `value` at `key` and `index` of `table`, removing what is there.
    /// Returns whether it was written over a line of what was removed, as
    /// [`Data::write_over`] does.
    fn write_value(&mut self, table: Id, index: usize, key: &str, value: Id) -> Option<bool> {
        let written = self.write_over(table, key, value);
        self.remove_entry(table, key, Some(value));
        let (next, index) = self.entry_at(table, index)?;

        if !written {
            self.add_line(table, key, value, next.as_deref())?;
        }

        self.insert_key(table, index, key, value)?;
        Some(written)
    }

    /// Replace anything at `key` of `table` with `raw`, along with the
    /// comments directly above it and the one after it. It is written at
    /// `index`, or in place if it was the last key of a dotted table.
    pub(crate) fn replace_entry(
        &mut self,
        table: Id,
        index: usize,
        key: &str,
        raw: Raw,
    ) -> Option<Id> {
        self.kind(table)?;
        self.promote(table);

        let value = self.alloc(raw);

        if !self.write_value(table, index, key, value)? {
            return Some(value);
        }

        let line = self
            .items
            .iter()
            .position(|item| matches!(item, Item::KeyValue { value: v, .. } if *v == value));

        // An item of an inline table has no comments.
        let Some(n) = line else {
            return Some(value);
        };

        if let Some(item) = self.items.get_mut(n).filter(|_| n > 0) {
            let prefix = item.prefix_mut();
            let (tail, rest) = split_line(prefix);
            let lines = after_line(prefix);

            let mut out = String::from(tail);
            out.push_str(newline_of(rest));
            out.push_str(lines.get(..above(lines)).unwrap_or_default());
            out.push_str(indent(rest));
            *prefix = out.into();
        }

        let next = match self.items.get_mut(n.saturating_add(1)) {
            Some(next) => next.prefix_mut(),
            None => &mut self.suffix,
        };

        *next = split_line(next).1.into();
        Some(value)
    }

    /// The index of the line where a header for a new key of `table` at
    /// `index` goes: before the first header written for the keys from
    /// `index` on, else after the sections of `table` and its sub-tables.
    fn header_position(&self, table: Id, index: usize) -> Option<usize> {
        let section = self.section(table);

        let mut later = match self.get(table)? {
            Raw::Table { entries, .. } => entries
                .iter()
                .skip(index)
                .flat_map(|e| self.subtree(e.1))
                .collect::<BTreeSet<_>>(),
            _ => BTreeSet::new(),
        };

        // A table without a header of its own, such as an implicit table,
        // comes before the keys after it in its parents too.
        let mut current = table;

        while let Some(TableKind::Dotted { .. }) = self.kind(current) {
            let Some((parent, key)) = self.parent_of(current) else {
                break;
            };

            if let Some(Raw::Table { entries, .. }) = self.get(parent) {
                let after = entries
                    .iter()
                    .skip_while(|e| e.0 != key)
                    .skip(1)
                    .flat_map(|e| self.subtree(e.1));

                later.extend(after);
            }

            current = parent;
        }

        // Only headers after the start of the section can be inserted
        // before, so the keys of the section stay with it.
        let start = self.section_start(section).unwrap_or(0);

        let before = self
            .items
            .iter()
            .enumerate()
            .skip(start)
            .find_map(|(n, item)| {
                matches!(item, Item::Table { table, .. } if later.contains(table)).then_some(n)
            });

        Some(before.unwrap_or_else(|| {
            self.region_end(&self.subtree(section))
                .and_then(|n| n.checked_add(1))
                .unwrap_or(self.items.len())
        }))
    }

    /// Insert a new table at `key` and `index`: an inline table into an
    /// inline table, else a table with a `[header]`. Returns the logical
    /// table.
    pub(crate) fn insert_table(&mut self, table: Id, index: usize, key: &str) -> Option<Id> {
        let section = self.section(table);

        if let TableKind::Inline { .. } = self.kind(section)? {
            let raw = self.new_inline_table();
            let id = self.insert_value(table, index, key, raw)?;

            return match self.get(id)? {
                Raw::InlineTable { table, .. } => Some(*table),
                _ => None,
            };
        }

        if !self.attach(table) {
            return None;
        }

        let mut path = self.path_of(table)?;
        self.remove_entry(table, key, None);
        path.push(key.into());

        let (_, index) = self.entry_at(table, index)?;
        let at = self.header_position(table, index)?;

        let id = self.insert(Raw::Table {
            entries: Vec::new(),
            kind: TableKind::Header,
        });

        let mut header = String::from("[");
        header.push_str(&format_path(&path));
        header.push(']');

        let item = Item::Table {
            prefix: Box::default(),
            header: header.into(),
            table: id,
        };

        self.insert_item(at, item, "", true);
        self.insert_key(table, index, key, id)?;
        Some(id)
    }

    /// Give an implicit table, which is only written through the headers of
    /// its sub-tables, a `[header]` of its own so that keys can be written
    /// in its section. It goes before the first header of its sub-tables,
    /// else after the section it was implicit in.
    fn promote(&mut self, table: Id) {
        let Some(TableKind::Dotted { implicit: true, .. }) = self.kind(table) else {
            return;
        };

        let section = self.section(table);

        if !matches!(
            self.kind(section),
            Some(TableKind::Root | TableKind::Header)
        ) {
            return;
        }

        let Some(abs) = self.path_of(table) else {
            return;
        };

        let sub = self.subtree(table);

        let at = self
            .items
            .iter()
            .position(|item| matches!(item, Item::Table { table: t, .. } if sub.contains(t)))
            .unwrap_or_else(|| {
                self.region_end(&self.subtree(section))
                    .and_then(|n| n.checked_add(1))
                    .unwrap_or(self.items.len())
            });

        // The dotted tables below it are now written in its section.
        self.adopt(table);

        if let Some(Raw::Table { kind, .. }) = self.get_mut(table) {
            *kind = TableKind::Header;
        }

        let mut header = String::from("[");
        header.push_str(&format_path(&abs));
        header.push(']');

        let item = Item::Table {
            prefix: Box::default(),
            header: header.into(),
            table,
        };

        self.insert_item(at, item, "", true);
    }

    /// Insert an implicit table at `key` and `index`: a table with no text
    /// of its own, written only through the keys and headers of what is
    /// inserted into it. Returns the logical table.
    pub(crate) fn insert_implicit_table(
        &mut self,
        table: Id,
        index: usize,
        key: &str,
    ) -> Option<Id> {
        self.kind(table)?;

        if !self.attach(table) {
            return None;
        }

        self.remove_entry(table, key, None);

        let (_, index) = self.entry_at(table, index)?;

        let id = self.insert(Raw::Table {
            entries: Vec::new(),
            kind: TableKind::Dotted {
                parent: table,
                key: key.into(),
                implicit: true,
            },
        });

        self.insert_key(table, index, key, id)?;
        Some(id)
    }

    /// Insert an empty array of tables at `key` and `index`, which has no
    /// text until a table is inserted into it, or an inline array into an
    /// inline table.
    pub(crate) fn insert_table_array(&mut self, table: Id, index: usize, key: &str) -> Option<Id> {
        let section = self.section(table);

        if let TableKind::Inline { .. } = self.kind(section)? {
            return self.insert_value(table, index, key, new_array());
        }

        if !self.attach(table) {
            return None;
        }

        self.remove_entry(table, key, None);
        let id = self.insert(Raw::TableArray(Vec::new()));
        self.insert_key(table, index, key, id)?;
        Some(id)
    }

    /// Rename `from` in `table` to `to`, keeping its position and
    /// everything written for it. Fails if `from` is missing or `to` is
    /// present.
    pub(crate) fn rename_key(&mut self, table: Id, from: &str, to: &str) -> bool {
        if !self.has_section(table) {
            return false;
        }

        let Some(entries) = self.entries_mut(table) else {
            return false;
        };

        if from == to {
            return entries.iter().any(|(k, _)| **k == *from);
        }

        if entries.iter().any(|(k, _)| **k == *to) {
            return false;
        }

        let Some(entry) = entries.iter_mut().find(|(k, _)| **k == *from) else {
            return false;
        };

        entry.0 = to.into();
        let value = entry.1;

        let Some((section, mut old)) = self.section_of(table) else {
            return true;
        };

        let depth = old.len();
        old.push(from.into());
        let sub = self.subtree(value);

        match self.kind(section) {
            Some(&TableKind::Inline { owner }) => {
                if let Some(Raw::InlineTable { items, .. }) = self.get_mut(owner) {
                    for item in items.iter_mut().filter(|i| i.path.starts_with(&old)) {
                        rewrite_segment(&mut item.key, depth, to);
                        rename_segment(&mut item.path, depth, to);
                    }
                }
            }
            Some(TableKind::Root | TableKind::Header) => {
                let has_headers = self
                    .items
                    .iter()
                    .any(|item| matches!(item, Item::Table { table, .. } if sub.contains(table)));

                let header_depth = if has_headers {
                    self.path_of(table).map(|p| p.len())
                } else {
                    None
                };

                for item in &mut self.items {
                    match item {
                        Item::Table { header, table, .. } => {
                            if let (true, Some(n)) = (sub.contains(table), header_depth) {
                                rewrite_segment(header, n, to);
                            }
                        }
                        Item::KeyValue {
                            key, path, table, ..
                        } => {
                            if *table == section && path.starts_with(&old) {
                                rewrite_segment(key, depth, to);
                                rename_segment(path, depth, to);
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        if let Some(TableKind::Dotted { .. }) = self.kind(value) {
            self.adopt(value);
        }

        if let Some(Raw::Table {
            kind: TableKind::Dotted { key, .. },
            ..
        }) = self.get_mut(value)
        {
            *key = to.into();
        }

        true
    }

    /// Remove `key` from `table` with everything written for it.
    pub(crate) fn remove_key(&mut self, table: Id, key: &str) -> bool {
        if !self.has_section(table) || !self.remove_entry(table, key, None) {
            return false;
        }

        self.prune(table);
        true
    }

    /// Remove `key` from `table` with everything written for it, except the
    /// line holding `keep`. The table is left where it is even if that
    /// empties it, so that something else can be inserted into it.
    pub(crate) fn remove_entry(&mut self, table: Id, key: &str, keep: Option<Id>) -> bool {
        let Some(entries) = self.entries_mut(table) else {
            return false;
        };

        let Some(index) = entries.iter().position(|(k, _)| **k == *key) else {
            return false;
        };

        let (_, value) = entries.remove(index);

        let Some((section, mut path)) = self.section_of(table) else {
            return true;
        };

        path.push(key.into());

        match self.kind(section) {
            Some(&TableKind::Inline { owner }) => {
                if let Some(Raw::InlineTable {
                    items, trailing, ..
                }) = self.get_mut(owner)
                {
                    while let Some(n) = items
                        .iter()
                        .rposition(|i| i.path.starts_with(&path) && Some(i.value) != keep)
                    {
                        remove_separated(items, trailing, n);
                    }
                }
            }
            Some(TableKind::Root | TableKind::Header) => {
                let sub = self.subtree(value);

                self.remove_items(|item| match item {
                    Item::Table { table, .. } => sub.contains(table),
                    Item::KeyValue {
                        table,
                        path: p,
                        value,
                        ..
                    } => {
                        sub.contains(table)
                            || (*table == section && p.starts_with(&path) && Some(*value) != keep)
                    }
                });
            }
            _ => {}
        }

        if !self.has_text(value) {
            // The dotted tables at the key, and with them those below, have
            // no section left to be written in.
            for id in self.tables_at(section, &path) {
                if let Some(Raw::Table {
                    kind: TableKind::Dotted { parent, .. },
                    ..
                }) = self.get_mut(id)
                {
                    *parent = Id::DANGLING;
                }
            }
        }

        true
    }

    /// Remove a dotted table without keys from its parent, and the parents
    /// that empties: without text of its own it would vanish from the
    /// output.
    fn prune(&mut self, mut table: Id) {
        while let Some(Raw::Table {
            entries,
            kind: TableKind::Dotted { .. },
        }) = self.get(table)
        {
            if !entries.is_empty() {
                break;
            }

            let Some((parent, _)) = self.parent_of(table) else {
                break;
            };

            if let Some(entries) = self.entries_mut(parent) {
                entries.retain(|(_, id)| *id != table);
            }

            table = parent;
        }
    }

    /// Remove every key from `table`.
    pub(crate) fn clear_table(&mut self, table: Id) {
        let keys = match self.get(table) {
            Some(Raw::Table { entries, .. }) => entries.iter().map(|e| e.0.clone()).collect(),
            _ => Vec::new(),
        };

        for key in keys {
            self.remove_key(table, &key);
        }
    }

    /// Set the value at `id`, returning where it now is. A table without
    /// text of its own is replaced through its parent table.
    pub(crate) fn set(&mut self, id: Id, raw: Raw) -> Id {
        if self.has_text(id) {
            self.replace(id, raw);
            return id;
        }

        let Some((table, key)) = self.parent_of(id) else {
            return id;
        };

        let index = match self.get(table) {
            Some(Raw::Table { entries, .. }) => entries.iter().position(|e| e.0 == key),
            _ => None,
        };

        self.insert_value(table, index.unwrap_or(usize::MAX), &key, raw)
            .unwrap_or(id)
    }

    /// Insert into an inline array, or push if `index` is past its end.
    pub(crate) fn insert_element(&mut self, array: Id, index: usize, raw: Raw) -> Option<Id> {
        if !matches!(self.get(array)?, Raw::Array { .. }) {
            return None;
        }

        let value = self.alloc(raw);

        let Some(Raw::Array { items, trailing }) = self.get_mut(array) else {
            return None;
        };

        let item = ArrayItem {
            prefix: Box::default(),
            value,
            suffix: Box::default(),
            comma: false,
        };

        insert_separated(items, trailing, index, item, "");
        Some(value)
    }

    /// Insert a table into an array of tables at `index`, or at the end if
    /// `index` is past it, or an inline table into an inline array. A new
    /// `[[header]]` goes before the header of the table at `index`, else
    /// after the last one's section. The first one goes where the header of
    /// a table at the key of the array would.
    pub(crate) fn insert_table_element(&mut self, array: Id, index: usize) -> Option<Id> {
        let (next, last, index) = match self.get(array)? {
            Raw::Array { .. } => {
                let raw = self.new_inline_table();
                let id = self.insert_element(array, index, raw)?;

                return match self.get(id)? {
                    Raw::InlineTable { table, .. } => Some(*table),
                    _ => None,
                };
            }
            Raw::TableArray(tables) => (
                tables.get(index).copied(),
                tables.last().copied(),
                index.min(tables.len()),
            ),
            _ => return None,
        };

        let header_of = |id: Id| {
            self.items
                .iter()
                .enumerate()
                .find_map(|(n, item)| match item {
                    Item::Table { table, header, .. } if *table == id => Some((n, header.clone())),
                    _ => None,
                })
        };

        let before = next.and_then(header_of);
        let existing = before.clone().or_else(|| last.and_then(header_of));
        let existing = existing.map(|(_, header)| header);

        let header = if let Some(header) = existing {
            header
        } else {
            let mut header = String::from("[[");
            header.push_str(&format_path(&self.path_of(array)?));
            header.push_str("]]");
            header.into()
        };

        let at = if let Some((n, _)) = before {
            n
        } else if let Some(n) = self.region_end(&self.subtree(array)) {
            n.checked_add(1)?
        } else {
            let (table, key) = self.parent_of(array)?;

            let Raw::Table { entries, .. } = self.get(table)? else {
                return None;
            };

            let after = entries.iter().position(|e| e.0 == key)?.checked_add(1)?;
            self.header_position(table, after)?
        };

        let id = self.insert(Raw::Table {
            entries: Vec::new(),
            kind: TableKind::Header,
        });

        let item = Item::Table {
            prefix: Box::default(),
            header,
            table: id,
        };

        self.insert_item(at, item, "", true);

        if let Some(Raw::TableArray(tables)) = self.get_mut(array) {
            tables.insert(index.min(tables.len()), id);
        }

        Some(id)
    }

    /// Remove the element at `index` of an inline array or an array of
    /// tables.
    pub(crate) fn remove_element(&mut self, array: Id, index: usize) -> bool {
        match self.get_mut(array) {
            Some(Raw::Array { items, trailing }) => remove_separated(items, trailing, index),
            Some(Raw::TableArray(tables)) => {
                if index >= tables.len() {
                    return false;
                }

                let table = tables.remove(index);
                let sub = self.subtree(table);

                self.remove_items(|item| match item {
                    Item::Table { table, .. } | Item::KeyValue { table, .. } => sub.contains(table),
                });

                true
            }
            _ => false,
        }
    }
}
