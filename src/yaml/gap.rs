//! The text between two entries of block collections.
//!
//! It is stored as the prefix of the second entry, or as the suffix of the
//! document after the last one. The rest of the line the first entry ends on
//! belongs to that entry, such as a comment, and so do the empty lines after a
//! block scalar which keeps them (`|+`). The lines after that belong to the
//! entry which follows.

use alloc::vec::Vec;

use crate::yaml::data::{Data, Id, StringId};
use crate::yaml::prefix;
use crate::yaml::raw::{self, Raw, RawStringKind, NEWLINE, SPACE};

/// Where the text after an entry is stored.
#[derive(Clone, Copy)]
enum Gap {
    /// The prefix of the entry which follows.
    Prefix(Id),
    /// The suffix of the document.
    Suffix,
}

impl Data {
    /// The line break to write, which is that of the first line.
    pub(crate) fn line_break(&self) -> &'static [u8] {
        if self.crlf {
            b"\r\n"
        } else {
            b"\n"
        }
    }

    /// Append a line break and `indent` spaces to `out`.
    pub(crate) fn push_line(&self, out: &mut Vec<u8>, indent: usize) {
        out.extend_from_slice(self.line_break());
        out.resize(out.len().saturating_add(indent), SPACE);
    }

    /// Find the text after the entry or value `id`, unless it is in a flow
    /// collection or a key.
    fn gap(&self, mut id: Id) -> Option<Gap> {
        if !self.contains(id) {
            return None;
        }

        loop {
            let Some(parent) = self.layout(id).parent else {
                return Some(Gap::Suffix);
            };

            let items = match self.raw(parent) {
                Raw::MappingItem(item) if item.value == id => {
                    id = parent;
                    continue;
                }
                Raw::SequenceItem(..) => {
                    id = parent;
                    continue;
                }
                Raw::Mapping(raw) if !raw.is_flow() => &raw.items,
                Raw::Sequence(raw) if !raw.is_flow() => &raw.items,
                _ => return None,
            };

            if items.last() != Some(&id) {
                let n = items.iter().position(|&item| item == id)?;
                return Some(Gap::Prefix(*items.get(n.checked_add(1)?)?));
            }

            id = parent;
        }
    }

    fn gap_text(&self, gap: Gap) -> &[u8] {
        match gap {
            Gap::Prefix(id) => self.prefix(id),
            Gap::Suffix => self.suffix(),
        }
    }

    fn set_gap(&mut self, gap: Gap, text: &[u8]) {
        let text = self.insert_str(text);

        match gap {
            Gap::Prefix(id) => self.set_prefix(id, text),
            Gap::Suffix => self.set_suffix(text),
        }
    }

    /// The block scalar the entry or value `id` ends in.
    fn last_block(&self, mut id: Id) -> Option<(Id, BlockScalar)> {
        loop {
            id = match self.raw(id) {
                Raw::MappingItem(item) => item.value,
                Raw::SequenceItem(item) => item.value,
                Raw::Mapping(raw) if !raw.is_flow() => *raw.items.last()?,
                Raw::Sequence(raw) if !raw.is_flow() => *raw.items.last()?,
                Raw::String(string) => return Some((id, BlockScalar::of(self, string)?)),
                _ => return None,
            };
        }
    }

    /// The value of the block scalar `id` ends in, if it keeps the empty lines
    /// after it.
    pub(crate) fn kept_block(&self, id: Id) -> Option<StringId> {
        let (id, block) = self.last_block(id)?;

        match self.raw(id) {
            Raw::String(string) if block.chomp == Some(b'+') => Some(string.id),
            _ => None,
        }
    }

    /// How much of `text`, which follows the entry or value `id`, belongs to
    /// it.
    fn rest_len(&self, id: Id, text: &[u8], suffix: bool) -> usize {
        let Some(mut end) = memchr::memchr(NEWLINE, text) else {
            return text.len();
        };

        let block = self.last_block(id);

        if let Some((id, _)) = block.filter(|(_, block)| block.chomp == Some(b'+')) {
            // Parsing takes a final line of spaces for an empty line, which a
            // block written by an edit does not count.
            let parsed = matches!(
                self.raw(id),
                Raw::String(raw::String {
                    kind: RawStringKind::Multiline { .. },
                    ..
                })
            );

            loop {
                let line = text.get(end.saturating_add(1)..).unwrap_or_default();

                match memchr::memchr(NEWLINE, line) {
                    Some(n) if line.get(..n).is_some_and(is_empty_line) => {
                        end = end.saturating_add(n).saturating_add(1);
                    }
                    None if suffix && parsed && !line.is_empty() && is_empty_line(line) => {
                        return text.len();
                    }
                    _ => break,
                }
            }
        }

        match end.checked_sub(1) {
            Some(before) if text.get(before) == Some(&b'\r') => before,
            _ => end,
        }
    }

    /// Take the text which belongs to the entry or value `id` out of the text
    /// after it.
    pub(crate) fn take_rest(&mut self, id: Id) -> Vec<u8> {
        let Some(gap) = self.gap(id) else {
            return Vec::new();
        };

        let text = self.gap_text(gap);
        let n = self.rest_len(id, text, matches!(gap, Gap::Suffix));
        let (rest, after) = text.split_at_checked(n).unwrap_or((text, &[]));

        if rest.is_empty() {
            return Vec::new();
        }

        let (rest, after) = (rest.to_vec(), after.to_vec());
        self.set_gap(gap, &after);
        rest
    }

    /// Prepare the text after the value `id` for replacing what it holds.
    ///
    /// The part of it which goes away with that is dropped: the rest of the
    /// line of its last entry, or its final empty lines.
    pub(crate) fn clear_rest(&mut self, id: Id) {
        // An empty root value can have a `...` marker directly after it.
        if self.layout(id).parent.is_none() && self.suffix().starts_with(b"...") {
            self.end_line(id);
        }

        let inner = match self.raw(id) {
            Raw::Mapping(raw) => !raw.is_flow() && !raw.items.is_empty(),
            Raw::Sequence(raw) => !raw.is_flow() && !raw.items.is_empty(),
            Raw::String(string) => BlockScalar::of(self, string).is_some(),
            _ => false,
        };

        if inner {
            self.take_rest(id);
        }
    }

    /// Take the comment on the line the value `id` ends on.
    pub(crate) fn take_comment(&mut self, id: Id) -> Vec<u8> {
        let rest = self.take_rest(id);
        rest.trim_ascii_end().to_vec()
    }

    /// Take the comment on the line a block scalar was placed on as `id`.
    pub(crate) fn take_line(&mut self, id: Id) -> Vec<u8> {
        let Some(gap) = self.gap(id) else {
            return Vec::new();
        };

        let text = self.gap_text(gap);
        let n = first_line(text).len();

        if n == 0 {
            return Vec::new();
        }

        let (line, after) = text.split_at_checked(n).unwrap_or((text, &[]));
        let (line, after) = (line.trim_ascii_end().to_vec(), after.to_vec());
        self.set_gap(gap, &after);
        line
    }

    /// The prefix for a new entry after `last`, which is the last one of a
    /// block collection indented by `indent`.
    pub(crate) fn append_prefix(&mut self, last: Option<Id>, indent: usize) -> StringId {
        let Some(last) = last else {
            return self.insert_str("");
        };

        self.end_block(last);
        let mut prefix = self.take_rest(last);
        self.push_line(&mut prefix, indent);
        self.insert_str(prefix)
    }

    /// Keep the value of a block scalar which ends the document without a line
    /// break, now that one is going to follow it.
    fn end_block(&mut self, last: Id) {
        if !matches!(self.gap(last), Some(Gap::Suffix)) || !self.suffix().is_empty() {
            return;
        }

        let Some((id, block)) = self.last_block(last) else {
            return;
        };

        let Raw::String(string) = self.raw(id) else {
            return;
        };

        let mut string = string.clone();
        let value = self.str(string.id);

        if block.chomp == Some(b'-') || value.is_empty() || value.ends_with(&[NEWLINE]) {
            return;
        }

        let source = match string.kind {
            RawStringKind::Multiline { prefix } => prefix,
            _ => string.original,
        };

        let source = self.str(source);
        let (header, body) = source.split_at_checked(block.header).unwrap_or_default();

        let mut out = Vec::new();
        out.extend(header.iter().copied().filter(|&b| b != b'+'));
        out.push(b'-');
        out.extend_from_slice(body);
        let out = self.insert_str(out);

        match &mut string.kind {
            RawStringKind::Multiline { prefix } => *prefix = out,
            _ => string.original = out,
        }

        self.replace(id, Raw::String(string));
    }

    /// The number of lines which end after the block scalar `id`: its own last
    /// one and the empty ones directly after it.
    pub(crate) fn following_breaks(&self, id: Id) -> Option<usize> {
        let lines = self
            .gap_text(self.gap(id)?)
            .split_inclusive(|&b| b == NEWLINE);
        let is_empty = |line: &&[u8]| line.strip_suffix(&[NEWLINE]).is_some_and(is_empty_line);
        Some(lines.take_while(is_empty).count())
    }

    /// Put a line break after the value `id`.
    pub(crate) fn end_line(&mut self, id: Id) {
        if let Some(gap) = self.gap(id) {
            let text = [self.line_break(), self.gap_text(gap)].concat();
            self.set_gap(gap, &text);
        }
    }

    /// Prepare the text around `item` of a block collection for its removal.
    /// The entries around it are `before` and `after`.
    pub(crate) fn remove_gaps(&mut self, item: Id, before: Option<Id>, after: Option<Id>) {
        self.take_rest(item);

        let Some(before) = before else {
            if let Some(after) = after {
                self.take_first_prefix(item, after);
            }

            return;
        };

        let Some(gap) = self.gap(item) else {
            return;
        };

        let prefix = self.prefix(item);
        let n = self.rest_len(before, prefix, false);
        let mut out = prefix.get(..n).unwrap_or_default().to_vec();

        // The empty lines after the removed entry are not part of the scalar
        // before it.
        let text = self.gap_text(gap);
        let n = self.rest_len(before, text, matches!(gap, Gap::Suffix));
        let text = text.get(n..).unwrap_or_default();

        let ends_line = text.is_empty()
            && self.last_block(before).is_some_and(|(id, _)| {
                matches!(self.raw(id), Raw::String(s) if self.str(s.id).ends_with(&[NEWLINE]))
            });

        if ends_line {
            out.extend_from_slice(self.line_break());
        } else {
            out.extend_from_slice(text);
        }

        self.set_gap(gap, &out);
    }

    /// Split the prefix of `at` for a new entry between `before` and `at`.
    ///
    /// The new entry gets the text which belongs to `before`, and `at` keeps
    /// the rest. Returns `None` if the prefix has no line break.
    pub(crate) fn split_item_prefix(&mut self, before: Id, at: Id) -> Option<StringId> {
        let prefix = self.layout(at).prefix;
        let line = self.line_prefix(prefix)?;

        let string = self.str(prefix);
        let n = self.rest_len(before, string, false);
        let (head, tail) = string.split_at_checked(n)?;

        let mut head = head.to_vec();
        let tail = tail.to_vec();
        head.extend_from_slice(self.str(line));

        let head = self.insert_str(head);
        let tail = self.insert_str(tail);
        self.set_prefix(at, tail);
        Some(head)
    }

    /// Mark the start of the document if the root value has no text, but is
    /// followed by a `...` marker which needs a document to end.
    pub(crate) fn settle_root(&mut self, id: Id) {
        let end: &[u8] = match self.raw(id) {
            Raw::Null(raw::Null::Empty) => b"",
            Raw::Mapping(raw) if !raw.is_flow() && raw.items.is_empty() => self.line_break(),
            Raw::Sequence(raw) if !raw.is_flow() && raw.items.is_empty() => self.line_break(),
            _ => return,
        };

        let is_marked = |text: &[u8], marker: &[u8]| {
            text.split(|&b| b == NEWLINE).any(|l| l.starts_with(marker))
        };

        if !self.contains(id)
            || self.layout(id).parent.is_some()
            || !is_marked(self.suffix(), b"...")
            || is_marked(self.prefix(id), b"---")
        {
            return;
        }

        let mut prefix = prefix::split(self.prefix(id)).0.to_vec();

        if !prefix.is_empty() {
            prefix.extend_from_slice(self.line_break());
        }

        prefix.extend_from_slice(b"---");
        prefix.extend_from_slice(end);
        let prefix = self.insert_str(prefix);
        self.set_prefix(id, prefix);
    }
}

/// How a block scalar is written.
pub(crate) struct BlockScalar {
    /// The length of the indicators it starts with.
    pub(crate) header: usize,
    /// The chomping indicator.
    pub(crate) chomp: Option<u8>,
}

impl BlockScalar {
    /// Read the indicators of `string` if it is a block scalar.
    pub(crate) fn of(data: &Data, string: &raw::String) -> Option<Self> {
        let source = match string.kind {
            RawStringKind::Multiline { prefix } => prefix,
            RawStringKind::Original => string.original,
            _ => return None,
        };

        let source = data.str(source);

        if !matches!(source.first(), Some(b'|' | b'>')) {
            return None;
        }

        let indicators = source.iter().skip(1);
        let indicators = indicators.take_while(|b| matches!(b, b'+' | b'-' | b'0'..=b'9'));

        Some(Self {
            header: indicators.clone().count().saturating_add(1),
            chomp: indicators.copied().find(|b| matches!(b, b'+' | b'-')),
        })
    }
}

/// The text up to the first line break.
fn first_line(text: &[u8]) -> &[u8] {
    let line = text.split(|&b| b == NEWLINE).next().unwrap_or_default();

    if line.len() < text.len() {
        line.strip_suffix(b"\r").unwrap_or(line)
    } else {
        line
    }
}

fn is_empty_line(line: &[u8]) -> bool {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    line.iter().all(|&b| b == SPACE)
}
