use core::fmt;
use core::num::NonZeroUsize;

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::toml::Datetime;

/// An opaque identifier for a value inside of a [`Document`].
///
/// Is constructed through [`Value::id`], [`Table::id`] or [`Array::id`] and
/// can be converted into a [`Value`] again through [`Document::value`].
///
/// An identifier follows its value through edits. It stays with a value
/// written as text, such as a number, array or inline table, when that is
/// replaced with another value, and then refers to the new one.
///
/// Edits through the identifier of a value which has been removed, or of a
/// table with a header or dotted keys which has been replaced, do nothing to
/// the document. A table defined by dotted keys goes away with its last key,
/// but inserting a key through its identifier brings it back, unless
/// something else has taken its place.
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let mut doc = toml::from_slice("c = { d = 2 }\na.b = 1\n")?;
/// let root = doc.as_ref().as_table().context("missing root")?;
/// let a = root.get("a").context("missing a")?.id();
/// let c = root.get("c").and_then(|v| v.as_table()).context("missing c")?.id();
///
/// let mut root = doc.as_mut().into_table_mut().context("missing root")?;
/// root.insert_i64("a", 5);
///
/// // The table at `a` was replaced, so this does nothing.
/// doc.value_mut(a).into_table_mut().context("missing a")?.insert_i64("b", 6);
/// doc.value_mut(c).set_i64(7);
/// assert_eq!(doc.to_string(), "c = 7\na = 5\n");
/// # Ok::<_, anyhow::Error>(())
/// ```
///
/// [`Value`]: crate::toml::Value
/// [`Value::id`]: crate::toml::Value::id
/// [`Table::id`]: crate::toml::Table::id
/// [`Array::id`]: crate::toml::Array::id
/// [`Document`]: crate::toml::Document
/// [`Document::value`]: crate::toml::Document::value
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct Id(NonZeroUsize);

impl Id {
    /// The root table, which is the first value of a document.
    pub(crate) const ROOT: Id = Id(NonZeroUsize::MIN);

    /// An identifier no value has, for a handle which edits nothing.
    pub(crate) const DANGLING: Id = Id(NonZeroUsize::MAX);

    #[inline]
    fn index(self) -> usize {
        self.0.get().wrapping_sub(1)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08x}", self.index())
    }
}

/// The kind of a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StringKind {
    /// A basic string, like `"a\tb"`.
    Basic,
    /// A literal string, like `'a\b'`.
    Literal,
    /// A multi-line basic string, delimited by `"""`.
    MultilineBasic,
    /// A multi-line literal string, delimited by `'''`.
    MultilineLiteral,
}

/// An item in an array, with the whitespace and comments around it.
#[derive(Debug, Clone)]
pub(crate) struct ArrayItem {
    pub(crate) prefix: Box<str>,
    pub(crate) value: Id,
    pub(crate) suffix: Box<str>,
    pub(crate) comma: bool,
}

/// A key-value pair in an inline table, with its surrounding whitespace.
#[derive(Debug, Clone)]
pub(crate) struct InlineItem {
    pub(crate) prefix: Box<str>,
    pub(crate) key: Box<str>,
    /// The decoded segments of `key`.
    pub(crate) path: Vec<Box<str>>,
    pub(crate) eq: Box<str>,
    pub(crate) value: Id,
    pub(crate) suffix: Box<str>,
    pub(crate) comma: bool,
}

/// A top-level line of a document, with the whitespace and comments before
/// it. The prefix also holds the rest of the line before it, such as its
/// trailing comment.
#[derive(Debug, Clone)]
pub(crate) enum Item {
    /// A `[table]` or `[[table]]` header opening `table`.
    Table {
        prefix: Box<str>,
        header: Box<str>,
        table: Id,
    },
    /// A key-value pair in the section of `table`, the root or a header
    /// table. `path` are the decoded segments of `key`.
    KeyValue {
        prefix: Box<str>,
        key: Box<str>,
        path: Vec<Box<str>>,
        eq: Box<str>,
        value: Id,
        table: Id,
    },
}

impl Item {
    pub(crate) fn prefix(&self) -> &str {
        match self {
            Item::Table { prefix, .. } | Item::KeyValue { prefix, .. } => prefix,
        }
    }

    pub(crate) fn prefix_mut(&mut self) -> &mut Box<str> {
        match self {
            Item::Table { prefix, .. } | Item::KeyValue { prefix, .. } => prefix,
        }
    }
}

/// Where the keys of a logical table are written.
#[derive(Debug, Clone)]
pub(crate) enum TableKind {
    /// The root table, whose keys come before the first header.
    Root,
    /// A table with a `[header]`, or an element of an array of tables.
    Header,
    /// The logical table of the inline table `owner`.
    Inline { owner: Id },
    /// A table without a header of its own, defined by dotted keys or by
    /// the header of a sub-table. It is at `key` in `parent`, and keeps
    /// pointing there while it is out of the document for being empty.
    ///
    /// Its keys are written in the section of the closest table above it
    /// which is not dotted, after the keys leading to it from there. See
    /// [`Data::section_of`].
    ///
    /// An `implicit` table is only written through the headers of its
    /// sub-tables, like `a` in a document with `[a.b]` but no `[a]`. It
    /// gets a header of its own once a key is inserted into it.
    Dotted {
        parent: Id,
        key: Box<str>,
        implicit: bool,
    },
}

#[derive(Debug, Clone)]
pub(crate) enum Raw {
    /// A table as seen through keys, built from headers, dotted keys and
    /// inline tables. It has no text of its own.
    Table {
        entries: Vec<(Box<str>, Id)>,
        kind: TableKind,
    },
    String {
        kind: StringKind,
        raw: Box<str>,
        value: Box<str>,
    },
    Integer {
        raw: Box<str>,
        value: i64,
    },
    Float {
        raw: Box<str>,
        value: f64,
    },
    Bool(bool),
    Datetime {
        raw: Box<str>,
        value: Datetime,
    },
    Array {
        items: Vec<ArrayItem>,
        trailing: Box<str>,
    },
    InlineTable {
        items: Vec<InlineItem>,
        trailing: Box<str>,
        table: Id,
    },
    /// An array of tables, built from `[[table]]` headers. Like
    /// [`Raw::Table`] it has no text of its own.
    TableArray(Vec<Id>),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Data {
    values: Vec<Raw>,
    pub(crate) items: Vec<Item>,
    pub(crate) suffix: Box<str>,
}

impl Data {
    pub(crate) fn insert(&mut self, raw: Raw) -> Id {
        let id = Id(NonZeroUsize::MIN.saturating_add(self.values.len()));
        self.values.push(raw);
        id
    }

    #[inline]
    pub(crate) fn get(&self, id: Id) -> Option<&Raw> {
        self.values.get(id.index())
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.values.len()
    }

    /// Drop the values added since the data had `len` values.
    #[inline]
    pub(crate) fn truncate(&mut self, len: usize) {
        self.values.truncate(len);
    }

    pub(crate) fn values_mut(&mut self) -> impl Iterator<Item = &mut Raw> {
        self.values.iter_mut()
    }

    /// Every value with its identifier, in the order they were added.
    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = (Id, &Raw)> {
        self.values
            .iter()
            .enumerate()
            .map(|(n, raw)| (Id(NonZeroUsize::MIN.saturating_add(n)), raw))
    }

    #[inline]
    pub(crate) fn get_mut(&mut self, id: Id) -> Option<&mut Raw> {
        self.values.get_mut(id.index())
    }

    /// Write the whole document.
    pub(crate) fn write_document(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        for item in &self.items {
            self.write_item(item, out)?;
        }

        out.write_str(&self.suffix)
    }

    /// Write a top-level item with the trivia before it.
    pub(crate) fn write_item(&self, item: &Item, out: &mut dyn fmt::Write) -> fmt::Result {
        match item {
            Item::Table { prefix, header, .. } => {
                out.write_str(prefix)?;
                out.write_str(header)?;
            }
            Item::KeyValue {
                prefix,
                key,
                eq,
                value,
                ..
            } => {
                out.write_str(prefix)?;
                out.write_str(key)?;
                out.write_str(eq)?;
                self.write(*value, out)?;
            }
        }

        Ok(())
    }

    /// Write the source text of the given value.
    pub(crate) fn write(&self, id: Id, out: &mut dyn fmt::Write) -> fmt::Result {
        let Some(raw) = self.get(id) else {
            return Ok(());
        };

        match raw {
            Raw::Table { .. } | Raw::TableArray(..) => {}
            Raw::String { raw, .. }
            | Raw::Integer { raw, .. }
            | Raw::Float { raw, .. }
            | Raw::Datetime { raw, .. } => {
                out.write_str(raw)?;
            }
            Raw::Bool(b) => out.write_str(if *b { "true" } else { "false" })?,
            Raw::Array { items, trailing } => {
                out.write_char('[')?;

                for item in items {
                    out.write_str(&item.prefix)?;
                    self.write(item.value, out)?;
                    out.write_str(&item.suffix)?;

                    if item.comma {
                        out.write_char(',')?;
                    }
                }

                out.write_str(trailing)?;
                out.write_char(']')?;
            }
            Raw::InlineTable {
                items, trailing, ..
            } => {
                out.write_char('{')?;

                for item in items {
                    out.write_str(&item.prefix)?;
                    out.write_str(&item.key)?;
                    out.write_str(&item.eq)?;
                    self.write(item.value, out)?;
                    out.write_str(&item.suffix)?;

                    if item.comma {
                        out.write_char(',')?;
                    }
                }

                out.write_str(trailing)?;
                out.write_char('}')?;
            }
        }

        Ok(())
    }
}
