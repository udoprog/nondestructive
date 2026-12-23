//! Placing a new value after the prefix of the value it replaces.
//!
//! The prefix of a value holds the whitespace and comments before it along
//! with its anchor and tag, and that of the root value also any directives and
//! the `---` marker. All of these stay when the value is replaced, while the
//! whitespace at the end is adapted to the new value where it has to be.

use crate::yaml::data::{Data, Id, StringId};
use crate::yaml::raw::{self, Raw, NEWLINE, SPACE};
use crate::yaml::Null;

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
        self.clear_rest(id);
        let is_item = self.parent_is_item(id);

        let raw = if is_item && self.in_flow(id) {
            self.flow_item(raw)
        } else {
            raw
        };

        if matches!(raw, Raw::Null(raw::Null::Empty)) {
            self.set_empty(id);
            self.settle_root(id);
            return;
        }

        self.fit_prefix(id);
        self.replace(id, raw);
    }

    /// Fit `raw` to an item of a flow sequence, where an empty null has to be
    /// written since there is no item without any text.
    pub(crate) fn flow_item(&mut self, raw: Raw) -> Raw {
        match raw {
            Raw::Null(raw::Null::Empty) => raw::new_null(self, Null::Keyword),
            raw => raw,
        }
    }

    /// Fit `raw` to a value of a flow mapping, where an empty null is written
    /// with its prefix since libyaml needs a space after the `:`.
    pub(crate) fn flow_value(&mut self, raw: Raw) -> Raw {
        match raw {
            Raw::Null(raw::Null::Empty) => self.only_prefix(),
            raw => raw,
        }
    }

    /// Prepare the last item of a flow collection for a `,` directly after it.
    ///
    /// The whitespace after a parsed `a: ` belongs to the end of the
    /// collection, so the space which has to follow the `:` is added.
    pub(crate) fn before_separator(&mut self, item: Id) {
        let (value, separator_prefix) = match self.raw(item) {
            Raw::MappingItem(item) if !item.key_only => (item.value, item.separator_prefix),
            Raw::SequenceItem(item) => (item.value, item.separator_prefix),
            _ => return,
        };

        if !self.str(separator_prefix).is_empty() {
            return;
        }

        match self.raw(value) {
            Raw::Null(raw::Null::Empty) => self.set_empty(value),
            Raw::Mapping(mapping) if !mapping.has_braces() => {
                if let Some(&last) = mapping.items.last() {
                    self.before_separator(last);
                }
            }
            _ => {}
        }
    }

    /// A null without any text, but whose prefix is written.
    fn only_prefix(&mut self) -> Raw {
        Raw::Null(raw::Null::Keyword(self.insert_str("")))
    }

    fn parent_is_item(&self, id: Id) -> bool {
        self.layout(id)
            .parent
            .is_some_and(|item| matches!(self.raw(item), Raw::SequenceItem(..)))
    }

    /// Replace the value `id` with an empty null.
    fn set_empty(&mut self, id: Id) {
        let (text, space) = split(self.prefix(id));

        let raw = match self.layout(id).parent {
            // The prefix of the root is always written.
            None => {
                if !text.is_empty() && own_line(space).is_none() {
                    self.set_text(id);
                }

                Raw::Null(raw::Null::Empty)
            }
            Some(item) if self.in_flow(id) => {
                let key_only = matches!(self.raw(item), Raw::MappingItem(item) if item.key_only);

                if key_only && text.is_empty() {
                    Raw::Null(raw::Null::Empty)
                } else {
                    self.fit_prefix(id);

                    if self.prefix(id).is_empty() {
                        let prefix = self.insert_str(" ");
                        self.set_prefix(id, prefix);
                    }

                    self.only_prefix()
                }
            }
            Some(..) if text.is_empty() => {
                self.fit_prefix(id);
                Raw::Null(raw::Null::Empty)
            }
            Some(..) => {
                self.set_text(id);
                self.only_prefix()
            }
        };

        self.replace(id, raw);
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
            self.push_line(&mut prefix, parent.map_or(0, |n| n.saturating_add(2)));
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
    /// a sequence item when nothing else is on that line. In the first case a
    /// comment after the value stays on the line it is on.
    pub(crate) fn collection_prefix(&mut self, id: Id) -> (usize, StringId) {
        let prefix = self.layout(id).prefix;
        let is_item = self.parent_is_item(id);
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
        prefix.extend(self.take_comment(id));
        self.push_line(&mut prefix, indent);
        (indent, self.insert_str(prefix))
    }
}

fn is_block_collection(raw: &Raw) -> bool {
    match raw {
        Raw::Mapping(raw) => !raw.is_flow(),
        Raw::Sequence(raw) => !raw.is_flow(),
        _ => false,
    }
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
