//! Support for non-destructive YAML editing.
//!
//! YAML is parsed with [`from_slice`], which returns a [`Document`], or with
//! [`stream_from_slice`] for a [`Stream`] of several documents. Both are
//! serialized through their [`std::fmt::Display`] and `write_to`
//! implementations.
//!
//! With `serde` support enabled, a [`Document`] can be deserialized through
//! [`serde`] and a [`Value`] can be both serialized and deserialized.
//!
//! ## Specification compliance
//!
//! This parser does not strictly adhere to the [YAML specification].
//!
//! In particular:
//! * Input is not required to be UTF-8. [`Document::write_to`] reproduces
//!   the bytes exactly, but [`Display`][std::fmt::Display] replaces invalid
//!   UTF-8 with `U+FFFD`, so `to_string()` is lossy for such documents.
//! * A byte order mark at the start of the input is not part of any value and
//!   is written back. Anywhere else it is read as text.
//! * Anchors (`&a`) and tags (`!!str`, `!foo`) are read as node properties
//!   but not interpreted: tags are not resolved and `%TAG` handles are not
//!   expanded. Aliases (`*a`) are kept as aliases, see
//!   [`Value::resolve_alias`].
//! * [`from_slice`] reads a single document, so a second document is an
//!   error. Use [`stream_from_slice`] for input with several. Directives such
//!   as `%YAML 1.2` are kept verbatim but not interpreted.
//! * Duplicate keys in a mapping are not rejected.
//! * Plain keys in block [Mappings][Mapping] can be anything on a single
//!   line, the only requirement is that they are succeeded by a colon (`:`)
//!   followed by whitespace. Quoted keys may be followed directly by a colon
//!   in block mappings too, so `"a":1` is accepted.
//! * Keys are looked up by their text, whatever their type. A collection used
//!   as a key, such as `[a, b]: c`, has the text of the collection. In block
//!   mappings, explicit `?` keys, aliases used as keys and keys with
//!   properties are also available as values, see
//!   [`Key::as_value`][mapping::Key::as_value].
//! * [Sequences][Sequence] can also be anything, everything after the `-` is
//!   used as a value.
//! * Plain scalars resolve as in the YAML 1.2 core schema (`null`, `Null`,
//!   `NULL` and `~`; `true`/`True`/`TRUE` and the same for `false`; decimal,
//!   `0x` and `0o` integers, floats, `.inf` and `.nan`), except that, like
//!   libyaml, a decimal integer with a leading zero such as `007` is a string.
//!
//! This means that we will validly parse both spec and non-spec compliant YAML.
//! The key here is that editing performed by this crate is non-destructive. So
//! if the source is spec compliant YAML, then we will produce spec compliant
//! YAML. If the source is **not** spec compliant YAML we will produce similarly
//! non-spec compliant YAML.
//!
//! If you want to ensure that valid YAML is produced, we recommend that you
//! enable the `serde` feature and use a crate such as [`serde-yaml`]. But keep in
//! mind that it will not preserve the original structure of the document. See
//! the [`serde` module][serde] for how this is done.
//!
//! <br>
//!
//! ## Nesting
//!
//! A value may be inside of at most 128 mappings and sequences, counting the
//! root: the `1` in `a: [1]` is inside of a mapping and a sequence. Input
//! nested deeper is rejected with [`ErrorKind::TooDeep`]. Edits, such as
//! [`ValueMut::make_sequence`], keep working past the limit, but the document
//! they write is not parsed again.
//!
//! <br>
//!
//! ## Pretty printing
//!
//! A document is written back exactly as it was parsed. To write it with a
//! new layout instead, use [`Document::pretty`] or
//! [`Document::write_pretty_to`] with a [`Format`], which sets the
//! indentation, how collections are laid out and how strings are quoted. The
//! document itself is left untouched, and so are its values, comments and,
//! unless asked to quote strings differently, the text of its scalars.
//!
//! ```
//! use nondestructive::yaml::{self, Format, Layout};
//!
//! let doc = yaml::from_slice("name:   example\ntags: [a, b] # Tags.\n")?;
//!
//! let format = Format::new().indent(4);
//! assert_eq!(doc.pretty(&format).to_string(), "name: example\ntags:\n    - a\n    - b # Tags.\n");
//!
//! let format = Format::new().layout(Layout::Preserve);
//! assert_eq!(doc.pretty(&format).to_string(), "name: example\ntags: [a, b] # Tags.\n");
//! # Ok::<_, Box<dyn std::error::Error>>(())
//! ```
//!
//! <br>
//!
//! ## Serde support
//!
//! Serde is supported through the `serde` feature, see the
//! [`serde` module][serde] for documentation.
//!
//! # Examples
//!
//! ```
//! use anyhow::Context;
//! use nondestructive::yaml;
//!
//! let doc = yaml::from_slice("32")?;
//! assert_eq!(doc.as_ref().as_u32(), Some(32));
//!
//! # Ok::<_, Box<dyn std::error::Error>>(())
//! ```
//!
//! [`serde-yaml`]: https://docs.rs/serde_yaml
//! [YAML specification]: https://yaml.org/

#[cfg(test)]
mod tests;

#[macro_use]
mod parsing;
pub(crate) use self::parsing::Parser;

mod any;
pub use self::any::Any;

mod any_mut;
pub use self::any_mut::AnyMut;

mod data;
pub use self::data::Id;

mod error;
mod gap;
pub use self::error::{Error, ErrorKind};

mod document;
pub use self::document::Document;

mod stream;
pub use self::stream::Stream;

mod pretty;
pub use self::pretty::{Format, Layout, Pretty, Quotes};

mod prefix;

mod raw;

mod sink;
#[cfg(any(feature = "serde-edits", feature = "musli02"))]
mod snapshot;

mod value;
pub use self::value::{Block, Chomp, Null, Separator, StringKind, Value};

mod value_mut;
pub use self::value_mut::ValueMut;

mod number;
pub use self::number::Number;

mod string;
pub use self::string::String;

pub mod sequence;
#[doc(inline)]
pub use self::sequence::{Sequence, SequenceMut};

pub mod mapping;
#[doc(inline)]
pub use self::mapping::{Mapping, MappingMut};

#[cfg(feature = "serde")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "serde")))]
pub mod serde;

#[cfg(any(feature = "serde", feature = "serde-edits", feature = "musli02"))]
mod serde_hint {
    #[cfg(feature = "serde-edits")]
    use serde::{Deserialize, Serialize};

    /// A number hint associated with a deserialized number.
    #[derive(Debug, Clone, Copy)]
    #[cfg_attr(feature = "serde-edits", derive(Serialize, Deserialize))]
    #[cfg_attr(feature = "serde-edits", serde(tag = "kind"))]
    #[cfg_attr(
        feature = "musli02",
        derive(musli_core02::Encode, musli_core02::Decode),
        musli(crate = musli_core02)
    )]
    pub(crate) enum RawNumberHint {
        /// A 32-bit float.
        Float32,
        /// A 64-bit float.
        Float64,
        /// An unsigned 8-bit number.
        Unsigned8,
        /// An unsigned 16-bit number.
        Unsigned16,
        /// An unsigned 32-bit number.
        Unsigned32,
        /// An unsigned 64-bit number.
        Unsigned64,
        /// An unsigned 128-bit number.
        Unsigned128,
        /// A signed 8-bit number.
        Signed8,
        /// A signed 16-bit number.
        Signed16,
        /// A signed 32-bit number.
        Signed32,
        /// A signed 64-bit number.
        Signed64,
        /// A signed 128-bit number.
        Signed128,
    }

    pub(crate) const F32: RawNumberHint = RawNumberHint::Float32;
    pub(crate) const F64: RawNumberHint = RawNumberHint::Float64;
    pub(crate) const U8: RawNumberHint = RawNumberHint::Unsigned8;
    pub(crate) const U16: RawNumberHint = RawNumberHint::Unsigned16;
    pub(crate) const U32: RawNumberHint = RawNumberHint::Unsigned32;
    pub(crate) const U64: RawNumberHint = RawNumberHint::Unsigned64;
    pub(crate) const U128: RawNumberHint = RawNumberHint::Unsigned128;
    pub(crate) const I8: RawNumberHint = RawNumberHint::Signed8;
    pub(crate) const I16: RawNumberHint = RawNumberHint::Signed16;
    pub(crate) const I32: RawNumberHint = RawNumberHint::Signed32;
    pub(crate) const I64: RawNumberHint = RawNumberHint::Signed64;
    pub(crate) const I128: RawNumberHint = RawNumberHint::Signed128;
}

#[cfg(not(any(feature = "serde", feature = "serde-edits", feature = "musli02")))]
mod serde_hint {
    #[derive(Debug, Clone, Copy)]
    #[repr(transparent)]
    #[non_exhaustive]
    pub(crate) struct RawNumberHint;

    pub(crate) const F32: RawNumberHint = RawNumberHint;
    pub(crate) const F64: RawNumberHint = RawNumberHint;
    pub(crate) const U8: RawNumberHint = RawNumberHint;
    pub(crate) const U16: RawNumberHint = RawNumberHint;
    pub(crate) const U32: RawNumberHint = RawNumberHint;
    pub(crate) const U64: RawNumberHint = RawNumberHint;
    pub(crate) const U128: RawNumberHint = RawNumberHint;
    pub(crate) const I8: RawNumberHint = RawNumberHint;
    pub(crate) const I16: RawNumberHint = RawNumberHint;
    pub(crate) const I32: RawNumberHint = RawNumberHint;
    pub(crate) const I64: RawNumberHint = RawNumberHint;
    pub(crate) const I128: RawNumberHint = RawNumberHint;
}

/// Parse a YAML document.
///
/// # Errors
///
/// Errors in case the document cannot be parsed as YAML, such as values
/// nested deeper than the limit of 128, see [`ErrorKind::TooDeep`].
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::yaml;
///
/// let input = "name: nondestructive # the crate\nversion: 1\n";
/// let mut doc = yaml::from_slice(input)?;
///
/// let mut root = doc.as_mut().into_mapping_mut().context("not a mapping")?;
/// root.insert_u32("version", 2);
///
/// assert_eq!(doc.to_string(), "name: nondestructive # the crate\nversion: 2\n");
///
/// assert!(yaml::from_slice("[1, 2]\n3\n").is_err());
/// # Ok::<_, anyhow::Error>(())
/// ```
pub fn from_slice<D>(input: D) -> Result<Document, Error>
where
    D: AsRef<[u8]>,
{
    let parser = Parser::new(input.as_ref());
    parser.parse()
}

/// Parse a stream of YAML documents, separated by `---` and `...` markers.
///
/// # Errors
///
/// Errors in case the stream cannot be parsed as YAML, such as values nested
/// deeper than the limit of 128, see [`ErrorKind::TooDeep`].
///
/// # Examples
///
/// ```
/// use nondestructive::yaml;
///
/// let input = "--- a\n--- b\n";
/// let stream = yaml::stream_from_slice(input)?;
///
/// let values = stream
///     .documents()
///     .iter()
///     .map(|d| d.as_ref().as_str())
///     .collect::<Vec<_>>();
///
/// assert_eq!(values, [Some("a"), Some("b")]);
/// assert_eq!(stream.to_string(), input);
/// # Ok::<_, Box<dyn std::error::Error>>(())
/// ```
pub fn stream_from_slice<D>(input: D) -> Result<Stream, Error>
where
    D: AsRef<[u8]>,
{
    let parser = Parser::new(input.as_ref());
    parser.parse_stream()
}
