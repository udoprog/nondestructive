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
    pub(crate) eq: Box<str>,
    pub(crate) value: Id,
    pub(crate) suffix: Box<str>,
    pub(crate) comma: bool,
}

#[derive(Debug, Clone)]
pub(crate) enum Raw {
    /// A table as seen through keys, built from headers, dotted keys and
    /// inline tables. It has no text of its own.
    Table(Vec<(Box<str>, Id)>),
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
    pub(crate) fn get_mut(&mut self, id: Id) -> Option<&mut Raw> {
        self.values.get_mut(id.index())
    }

    /// Write the source text of the given value.
    pub(crate) fn write(&self, id: Id, out: &mut dyn fmt::Write) -> fmt::Result {
        let Some(raw) = self.get(id) else {
            return Ok(());
        };

        match raw {
            Raw::Table(..) | Raw::TableArray(..) => {}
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
