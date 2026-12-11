use core::fmt;

use alloc::vec::Vec;

use std::io;

use bstr::BStr;
#[cfg(feature = "serde-edits")]
use serde::{Deserialize, Serialize};

use crate::yaml::{Document, Format, Pretty};

/// A whitespace preserving stream of YAML documents, as parsed by
/// [`stream_from_slice`][crate::yaml::stream_from_slice].
///
/// Each document keeps the markers, directives and comments around it, so
/// writing the stream reproduces its input byte for byte.
///
/// # Examples
///
/// ```
/// use nondestructive::yaml;
///
/// let input = "first: 1\n---\nsecond: 2\n...\n";
/// let mut stream = yaml::stream_from_slice(input)?;
///
/// assert_eq!(stream.documents().len(), 2);
///
/// let second = stream.documents()[1].as_ref().as_mapping();
/// assert_eq!(second.and_then(|m| m.get("second")?.as_u32()), Some(2));
///
/// stream.documents_mut()[0].as_mut().set_u32(42);
/// assert_eq!(stream.to_string(), "42\n---\nsecond: 2\n...\n");
/// # Ok::<_, Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone)]
#[cfg_attr(feature = "serde-edits", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "musli02",
    derive(musli_core02::Encode, musli_core02::Decode),
    musli(crate = musli_core02)
)]
pub struct Stream {
    documents: Vec<Document>,
    /// Text after the last document which belongs to none, such as the
    /// comments of a stream without documents.
    suffix: Vec<u8>,
}

impl Stream {
    pub(crate) fn from_parsed(documents: Vec<Document>, suffix: Vec<u8>) -> Self {
        Self { documents, suffix }
    }

    /// The documents of the stream, in order.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// let stream = yaml::stream_from_slice("--- 1\n--- 2\n")?;
    ///
    /// let values = stream.documents().iter().map(|d| d.as_ref().as_u32()).collect::<Vec<_>>();
    /// assert_eq!(values, [Some(1), Some(2)]);
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    #[inline]
    pub fn documents(&self) -> &[Document] {
        &self.documents
    }

    /// The documents of the stream, in order, for editing.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// let mut stream = yaml::stream_from_slice("--- 1 # one\n--- 2\n")?;
    ///
    /// for document in stream.documents_mut() {
    ///     document.as_mut().set_string("x");
    /// }
    ///
    /// assert_eq!(stream.to_string(), "--- x # one\n--- x\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[inline]
    pub fn documents_mut(&mut self) -> &mut [Document] {
        &mut self.documents
    }

    pub(crate) fn suffix_bytes(&self) -> &[u8] {
        &self.suffix
    }

    /// Pretty print the stream, see [`Document::pretty`].
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml::{self, Format};
    ///
    /// let stream = yaml::stream_from_slice("--- {a: 1}\n--- [1, 2]\n")?;
    /// let format = Format::new();
    /// assert_eq!(stream.pretty(&format).to_string(), "---\na: 1\n---\n- 1\n- 2\n");
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub fn pretty<'a>(&'a self, format: &'a Format) -> Pretty<'a> {
        Pretty::stream(self, format)
    }

    /// Write the stream pretty printed to the given `output`, see
    /// [`Stream::pretty`].
    ///
    /// # Errors
    ///
    /// Raises an I/O error if the underlying resource being written to raises
    /// it.
    pub fn write_pretty_to<O>(&self, output: O, format: &Format) -> io::Result<()>
    where
        O: io::Write,
    {
        Pretty::stream(self, format).write_to(output)
    }

    /// Write the bytes of the stream to the given `output`.
    ///
    /// # Errors
    ///
    /// Raises an I/O error if the underlying resource being written to raises
    /// it.
    ///
    /// # Examples
    ///
    /// ```
    /// use nondestructive::yaml;
    ///
    /// let input = "# comment\n--- a\n...\n--- b\n";
    /// let stream = yaml::stream_from_slice(input)?;
    ///
    /// let mut output = Vec::new();
    /// stream.write_to(&mut output)?;
    /// assert_eq!(output, input.as_bytes());
    /// # Ok::<_, Box<dyn std::error::Error>>(())
    /// ```
    pub fn write_to<O>(&self, mut output: O) -> io::Result<()>
    where
        O: io::Write,
    {
        for document in &self.documents {
            document.write_to(&mut output)?;
        }

        output.write_all(&self.suffix)
    }
}

impl fmt::Display for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for document in &self.documents {
            document.fmt(f)?;
        }

        BStr::new(&self.suffix).fmt(f)
    }
}

impl fmt::Debug for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stream")
            .field("documents", &self.documents)
            .field("suffix", &BStr::new(&self.suffix))
            .finish()
    }
}
