use core::fmt;

use alloc::string::String;
use alloc::vec::Vec;

use std::io;

#[cfg(feature = "serde-edits")]
use serde::{Deserialize, Serialize};

use crate::yaml::data::{Data, Id, StringId};
use crate::yaml::raw::{Null, Raw, BOM, NEWLINE};
use crate::yaml::sink::{FmtSink, IoSink, Sink};
use crate::yaml::{Format, Pretty, Value, ValueMut};

/// A whitespace preserving YAML document.
///
/// # Examples
///
/// ```
/// use anyhow::Context;
/// use nondestructive::yaml;
///
/// let input = r#"
/// %YAML 1.2
/// ---
/// first: 32
/// second: 64
/// "#;
///
/// let doc = yaml::from_slice(input)?;
///
/// let root = doc.as_ref().as_mapping().context("missing root")?;
/// assert_eq!(root.get("first").and_then(|v| v.as_u32()), Some(32));
/// assert_eq!(root.get("second").and_then(|v| v.as_u32()), Some(64));
/// assert_eq!(doc.to_string(), input);
/// # Ok::<_, anyhow::Error>(())
/// ```
#[derive(Clone)]
#[cfg_attr(feature = "serde-edits", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "serde-edits",
    serde(try_from = "crate::yaml::snapshot::Snapshot")
)]
#[cfg_attr(
    feature = "musli02",
    derive(musli_core02::Encode),
    musli(crate = musli_core02)
)]
pub struct Document {
    pub(crate) root: Id,
    pub(crate) data: Data,
}

impl Document {
    /// Construct a new empty document.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml::{Document, Separator};
    ///
    /// let mut doc = Document::new();
    /// assert_eq!(doc.to_string(), "\n");
    ///
    /// let mut mapping_item = doc.as_mut().make_mapping();
    /// mapping_item.insert("foo", Separator::Auto).set_u32(42);
    /// assert_eq!(doc.to_string(), "foo: 42\n");
    /// ```
    #[must_use]
    pub fn new() -> Self {
        let mut data = Data::default();
        let prefix = data.insert_str(b"");
        let root = data.insert(Raw::Null(Null::Empty), prefix, None);
        let suffix = data.insert_str([NEWLINE]);
        data.set_suffix(suffix);

        Self { root, data }
    }

    /// Construct a new document.
    pub(crate) fn from_parsed(suffix: StringId, root: Id, mut data: Data) -> Self {
        data.set_suffix(suffix);
        Self { root, data }
    }

    /// Get the document as a [`Value`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice("32")?;
    /// assert_eq!(doc.as_ref().as_u32(), Some(32));
    ///
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn as_ref(&self) -> Value<'_> {
        Value::new(&self.data, self.root)
    }

    /// Get the document as a [`ValueMut`].
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice("  32")?;
    /// doc.as_mut().set_u32(42);
    /// assert_eq!(doc.to_string(), "  42");
    ///
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn as_mut(&mut self) -> ValueMut<'_> {
        ValueMut::new(&mut self.data, self.root)
    }

    /// Get the given value.
    ///
    /// If [`Id`]'s are shared between documents, this might also result in
    /// unspecified behavior, such as it referencing a random value in the other
    /// document.
    ///
    /// The identifier of a value which has been removed reads as null, unless
    /// it has been given to a value added since.
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     first: 32
    ///     second: [1, 2, 3]
    ///     "
    /// )?;
    ///
    /// let root = doc.as_ref().as_mapping().context("missing mapping")?;
    /// let second = root.get("second").context("missing second")?;
    /// let id = second.id();
    ///
    /// let mut root = doc.as_mut().into_mapping_mut().context("missing mapping")?;
    /// assert!(root.remove("second"));
    ///
    /// assert!(doc.value(id).is_null());
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let doc = yaml::from_slice(
    ///     r"
    ///     first: 32
    ///     second: [1, 2, 3]
    ///     "
    /// )?;
    ///
    /// let root = doc.as_ref().as_mapping().context("missing mapping")?;
    /// let second = root.get("second").context("missing second")?;
    /// let id = second.id();
    ///
    /// // Reference the same value again using the id.
    /// assert_eq!(doc.value(id).to_string(), "[1, 2, 3]");
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn value(&self, id: Id) -> Value<'_> {
        Value::new(&self.data, self.data.value_id(id))
    }

    /// Get the given value mutably.
    ///
    /// If [`Id`]'s are shared between documents, this might also result in
    /// unspecified behavior, such as it referencing a random value in the other
    /// document.
    ///
    /// The identifier of a value which has been removed reads as null and
    /// changing it does nothing, unless it has been given to a value added since.
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     first: 32
    ///     second: [1, 2, 3]
    ///     "
    /// )?;
    ///
    /// let root = doc.as_ref().as_mapping().context("missing mapping")?;
    /// let second = root.get("second").context("missing second")?;
    /// let id = second.id();
    ///
    /// let mut root = doc.as_mut().into_mapping_mut().context("missing mapping")?;
    /// assert!(root.remove("second"));
    ///
    /// doc.value_mut(id).set_u32(1);
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     first: 32
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     first: 32
    ///     second: [1, 2, 3]
    ///     "
    /// )?;
    ///
    /// let root = doc.as_ref().as_mapping().context("missing mapping")?;
    /// let second = root.get("second").context("missing second")?;
    /// let id = second.id();
    ///
    /// // Reference the same value again using the id.
    /// doc.value_mut(id).set_string("Hello World");
    ///
    /// assert_eq!(
    ///     doc.to_string(),
    ///     r"
    ///     first: 32
    ///     second: Hello World
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn value_mut(&mut self, id: Id) -> ValueMut<'_> {
        let id = self.data.value_id(id);
        ValueMut::new(&mut self.data, id)
    }

    /// Write the bytes of the document to the given `output`.
    ///
    /// # Errors
    ///
    /// Raises an I/O error if the underlying resource being written to raises
    /// it.
    ///
    /// # Examples
    ///
    /// ```
    /// use anyhow::Context;
    /// use nondestructive::yaml;
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     string
    ///     "
    /// )?;
    ///
    /// let mut mapping = doc.as_mut().make_mapping();
    /// mapping.insert_u32("first", 1);
    /// mapping.insert_u32("second", 2);
    ///
    /// let mut out = Vec::new();
    /// doc.write_to(&mut out)?;
    ///
    /// assert_eq!(
    ///     &out[..],
    ///     br"
    ///     first: 1
    ///     second: 2
    ///     "
    /// );
    ///
    /// let mut doc = yaml::from_slice(
    ///     r"
    ///     first: second
    ///     "
    /// )?;
    ///
    /// let mut mapping = doc.as_mut().into_mapping_mut().and_then(|m| Some(m.get_into_mut("first")?.make_mapping())).context("missing first")?;
    /// mapping.insert_u32("second", 2);
    /// mapping.insert_u32("third", 3);
    ///
    /// let mut out = Vec::new();
    /// doc.write_to(&mut out)?;
    ///
    /// assert_eq!(
    ///     &out[..],
    ///     br"
    ///     first:
    ///       second: 2
    ///       third: 3
    ///     "
    /// );
    /// # Ok::<_, anyhow::Error>(())
    /// ```
    pub fn write_to<O>(&self, output: O) -> io::Result<()>
    where
        O: io::Write,
    {
        self.write(&mut IoSink(output))
    }

    /// Pretty print the document with the given `format`.
    ///
    /// This writes the document with a new layout, while the document itself
    /// is left as it is. Values and the exact text of scalars are kept, and so
    /// are comments, which are moved along with the entries they belong to.
    /// The text before and after the root value, such as a `---` marker, is
    /// kept as written apart from trailing whitespace.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml::{self, Format};
    ///
    /// let doc = yaml::from_slice("# Settings.\nname:    \"example\"\ntags: [a,   b] # Two tags.\n")?;
    ///
    /// let format = Format::new();
    ///
    /// assert_eq!(
    ///     doc.pretty(&format).to_string(),
    ///     "# Settings.\nname: \"example\"\ntags:\n  - a\n  - b # Two tags.\n"
    /// );
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn pretty<'a>(&'a self, format: &'a Format) -> Pretty<'a> {
        Pretty::document(self, format)
    }

    /// Write the document pretty printed to the given `output`, see
    /// [`Document::pretty`].
    ///
    /// # Errors
    ///
    /// Raises an I/O error if the underlying resource being written to raises
    /// it.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml::{self, Format};
    ///
    /// let doc = yaml::from_slice("a: {b: 1}\n")?;
    ///
    /// let mut out = Vec::new();
    /// doc.write_pretty_to(&mut out, &Format::new().indent(4))?;
    /// assert_eq!(out, b"a:\n    b: 1\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    pub fn write_pretty_to<O>(&self, output: O, format: &Format) -> io::Result<()>
    where
        O: io::Write,
    {
        Pretty::document(self, format).write_to(output)
    }

    fn write<S>(&self, sink: &mut S) -> Result<(), S::Error>
    where
        S: Sink,
    {
        if self.data.bom {
            sink.write(BOM)?;
        }

        sink.write(self.data.prefix(self.root))?;
        self.data.raw(self.root).write(&self.data, sink, None)?;
        sink.write(self.data.suffix())
    }
}

impl fmt::Display for Document {
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // If we're running in debug mode, assert that the produced document
        // matches whatever would've been produced through `Document::write_to`.
        //
        // This is only enabled with `--cfg nondestructive_write_to_eq`.
        if cfg!(nondestructive_write_to_eq) {
            use bstr::BStr;
            use std::fmt::Write;

            #[repr(transparent)]
            struct Inner<'a>(&'a Document);

            impl fmt::Display for Inner<'_> {
                #[inline]
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    self.0.write(&mut FmtSink(f))
                }
            }

            let mut string = String::new();
            write!(string, "{}", Inner(self))?;
            let mut bytes = Vec::new();

            self.write_to(&mut bytes).map_err(|_| fmt::Error)?;

            // Text which is not UTF-8 is replaced when displayed.
            if core::str::from_utf8(&bytes).is_ok() {
                debug_assert_eq!(
                    BStr::new(string.as_bytes()),
                    BStr::new(&bytes),
                    "nondestructive_write_to_eq: ensure write_to produces the same output"
                );
            }

            return string.fmt(f);
        }

        self.write(&mut FmtSink(f))
    }
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("suffix", &self.data.suffix())
            .field("root", &self.root)
            .finish_non_exhaustive()
    }
}
