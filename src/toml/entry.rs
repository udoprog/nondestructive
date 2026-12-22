//! Entries taken out of a document with their text, to be inserted into
//! another one.

use core::fmt;
use core::ops::Range;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::toml::body::attached;
use crate::toml::data::{Data, Id, Item, Raw, TableKind};
use crate::toml::edit::{after_line, format_path, segment_spans, split_line};
use crate::toml::parsing::Parser;
use crate::toml::{Error, ErrorKind};

/// Stands in for the lines of an entry while it is inserted.
const LINES: &str = "\0nondestructive-entry-lines\0";
/// Stands in for the headers of an entry while it is inserted.
const HEADERS: &str = "\0nondestructive-entry-headers\0";
/// The key the headers of an entry are inserted at when its lines already
/// take its key.
const DUMMY: &str = "\0nondestructive-entry\0";

/// A key-value line written for an entry in the section of its table, or an
/// item of an inline table.
#[derive(Clone)]
struct Line {
    /// The comments and blank lines before the line, with its indentation.
    before: Box<str>,
    /// The key as written, whose segments in `slot` are the path to the
    /// entry.
    key: Box<str>,
    slot: Range<usize>,
    eq: Box<str>,
    /// The text of the value.
    value: Box<str>,
    /// The rest of the line after the value, such as a trailing comment.
    trailing: Box<str>,
}

/// An entry of a table with all the text written for it: its key-value
/// lines, comments and `[header]` sections. It is taken out of a document
/// with [`Table::copy_entry`] or [`TableMut::take_entry`], and inserted into
/// a table of the same or another document with [`TableMut::insert_entry`],
/// under any key.
///
/// [`Table::copy_entry`]: crate::toml::Table::copy_entry
/// [`TableMut::take_entry`]: crate::toml::TableMut::take_entry
/// [`TableMut::insert_entry`]: crate::toml::TableMut::insert_entry
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let mut from = toml::from_slice("[repo.\"~/a\"] # a\nurl = \"a\"\n")?;
/// let mut to = toml::from_slice("# Config.\n")?;
///
/// let mut root = from.as_mut().into_table_mut().context("missing root")?;
/// let mut repo = root.get_into_mut("repo").and_then(|v| v.into_table_mut()).context("missing repo")?;
/// let entry = repo.take_entry("~/a").context("missing ~/a")?;
///
/// let mut root = to.as_mut().into_table_mut().context("missing root")?;
/// root.insert_implicit_table("repo").insert_entry("~/a", &entry)?;
///
/// assert_eq!(from.to_string(), "");
/// assert_eq!(to.to_string(), "# Config.\n\n[repo.\"~/a\"] # a\nurl = \"a\"\n");
/// # Ok::<_, anyhow::Error>(())
/// ```
#[derive(Clone)]
pub struct Entry {
    /// The key-value lines written in the section of the table.
    lines: Vec<Line>,
    /// The `[header]` sections of the entry and its sub-tables.
    headers: String,
    /// The ranges in `headers` of the paths from the root to the entry.
    slots: Vec<Range<usize>>,
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lines = self
            .lines
            .iter()
            .map(|line| {
                let mut out = String::new();
                out.push_str(&line.before);
                out.push_str(&line.key);
                out.push_str(&line.eq);
                out.push_str(&line.value);
                out.push_str(&line.trailing);
                out
            })
            .collect::<Vec<_>>();

        f.debug_struct("Entry")
            .field("lines", &lines)
            .field("headers", &self.headers)
            .finish_non_exhaustive()
    }
}

/// The range of the segments of `text` up to and including segment `depth`.
fn slot(text: &str, depth: usize) -> Option<Range<usize>> {
    let spans = segment_spans(text);
    let start = spans.first()?.0;
    let end = spans.get(depth)?.1;
    Some(start..end)
}

/// `s` without the blank lines it starts with.
fn trim_blank_lines(s: &str) -> &str {
    let mut offset = 0usize;

    for line in s.split_inclusive('\n') {
        if !line.ends_with('\n') || !line.trim_start_matches([' ', '\t', '\r', '\n']).is_empty() {
            break;
        }

        offset = offset.saturating_add(line.len());
    }

    s.get(offset..).unwrap_or_default()
}

/// The text before item `n` which belongs to it: the comments and blank
/// lines after the end of the line before it, or for the first item the
/// comments directly before it.
fn before(n: usize, prefix: &str) -> &str {
    match n {
        0 => prefix.get(attached(prefix)..).unwrap_or_default(),
        _ => after_line(prefix),
    }
}

/// Write `text` with its line endings as `nl`.
fn push_lines(out: &mut String, text: &str, nl: &str) {
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push_str(nl);
        }

        out.push_str(line.strip_suffix('\r').unwrap_or(line));
    }
}

/// A step from a value to one inside of it.
enum Step {
    Key(Box<str>),
    Index(usize),
}

impl Data {
    /// The trivia after item `n`, up to the end of the document.
    fn prefix_after(&self, n: usize) -> &str {
        match self.items.get(n.saturating_add(1)) {
            Some(item) => item.prefix(),
            None => &self.suffix,
        }
    }

    /// The entry at `key` of `table` with the text written for it.
    pub(crate) fn copy_entry(&self, table: Id, key: &str) -> Option<Entry> {
        if !self.has_section(table) {
            return None;
        }

        let value = self.entry(table, key)?;
        let (section, mut path) = self.section_of(table)?;
        let depth = path.len();
        path.push(key.into());

        let mut entry = Entry {
            lines: Vec::new(),
            headers: String::new(),
            slots: Vec::new(),
        };

        if let TableKind::Inline { owner } = *self.kind(section)? {
            let Some(Raw::InlineTable { items, .. }) = self.get(owner) else {
                return None;
            };

            for item in items.iter().filter(|i| i.path.starts_with(&path)) {
                let mut text = String::new();
                self.write(item.value, &mut text).ok()?;

                entry.lines.push(Line {
                    before: Box::default(),
                    key: item.key.clone(),
                    slot: slot(&item.key, depth)?,
                    eq: item.eq.clone(),
                    value: text.into(),
                    trailing: Box::default(),
                });
            }

            return Some(entry);
        }

        let sub = self.subtree(value);

        let is_line = |item: &Item| matches!(item, Item::KeyValue { table, path: p, .. } if *table == section && p.starts_with(&path));

        let is_section = |item: &Item| match item {
            Item::Table { table, .. } | Item::KeyValue { table, .. } => sub.contains(table),
        };

        let header_depth = if self.items.iter().any(is_section) {
            self.path_of(table)?.len()
        } else {
            0
        };

        let mut last_line = None;
        let mut last_section = None;

        for (n, item) in self.items.iter().enumerate() {
            if is_line(item) {
                let Item::KeyValue {
                    prefix,
                    key,
                    eq,
                    value,
                    ..
                } = item
                else {
                    continue;
                };

                let mut before = before(n, prefix);

                if n == 0 || last_line != n.checked_sub(1) {
                    before = trim_blank_lines(before);
                }

                let mut text = String::new();
                self.write(*value, &mut text).ok()?;

                entry.lines.push(Line {
                    before: before.into(),
                    key: key.clone(),
                    slot: slot(key, depth)?,
                    eq: eq.clone(),
                    value: text.into(),
                    trailing: split_line(self.prefix_after(n)).0.into(),
                });

                last_line = Some(n);
                continue;
            }

            if !is_section(item) {
                continue;
            }

            let out = &mut entry.headers;

            if n > 0 && last_section == n.checked_sub(1) {
                out.push_str(item.prefix());
            } else {
                if !out.is_empty() {
                    out.push_str("\n\n");
                }

                out.push_str(trim_blank_lines(before(n, item.prefix())));
            }

            match item {
                Item::Table { header, .. } => {
                    let range = slot(header, header_depth)?;
                    let start = out.len().saturating_add(range.start);
                    let end = out.len().saturating_add(range.end);
                    entry.slots.push(start..end);
                    out.push_str(header);
                }
                Item::KeyValue { key, eq, value, .. } => {
                    out.push_str(key);
                    out.push_str(eq);
                    self.write(*value, out).ok()?;
                }
            }

            if !self.items.get(n.saturating_add(1)).is_some_and(is_section) {
                out.push_str(split_line(self.prefix_after(n)).0);
            }

            last_section = Some(n);
        }

        Some(entry)
    }

    /// Remove the entry at `key` of `table`, returning it with the text
    /// written for it.
    pub(crate) fn take_entry(&mut self, table: Id, key: &str) -> Option<Entry> {
        let entry = self.copy_entry(table, key)?;

        // The comments directly before the first item go with it, but are
        // kept in the document when it is removed.
        let first = match self.items.first() {
            Some(item) => {
                let (section, mut path) = self.section_of(table)?;
                path.push(key.into());
                let sub = self.entry(table, key).map(|v| self.subtree(v));

                let taken = match item {
                    Item::Table { table, .. } => sub.as_ref().is_some_and(|s| s.contains(table)),
                    Item::KeyValue { table, path: p, .. } => {
                        sub.as_ref().is_some_and(|s| s.contains(table))
                            || (*table == section && p.starts_with(&path))
                    }
                };

                taken.then(|| {
                    // The blank lines before the comments stay too.
                    let prefix = item.prefix();
                    let rest = prefix.get(attached(prefix)..).unwrap_or_default();
                    let keep = prefix.len().saturating_sub(trim_blank_lines(rest).len());
                    (String::from(prefix), keep)
                })
            }
            None => None,
        };

        self.remove_key(table, key);

        if let Some((prefix, keep)) = first {
            let next = match self.items.first_mut() {
                Some(item) => item.prefix_mut(),
                None => &mut self.suffix,
            };

            if let (Some(rest), Some(kept)) = (next.strip_prefix(&*prefix), prefix.get(..keep)) {
                let mut out = String::from(kept);
                out.push_str(rest);
                *next = out.into();
            }
        }

        Some(entry)
    }

    /// The steps from the root to `target`.
    fn locate(&self, target: Id) -> Option<Vec<Step>> {
        fn walk(data: &Data, id: Id, target: Id, steps: &mut Vec<Step>) -> bool {
            if id == target {
                return true;
            }

            match data.get(id) {
                Some(Raw::Table { entries, .. }) => {
                    for (key, value) in entries {
                        steps.push(Step::Key(key.clone()));

                        if walk(data, *value, target, steps) {
                            return true;
                        }

                        steps.pop();
                    }
                }
                Some(Raw::TableArray(tables)) => {
                    for (n, value) in tables.iter().enumerate() {
                        steps.push(Step::Index(n));

                        if walk(data, *value, target, steps) {
                            return true;
                        }

                        steps.pop();
                    }
                }
                Some(Raw::Array { items, .. }) => {
                    for (n, item) in items.iter().enumerate() {
                        steps.push(Step::Index(n));

                        if walk(data, item.value, target, steps) {
                            return true;
                        }

                        steps.pop();
                    }
                }
                Some(Raw::InlineTable { table, .. }) => return walk(data, *table, target, steps),
                _ => {}
            }

            false
        }

        let mut steps = Vec::new();
        walk(self, Id::ROOT, target, &mut steps).then_some(steps)
    }

    /// The table at the end of `steps` from the root.
    fn resolve(&self, steps: &[Step]) -> Option<Id> {
        let mut current = Id::ROOT;

        for step in steps {
            if let Some(Raw::InlineTable { table, .. }) = self.get(current) {
                current = *table;
            }

            current = match (step, self.get(current)?) {
                (Step::Key(key), Raw::Table { .. }) => self.entry(current, key)?,
                (Step::Index(n), Raw::TableArray(tables)) => *tables.get(*n)?,
                (Step::Index(n), Raw::Array { items, .. }) => items.get(*n)?.value,
                _ => return None,
            };
        }

        if let Some(Raw::InlineTable { table, .. }) = self.get(current) {
            current = *table;
        }

        Some(current)
    }

    /// Insert `entry` at `key` and `index` of `table`, returning the table's
    /// new identifier. The document is left unchanged on errors.
    pub(crate) fn insert_entry(
        &mut self,
        table: Id,
        index: usize,
        key: &str,
        entry: &Entry,
    ) -> Result<Id, Error> {
        if entry.lines.is_empty() && entry.headers.is_empty() {
            return match self.insert_implicit_table(table, index, key) {
                Some(_) => Ok(table),
                None => Err(Error::new(0..0, ErrorKind::RemovedTable)),
            };
        }

        let mut data = self.clone();

        if !data.attach(table) {
            return Err(Error::new(0..0, ErrorKind::RemovedTable));
        }

        let (Some(steps), Some((section, _))) = (data.locate(table), data.section_of(table)) else {
            return Err(Error::new(0..0, ErrorKind::RemovedTable));
        };

        let inline = matches!(data.kind(section), Some(TableKind::Inline { .. }));

        if inline && !entry.headers.is_empty() {
            return Err(Error::new(0..0, ErrorKind::InlineHeaders));
        }

        let nl = self.newline();
        data.remove_entry(table, key, None);

        let mut texts = Vec::new();

        if !entry.lines.is_empty() {
            let placeholder = Raw::Integer {
                raw: LINES.into(),
                value: 0,
            };

            let id = data
                .insert_value(table, index, key, placeholder)
                .ok_or(Error::new(0..0, ErrorKind::NoBody))?;
            let (section, mut path) = data
                .section_of(table)
                .ok_or(Error::new(0..0, ErrorKind::NoBody))?;
            data.clear_key(section, id);
            path.push(key.into());
            let prefix = format_path(&path);

            let mut text = String::new();

            for (n, line) in entry.lines.iter().enumerate() {
                if n > 0 {
                    text.push_str(if inline { ", " } else { "\n" });
                }

                if !inline {
                    text.push_str(&line.before);
                }

                text.push_str(line.key.get(..line.slot.start).unwrap_or_default());
                text.push_str(&prefix);
                text.push_str(line.key.get(line.slot.end..).unwrap_or_default());
                text.push_str(&line.eq);
                text.push_str(&line.value);

                if !inline {
                    text.push_str(&line.trailing);
                }
            }

            texts.push((LINES, text, !inline, false));
        }

        if !entry.headers.is_empty() {
            let (at, name) = if entry.lines.is_empty() {
                (index, key)
            } else {
                (index.saturating_add(1), DUMMY)
            };

            let id = data
                .insert_table(table, at, name)
                .ok_or(Error::new(0..0, ErrorKind::NoBody))?;

            for item in &mut data.items {
                if let Item::Table { header, table, .. } = item {
                    if *table == id {
                        *header = HEADERS.into();
                    }
                }
            }

            let mut path = data
                .path_of(table)
                .ok_or(Error::new(0..0, ErrorKind::NoBody))?;
            path.push(key.into());
            let prefix = format_path(&path);

            let mut text = String::new();
            let mut last = 0;

            for slot in &entry.slots {
                text.push_str(entry.headers.get(last..slot.start).unwrap_or_default());
                text.push_str(&prefix);
                last = slot.end;
            }

            text.push_str(entry.headers.get(last..).unwrap_or_default());
            texts.push((HEADERS, text, true, true));
        }

        let mut out = String::new();
        let _ = data.write_document(&mut out);

        let mut edits = Vec::new();

        for (marker, text, line, blank) in texts {
            let mut found = out.match_indices(marker);

            let (Some((start, _)), None) = (found.next(), found.next()) else {
                return Err(Error::new(0..0, ErrorKind::NoBody));
            };

            let end = start.saturating_add(marker.len());

            // A line replaces the indentation before it too.
            let start = if line {
                out.get(..start)
                    .and_then(|s| s.rfind('\n'))
                    .map_or(0, |n| n.saturating_add(1))
            } else {
                start
            };

            edits.push((start..end, text, blank));
        }

        edits.sort_by_key(|(range, _, _)| core::cmp::Reverse(range.start));

        for (range, text, blank) in edits {
            let (Some(before), Some(after)) = (out.get(..range.start), out.get(range.end..)) else {
                return Err(Error::new(0..0, ErrorKind::NoBody));
            };

            let mut replaced = String::from(before);

            // Headers are set apart from what comes before them by a blank
            // line, such as comments at the start of the document.
            if blank
                && !before.is_empty()
                && !before.ends_with("\n\n")
                && !before.ends_with("\n\r\n")
            {
                replaced.push_str(nl);
            }

            push_lines(&mut replaced, &text, nl);
            replaced.push_str(after);
            out = replaced;
        }

        let parsed = Parser::new(&out)
            .parse_document()
            .map_err(|error| Error::new(0..0, error.kind().clone()))?
            .into_data();

        let id = parsed.resolve(&steps).unwrap_or(Id::DANGLING);
        *self = parsed;
        Ok(id)
    }

    /// Empty the key and `=` of the line or inline item writing `value` in
    /// `section`, so that only the text of the value is left.
    fn clear_key(&mut self, section: Id, value: Id) {
        if let Some(&TableKind::Inline { owner }) = self.kind(section) {
            if let Some(Raw::InlineTable { items, .. }) = self.get_mut(owner) {
                for item in items.iter_mut().filter(|i| i.value == value) {
                    item.key = Box::default();
                    item.eq = Box::default();
                }
            }

            return;
        }

        for item in &mut self.items {
            if let Item::KeyValue {
                key, eq, value: v, ..
            } = item
            {
                if *v == value {
                    *key = Box::default();
                    *eq = Box::default();
                }
            }
        }
    }
}
