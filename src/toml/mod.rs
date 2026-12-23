//! Support for non-destructive TOML editing.
//!
//! TOML is parsed with [`from_slice`], which returns a [`Document`]. It is
//! written back through its [`std::fmt::Display`] and
//! [`write_to`][Document::write_to] implementations, which reproduce the
//! input byte for byte, whitespace and comments included.
//!
//! Values are reached from the root table through [`Document::as_ref`]. A
//! table is the same [`Table`] whether it comes from a `[table]` header,
//! dotted keys or an inline table.
//!
//! Values are edited through [`Document::as_mut`], which gives a
//! [`ValueMut`], and from it a [`TableMut`] or an [`ArrayMut`]. An edit only
//! touches the text of what it changes: a new key is written beside the
//! table's other keys, in the same style, and comments and formatting
//! elsewhere are kept.
//!
//! Where a value is written in the text of a document is given by
//! [`Document::span`], and where a key is written by [`Table::key_span`].
//!
//! ## Nesting
//!
//! A value may be inside of at most 128 tables and arrays, not counting the
//! root table. This includes the tables made by dotted keys and headers: the
//! `1` in `a.b = [1]` is inside of the table `a` and an array. Input nested
//! deeper is rejected with [`ErrorKind::TooDeep`], and so are edits which
//! parse text, such as [`ValueMut::set_raw`] and [`TableMut::insert_entry`].
//! Other edits, such as [`ArrayMut::push_array`], keep working past the limit,
//! but the document they write is not parsed again.
//!
//! ## Pretty printing
//!
//! A document is written back exactly as it was parsed. To write it with a
//! new layout instead, use [`Document::pretty`] or
//! [`Document::write_pretty_to`] with a [`Format`], which sets how arrays are
//! laid out, how strings are quoted and the indentation. Spacing around keys
//! and values and the empty lines between tables are normalised. The
//! document itself is left untouched, and so are its values and comments.
//!
//! ```
//! use nondestructive::toml::{self, Format, Layout};
//!
//! let doc = toml::from_slice("name='example'\ntags=[ 'a','b' ] # Tags.\n[dependencies]\n")?;
//!
//! let format = Format::new();
//! assert_eq!(doc.pretty(&format).to_string(), "name = 'example'\ntags = ['a', 'b'] # Tags.\n\n[dependencies]\n");
//!
//! let format = Format::new().layout(Layout::Expanded);
//! assert_eq!(doc.pretty(&format).to_string(), "name = 'example'\ntags = [\n    'a',\n    'b',\n] # Tags.\n\n[dependencies]\n");
//! # Ok::<_, Box<dyn std::error::Error>>(())
//! ```
//!
//! ## Specification compliance
//!
//! This module reads all of [TOML 1.0] and rejects input which is not valid
//! TOML 1.0, such as duplicate keys or tables. It is checked against every
//! valid and invalid case of the [toml-test] suite. Additions of later TOML
//! versions are rejected too, such as trailing commas or newlines in inline
//! tables and times without seconds.
//!
//! An array of tables (`[[table]]`) is an [`Array`] of [`Table`]s. Dates and
//! times are [`Datetime`]s, and their text as written is the [`Value`]'s
//! [`Display`][std::fmt::Display].
//!
//! # Examples
//!
//! ```
//! use anyhow::Context;
//! use nondestructive::toml;
//!
//! let doc = toml::from_slice(
//!     r#"
//!     [package]
//!     name = "nondestructive" # The name.
//!     "#
//! )?;
//!
//! let root = doc.as_ref().as_table().context("missing root")?;
//! let package = root.get("package").and_then(|v| v.as_table()).context("missing package")?;
//! assert_eq!(package.get("name").and_then(|v| v.as_str()), Some("nondestructive"));
//! # Ok::<_, anyhow::Error>(())
//! ```
//!
//! Editing a document:
//!
//! ```
//! use anyhow::Context;
//! use nondestructive::toml;
//!
//! let mut doc = toml::from_slice(
//!     r#"
//!     [package]
//!     name = "nondestructive" # The name.
//!     "#
//! )?;
//!
//! let mut root = doc.as_mut().into_table_mut().context("missing root")?;
//! let mut package = root.get_mut("package").and_then(|v| v.into_table_mut()).context("missing package")?;
//! package.insert_string("version", "1.0.0");
//!
//! assert_eq!(
//!     doc.to_string(),
//!     r#"
//!     [package]
//!     name = "nondestructive" # The name.
//!     version = "1.0.0"
//!     "#
//! );
//! # Ok::<_, anyhow::Error>(())
//! ```
//!
//! [TOML 1.0]: https://toml.io/en/v1.0.0
//! [toml-test]: https://github.com/toml-lang/toml-test

#[cfg(test)]
mod tests;

mod parsing;

mod edit;

mod body;

mod span;

mod entry;
pub use self::entry::Entry;

mod any;
pub use self::any::Any;

mod any_mut;
pub use self::any_mut::AnyMut;

mod array;
pub use self::array::Array;

mod array_mut;
pub use self::array_mut::ArrayMut;

mod data;
pub use self::data::{Id, StringKind};

mod datetime;
pub use self::datetime::{Date, Datetime, Offset, Time};

mod document;
pub use self::document::Document;

mod pretty;
pub use self::pretty::{Format, Layout, Pretty, Quotes};

mod error;
pub use self::error::{Error, ErrorKind};

mod table;
pub use self::table::Table;

mod table_mut;
pub use self::table_mut::TableMut;

mod value;
pub use self::value::Value;

mod value_mut;
pub use self::value_mut::ValueMut;

/// Iterators over the contents of tables and arrays.
pub mod iter {
    pub use super::array::Iter as ArrayIter;
    pub use super::table::Iter as TableIter;
}

/// Parse a TOML document.
///
/// # Errors
///
/// Errors if the input is not TOML this module can read, such as values
/// nested deeper than the limit of 128, see [`ErrorKind::TooDeep`].
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::toml;
///
/// let doc = toml::from_slice("answer = 42")?;
/// let root = doc.as_ref().as_table().context("missing root")?;
/// assert_eq!(root.get("answer").and_then(|v| v.as_i64()), Some(42));
/// # Ok::<_, anyhow::Error>(())
/// ```
pub fn from_slice<D>(input: D) -> Result<Document, Error>
where
    D: AsRef<[u8]>,
{
    let input = input.as_ref();

    let input = match core::str::from_utf8(input) {
        Ok(input) => input,
        Err(error) => {
            let start = error.valid_up_to();
            let end = start.saturating_add(error.error_len().unwrap_or(1));
            return Err(Error::new(start..end, ErrorKind::InvalidUtf8));
        }
    };

    parsing::Parser::new(input).parse_document()
}
