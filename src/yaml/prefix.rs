//! Placing a new value after the prefix of the value it replaces.
//!
//! The prefix of a value holds the whitespace and comments before it along
//! with its anchor and tag, and that of the root value also any directives and
//! the `---` marker. All of these stay when the value is replaced, while the
//! whitespace at the end is adapted to the new value where it has to be.

use alloc::vec::Vec;

use crate::yaml::data::{Data, Id, StringId};
use crate::yaml::raw::{self, Raw, NEWLINE, SPACE};

impl Data {
    /// Test if `id` is nested inside a flow collection.
    pub(crate) fn in_flow(&self, id: Id) -> bool {
        self.layout(id)
            .parent
            .is_some_and(|parent| self.is_flow(parent))
    }

    /// The indentation of the block collection `id` is a value in, which the
    /// value must be indented deeper than.
    pub(crate) fn parent_indent(&self, id: Id) -> Option<usize> {
        let item = self.layout(id).parent?;
        raw::container_indent(self, self.layout(item).parent?)
    }

    /// Replace the value `id` with `raw`, which is not a block collection.
    pub(crate) fn set_value(&mut self, id: Id, raw: Raw) {
        if matches!(raw, Raw::Null(raw::Null::Empty)) {
            self.set_empty(id);
            return;
        }

        self.fit_prefix(id);
        self.replace(id, raw);
    }

    /// Replace the value `id` with an empty null.
    fn set_empty(&mut self, id: Id) {
        let is_root = self.layout(id).parent.is_none();
        let (text, space) = split(self.prefix(id));
        let has_line = own_line(space).is_some();

        // The prefix of the root is always written.
        if is_root {
            if !text.is_empty() && !has_line {
                self.set_text(id);
            }

            self.replace(id, Raw::Null(raw::Null::Empty));
            return;
        }

        if text.is_empty() {
            self.fit_prefix(id);
            self.replace(id, Raw::Null(raw::Null::Empty));
            return;
        }

        // An empty null is written without its prefix, so what has to stay is
        // represented like a value which was parsed with only properties.
        if self.in_flow(id) {
            self.fit_prefix(id);
        } else {
            self.set_text(id);
        }

        let empty = self.insert_str("");
        self.replace(id, Raw::Null(raw::Null::Keyword(empty)));
    }

    /// Drop the whitespace at the end of the prefix of `id`.
    fn set_text(&mut self, id: Id) {
        let text = split(self.prefix(id)).0.to_vec();
        let prefix = self.insert_str(text);
        self.set_prefix(id, prefix);
    }

    /// Fit the prefix of `id` to a value which is not a block collection.
    ///
    /// The value goes on the line of its key or `-` if it replaces a block
    /// collection or would not be indented deep enough on a line of its own,
    /// unless a comment ends that line.
    pub(crate) fn fit_prefix(&mut self, id: Id) {
        let parent = if self.in_flow(id) {
            None
        } else {
            self.parent_indent(id)
        };

        let (text, space) = split(self.prefix(id));
        let comment = ends_in_comment(text);

        let fits = match own_line(space) {
            Some(line) => parent.is_none_or(|parent| {
                line.len() > parent && (comment || !is_block_collection(self.raw(id)))
            }),
            None => !comment && (text.is_empty() || !space.is_empty()),
        };

        if fits {
            return;
        }

        let mut prefix = text.to_vec();

        if comment {
            push_line(&mut prefix, parent.map_or(0, |n| n.saturating_add(2)));
        } else {
            prefix.push(SPACE);
        }

        let prefix = self.insert_str(prefix);
        self.set_prefix(id, prefix);
    }

    /// The prefix for making `id` a block collection, and the indentation of
    /// the collection.
    ///
    /// The collection starts on a line of its own, or directly after the `-` of
    /// a sequence item when nothing else is on that line.
    pub(crate) fn collection_prefix(&mut self, id: Id) -> (usize, StringId) {
        let layout = self.layout(id);
        let prefix = layout.prefix;
        let is_item = layout
            .parent
            .is_some_and(|item| matches!(self.raw(item), Raw::SequenceItem(..)));
        let parent = self.parent_indent(id);
        let (text, space) = split(self.str(prefix));
        let is_indent = |line: &[u8]| line.iter().all(|&b| b == SPACE);

        let line = match own_line(space) {
            None if parent.is_none() && text.is_empty() => Some(space),
            line => line,
        };

        if let Some(line) = line {
            if is_indent(line) && parent.is_none_or(|parent| line.len() > parent) {
                return (line.len(), prefix);
            }
        }

        if let (Some(parent), true, true) = (parent, is_item, text.is_empty()) {
            let dash = parent.saturating_add(1);

            // This allows for a more natural representation of sequences, like
            // these:
            //
            // ```yaml
            // - one
            // - two: 2
            //   three: 3
            // ```
            if !space.is_empty() && is_indent(space) {
                return (dash.saturating_add(space.len()), prefix);
            }

            return (dash.saturating_add(1), self.insert_str(" "));
        }

        let indent = match parent {
            Some(parent) => parent.saturating_add(2),
            None => raw::indent(text)
                .iter()
                .take_while(|&&b| b == SPACE)
                .count(),
        };

        let mut prefix = text.to_vec();
        push_line(&mut prefix, indent);
        (indent, self.insert_str(prefix))
    }
}

fn is_block_collection(raw: &Raw) -> bool {
    match raw {
        Raw::Mapping(raw) => !raw.is_flow(),
        Raw::Sequence(raw) => matches!(raw.kind, raw::SequenceKind::Mapping),
        _ => false,
    }
}

fn push_line(out: &mut Vec<u8>, indent: usize) {
    out.push(NEWLINE);
    out.resize(out.len().saturating_add(indent), SPACE);
}

/// Split a prefix into its text and the whitespace after it.
pub(crate) fn split(prefix: &[u8]) -> (&[u8], &[u8]) {
    let len = prefix.trim_ascii_end().len();
    prefix.split_at_checked(len).unwrap_or((prefix, &[]))
}

/// The indentation of the value following `space`, if it is on a line of its
/// own.
fn own_line(space: &[u8]) -> Option<&[u8]> {
    space.contains(&NEWLINE).then(|| raw::indent(space))
}

/// Test if the last line of `text` ends in a comment.
fn ends_in_comment(text: &[u8]) -> bool {
    let mut spaced = true;

    for &b in raw::indent(text) {
        if b == b'#' && spaced {
            return true;
        }

        spaced = matches!(b, b' ' | b'\t');
    }

    false
}
